//! Coloration enrichie : valeurs typées, champs, pipeline, needs, fonctions,
//! secrets, accolades par niveau, variables inconnues.

use vxs::highlight::{classify_with, highlight_with, CommandKind, Known, Style};

fn fake(name: &str) -> CommandKind {
    match name {
        "ls" | "print" | "sort" | "where" | "cp" => CommandKind::Builtin,
        "git" | "rsync" => CommandKind::External,
        _ => CommandKind::Unknown,
    }
}

fn styles(src: &str, known: &Known) -> Vec<(String, Style)> {
    classify_with(src, &fake, known)
        .into_iter()
        .map(|(s, st)| (src[s.start..s.end].to_string(), st))
        .collect()
}

const SCRIPT: &str = "needs {\n    write ./s\n}\ndef sauver(d: path, --max: size = 50mb) {\n    let r = (ls $d | where .size < $max)\n    for f in $r { cp $f.name ./s }\n}\nlet jeton = (secret --env T)\nsauver ~/docs --max 20mb\n^rsync -a ./s/ x:/a/\nprint $rr";

#[test]
fn script_entier() {
    let vars: Vec<String> = vec![];
    let known = Known {
        vars: Some(&vars),
        functions: &[],
    };
    let s = styles(SCRIPT, &known);
    let has = |t: &str, st: Style| s.contains(&(t.to_string(), st));
    assert!(has("write", Style::NeedsVerb));
    assert!(has("50mb", Style::Unit));
    assert!(has("20mb", Style::Unit));
    assert!(has(".size", Style::Field));
    assert!(has(".name", Style::Field));
    assert!(has("|", Style::Pipe));
    assert!(has("secret", Style::Secret));
    assert!(has("^", Style::Caret));
    assert!(has("rsync", Style::Command));
    assert_eq!(
        s.iter()
            .filter(|(t, st)| t == "sauver" && *st == Style::Function)
            .count(),
        2
    );
    // paramètres, variables de boucle et `let` sont connus
    for v in ["$d", "$max", "$r", "$f"] {
        assert!(has(v, Style::Var), "{v}");
    }
    assert!(has("$rr", Style::VarUnknown));
}

#[test]
fn texte_jamais_modifie() {
    let vars = vec!["x".to_string()];
    let known = Known {
        vars: Some(&vars),
        functions: &[],
    };
    for src in [
        SCRIPT,
        "print \"é ${x}.txt\" | ^git (([[",
        "}}) ] $",
        "def",
        "^",
    ] {
        let h = highlight_with(src, &fake, &known);
        let mut out = String::new();
        let mut it = h.chars();
        while let Some(c) = it.next() {
            if c == '\x1b' {
                for c in it.by_ref() {
                    if c == 'm' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        assert_eq!(out, src);
    }
}
