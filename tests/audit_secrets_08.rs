//! Audit secrets n°8 : pour annuler `save --append`, `vxs undo` ne vérifie
//! que la taille du fichier (`src/trash.rs:517-533`). Un fichier réécrit
//! entièrement depuis, avec la même taille, est tronqué : une partie du
//! nouveau contenu est perdue. Viole P10.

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
fn undo_tronque_un_fichier_reecrit_depuis_append() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("j.txt");
    std::fs::write(&f, "debut\n").unwrap();
    let o = vxs(d.path(), &["-c", "\"ajout\" -> save ./j.txt --append"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    // réécrit entièrement depuis, même taille (11 octets)
    std::fs::write(&f, "NOUVEAU-TXT").unwrap();
    let _ = vxs(d.path(), &["undo"]);
    assert_eq!(
        std::fs::read_to_string(&f).unwrap(),
        "NOUVEAU-TXT",
        "undo a tronqué un fichier modifié depuis"
    );
}
