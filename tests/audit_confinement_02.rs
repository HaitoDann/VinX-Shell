//! Audit confinement n°2 : même faille que le n°1, mais par `cp` au lieu de
//! `save`. Un script qui n'a que `write ./out` crée un lien cassé
//! `./out/s` vers un fichier hors de `./out`, puis `cp ... ./out/s --force`
//! recopie « à travers » le lien : la copie atterrit hors des droits.
//! Viole P2.
//!
//! Même cause que le n°1 : la destination `./out/s` est un lien cassé ;
//! `resolve` la juge dans `./out`, mais `std::fs::copy` suit le lien.

#![cfg(unix)]

use std::process::Command;

#[test]
fn cp_cannot_write_through_a_dangling_link() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("out")).unwrap();
    let cible = d.path().join("hors.txt"); // hors de ./out

    let script = format!(
        "needs {{\n    write ./out\n    run ln\n}}\n\
         ^ln -s {} ./out/s\n\
         \"ECRIT-HORS-WRITE\" -> save ./out/src.txt\n\
         cp ./out/src.txt ./out/s --force\n",
        cible.display()
    );
    std::fs::write(d.path().join("s.vxs"), script).unwrap();

    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .arg("s.vxs")
        .current_dir(d.path())
        .env("VXS_AUDIT_LOG", d.path().join("audit.log"))
        .env("VXS_UNDO", "0")
        .output()
        .unwrap();

    assert!(
        !cible.exists(),
        "écriture hors de `write ./out` par cp : {} a été créé\nstdout={}\nstderr={}",
        cible.display(),
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr),
    );
}
