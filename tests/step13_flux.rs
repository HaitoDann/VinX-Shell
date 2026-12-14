//! Chantier 1 : pipelines en flux (éléments produits et consommés un par un).

mod common;
use common::{exec, fail, run, run_at};
use vxs::{ErrorKind, Mode};

#[test]
fn range_is_lazy_and_first_stops_early() {
    // 10 milliards d'éléments : seul un flux paresseux peut répondre
    assert_eq!(
        run("print (range 1 10000000000 -> where $it % 7 == 0 -> first 3)"),
        "7\n14\n21\n"
    );
    assert_eq!(run("print (range 1 10000000000 -> first)"), "1\n");
    // matérialiser un range géant reste refusé (mémoire)
    assert_eq!(fail("let x = (range 1 100000000)").kind, ErrorKind::User);
}

#[test]
fn results_are_identical_to_lists() {
    let pairs = [
        (
            "range 1 5 -> each { $it * 2 }",
            "[1, 2, 3, 4, 5] -> each { $it * 2 }",
        ),
        (
            "range 1 5 -> where $it > 2",
            "[1, 2, 3, 4, 5] -> where $it > 2",
        ),
        (
            "range 1 5 -> each { null }",
            "[1, 2, 3, 4, 5] -> each { null }",
        ),
        ("range 5 1 -> each { $it }", "[] -> each { $it }"),
        ("range 1 3 -> first 0", "[1, 2, 3] -> first 0"),
        ("range 1 4 -> sum", "[1, 2, 3, 4] -> sum"),
        ("range 1 3 -> length", "[1, 2, 3] -> length"),
        ("range 3 1 -> sum", "[] -> sum"),
        ("range 1 4 -> sort --desc", "[4, 3, 2, 1]"),
    ];
    for (a, b) in pairs {
        let src =
            format!("print (({a}) == ({b}))\nprint (({a}) -> describe)\nprint (({b}) -> describe)");
        let out = run(&src);
        let mut l = out.lines();
        assert_eq!(l.next(), Some("true"), "{a} ≠ {b}");
        assert_eq!(l.next(), l.next(), "{a}");
    }
}

#[test]
fn each_without_results_keeps_its_old_errors() {
    // `each` qui ne renvoie que des null donne null : `first` le refuse
    let e = fail("range 1 3 -> each { null } -> first");
    assert_eq!(e.kind, ErrorKind::Type);
    assert!(e.message.contains("attend une liste"), "{}", e.message);
    let e = fail("for x in (range 1 3 -> each { null }) { print $x }");
    assert!(
        e.message.contains("`for` attend une liste"),
        "{}",
        e.message
    );
    let e = fail("range 1 3 -> each { null } -> where $it > 1");
    assert!(
        e.message.contains("`where` attend une liste"),
        "{}",
        e.message
    );
}

#[test]
fn for_loop_reads_a_stream_without_seeing_its_own_variable() {
    assert_eq!(
        run("let x = 2\nfor x in (range 1 4 -> where $it > $x) { print $x }"),
        "3\n4\n"
    );
}

#[test]
fn side_effects_happen_only_for_consumed_elements() {
    assert_eq!(
        run("range 1 100 -> each { print \"vu $it\"; $it } -> first 2 -> length"),
        "vu 1\nvu 2\n2\n"
    );
}

#[test]
fn csv_and_text_files_are_read_progressively() {
    let d = tempfile::tempdir().unwrap();
    let mut csv = String::from("nom,age\n");
    for i in 0..5000 {
        csv.push_str(&format!("p{i},{}\n", i % 90));
    }
    std::fs::write(d.path().join("gens.csv"), &csv).unwrap();
    std::fs::write(d.path().join("j.log"), "a\r\nERREUR b\nc\nERREUR d\n").unwrap();
    let out = run_at(
        "print (open gens.csv -> where .age > 88 -> first 2 -> each { .nom } -> join \",\")\n\
         print ((open gens.csv) == (open gens.csv --raw -> from csv))\n\
         print (open j.log -> lines -> where ($it -> starts-with \"ERREUR\") -> length)\n\
         print ((open j.log -> lines) == (open j.log | lines))\n\
         print (open j.log -> lines -> first)",
        d.path(),
    )
    .unwrap();
    assert_eq!(out, "p89,p179\ntrue\n2\ntrue\na\n");
}

#[test]
fn recursive_ls_has_the_same_order_as_a_sorted_list() {
    let d = tempfile::tempdir().unwrap();
    for p in ["a/x", "a-b", "a.c", "b"] {
        std::fs::create_dir_all(d.path().join(p)).unwrap();
    }
    // (Windows ne distingue pas `A` de `a` : on prend `Bz`)
    for f in ["a/x/f", "a-b/g", "a0", "Bz", ".h"] {
        std::fs::write(d.path().join(f), "x").unwrap();
    }
    let out = run_at(
        "let l = (ls . --recursive)\n\
         print ($l == ($l -> sort .name))\n\
         print ($l -> each { .name } -> join \" \")\n\
         print (ls . --recursive --all -> length)\n\
         let f = (ls . --recursive -> where .type == \"file\" -> first)\n\
         print $f.name",
        d.path(),
    )
    .unwrap();
    assert_eq!(out, "true\nBz a a-b a-b/g a.c a/x a/x/f a0 b\n10\nBz\n");
}

#[cfg(unix)]
#[test]
fn external_output_is_read_line_by_line_and_stopped() {
    // `yes` ne s'arrête jamais : il est tué après 3 lignes
    assert_eq!(run("print (^yes -> lines -> first 3 -> length)"), "3\n");
    assert_eq!(
        run("print (^seq 1 1000000 -> lines -> where ($it -> ends-with \"999\") -> first 2)"),
        "999\n1999\n"
    );
    // un programme qui échoue reste une erreur quand on lit tout
    let e = fail("^sh -c \"echo a; exit 3\" -> lines -> length");
    assert_eq!(e.kind, ErrorKind::Command);
    assert!(e.message.contains("code 3"), "{}", e.message);
    // tube + flux
    assert_eq!(
        run("print (^seq 1 50 -> ^grep 5 -> lines -> length)"),
        "6\n"
    );
    // en simulation, rien n'est lancé
    let out = exec("^seq 3 -> lines", Mode::Interactive, |it| it.dry_run = true).unwrap_err();
    assert_eq!(out.kind, ErrorKind::Type);
}

#[cfg(unix)]
#[test]
fn streamed_external_is_audited() {
    let d = tempfile::tempdir().unwrap();
    let log = d.path().join("audit.log");
    exec(
        "^seq 1 1000000 -> lines -> first 2",
        Mode::Interactive,
        |it| it.audit = Some(vxs::audit::Audit::new(log.clone(), "t")),
    )
    .unwrap();
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("\"phase\":\"start\""), "{text}");
    assert!(text.contains("\"phase\":\"end\""), "{text}");
}

#[test]
fn display_streams_simple_values() {
    assert_eq!(run("range 1 3"), "1\n2\n3\n");
    assert_eq!(run("range 1 2 -> each { {n: $it} }"), "n\n─\n1\n2\n");
    assert_eq!(
        run("[\"\"] -> each { $it }"),
        run("range 1 1 -> each { \"\" }")
    );
}

#[test]
fn huge_range_respects_the_time_limit() {
    // autrefois : dépassement de capacité, puis plantage du programme
    let e = exec(
        "needs {\n    time 1s\n}\nrange -9223372036854775807 9223372036854775807 -> length",
        Mode::Script,
        |_| {},
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Timeout);
}
