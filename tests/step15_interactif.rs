//! Chantier 3 : historique structuré, suggestions de correction,
//! complétion des champs (la vue navigable est testée dans `pager.rs`).

mod common;
use common::{exec, fail};
use std::collections::HashMap;
use std::path::Path;
use vxs::{ErrorKind, Mode};

#[test]
fn history_is_structured_and_filterable() {
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("h.jsonl");
    std::env::set_var("VXS_HISTORY_FILE", &f);
    vxs::history::record(&f, "ls ~", Path::new("/tmp"), 1_800_000_000.0, 12, 0);
    vxs::history::record(&f, "lss", d.path(), 1_800_000_010.0, 3, 1);
    vxs::value::register_secret("mot-de-passe-9");
    vxs::history::record(
        &f,
        "secret \"mot-de-passe-9\"",
        d.path(),
        1_800_000_020.0,
        2_500,
        0,
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(f.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert!(!std::fs::read_to_string(&f)
        .unwrap()
        .contains("mot-de-passe-9"));
    let out = exec(
        "print (history -> length)\n\
         print (history --failed -> each { .command })\n\
         print (history 1 -> each { .duration })\n\
         print (history --here -> length)\n\
         print (history -> first -> describe)",
        Mode::Interactive,
        |it| it.cwd = d.path().to_path_buf(),
    )
    .unwrap();
    assert_eq!(out, "3\nlss\n2s 500ms\n2\nrecord\n");
    // dans un script avec needs, lire l'historique demande `read`
    let e = exec(
        "needs {\n    read /nulle-part\n}\nhistory",
        Mode::Script,
        |_| {},
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission);
}

#[test]
fn typos_get_suggestions() {
    let e = fail("let nom = 1\nprint $nmo");
    assert!(
        e.message.ends_with("vouliez-vous dire `$nom` ?"),
        "{}",
        e.message
    );
    let e = fail("ls . -> where .sise > 1kb");
    assert!(
        e.message.ends_with("vouliez-vous dire `.size` ?"),
        "{}",
        e.message
    );
    let e = fail("prnit 3");
    assert!(
        e.message.contains("vouliez-vous dire `print` ?"),
        "{}",
        e.message
    );
    let e = fail("def bonjour() { 1 }\nbonjuor");
    assert!(
        e.message.contains("vouliez-vous dire `bonjour` ?"),
        "{}",
        e.message
    );
    // trop loin : pas de suggestion hasardeuse
    let e = fail("print $zzzzzz");
    assert!(!e.message.contains("vouliez-vous"), "{}", e.message);
}

#[test]
fn check_suggests_too() {
    let resolve = |n: &str| {
        if vxs::builtins::NAMES.contains(&n) {
            vxs::highlight::CommandKind::Builtin
        } else {
            vxs::highlight::CommandKind::Unknown
        }
    };
    let r = vxs::check::check(
        "let nom = 1\nprint $nmo\nprnit 2",
        Path::new("."),
        Path::new("/"),
        &resolve,
    );
    let msgs: Vec<String> = r.diagnostics.iter().map(|d| d.message.clone()).collect();
    assert!(msgs.iter().any(|m| m.contains("`$nom` ?")), "{msgs:?}");
    assert!(msgs.iter().any(|m| m.contains("`print` ?")), "{msgs:?}");
}

#[test]
fn field_completion_from_values_and_commands() {
    let it = {
        let mut it = vxs::Interpreter::new(vxs::permissions::Policy::unrestricted());
        it.out = Box::new(std::io::sink());
        it.run_source(
            "let fichiers = (ls .)\nlet conf = {port: 1, hote: \"a\"}",
            Mode::Interactive,
        )
        .unwrap();
        it
    };
    let vars: HashMap<String, Vec<String>> = it.var_fields();
    let c = |s: &str| {
        vxs::complete::complete_field(s, &vars, Path::new("."))
            .map(|(_, v)| v)
            .unwrap_or_default()
    };
    assert_eq!(c("print $conf.p"), vec!["$conf.port"]);
    assert_eq!(c("$fichiers -> where .ty"), vec![".type"]);
    assert_eq!(
        c("ls . -> sort .size -> first 3 -> select .n"),
        vec![".name"]
    );
    assert_eq!(c("disk ~ -> select .f"), vec![".free"]);
}
