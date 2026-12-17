//! Audit secrets n°1 : le journal d'audit masque les secrets APRÈS avoir
//! sérialisé la ligne en JSON (`src/audit.rs:86`). Un secret qui contient
//! `"` ou `\` y est échappé (`pa\"ss`), ne correspond plus au texte du
//! registre, et se retrouve en clair dans le journal. Viole P8 et P9.

use std::process::Command;

#[test]
fn secret_avec_guillemet_en_clair_dans_le_journal() {
    let d = tempfile::tempdir().unwrap();
    let log = d.path().join("audit.log");
    let script =
        "needs {\n    run echo\n    env MDP\n}\nlet s = (secret --env MDP)\nlet o = (echo $s)\n";
    std::fs::write(d.path().join("s.vxs"), script).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .arg("s.vxs")
        .current_dir(d.path())
        .env("HOME", d.path())
        .env("XDG_STATE_HOME", d.path().join("state"))
        .env("VXS_AUDIT_LOG", &log)
        .env("VXS_UNDO", "0")
        .env("MDP", "Mot\"De\\Passe-42")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let journal = std::fs::read_to_string(&log).unwrap();
    assert!(
        journal.contains("exec"),
        "l'action doit être journalisée : {journal}"
    );
    // le bon comportement : aucune trace du secret, ni brute ni échappée
    for l in journal.lines() {
        let v: serde_json::Value = serde_json::from_str(l).unwrap();
        assert!(
            !v.to_string().contains("Passe-42") && !l.contains("Passe-42"),
            "secret en clair (échappé JSON) dans le journal : {l}"
        );
    }
}
