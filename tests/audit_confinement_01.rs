//! Audit confinement n°1 : un script qui n'a que `write ./out` écrit
//! quand même hors de `./out`. Il crée (avec `ln`, le seul programme qu'il
//! déclare) un lien symbolique *cassé* `./out/s` qui pointe vers un fichier
//! encore inexistant situé hors de `./out`, puis `save ./out/s` écrit « à
//! travers » ce lien. Le fichier cible est créé hors des droits. Viole P2.
//!
//! Cause : `permissions::resolve` ne suit pas un lien cassé (la cible
//! n'existe pas, `canonicalize` échoue et le chemin retombe sur `./out/s`,
//! jugé dans les droits), alors que l'ouverture en écriture, elle, suit le
//! lien. L'action `save` du journal d'audit enregistre d'ailleurs `./out/s`
//! et non la vraie cible.

#![cfg(unix)]

use std::process::Command;

#[test]
fn save_cannot_write_through_a_dangling_link() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("out")).unwrap();
    let cible = d.path().join("hors.txt"); // hors de ./out

    let script = format!(
        "needs {{\n    write ./out\n    run ln\n}}\n\
         ^ln -s {} ./out/s\n\
         \"ECRIT-HORS-WRITE\" -> save ./out/s\n",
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

    // bon comportement : rien n'est écrit hors de ./out
    assert!(
        !cible.exists(),
        "écriture hors de `write ./out` : {} a été créé\nstdout={}\nstderr={}",
        cible.display(),
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr),
    );
}
