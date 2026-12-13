//! Étape 10 : programmes externes reliés directement par des tubes.
#![cfg(unix)]

mod common;
use common::{exec, fail, run};
use vxs::{ErrorKind, Mode};

#[test]
fn programs_are_piped_directly() {
    assert_eq!(
        run("print (^seq 1 100000 -> ^grep 77 -> ^wc -l -> trim)"),
        "3691\n"
    );
    // une valeur VXS en entrée, puis deux programmes
    assert_eq!(run("print ([\"b\", \"c\", \"a\"] -> join \"\\n\" -> ^sort -> ^head -2 -> lines -> join \",\")"), "a,b\n");
    // le producteur infini s'arrête quand le lecteur a fini
    assert_eq!(run("print (^yes -> ^head -3 -> lines -> length)"), "3\n");
}

#[test]
fn any_failure_is_an_error() {
    let e = fail("^seq 3 -> ^false");
    assert_eq!(e.kind, ErrorKind::Command);
    assert!(e.message.contains("false"), "{}", e.message);
    assert_eq!(
        fail("^seq 3 -> ^programme-qui-n-existe-pas").kind,
        ErrorKind::Command
    );
}

#[test]
fn chain_is_checked_and_simulated() {
    let out = exec("^seq 3 -> ^wc -l", Mode::Interactive, |it| {
        it.dry_run = true
    })
    .unwrap();
    assert_eq!(out, "[DRY] seq 3 | wc -l\n");
    let e = exec(
        "needs {\n    run seq\n}\n^seq 3 -> ^wc -l",
        Mode::Script,
        |_| {},
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission);
    assert!(e.message.contains("wc"), "{}", e.message);
}
