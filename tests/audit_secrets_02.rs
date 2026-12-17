//! Audit secrets n°2 : en `--dry-run`, `act()` met chaque argument entre
//! apostrophes à la manière de sh (`src/interpreter.rs:1512-1518`) AVANT de
//! masquer les secrets. Un secret qui contient une apostrophe devient
//! `'l'\''arbre…'`, n'est plus reconnu et s'affiche en clair. Viole P9.

use std::process::Command;

#[test]
fn secret_avec_apostrophe_en_clair_en_dry_run() {
    let d = tempfile::tempdir().unwrap();
    let script = "needs {\n    run echo\n    env MDP\n}\nlet s = (secret --env MDP)\n!echo $s\n";
    std::fs::write(d.path().join("s.vxs"), script).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(["--dry-run", "s.vxs"])
        .current_dir(d.path())
        .env("HOME", d.path())
        .env("XDG_STATE_HOME", d.path().join("state"))
        .env("VXS_AUDIT_LOG", d.path().join("audit.log"))
        .env("VXS_UNDO", "0")
        .env("MDP", "l'arbre-SECRET-42")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("[DRY] echo"), "simulation attendue : {out}");
    // le bon comportement : aucun morceau du secret à l'écran
    assert!(
        !out.contains("SECRET-42"),
        "secret en clair en --dry-run : {out}"
    );
}
