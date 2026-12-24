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
