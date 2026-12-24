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

#[test]
fn closures() {
    let code = "let seuil = 2\nlet gros = { |x| $x > $seuil }\nprint ([1, 2, 3, 4] -> where $gros -> length)\nlet double = { |x| $x * 2 }\nprint (call $double 21)\nprint (5 -> call $double)\ndef appliquer(f: closure, v) { call $f $v }\nprint (appliquer $double 4)\nprint (call { |a, b| $a + $b } 2 3)";
    assert_eq!(run(code), "2\n42\n10\n8\n5\n");
    let d = tempfile::tempdir().unwrap();
    let (ok, _, err) = vxs(&["-c", "call { |a| $a } 1 2"], d.path());
    assert!(!ok && err.contains("attend 1 argument"), "{err}");
}

#[test]
fn profil_et_pas_a_pas() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("s.vxs"),
        "let mut t = 0\nfor i in (range 1 100) {\n    t = $t + $i\n}\nprint $t\n",
    )
    .unwrap();
    let (ok, out, err) = vxs(&["--profile", "s.vxs"], d.path());
    assert!(ok && out == "5050\n", "{err}");
    assert!(
        err.contains("profil :") && err.contains("t = $t + $i") && err.contains("100"),
        "{err}"
    );
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(["--step", "s.vxs"])
        .current_dir(d.path())
        .env("VXS_LANG", "fr")
        .env("VXS_UNDO", "0")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    let mut o = o;
    o.stdin.take().unwrap().write_all(b"\n\nv\nq\n").unwrap();
    let r = o.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&r.stderr);
    assert!(
        err.contains("[pas à pas] ligne 1") && err.contains("$t (int) = 0"),
        "{err}"
    );
    assert!(
        !String::from_utf8_lossy(&r.stdout).contains("5050"),
        "q n'a pas arrêté"
    );
}

/// Les fonctions `def` compilées par la machine virtuelle donnent les mêmes
/// résultats et les mêmes erreurs (texte et position) que l'interpréteur.
#[test]
fn def_compile_comme_l_interpreteur() {
    let cas = [
        "def fib(n: int) { if $n < 2 { $n } else { (fib ($n - 1)) + (fib ($n - 2)) } }\nprint (fib 15)",
        "def f(a, b) { let c = $a * 2\n $c + $b }\nprint (f 3 4)",
        "def g(n: int) { $n + 1 }\ndef h(x) { (g $x) }\nprint (h \"texte\")",
        "def k(x) { $x + $absente }\nprint (k 1)",
        "def z() { 42 }\nprint (z)",
        "def r(n: int) { (r ($n + 1)) }\nprint (r 0)",
    ];
    for code in cas {
        let d = tempfile::tempdir().unwrap();
        let out = |vm: &str| {
            let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
                .args(["-c", code])
                .current_dir(d.path())
                .env("VXS_LANG", "fr")
                .env("VXS_VM", vm)
                .env("VXS_AUDIT_LOG", d.path().join("audit.log"))
                .output()
                .unwrap();
            format!(
                "{:?}\n{}\n{}",
                o.status.code(),
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
        };
        assert_eq!(out("1"), out("0"), "différence pour :\n{code}");
    }
}
