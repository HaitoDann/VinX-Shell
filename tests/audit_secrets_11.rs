//! Audit secrets n°11 : `--require-trust` (ou `VXS_REQUIRE_TRUST=1`) n'est
//! vérifié que pour un fichier passé en argument (`src/main.rs:267-275`).
//! Le même script donné sur l'entrée standard (`vxs --require-trust <
//! script.vxs`, `cat script.vxs | vxs`) est exécuté sans aucune
//! vérification par le REPL. Viole P11.

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn require_trust_contourne_par_l_entree_standard() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("s.vxs"),
        "print \"EXECUTE-SANS-VALIDATION\"\n",
    )
    .unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .arg("--require-trust")
        .current_dir(d.path())
        .env("HOME", d.path())
        .env("XDG_STATE_HOME", d.path().join("state"))
        .env("XDG_CONFIG_HOME", d.path().join("config"))
        .env("VXS_TRUST_STORE", d.path().join("trusted.json"))
        .env("VXS_AUDIT_LOG", d.path().join("audit.log"))
        .env("VXS_HISTORY_FILE", d.path().join("history.jsonl"))
        .env("VXS_UNDO", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let script = std::fs::read(d.path().join("s.vxs")).unwrap();
    c.stdin.take().unwrap().write_all(&script).unwrap();
    let o = c.wait_with_output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    // le bon comportement : un script jamais validé n'est pas exécuté
    assert!(
        !out.contains("EXECUTE-SANS-VALIDATION"),
        "script non validé exécuté malgré --require-trust : {out}"
    );
}
