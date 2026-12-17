//! Audit secrets n°4 : la documentation de `reveal` promet que le texte
//! « reste masqué dans tout ce que VXS affiche » (`src/extras.rs:883`,
//! `help reveal`). Le masquage ne reconnaît que le texte exact du secret :
//! après `upper` ou `split`, il s'affiche en clair. Viole P9 (écran).

use std::process::Command;

fn vxs(code: &str, d: &std::path::Path) -> String {
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(["-c", code])
        .current_dir(d)
        .env("HOME", d)
        .env("XDG_STATE_HOME", d.join("state"))
        .env("VXS_AUDIT_LOG", d.join("audit.log"))
        .env("VXS_UNDO", "0")
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn reveal_puis_transformation_affiche_le_secret() {
    let d = tempfile::tempdir().unwrap();
    let up = vxs(
        "let s = (secret \"motdepasse42\"); $s -> reveal -> upper",
        d.path(),
    );
    assert!(
        !up.contains("MOTDEPASSE42"),
        "secret en clair après upper : {up}"
    );
    let parts = vxs(
        "let s = (secret \"motdepasse42\"); $s -> reveal -> split \"de\"",
        d.path(),
    );
    assert!(
        !(parts.contains("mot") && parts.contains("passe42")),
        "secret en clair après split : {parts}"
    );
}
