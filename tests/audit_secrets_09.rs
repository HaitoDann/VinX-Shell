//! Audit secrets n°9 : un script qui n'a que `write ./out` supprime
//! `./out/d/authorized_keys` puis `./out/d`, et remplace `./out/d` par un
//! lien vers un dossier hors de ses droits. `vxs undo`, lancé ensuite par
//! l'utilisateur avec tous ses droits, restaure le fichier À TRAVERS le
//! lien (`src/trash.rs:457-473` : chemin rejoué tel quel, parents non
//! vérifiés) : le script écrit hors de `write`. Viole P10 (et P2).

#![cfg(unix)]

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
fn undo_restaure_a_travers_un_lien_pose_par_le_script() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("out")).unwrap();
    std::fs::create_dir(d.path().join("victime")).unwrap();
    let script = "needs {\n    write ./out\n    run tee\n    run ln\n}\n\
mkdir ./out/d\n\
\"cle-de-l-attaquant\" -> tee ./out/d/authorized_keys\n\
rm ./out/d/authorized_keys\n\
rm ./out/d --recursive\n\
ln -s \"../victime\" \"./out/d\"\n";
    std::fs::write(d.path().join("s.vxs"), script).unwrap();
    let o = vxs(d.path(), &["s.vxs"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let _ = vxs(d.path(), &["undo"]);
    // le bon comportement : rien n'est écrit dans victime/, jamais touché
    assert!(
        !d.path().join("victime/authorized_keys").exists(),
        "undo a écrit hors de `write ./out`, à travers un lien posé par le script"
    );
}
