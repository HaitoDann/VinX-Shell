//! Étape 5 : flèche ->, .champ, each, durées et dates, needs optionnel.

mod common;
use common::{fail, run, run_at};
use vxs::ErrorKind;

#[test]
fn arrow_pipeline_on_several_lines() {
    let out = run("[3, 1, 2]\n    -> sort\n    -> first 2");
    assert_eq!(out, "1\n2\n");
    assert_eq!(run("[1, 2] | length"), run("[1, 2] -> length"));
}

#[test]
fn dot_fields_in_where_sort_select() {
    let src = "let l = [{n: \"a\", t: 3}, {n: \"b\", t: 1}, {n: \"c\", t: 2}]\n\
               $l -> where .t > 1 -> sort .t --desc -> select .n -> each { $it.n }";
    assert_eq!(run(src), "a\nc\n");
    // les noms nus restent acceptés dans where
    assert_eq!(run("[{t: 1}, {t: 5}] -> where t > 2 -> length"), "1\n");
}

#[test]
fn each_returns_results_and_binds_it_or_name() {
    assert_eq!(run("[1, 2, 3] -> each { $it * 10 }"), "10\n20\n30\n");
    assert_eq!(run("[1, 2] -> each n { $n + 1 }"), "2\n3\n");
    // .champ dans each = $it.champ
    assert_eq!(run("[{a: 1}, {a: 2}] -> each { .a }"), "1\n2\n");
    // un bloc qui ne renvoie rien : pas de sortie supplémentaire
    assert_eq!(run("[1, 2] -> each { print \"x$it\" }"), "x1\nx2\n");
    // les erreurs dans each arrêtent tout
    assert_eq!(fail("[1, 2] -> each { $it + \"a\" }").kind, ErrorKind::Type);
    // .champ hors where/each
    assert_eq!(fail("print .a").kind, ErrorKind::Name);
}

#[test]
fn durations() {
    assert_eq!(run("print 90s"), "1min 30s\n");
    assert_eq!(run("print (1h + 30min)"), "1h 30min\n");
    assert_eq!(run("print (2 * 500ms)"), "1s\n");
    assert_eq!(run("print (5min > 299s)"), "true\n");
    assert_eq!(run("describe 7d"), "duration\n");
}

#[test]
fn dates_and_now() {
    assert_eq!(run("describe (now)"), "date\n");
    assert_eq!(run("print ((now) - 7d < now)"), "true\n");
    assert_eq!(run("print (now - (now - 1h))"), "1h\n");
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("a.txt"), "x").unwrap();
    let out = run_at(
        "ls . -> where .modified > now - 1d -> each { .name }",
        d.path(),
    )
    .unwrap();
    assert_eq!(out, "a.txt\n");
    let out = run_at("ls . -> first -> each { describe .modified }", d.path()).unwrap();
    assert_eq!(out, "date\n");
}

#[test]
fn sleep_waits_and_rejects_bad_values() {
    let t = std::time::Instant::now();
    run("sleep 120ms");
    assert!(t.elapsed().as_millis() >= 110);
    assert_eq!(fail("sleep 5").kind, ErrorKind::Type);
}

#[test]
fn duration_passed_to_externals_as_seconds() {
    #[cfg(unix)]
    {
        let t = std::time::Instant::now();
        run("^sleep 200ms");
        assert!(t.elapsed().as_millis() >= 190);
    }
}
