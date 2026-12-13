//! Étapes 2 et 4 : gestion des erreurs et fonctions.
mod common;
use common::*;
use vxs::ErrorKind;

#[test]
fn try_catch_gives_error_record() {
    assert_eq!(
        run("try {\n  error \"boum\"\n  print jamais\n} catch e {\n  print $e.kind $e.message\n}"),
        "script boum\n"
    );
    assert_eq!(
        run("try { print (1 / 0) } catch { print attrapé }"),
        "attrapé\n"
    );
    // try sans catch : l'erreur est ignorée, le script continue
    assert_eq!(run("try { error x }\nprint suite"), "suite\n");
}

#[test]
fn errors_still_stop_without_handling() {
    assert_eq!(fail("error \"stop\"\nprint jamais").kind, ErrorKind::User);
}

#[test]
fn question_mark_and_coalesce() {
    assert_eq!(
        run("let c = open /chemin/inexistant ?\nprint ($c == null)"),
        "true\n"
    );
    assert_eq!(
        run("let r = {a: 1}\nprint ($r.b ?? 2) ($r.a ?? 2)"),
        "2 1\n"
    );
    assert_eq!(run("print (null ?? \"défaut\")"), "défaut\n");
    assert_eq!(run("print ((1 / 0) ? == null)"), "true\n");
    // `?` en fin de commande externe
    assert_eq!(run("let x = commande-introuvable-vxs ?\nprint ok"), "ok\n");
}

#[test]
fn exit_is_never_caught() {
    let e = fail("try { exit 3 } catch { print non }");
    assert_eq!(e.kind, ErrorKind::Exit(3));
    assert_eq!(fail("let a = (exit 1) ?").kind, ErrorKind::Exit(1));
}

#[test]
fn functions_with_typed_params() {
    let src = "def add(a: int, b: int) {\n  $a + $b\n}\nprint (add 2 3)";
    assert_eq!(run(src), "5\n");
    assert_eq!(
        fail("def add(a: int) { $a }\nadd \"x\"").kind,
        ErrorKind::Type
    );
    assert_eq!(fail("def f(a) { $a }\nf 1 2").kind, ErrorKind::Syntax);
}

#[test]
fn functions_are_isolated_and_can_recurse() {
    assert_eq!(
        fail("let secret = 1\ndef f() { $secret }\nf").kind,
        ErrorKind::Name
    );
    let fact =
        "def fact(n: int) {\n  if $n <= 1 { return 1 }\n  $n * (fact ($n - 1))\n}\nprint (fact 10)";
    assert_eq!(run(fact), "3628800\n");
    assert_eq!(fail("def f() { f }\nf").kind, ErrorKind::Command);
}

#[test]
fn function_receives_pipeline_input() {
    assert_eq!(run("def double() { $in * 2 }\nprint (21 | double)"), "42\n");
    assert_eq!(
        run("def noms() { $in | where size > 1 }\nprint ([{size: 1}, {size: 5}] | noms | length)"),
        "1\n"
    );
}

#[test]
fn interpolation_with_dollar() {
    assert_eq!(
        run("let nom = \"rapport\"\nlet f = {name: \"a.md\"}\nprint \"${nom}.txt $f.name {pas} coûte 5$ \\$nom\""),
        "rapport.txt a.md {pas} coûte 5$ $nom\n"
    );
    assert_eq!(fail("print \"$inconnue\"").kind, ErrorKind::Name);
}

#[test]
fn def_requires_parentheses() {
    let e = fail("def f [a] { $a }");
    assert!(e.message.contains("parenthèses"), "{}", e.message);
    assert_eq!(run("def f(a, b: int,) { $b }\nprint (f x 2)"), "2\n");
}

#[test]
fn def_rules() {
    assert_eq!(fail("if true { def f() { 1 } }").kind, ErrorKind::Syntax);
    assert_eq!(fail("def ls() { 1 }").kind, ErrorKind::Syntax);
    assert_eq!(fail("def f(x: entier) { 1 }").kind, ErrorKind::Syntax);
    assert_eq!(fail("return 1").kind, ErrorKind::Syntax);
}

#[test]
fn env_and_globals() {
    std::env::set_var("VXS_TEST_VAR", "bonjour");
    assert_eq!(run("print $env.VXS_TEST_VAR"), "bonjour\n");
    assert_eq!(run("def f() { $env.VXS_TEST_VAR }\nprint (f)"), "bonjour\n");
}

#[test]
fn json_roundtrip_in_pipeline() {
    assert_eq!(
        run("let j = {a: [1, 2]} | to json\nprint ($j | from json).a"),
        "1\n2\n"
    );
}
