//! Les exemples ```vxs de la documentation s'exécutent sans erreur.

use std::process::{Command, Stdio};

#[test]
fn exemples_de_la_documentation() {
    let root = env!("CARGO_MANIFEST_DIR");
    let docs = [
        "docs/tutoriel.md",
        "docs/depuis-bash.md",
        "docs/en/tutorial.md",
        "docs/en/from-bash.md",
    ];
    let mut n = 0;
    for d in docs {
        let text = std::fs::read_to_string(format!("{root}/{d}"))
            .expect(d)
            .replace("\r\n", "\n");
        for block in text.split("```vxs\n").skip(1) {
            let code = block.split("```").next().unwrap_or("");
            let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
                .args(["-c", code])
                .current_dir(format!("{root}/examples"))
                .env("VXS_UNDO", "0")
                .stdin(Stdio::null())
                .output()
                .expect("vxs");
            assert!(
                o.status.success(),
                "{d} :\n{code}\n{}",
                String::from_utf8_lossy(&o.stderr)
            );
            n += 1;
        }
    }
    assert!(n >= 20, "{n} exemples seulement");
}

#[test]
fn script_de_demonstration() {
    // la démo ouverte par l'installateur Windows : elle tourne, et le refus
    // d'écriture est bien montré
    let root = env!("CARGO_MANIFEST_DIR");
    let home = std::env::temp_dir().join(format!("vxs-demo-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("photo.jpg"), vec![0u8; 50_000]).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .arg(format!("{root}/examples/demo.vxs"))
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("VXS_UNDO", "0")
        .stdin(Stdio::null())
        .output()
        .expect("vxs");
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(out.contains("photo.jpg"), "{out}");
    assert!(out.contains("Bloqué comme prévu"), "{out}");
    assert!(!home.join("vxs-test.txt").exists());
    let _ = std::fs::remove_dir_all(&home);
}
