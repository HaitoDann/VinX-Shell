//! Ajouts décidés après la bêta 4 : commandes de listes et de maths,
//! `match`, options inconnues signalées par `vxs check`.

use std::process::Command;

fn vxs(args: &[&str], dir: &std::path::Path) -> (bool, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(args)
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

fn run(code: &str) -> String {
    let d = tempfile::tempdir().unwrap();
    let (ok, out, err) = vxs(&["-c", code], d.path());
    assert!(ok, "{err}");
    out
}

#[test]
fn listes_et_maths() {
    assert_eq!(run("print (16 -> sqrt)"), "4.0\n");
    assert_eq!(run("print (2 -> pow 10)"), "1024\n");
    assert_eq!(run("print ([3, 1, 2] -> median)"), "2\n");
    assert_eq!(run("print ([4, 1, 2, 3] -> median)"), "2.5\n");
    assert_eq!(
        run("print ([1, 2] -> zip [\"a\", \"b\", \"c\"] -> length)"),
        "2\n"
    );
    assert_eq!(run("print (range 1 7 -> chunk 3 -> length)"), "3\n");
    assert_eq!(run("print ([[1, 2], [3], 4] -> flatten -> sum)"), "10\n");
}

#[test]
fn match_choisit_le_bon_cas() {
    let code = "for t in [\"file\", \"dir\", \"link\", \"x\"] {\n    match $t {\n        \"file\" { print f }\n        \"dir\", \"link\" { print d }\n        else { print autre }\n    }\n}\nlet n = match 2 {\n    1 { \"un\" }\n    2 { \"deux\" }\n}\nprint $n";
    assert_eq!(run(code), "f\nd\nd\nautre\ndeux\n");
    // aucun cas et pas de else : rien
    assert_eq!(run("match 3 { 1 { print un } }\nprint fin"), "fin\n");
}

#[test]
fn check_signale_une_option_inconnue() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("s.vxs"), "ls . -> sort .size --reverse\n").unwrap();
    let (_, out, err) = vxs(&["check", "s.vxs"], d.path());
    let all = out + &err;
    assert!(
        all.contains("ne connaît pas l'option --reverse") && all.contains("--desc"),
        "{all}"
    );
}

/// Garde-fou : chaque option acceptée par une commande intégrée figure
/// dans son aide (sinon `vxs check` la signalerait à tort).
#[test]
fn toutes_les_options_sont_dans_l_aide() {
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    for entry in std::fs::read_dir(src).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for (i, _) in text.match_indices("split(\"") {
            let rest = &text[i + 7..];
            let Some(end) = rest.find('"') else { continue };
            let cmd = &rest[..end];
            let tail = &rest[end..rest.len().min(end + 200)];
            let Some(open) = tail.find("&[") else {
                continue;
            };
            let Some(close) = tail[open..].find(']') else {
                continue;
            };
            let list = &tail[open + 2..open + close];
            let Some(known) = vxs::help::flags(cmd) else {
                continue;
            };
            for f in list
                .split(',')
                .map(|f| f.trim().trim_matches('"'))
                .filter(|f| !f.is_empty())
            {
                assert!(
                    known.iter().any(|k| k == f),
                    "`{cmd} --{f}` absent de l'aide"
                );
            }
        }
    }
}
