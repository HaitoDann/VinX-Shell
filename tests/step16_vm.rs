//! Chantier 4 : la machine virtuelle doit donner exactement les mêmes
//! résultats, messages d'erreur et positions que l'interpréteur.

mod common;
use common::exec;
use vxs::interpreter::vm;
use vxs::Mode;

/// Résultat comparable : sortie, ou (type, message, position) de l'erreur.
fn outcome(src: &str, vm_on: bool) -> String {
    vm::force(Some(vm_on));
    let r = exec(src, Mode::Interactive, |_| {});
    vm::force(None);
    match r {
        Ok(out) => format!("ok: {out}"),
        Err(e) => format!("err: {:?} {} {:?}", e.kind, e.message, e.span),
    }
}

const CASES: &[&str] = &[
    // valeurs
    "range 1 1000 -> each { ($it * $it) % 7 } -> sum",
    "[1, 2, 3] -> each { $it * 2 }",
    "[1, 2, 3] -> each x { $x - 10 }",
    "[1, 2, 3] -> each { if $it > 1 { $it } }",
    "[1, 2, 3] -> each { if $it > 1 { \"grand\" } else { \"petit\" } }",
    "[1, 2, 3] -> each { let d = $it * 2\n let d = $d + 1\n $d }",
    "[1, 2, 3] -> each { let mut a = $it\n a = $a * 10\n $a }",
    "[1, 2, 3] -> each { if true { let a = 5\n $a } else { 0 } }",
    "[{n: 1, s: \"a\"}, {n: 2, s: \"b\"}] -> each { .n + 1 }",
    "[{n: 1, s: \"a\"}, {n: 2, s: \"b\"}] -> each r { \"$r.s:$r.n\" }",
    "[{n: 1}] -> each { {a: .n, b: [.n, 2], a: 3} }",
    "[1, 2] -> each { - $it }",
    "[true, false] -> each { not $it }",
    "[1, 2, 3] -> each { 1.5 * $it }",
    "[1, 2, 3] -> each { $it / 2 }",
    "[1kb, 2kb] -> each { $it * 2 }",
    "[5, -5] -> each { $it % 3 }",
    "[1, 2] -> each { $it == 1 and $it < 5 }",
    "[1, 2] -> each { $it == 1 or $it / 0 == 1 }",
    "[1, 2] -> each { ($it / 0)? }",
    "[1, 2] -> each { ($it / 0) ?? 7 }",
    "[1, null] -> each { $it ?? 9 }",
    "[\"a\"] -> each { ./dossier/ }",
    "[1, 2] -> each { $it\n }",
    "[1, 2] -> each { 99\n $it }",
    "let base = 100\n[1, 2] -> each { $base + $it }",
    "let r = {x: 4}\n[1, 2] -> each { $r.x + $it }",
    "[] -> each { $it }",
    "[1, 2] -> each { }",
    "[1, 2, 3] -> each { let x = 1 }",
    "let it = {k: 3}\n[1, 2] -> each n { .k + $n }",
    "[[1, 2], [3]] -> each { $it -> length }",
    // where
    "[1, 2, 3, 4] -> where $it % 2 == 0",
    "[{a: 1}, {a: 5}] -> where .a > 2",
    "range 1 50 -> where $it % 7 == 0 -> sum",
    "ls . -> where .size >= 0b -> length",
    // flux par lots : erreurs au milieu d'un lot, affichages, flux vides
    "range 1 10 -> each { 10 / (5 - $it) } -> sum",
    "range 1 10 -> each { $it } -> each { 10 / (5 - $it) } -> sum",
    "range 1 10000 -> each { 10 / (5000 - $it) } -> sum",
    "range 1 5 -> each { print $it\n $it } -> sum",
    "range 1 3 -> each { print a\n $it } -> each { print b\n $it }",
    "range 1 5 -> each { $it * 2 }",
    "range 1 9000 -> each { $it * 2 } -> length",
    "range 1 9000 -> where $it % 3 == 0 -> each { $it + 1 } -> sum",
    "range 5 1 -> where $it > 0",
    "range 5 1 -> each { $it } -> sum",
    "range 1 3 -> each { if $it > 5 { 1 } } -> sum",
    "range 1 3 -> each { if $it > 5 { 1 } }",
    "range 1 100000 -> each { $it * $it } -> first 3",
    "range 1 20000 -> where $it > 19990 -> each { $it - 19990 } -> sum",
    "let k = 3\nrange 1 10 -> each { $it * $k } -> sum",
    "range 1 10 -> each { {v: $it} } -> sum .v",
    "range 1 10 -> each { {v: $it} } -> sum .w",
    "range 9223372036854775800 9223372036854775807 -> each { $it + 1 } -> sum",
    // for
    "let mut t = 0\nfor i in [1, 2, 3] { t = $t + $i }\nprint $t",
    "let mut t = 0\nfor i in (range 1 100) { if $i % 2 == 0 { t = $t + $i } }\nprint $t",
    "for i in [1, 2] { print $i }",
    "for i in [1, 2] { $i * 2 }",
    "let mut n = 0\nfor i in [1, 2, 3] { let d = $i * $i\n n = $n + $d }\nprint $n",
    // erreurs : même message, même position
    "[1, 2] -> each { $it + \"a\" }",
    "[1, 2] -> each { $nope }",
    "let nom = 1\n[1] -> each { $nmo }",
    "[1] -> each { let valeur = 3\n $valuer }",
    "[1] -> each { $it.champ }",
    "[{a: 1}] -> each { .b }",
    "[{a: 1}] -> each { $it.b }",
    "[1] -> each x { .a }",
    "[1] -> each { if $it { 1 } }",
    "[1] -> each { if 1 { 1 } else { 2 } }",
    "[1] -> each { 1 and true }",
    "[1] -> each { true and 1 }",
    "[1] -> each { - \"a\" }",
    "[1] -> each { not 1 }",
    "[1] -> each { 9223372036854775807 + $it }",
    "[1] -> each { -9223372036854775807 - 2 }",
    "[0] -> each { 5 % $it }",
    "[0] -> each { 5 / $it }",
    "[1, 2] -> where $it",
    "[1, 2] -> where .x > 1",
    "range 1 10 -> where $it + \"a\"",
    "let x = 1\nfor i in [1] { x = 2 }",
    "for i in [1] { y = 2 }",
    "for i in [1] { i = 2 }",
    "for i in [1] { let a = 1\n a = 2 }",
    "for i in (range 1 3) { $i + \"z\" }",
    "[1] -> each { (\"a\" / 2)? }",
    "[1] -> each { $zz ?? 3 }",
    "[1] -> each { $zz? }",
];

#[test]
fn vm_and_interpreter_agree() {
    for src in CASES {
        let tree = outcome(src, false);
        let vm = outcome(src, true);
        assert!(!tree.contains("Syntax"), "cas mal écrit : {src} → {tree}");
        if std::env::var("VXS_SHOW").is_ok() {
            eprintln!("{src:?}\n    → {tree}");
        }
        assert_eq!(vm, tree, "différence pour : {src}");
    }
}

#[test]
fn errors_keep_their_suggestions_inside_compiled_blocks() {
    let out = outcome("[1] -> each { let valeur = 3\n $valuer }", true);
    assert!(out.contains("vouliez-vous dire `$valeur` ?"), "{out}");
}

#[test]
fn compiled_blocks_are_much_faster() {
    // garde-fou grossier : 300 000 tours doivent rester rapides
    let t = std::time::Instant::now();
    let out = outcome("range 1 300000 -> each { ($it * $it) % 7 } -> sum", true);
    assert_eq!(out, "ok: 599999\n");
    assert!(t.elapsed().as_secs() < 20);
}
