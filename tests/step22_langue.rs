//! Langue des messages : français ou anglais selon le système.

use std::process::{Command, Stdio};

fn run(env: &[(&str, &str)], args: &[&str]) -> (String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_vxs"));
    c.args(args).stdin(Stdio::null());
    for v in ["VXS_LANG", "LC_ALL", "LC_MESSAGES", "LANG"] {
        c.env_remove(v);
    }
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c.output().expect("vxs");
    (
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

#[test]
fn francais_par_defaut() {
    // sans variable, Windows suit la langue de son interface
    if cfg!(unix) {
        let (_, e) = run(&[], &["-c", "print (1 / 0)"]);
        assert!(e.starts_with("erreur de type : division par zéro"), "{e}");
    }
    // C / POSIX ne choisissent pas de langue
    if cfg!(unix) {
        let (_, e) = run(&[("LANG", "C.UTF-8")], &["-c", "print (1 / 0)"]);
        assert!(e.starts_with("erreur de type"), "{e}");
    }
    let (_, e) = run(&[("LANG", "fr_FR.UTF-8")], &["-c", "print (1 / 0)"]);
    assert!(e.starts_with("erreur de type"), "{e}");
}

#[test]
fn anglais_selon_le_systeme() {
    let (_, e) = run(&[("LANG", "en_US.UTF-8")], &["-c", "print (1 / 0)"]);
    assert!(e.starts_with("type error: division by zero"), "{e}");
    let (_, e) = run(&[("LANG", "de_DE.UTF-8")], &["-c", "frobnicate"]);
    assert!(e.starts_with("command error: command not found"), "{e}");
    // VXS_LANG l'emporte
    let (_, e) = run(
        &[("LANG", "en_US.UTF-8"), ("VXS_LANG", "fr")],
        &["-c", "print (1 / 0)"],
    );
    assert!(e.starts_with("erreur de type"), "{e}");
}

#[test]
fn messages_composes() {
    let en = [("VXS_LANG", "en")];
    let (_, e) = run(&en, &["-c", "let l = [1, 2]\nprint $l.5"]);
    assert!(
        e.contains("position 5 outside the list (2 elements); `?` to get null"),
        "{e}"
    );
    let (_, e) = run(&en, &["-c", "\"5\" == 5"]);
    assert!(
        e.contains("cannot compare string and int; convert first with `into int`"),
        "{e}"
    );
    let (_, e) = run(&en, &["-c", "print (1/0)"]);
    assert!(e.contains("unexpected bare word `1/0`"), "{e}");
}

#[test]
fn aide_et_usage() {
    let en = [("VXS_LANG", "en")];
    let (o, _) = run(&en, &["-c", "help"]);
    assert!(o.starts_with("Built-in commands"), "{o}");
    assert!(o.contains("Topics: modules, undo, streams, syntax"), "{o}");
    let (o, _) = run(&en, &["-c", "help ls"]);
    assert!(
        o.contains("Lists a folder") && o.contains("usage: ls [path]"),
        "{o}"
    );
    // noms français et anglais des sujets acceptés
    let (a, _) = run(&en, &["-c", "help syntax"]);
    let (b, _) = run(&en, &["-c", "help syntaxe"]);
    assert_eq!(a, b);
    assert!(a.starts_with("VXS basics"));
    let (o, _) = run(&[("VXS_LANG", "fr")], &["-c", "help syntax"]);
    assert!(o.starts_with("Les bases de VXS"), "{o}");
    let (o, _) = run(&en, &["--help"]);
    assert!(o.contains("secure shell with typed values"), "{o}");
    let (o, _) = run(&[("VXS_LANG", "fr")], &["--help"]);
    assert!(o.contains("shell sécurisé à valeurs typées"), "{o}");
}

#[test]
fn les_donnees_ne_sont_pas_traduites() {
    // un texte du script qui ressemble à un message reste tel quel
    let (o, _) = run(
        &[("VXS_LANG", "en")],
        &["-c", "print \"division par zéro\""],
    );
    assert_eq!(o.trim(), "division par zéro");
}
