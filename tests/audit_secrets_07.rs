//! Audit secrets n°7 : pour un dossier créé (`cp --recursive`), l'empreinte
//! gardée par la corbeille n'est que (taille totale, nombre d'éléments) ;
//! le contenu des fichiers n'en fait pas partie (`src/trash.rs:111-142`).
//! Un fichier du dossier modifié sans changer de taille n'est pas vu, et
//! `vxs undo` supprime définitivement le dossier. Viole P10.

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
fn undo_supprime_un_dossier_cree_puis_modifie() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("modele")).unwrap();
    std::fs::write(d.path().join("modele/notes.txt"), "AAAA").unwrap();
    let o = vxs(d.path(), &["-c", "cp ./modele ./copie --recursive"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    // l'utilisateur modifie la copie (même taille)
    std::fs::write(d.path().join("copie/notes.txt"), "BBBB").unwrap();
    let _ = vxs(d.path(), &["undo"]);
    // le bon comportement : le dossier modifié depuis est gardé
    assert_eq!(
        std::fs::read_to_string(d.path().join("copie/notes.txt"))
            .ok()
            .as_deref(),
        Some("BBBB"),
        "undo a supprimé un dossier modifié depuis"
    );
}
