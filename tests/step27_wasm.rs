//! Modules WebAssembly : ils calculent, dans un bac à sable, sans aucun
//! accès au système.

use std::process::Command;

fn module(dir: &std::path::Path, name: &str, wat: &str) {
    std::fs::write(dir.join(name), wat::parse_str(wat).unwrap()).unwrap();
}

fn vxs(code: &str, dir: &std::path::Path) -> (bool, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(["-c", code])
        .current_dir(dir)
        .env("VXS_LANG", "fr")
        .env("VXS_UNDO", "0")
        .env("VXS_AUDIT_LOG", dir.join("audit.log"))
        .output()
        .unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

const CALC: &str = r#"(module
  (func (export "add") (param i64 i64) (result i64) local.get 0 local.get 1 i64.add)
  (func (export "moitie") (param f64) (result f64) local.get 0 f64.const 2 f64.div)
  (func (export "fib") (param i32) (result i32)
    local.get 0 i32.const 2 i32.lt_s
    if (result i32) local.get 0
    else
      local.get 0 i32.const 1 i32.sub call 2
      local.get 0 i32.const 2 i32.sub call 2
      i32.add
    end)
  (func (export "boucle") (loop br 0)))"#;

#[test]
fn appel_de_fonctions() {
    let d = tempfile::tempdir().unwrap();
    module(d.path(), "calc.wasm", CALC);
    let (ok, out, err) = vxs(
        "needs {\n    read ./calc.wasm\n}\nprint (wasm ./calc.wasm add 40 2)\nprint (wasm ./calc.wasm moitie 5)\nprint (wasm ./calc.wasm fib 20)",
        d.path(),
    );
    assert!(ok, "{err}");
    assert_eq!(out, "42\n2.5\n6765\n");
}

#[test]
fn droit_read_obligatoire() {
    let d = tempfile::tempdir().unwrap();
    module(d.path(), "calc.wasm", CALC);
    let (ok, _, err) = vxs(
        "needs {\n    read ./autre\n}\nwasm ./calc.wasm add 1 2",
        d.path(),
    );
    assert!(!ok && err.contains("permission"), "{err}");
}

#[test]
fn module_qui_demande_le_systeme_refuse() {
    let d = tempfile::tempdir().unwrap();
    module(
        d.path(),
        "espion.wasm",
        r#"(module (import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32))) (func (export "f")))"#,
    );
    let (ok, _, err) = vxs("wasm ./espion.wasm f", d.path());
    assert!(
        !ok && err.contains("refusé") && err.contains("fd_write"),
        "{err}"
    );
}

#[test]
fn boucle_infinie_arretee_par_time() {
    let d = tempfile::tempdir().unwrap();
    module(d.path(), "calc.wasm", CALC);
    let t = std::time::Instant::now();
    let (ok, _, err) = vxs(
        "needs {\n    read .\n    time 1s\n}\nwasm ./calc.wasm boucle",
        d.path(),
    );
    assert!(!ok && t.elapsed().as_secs() < 10, "{err}");
}

#[test]
fn memoire_limitee() {
    let d = tempfile::tempdir().unwrap();
    // demande 512 Mo de mémoire (8192 pages de 64 Ko)
    module(
        d.path(),
        "gros.wasm",
        r#"(module (memory 8192) (func (export "f")))"#,
    );
    let (ok, _, err) = vxs("wasm ./gros.wasm f", d.path());
    assert!(!ok, "{err}");
}

#[test]
fn mauvais_arguments() {
    let d = tempfile::tempdir().unwrap();
    module(d.path(), "calc.wasm", CALC);
    let (ok, _, err) = vxs("wasm ./calc.wasm add 1", d.path());
    assert!(!ok && err.contains("attend 2 argument"), "{err}");
    let (ok, _, err) = vxs("wasm ./calc.wasm absente", d.path());
    assert!(!ok && err.contains("fonctions : add"), "{err}");
    let (ok, _, err) = vxs("wasm ./calc.wasm add \"a\" 1", d.path());
    assert!(!ok && err.contains("argument WASM"), "{err}");
}
