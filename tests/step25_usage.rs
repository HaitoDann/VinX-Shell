//! Retours des testeurs d'usage (débutant, bash, admin, IDE) : chaque
//! problème bloquant corrigé garde ici son test.

use std::process::Command;

fn vxs(code: &str, dir: &std::path::Path) -> (bool, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(["-c", code])
        .current_dir(dir)
        .env("VXS_LANG", "fr")
        .env("VXS_UNDO", "0")
        .env("VXS_AUDIT_LOG", dir.join("audit.log"))
        .output()
        .unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

/// `rm $base/cache --recursive` supprimait tout `$base` : le mot était
/// coupé en deux arguments.
#[test]
fn variable_collee_a_un_chemin_reste_un_seul_argument() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("base/cache")).unwrap();
    std::fs::write(d.path().join("base/garder.txt"), "x").unwrap();
    let (ok, _, err) = vxs(
        "let base = \"./base\"\nrm $base/cache --recursive",
        d.path(),
    );
    assert!(ok, "{err}");
    assert!(!d.path().join("base/cache").exists());
    assert!(
        d.path().join("base/garder.txt").exists(),
        "tout $base supprimé"
    );
    let (_, out, _) = vxs("let v = \"1.2\"; print ./release/$v", d.path());
    assert_eq!(out.trim(), "./release/1.2");
}

/// `mkdir a && cd a` créait les dossiers `&&` et `cd`.
#[test]
fn operateurs_de_bash_refuses_avec_l_equivalent() {
    let d = tempfile::tempdir().unwrap();
    for (code, aide) in [
        ("mkdir a && cd a", "`;`"),
        ("ls > liste.txt", "save"),
        ("ls 2>/dev/null", "try"),
        ("ls || print non", "try"),
    ] {
        let (ok, _, err) = vxs(code, d.path());
        assert!(!ok, "{code} accepté");
        assert!(
            err.contains("n'existe pas en VXS") && err.contains(aide),
            "{code} : {err}"
        );
    }
    assert!(!d.path().join("&&").exists() && !d.path().join("a").exists());
    // une comparaison reste une comparaison
    let (ok, out, _) = vxs("print (3 > 2)", d.path());
    assert!(ok && out.trim() == "true");
}

/// Le README utilise `ls *.jpg`, qui n'existait pas.
#[test]
fn ls_accepte_un_motif_et_un_fichier() {
    let d = tempfile::tempdir().unwrap();
    for f in ["a.jpg", "b.jpg", "c.txt"] {
        std::fs::write(d.path().join(f), "x").unwrap();
    }
    let (ok, out, err) = vxs("ls *.jpg -> length", d.path());
    assert!(ok, "{err}");
    assert_eq!(out.trim(), "2");
    let (_, out, _) = vxs("ls ./?.txt -> length", d.path());
    assert_eq!(out.trim(), "1");
    let (ok, out, err) = vxs("ls c.txt -> length", d.path());
    assert!(ok && out.trim() == "1", "{err}");
}

/// Le REPL se fermait (« Input/output error ») après une commande
/// introuvable : le terminal restait au programme qui n'avait pas démarré.
#[cfg(target_os = "linux")]
#[test]
fn repl_survit_a_une_commande_introuvable() {
    if Command::new("python3").arg("-V").output().is_err() {
        eprintln!("python3 absent : test sauté");
        return;
    }
    const DRIVER: &str = r#"
import os, pty, sys, time, select, re
exe = sys.argv[1]
pid, fd = pty.fork()
if pid == 0:
    os.environ['VXS_LANG'] = 'fr'
    os.execv(exe, [exe, '--no-config'])
out = b''
def rd(t):
    global out
    end = time.time() + t
    while time.time() < end:
        r, _, _ = select.select([fd], [], [], 0.05)
        if r:
            try:
                out += os.read(fd, 65536)
            except OSError:
                return
rd(1)
for c in [b'gti-introuvable\r', b'print ("ENCORE-" + "LA")\r', b'exit\r']:
    try:
        os.write(fd, c)
    except OSError:
        break
    rd(1.5)
os.waitpid(pid, 0)
print(re.sub(rb'\x1b\[[0-9;:?]*[a-zA-Z]', b'', out).decode(errors='replace'))
"#;
    let o = Command::new("python3")
        .args(["-c", DRIVER, env!("CARGO_BIN_EXE_vxs")])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("introuvable"), "{out}");
    assert!(out.contains("ENCORE-LA"), "REPL fermé :\n{out}");
}

/// `VXS_STRICT=1 vxs -c …` et `… | vxs` contournaient le mode strict ; les
/// refus n'étaient pas journalisés.
#[test]
fn mode_strict_et_trust_couvrent_c_et_journal() {
    let d = tempfile::tempdir().unwrap();
    let log = d.path().join("audit.log");
    let run = |args: &[&str], strict: bool| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_vxs"));
        c.args(args)
            .current_dir(d.path())
            .env("VXS_LANG", "fr")
            .env("VXS_AUDIT_LOG", &log)
            .env("HOME", d.path())
            .env("XDG_STATE_HOME", d.path().join("state"));
        if strict {
            c.env("VXS_STRICT", "1");
        }
        c.output().unwrap()
    };
    assert!(!run(&["-c", "print 1"], true).status.success());
    assert!(run(&["-c", "needs all\nprint 1"], true).status.success());
    assert!(!run(&["--require-trust", "-c", "print 1"], false)
        .status
        .success());
    let journal = std::fs::read_to_string(&log).unwrap();
    let lignes: Vec<serde_json::Value> = journal
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(
        lignes.iter().filter(|e| e["phase"] == "denied").count(),
        2,
        "{journal}"
    );
    let run_ev = lignes
        .iter()
        .find(|e| e["phase"] == "run")
        .expect("événement run");
    assert_eq!(run_ev["needs"], "all");
    assert_eq!(run_ev["sha256"].as_str().unwrap().len(), 64);
    assert!(run_ev["host"].is_string() && run_ev["user"].is_string());
}

/// F7 classait en erreur le refus voulu de la démo, et F8 proposait le
/// droit refusé : un refus dans un `try` est un simple avertissement.
#[test]
fn refus_attrape_par_try_n_est_pas_une_erreur() {
    let d = tempfile::tempdir().unwrap();
    let src = "needs {\n    read .\n}\ntry {\n    \"x\" -> save ./interdit.txt\n} catch e {\n    print \"bloqué\"\n}\n";
    std::fs::write(d.path().join("s.vxs"), src).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(["check", "s.vxs"])
        .current_dir(d.path())
        .env("VXS_LANG", "fr")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{out}");
    assert!(
        out.contains("attention") && out.contains("attrapé par try"),
        "{out}"
    );
    assert!(
        !out.contains("write ./interdit.txt"),
        "droit refusé proposé : {out}"
    );
}

/// Le tutoriel tapé dans le REPL : une ligne qui commence par `->` explique
/// qu'il faut finir la ligne précédente par `->`.
#[test]
fn ligne_commencant_par_fleche_explique_la_suite() {
    let d = tempfile::tempdir().unwrap();
    let (ok, _, err) = vxs("-> where .size > 1kb", d.path());
    assert!(
        !ok && err.contains("terminez la ligne précédente par `->`"),
        "{err}"
    );
}

/// L'habitué de bash : pas de while, break ni continue.
#[test]
fn while_break_continue() {
    let d = tempfile::tempdir().unwrap();
    let code = "let mut i = 0\nlet mut vus = []\nwhile $i < 10 {\n    i = $i + 1\n    if $i == 2 { continue }\n    if $i == 5 { break }\n    vus = ($vus + [$i])\n}\nprint ($vus -> each { $it * 10 } -> sum)\nfor x in [1, 2, 3] {\n    if $x == 2 { break }\n    print \"for $x\"\n}";
    let (ok, out, err) = vxs(code, d.path());
    assert!(ok, "{err}");
    assert!(
        out.contains("80") && out.contains("for 1") && !out.contains("for 2"),
        "{out}"
    );
    let (ok, _, err) = vxs("[1] -> each { break }", d.path());
    assert!(!ok && err.contains("for x in"), "{err}");
    let (ok, _, err) = vxs("break", d.path());
    assert!(!ok && err.contains("en dehors d'une boucle"), "{err}");
}
