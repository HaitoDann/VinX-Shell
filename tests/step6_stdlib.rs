//! Étape 6 : bibliothèque standard (texte, nombres, listes, dates, formats).

mod common;
use common::{fail, run, run_at};
use vxs::ErrorKind;

#[test]
fn text() {
    assert_eq!(run(r#""a,b,,c" -> split "," -> length"#), "4\n");
    assert_eq!(run(r#""  un   deux " -> split -> join "-""#), "un-deux\n");
    assert_eq!(
        run(r#""chat chien chat" -> replace "chat" "loup""#),
        "loup chien loup\n"
    );
    assert_eq!(
        run(r#""v1.2 et v3.4" -> replace 'v(\d)' 'V$1' --regex"#),
        "V1.2 et V3.4\n"
    );
    assert_eq!(run(r#"["a", "b"] -> upper -> join """#), "AB\n");
    assert_eq!(run(r#""ÉTÉ" -> lower"#), "été\n");
    assert_eq!(
        run(
            r#"print ("rapport.pdf" -> ends-with ".pdf") ("abc" -> contains "b") ([1, 2] -> contains 3)"#
        ),
        "true true false\n"
    );
    assert_eq!(
        run(r#""tel 06 12, 07 89" -> find '\d\d \d\d' -> join "|""#),
        "06 12|07 89\n"
    );
    assert_eq!(run(r#""v=42;w=7" -> find '=(\d+)' -> join ",""#), "42,7\n");
    assert_eq!(
        run(r#""2026-03-01" -> matches '^\d{4}-\d\d-\d\d$'"#),
        "true\n"
    );
    assert_eq!(fail(r#""a" -> matches '(' "#).kind, ErrorKind::Syntax);
    assert_eq!(fail("42 -> upper").kind, ErrorKind::Type);
    // dans where, une sous-commande voit l'élément avec .champ
    let src = r#"[{name: "a.pdf"}, {name: "b.jpg"}] -> where (.name -> ends-with ".pdf") -> each { .name }"#;
    assert_eq!(run(src), "a.pdf\n");
}

#[test]
fn numbers() {
    assert_eq!(run("[1, 2, 3] -> sum"), "6\n");
    assert_eq!(run("[1, 2] -> avg"), "1.5\n");
    assert_eq!(run("[1.5, 2] -> sum"), "3.5\n");
    assert_eq!(run("[1kb, 2kb] -> sum"), "3.0 kB\n");
    assert_eq!(run("[30s, 1min] -> sum"), "1min 30s\n");
    assert_eq!(run("[3, 9, 1] -> max"), "9\n");
    assert_eq!(run("[{n: 3}, {n: 9}] -> min .n"), "3\n");
    assert_eq!(run("[{t: 2kb}, {t: 4kb}] -> avg .t"), "3.0 kB\n");
    assert_eq!(run("3.14159 -> round 2"), "3.14\n");
    assert_eq!(run("2.6 -> round"), "3\n");
    assert_eq!(run("[] -> sum"), "0\n");
    assert_eq!(fail(r#"["a"] -> sum"#).kind, ErrorKind::Type);
}

#[test]
fn lists() {
    assert_eq!(run("[1, 2, 3] -> reverse -> first"), "3\n");
    assert_eq!(run("[1, 2, 1, 3, 2] -> uniq -> join ' '"), "1 2 3\n");
    assert_eq!(run("[1, 2, 3, 4] -> last"), "4\n");
    assert_eq!(run("[1, 2, 3, 4] -> last 2 -> join ' '"), "3 4\n");
    assert_eq!(run("[1, 2, 3, 4] -> skip 3 -> join ' '"), "4\n");
    let src = r#"[{t: "pdf", n: 1}, {t: "jpg", n: 2}, {t: "pdf", n: 3}]
        -> group-by .t
        -> each { "$it.group:$it.count" }
        -> join " ""#;
    assert_eq!(run(src), "pdf:2 jpg:1\n");
}

#[test]
fn dates_and_conversions() {
    assert_eq!(
        run(r#"date "2026-03-01 14:30" -> format-date "%d/%m/%Y %Hh%M""#),
        "01/03/2026 14h30\n"
    );
    assert_eq!(
        run(r#"print ((date "2026-03-02") - (date "2026-03-01"))"#),
        "1d\n"
    );
    assert_eq!(
        run(r#"print ((date "2026-03-01") + 36h -> format-date "%d %H")"#),
        "02 12\n"
    );
    assert_eq!(fail(r#"date "hier""#).kind, ErrorKind::Type);
    assert_eq!(run(r#"["1", "2"] -> into int -> sum"#), "3\n");
    assert_eq!(run(r#""2mb" -> into size"#), "2.0 MB\n");
    assert_eq!(run(r#"42 -> into string -> describe"#), "string\n");
    assert_eq!(fail(r#""abc" -> into int"#).kind, ErrorKind::Type);
}

#[test]
fn formats_open_and_save() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("ventes.csv"),
        "produit,montant\npain,2.5\nlait,1.2\npain,3\n",
    )
    .unwrap();
    let out = run_at(
        "open ./ventes.csv -> group-by .produit -> each { {produit: $it.group, total: ($it.items -> sum .montant)} } -> save ./r.yaml\nopen ./r.yaml -> first -> each { $it.total }",
        d.path(),
    )
    .unwrap();
    assert_eq!(out, "5.5\n");
    assert!(std::fs::read_to_string(d.path().join("r.yaml"))
        .unwrap()
        .contains("produit: pain"));
    std::fs::write(d.path().join("c.toml"), "[serveur]\nport = 8080\n").unwrap();
    assert_eq!(
        run_at("print (open ./c.toml).serveur.port", d.path()).unwrap(),
        "8080\n"
    );
    assert_eq!(run_at("[{a: 1}] -> to csv", d.path()).unwrap(), "a\n1\n\n");
    assert_eq!(
        run_at("open ./ventes.csv --raw -> lines -> length", d.path()).unwrap(),
        "4\n"
    );
}

#[test]
fn range_and_modulo() {
    assert_eq!(run("range 1 4 -> join \",\""), "1,2,3,4\n");
    assert_eq!(run("range 0 10 5 -> join \",\""), "0,5,10\n");
    assert_eq!(run("range 1 100 -> sum"), "5050\n");
    assert_eq!(run("print (7 % 3) (-7 % 3) (7.5 % 2)"), "1 2 1.5\n");
    assert_eq!(fail("5 % 0").kind, ErrorKind::Type);
    assert_eq!(fail("range 1 5 0").kind, ErrorKind::Syntax);
}
