//! Points « gênants » des testeurs d'usage : chacun garde son test.

use std::process::Command;

fn vxs(args: &[&str], dir: &std::path::Path) -> (bool, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(args)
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

fn err_of(code: &str, dir: &std::path::Path) -> String {
    let (ok, _, err) = vxs(&["-c", code], dir);
    assert!(!ok, "aurait dû échouer : {code}");
    err
}

#[test]
fn erreurs_du_systeme_en_clair() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("Téléchargements")).unwrap();
    std::fs::write(d.path().join("v.csv"), "x").unwrap();
    let e = err_of("ls ./Telechargements", d.path());
    assert!(
        e.contains("n'existe pas") && e.contains("Téléchargements` ?"),
        "{e}"
    );
    assert!(err_of("mkdir ./a/b/c", d.path()).contains("--parents"));
    assert!(err_of("ls -la", d.path()).contains("deux tirets"));
    let e = err_of("cp v.csv ./nulle/part/x", d.path());
    assert!(e.contains("dossier de destination"), "{e}");
    assert!(!e.contains("os error"), "{e}");
}

#[test]
fn options_de_vxs_apres_le_script() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("s.vxs"), "def main() { print hi }\n").unwrap();
    let (ok, _, err) = vxs(&["s.vxs", "--dry-run"], d.path());
    assert!(!ok && err.contains("vxs --dry-run script.vxs"), "{err}");
}

#[test]
fn messages_de_syntaxe_qui_expliquent() {
    let d = tempfile::tempdir().unwrap();
    assert!(err_of("let x = 5\nif $x>3 { print ok }", d.path())
        .contains("entourez les opérateurs d'espaces"));
    assert!(err_of("if ls . -> length > 3 { print a }", d.path()).contains("entre parenthèses"));
    let e = err_of("if 3 > 2 {\n  print a\n\n", d.path());
    assert!(e.contains("ouvert ligne 1") && e.contains("<-c>:1:"), "{e}");
}

#[test]
fn save_sans_rien_et_trim() {
    let d = tempfile::tempdir().unwrap();
    assert!(err_of("print \"x\" -> save ./p.txt", d.path()).contains("`print` affiche"));
    assert!(!d.path().join("p.txt").exists());
    let (ok, out, err) = vxs(&["-c", "print (\"kernel:\" -> trim \":\")"], d.path());
    assert!(ok && out == "kernel\n", "{err}");
}

#[test]
fn aide_des_mots_du_langage() {
    let d = tempfile::tempdir().unwrap();
    for w in [
        "for", "if", "let", "def", "try", "while", "match", "else", "break",
    ] {
        let (ok, out, err) = vxs(&["-c", &format!("help {w}")], d.path());
        assert!(ok && !out.is_empty(), "help {w} : {err}");
    }
    let (_, out, _) = vxs(&["-c", "help"], d.path());
    assert_eq!(out.matches("modules").count(), 1, "{out}");
    let (_, out, _) = vxs(&["-c", "help mv"], d.path());
    assert!(!out.contains("fs.write"), "{out}");
}

#[test]
fn champ_absent_d_un_gros_record() {
    let d = tempfile::tempdir().unwrap();
    let e = err_of("print $env.ZZZ_ABSENT", d.path());
    assert!(
        e.contains("champs)") && e.lines().next().unwrap().len() < 200,
        "{e}"
    );
}

fn out_of(code: &str, dir: &std::path::Path) -> String {
    let (ok, out, err) = vxs(&["-c", code], dir);
    assert!(ok, "a échoué : {code}\n{err}");
    out
}

#[test]
fn chemins_extension_et_comparaison() {
    let d = tempfile::tempdir().unwrap();
    for f in ["a.PDF", "b.jpg", "c.txt"] {
        std::fs::write(d.path().join(f), "x").unwrap();
    }
    let o = out_of(
        r#"print (ls . -> where .ext in ["pdf", "jpg"] -> length)
let p = ./x/arch.tar.gz
print $p.name $p.stem $p.ext
print ((ls . -> where .name == "a.PDF" -> first).path == "./a.PDF")
print ("a" -> into path -> describe)
print (2 in [1, 2]) ("ab" in "xaby")"#,
        d.path(),
    );
    assert_eq!(o, "2\narch.tar.gz arch.tar gz\ntrue\npath\ntrue true\n");
}

#[test]
fn try_valeur_print_err_et_comptages() {
    let d = tempfile::tempdir().unwrap();
    let (ok, out, err) = vxs(
        &[
            "-c",
            r#"let r = try { error "x" } catch e { 0 }
print $r (try { 5 } catch e { 0 })
print --err attention
print (["a", "b", "a"] -> uniq --count -> sort .count --desc -> first).count
print (["a", "b", "a"] -> group-by -> length)
print ([] -> sum .size)
print (["1.2.3.4 200"] -> parse "(?P<ip>[^ ]+) (?P<code>[0-9]+)" -> first).code
print ({d: now} -> to json --compact -> matches "T[0-9:]{8}")"#,
        ],
        d.path(),
    );
    assert!(ok, "{err}");
    assert_eq!(out, "0 5\n2\n2\n0 B\n200\ntrue\n");
    assert!(err.contains("attention"));
}

#[test]
fn erreurs_structurees_codes_et_setenv() {
    let d = tempfile::tempdir().unwrap();
    let o = out_of(
        r#"try { ls ./absent } catch e { print ($e.path -> describe) }
try { !false } catch e { print $e.code }
setenv VXS_TEST_X bonjour
print $env.VXS_TEST_X"#,
        d.path(),
    );
    assert_eq!(o, "path\n1\nbonjour\n");
    let code = |c: &str| {
        Command::new(env!("CARGO_BIN_EXE_vxs"))
            .args(["-c", c])
            .current_dir(d.path())
            .output()
            .unwrap()
            .status
            .code()
    };
    assert_eq!(code("error \"x\""), Some(1));
    assert_eq!(code("let x = ("), Some(2));
    assert_eq!(code("needs {\n    read .\n}\nsetenv PATH /tmp"), Some(3));
    assert_eq!(code("needs {\n    time 50ms\n}\nsleep 2s"), Some(4));
    assert!(err_of("let s = \"a\"\nprint \"$s.tar.gz\"", d.path()).contains("${x}.tar"));
    std::fs::write(d.path().join("f"), "x").unwrap();
    assert!(err_of("mv ./f ./absent/", d.path()).contains("mkdir"));
    assert!(d.path().join("f").exists());
}

#[test]
fn lock_une_seule_execution() {
    let d = tempfile::tempdir().unwrap();
    let state = d.path().join("etat");
    let bin = std::path::Path::new(env!("CARGO_BIN_EXE_vxs"))
        .parent()
        .unwrap()
        .to_path_buf();
    let mut dirs = vec![bin];
    dirs.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let path = std::env::join_paths(dirs).unwrap();
    let run = |code: &str| {
        Command::new(env!("CARGO_BIN_EXE_vxs"))
            .args(["-c", code])
            .current_dir(d.path())
            .env("XDG_STATE_HOME", &state)
            .env("LOCALAPPDATA", &state)
            .env("VXS_LANG", "fr")
            .env("PATH", path.clone())
            .output()
            .unwrap()
    };
    let o = run("lock essai\n!vxs -c \"lock essai\"");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("déjà verrouillé"), "{err}");
    // le verrou est relâché à la fin : un nouveau lancement passe
    assert!(run("lock essai").status.success());
    assert!(!run("lock ../x").status.success());
}

#[test]
fn undo_retire_les_dossiers_crees_et_explique() {
    let d = tempfile::tempdir().unwrap();
    let st = d.path().join("etat");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_vxs"))
            .args(args)
            .current_dir(d.path())
            .env("XDG_STATE_HOME", &st)
            .env("LOCALAPPDATA", &st)
            .env("VXS_TRASH_DIR", st.join("corbeille"))
            .env("VXS_LANG", "fr")
            .output()
            .unwrap()
    };
    std::fs::write(d.path().join("f.pdf"), "x").unwrap();
    assert!(
        run(&["-c", "mkdir ./Docs/PDF --parents\nmv ./f.pdf ./Docs/PDF/"])
            .status
            .success()
    );
    let o = run(&["undo"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    assert!(d.path().join("f.pdf").exists());
    assert!(!d.path().join("Docs").exists());
    // conflit : le fichier d'origine a été recréé
    assert!(run(&["-c", "mkdir ./A\nmv ./f.pdf ./A/"]).status.success());
    std::fs::write(d.path().join("f.pdf"), "nouveau").unwrap();
    let o = run(&["undo"]);
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("existe à nouveau"), "{out}");
    assert!(run(&["undo", "--help"]).status.success());
}
