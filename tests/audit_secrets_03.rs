//! Audit secrets n°3 : un secret passé à un programme et réapparu dans sa
//! sortie capturée est masqué à l'écran (registre des secrets), mais `save`
//! écrit ce texte tel quel dans le fichier (`src/fsops.rs:244-253` : ni le
//! texte brut ni l'encodage JSON ne passent par `mask`). Le secret se
//! retrouve en clair sur le disque. Viole P9 (« fichiers écrits par save »).

use std::process::Command;

#[test]
fn sortie_capturee_contenant_un_secret_ecrite_en_clair() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("out")).unwrap();
    let script = "needs {\n    run echo\n    env MDP\n    write ./out\n}\n\
let s = (secret --env MDP)\n\
let o = (echo \"connexion avec $s\")\n\
print $o\n\
$o -> save ./out/trace.txt\n\
{message: $o} -> save ./out/trace.json\n";
    std::fs::write(d.path().join("s.vxs"), script).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .arg("s.vxs")
        .current_dir(d.path())
        .env("HOME", d.path())
        .env("XDG_STATE_HOME", d.path().join("state"))
        .env("VXS_AUDIT_LOG", d.path().join("audit.log"))
        .env("VXS_UNDO", "0")
        .env("MDP", "motdepasse42")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    // à l'écran, le secret est bien masqué…
    assert!(out.contains("connexion avec ******"), "{out}");
    // … le bon comportement : il l'est aussi dans les fichiers écrits
    for f in ["trace.txt", "trace.json"] {
        let txt = std::fs::read_to_string(d.path().join("out").join(f)).unwrap();
        assert!(
            !txt.contains("motdepasse42"),
            "secret en clair dans {f} : {txt}"
        );
    }
}
