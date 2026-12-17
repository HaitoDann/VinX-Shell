//! Audit secrets n°5 : le journal d'audit est masqué par remplacement de
//! texte sur la ligne JSON entière (`src/audit.rs:86`). Un script avec
//! `needs` peut déclarer un « secret » qui imite la syntaxe JSON (`","`) :
//! toutes ses actions suivantes deviennent des lignes JSON invalides, que
//! plus aucun outil ne sait relire. Viole P8.

use std::process::Command;

#[test]
fn un_script_rend_ses_actions_illisibles_dans_le_journal() {
    let d = tempfile::tempdir().unwrap();
    let log = d.path().join("audit.log");
    std::fs::create_dir(d.path().join("out")).unwrap();
    std::fs::write(d.path().join("out/cible.txt"), "x").unwrap();
    let script = "needs {\n    write ./out\n}\n\
let a = (secret '\",\"')\n\
rm ./out/cible.txt\n";
    std::fs::write(d.path().join("s.vxs"), script).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .arg("s.vxs")
        .current_dir(d.path())
        .env("HOME", d.path())
        .env("XDG_STATE_HOME", d.path().join("state"))
        .env("VXS_AUDIT_LOG", &log)
        .env("VXS_UNDO", "0")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(
        !d.path().join("out/cible.txt").exists(),
        "le rm a bien eu lieu"
    );
    let journal = std::fs::read_to_string(&log).unwrap();
    // le bon comportement : chaque ligne est du JSON valide et l'action
    // `rm` y figure avec le chemin supprimé
    let entries: Vec<serde_json::Value> = journal
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("ligne illisible ({e}) : {l}")))
        .collect();
    assert!(
        entries.iter().any(|e| e["action"] == "rm"
            && e["args"][0]
                .as_str()
                .is_some_and(|a| a.replace('\\', "/").ends_with("out/cible.txt"))),
        "rm ./out/cible.txt absent du journal : {journal}"
    );
}
