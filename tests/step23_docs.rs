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
