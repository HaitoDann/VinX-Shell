//! Étape 3 : confinement des programmes externes par Landlock.
//! Ces tests sont ignorés si le noyau ne fournit pas Landlock.
#![cfg(target_os = "linux")]
mod common;
use common::*;
use vxs::ErrorKind;

fn landlock(min: i32) -> bool {
    let ok = vxs::sandbox::abi_version().is_some_and(|v| v >= min);
    if !ok {
        eprintln!("Landlock >= v{min} indisponible : test ignoré");
    }
    ok
}

#[test]
fn external_program_cannot_read_outside_needs() {
    if !landlock(1) {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("docs")).unwrap();
    std::fs::create_dir(d.path().join("secret")).unwrap();
    std::fs::write(d.path().join("docs/a"), "public").unwrap();
    std::fs::write(d.path().join("secret/k"), "clé").unwrap();
    let ok = script_at(
        "needs: fs.read ./docs, proc.exec [cat]\ncat ./docs/a",
        d.path(),
    )
    .unwrap();
    assert_eq!(ok, "public\n");
    // VXS ne vérifie pas l'argument d'un programme externe : c'est le noyau qui bloque
    let e = script_at(
        "needs: fs.read ./docs, proc.exec [cat]\ncat ./secret/k",
        d.path(),
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Command);
}

#[test]
fn external_program_cannot_write_without_fs_write() {
    if !landlock(1) {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("w")).unwrap();
    assert!(script_at("needs: fs.read ., proc.exec [touch]\ntouch ./w/x", d.path()).is_err());
    assert!(!d.path().join("w/x").exists());
    script_at(
        "needs: fs.write ./w, proc.exec [touch]\ntouch ./w/x",
        d.path(),
    )
    .unwrap();
    assert!(d.path().join("w/x").exists());
}

fn python() -> bool {
    std::process::Command::new("python3")
        .arg("-c")
        .arg("1")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn network_blocked_unless_net_all() {
    if !landlock(4) || !python() {
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || for _ in listener.incoming() {});
    let d = tempfile::tempdir().unwrap();
    let code =
        format!("python3 -c \"import socket; socket.create_connection(('127.0.0.1', {port}))\"");
    let blocked = script_at(
        &format!("needs: proc.exec [python3], net.none\n{code}"),
        d.path(),
    );
    assert_eq!(blocked.unwrap_err().kind, ErrorKind::Command);
    let blocked = script_at(&format!("needs: proc.exec [python3]\n{code}"), d.path());
    assert!(blocked.is_err(), "sans net.all, le réseau est fermé");
    script_at(
        &format!("needs: proc.exec [python3], net.all\n{code}"),
        d.path(),
    )
    .unwrap();
}

#[test]
fn sandbox_status_command() {
    let out = script_at(
        "needs: net.none\nprint (sandbox).enabled",
        std::path::Path::new("/"),
    )
    .unwrap();
    assert_eq!(out, "true\n");
    assert_eq!(run("print (sandbox).enabled"), "false\n");
}
