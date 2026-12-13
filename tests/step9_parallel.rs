//! `each --parallel` : plusieurs éléments traités en même temps.

mod common;
use common::{exec, fail, run};
use std::time::Instant;
use vxs::{ErrorKind, Mode};

#[test]
fn runs_at_the_same_time_and_keeps_order() {
    let t = Instant::now();
    let out = run(
        "[1, 2, 3, 4, 5, 6] -> each --parallel 6 n { sleep 200ms; print \"t\" $n; $n * 10 } -> sum",
    );
    assert!(t.elapsed().as_millis() < 1000, "{:?}", t.elapsed());
    assert_eq!(out, "t 1\nt 2\nt 3\nt 4\nt 5\nt 6\n210\n");
    // nombre de tâches automatique, fonctions et variables visibles
    let src = "def carre(x: int) { $x * $x }\nlet k = 1\n[1, 2, 3] -> each --parallel { (carre $it) + $k } -> join \",\"";
    assert_eq!(run(src), "2,5,10\n");
    assert_eq!(run("[] -> each --parallel { $it }"), "");
}

#[test]
fn errors_stop_everything() {
    let e =
        fail("[1, 2, 3, 4] -> each --parallel 2 { if $it == 2 { error \"raté\" }; sleep 50ms }");
    assert_eq!(e.message, "raté");
    let out = run("try { [1, 2] -> each --parallel { error \"x\" } } catch e { print \"rattrapé\" $e.message }");
    assert_eq!(out, "rattrapé x\n");
    let e = fail("let mut t = 0\n[1, 2] -> each --parallel { t = $t + $it }");
    assert_eq!(e.kind, ErrorKind::Name);
    assert!(e.message.contains("--parallel"));
    assert_eq!(
        fail("[1] -> each --parallel 0 { $it }").kind,
        ErrorKind::Syntax
    );
}

#[test]
fn dry_run_and_permissions_apply_in_tasks() {
    let d = tempfile::tempdir().unwrap();
    let out = exec(
        "[\"a\", \"b\"] -> each --parallel { mkdir $it }",
        Mode::Interactive,
        |it| {
            it.dry_run = true;
            it.cwd = d.path().to_path_buf();
        },
    )
    .unwrap();
    assert_eq!(
        out.lines().filter(|l| l.starts_with("[DRY] mkdir")).count(),
        2,
        "{out}"
    );
    let e = exec(
        "needs {\n    read .\n}\n[\"a\"] -> each --parallel { mkdir $it }",
        Mode::Script,
        |it| {
            it.cwd = d.path().to_path_buf();
        },
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission);
    assert!(!d.path().join("a").exists());
}
