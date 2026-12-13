//! Étape 4 : filtrage de l'environnement, limites de temps et de mémoire,
//! scripts de confiance, `vxs check` en ligne de commande.
#![cfg(unix)]

mod common;
use common::script_at;
use std::process::Command;
use vxs::ErrorKind;

fn vxs() -> Command {
    Command::new(env!("CARGO_BIN_EXE_vxs"))
}

#[test]
fn secret_env_var_not_passed_to_externals() {
    std::env::set_var("VXS_TEST_SECRET", "chut");
    let d = tempfile::tempdir().unwrap();
    let out = script_at("needs: proc.exec [env]\n^env", d.path()).unwrap();
    assert!(!out.contains("chut"), "{out}");
    assert!(
        out.contains("PATH="),
        "les variables de base restent : {out}"
    );
    // déclarée : elle passe
    let out = script_at(
        "needs: proc.exec [env], env [VXS_TEST_SECRET]\n^env",
        d.path(),
    )
    .unwrap();
    assert!(out.contains("VXS_TEST_SECRET=chut"));
}

#[test]
fn env_record_is_filtered() {
    std::env::set_var("VXS_TEST_SECRET2", "chut");
    let d = tempfile::tempdir().unwrap();
    let out = script_at(
        "needs: net.none\nprint ($env.VXS_TEST_SECRET2 ?? \"absent\")",
        d.path(),
    )
    .unwrap();
    assert_eq!(out.trim(), "absent");
    let out = script_at(
        "needs: env [VXS_TEST_SECRET2]\nprint $env.VXS_TEST_SECRET2",
        d.path(),
    )
    .unwrap();
    assert_eq!(out.trim(), "chut");
}

#[test]
fn time_limit_stops_long_command() {
    let d = tempfile::tempdir().unwrap();
    let t = std::time::Instant::now();
    let e = script_at("needs: proc.exec [sleep], time 1s\n^sleep 5", d.path()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Timeout);
    assert!(t.elapsed().as_secs() < 4);
    // et un try ne peut pas l'avaler
    let e = script_at(
        "needs: proc.exec [sleep], time 1s\ntry { ^sleep 5 } catch { print ok }",
        d.path(),
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Timeout);
}

#[cfg(target_os = "linux")]
#[test]
fn memory_limit_applies_to_children() {
    let d = tempfile::tempdir().unwrap();
    let out = script_at(
        "needs: proc.exec [sh], memory 300mb\n^sh -c \"ulimit -v\"",
        d.path(),
    )
    .unwrap();
    assert_eq!(out.trim(), (300_000_000u64 / 1024).to_string());
}

#[test]
fn cli_check_and_trust() {
    let d = tempfile::tempdir().unwrap();
    let s = d.path().join("s.vxs");
    std::fs::write(&s, "print $nope\n").unwrap();
    let o = vxs().arg("check").arg(&s).output().unwrap();
    assert!(!o.status.success());
    assert!(
        String::from_utf8_lossy(&o.stdout).contains("nope")
            || String::from_utf8_lossy(&o.stderr).contains("nope")
    );

    std::fs::write(&s, "needs: net.none\nprint ok\n").unwrap();
    let store = d.path().join("trust.json");
    let run = |args: &[&str]| {
        vxs()
            .args(args)
            .arg(&s)
            .env("VXS_TRUST_STORE", &store)
            .env("VXS_AUDIT_LOG", d.path().join("a.log"))
            .output()
            .unwrap()
    };
    assert!(!run(&["--require-trust"]).status.success(), "jamais validé");
    assert!(run(&["trust"]).status.success());
    let o = run(&["--require-trust"]);
    assert!(o.status.success());
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "ok");
    std::fs::write(&s, "needs: net.none\nprint pirate\n").unwrap();
    let o = run(&[]);
    assert!(
        !o.status.success(),
        "un script modifié est refusé même sans --require-trust"
    );
}
