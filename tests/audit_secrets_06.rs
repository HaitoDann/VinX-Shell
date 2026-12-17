//! Audit secrets n°6 : `vxs undo` remet l'ancien contenu d'un fichier
//! écrasé par `save --force` sans vérifier qu'il n'a pas changé depuis
//! (`src/trash.rs:474-481`, opération `overwritten`). Le travail fait sur
//! le fichier après le script est perdu. Viole P10.

use std::path::Path;
use std::process::Command;

fn vxs(d: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(args)
        .current_dir(d)
        .env("HOME", d)
        .env("XDG_STATE_HOME", d.join("state"))
        .env("VXS_AUDIT_LOG", d.join("audit.log"))
        .env("VXS_TRASH_DIR", d.join("corbeille"))
        .output()
        .unwrap()
}

#[test]
fn undo_ecrase_un_fichier_modifie_depuis_save_force() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("f.txt");
    std::fs::write(&f, "version 1").unwrap();
    let o = vxs(
        d.path(),
        &["-c", "\"version du script\" -> save ./f.txt --force"],
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    // l'utilisateur travaille ensuite sur le fichier
    std::fs::write(&f, "travail important fait après le script").unwrap();
    let _ = vxs(d.path(), &["undo"]);
    // le bon comportement : undo saute ce fichier, modifié depuis
    assert_eq!(
        std::fs::read_to_string(&f).unwrap(),
        "travail important fait après le script",
        "undo a écrasé un fichier modifié depuis"
    );
}
