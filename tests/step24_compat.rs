//! Compatibilité 1.x : la sortie des scripts de tests/compat ne change pas.

use std::process::{Command, Stdio};

#[test]
fn sorties_figees() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat");
    let audit = std::env::temp_dir().join(format!("vxs-compat-{}.log", std::process::id()));
    let bless = std::env::var("VXS_COMPAT_BLESS").is_ok();
    let mut scripts: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "vxs"))
        .collect();
    scripts.sort();
    assert!(scripts.len() >= 19, "scripts de compatibilité manquants");
    let mut echecs = Vec::new();
    for s in &scripts {
        let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
            .arg(s.file_name().unwrap())
            .current_dir(dir)
            .env("VXS_LANG", "fr")
            .env("VXS_UNDO", "0")
            .env("VXS_AUDIT_LOG", &audit)
            .stdin(Stdio::null())
            .output()
            .expect("vxs");
        let got = format!(
            "{}[code {}]\n",
            String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n"),
            o.status.code().unwrap_or(-1)
        );
        let out = s.with_extension("out");
        match std::fs::read_to_string(&out) {
            Ok(want) => {
                if want.replace("\r\n", "\n") != got {
                    echecs.push(format!(
                        "{} :\n--- attendu\n{want}--- obtenu\n{got}{}",
                        s.display(),
                        String::from_utf8_lossy(&o.stderr)
                    ));
                }
            }
            Err(_) if bless => std::fs::write(&out, &got).unwrap(),
            Err(_) => echecs.push(format!(
                "{} : pas de .out (VXS_COMPAT_BLESS=1 pour le créer)",
                s.display()
            )),
        }
    }
    let _ = std::fs::remove_file(&audit);
    assert!(
        echecs.is_empty(),
        "rupture de compatibilité :\n\n{}",
        echecs.join("\n")
    );
}
