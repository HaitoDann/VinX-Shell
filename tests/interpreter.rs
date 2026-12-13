//! Tests de bout en bout : source VXS → sortie.

mod common;
use common::{exec, fail, run};
use vxs::{ErrorKind, Mode, VxsError};

fn run_in(
    src: &str,
    mode: Mode,
    cwd: Option<&std::path::Path>,
    dry: bool,
) -> Result<String, VxsError> {
    let cwd = cwd.map(|c| c.to_path_buf());
    exec(src, mode, move |it| {
        if let Some(c) = cwd {
            it.cwd = c;
        }
        it.dry_run = dry;
    })
}

#[test]
fn variables_and_interpolation() {
    assert_eq!(
        run("let nom = \"Ana\"\nprint \"Bonjour $nom !\""),
        "Bonjour Ana !\n"
    );
    assert_eq!(run("let mut n = 1\nn = $n + 41\nprint $n"), "42\n");
    assert_eq!(run("let r = {a: {b: 7}}\nprint $r.a.b \"$r.a.b\""), "7 7\n");
}

#[test]
fn immutability_and_unknown_vars() {
    assert_eq!(fail("let n = 1\nn = 2").kind, ErrorKind::Name);
    assert_eq!(fail("print $absent").kind, ErrorKind::Name);
}

#[test]
fn arithmetic_and_types() {
    assert_eq!(
        run("print (1 + 2 * 3) (10kb + 500b) (2mb > 1mb)"),
        "7 10.5 kB true\n"
    );
    assert_eq!(fail("print (1 + \"a\")").kind, ErrorKind::Type);
    assert_eq!(fail("print (1 / 0)").kind, ErrorKind::Type);
    assert_eq!(fail("if 1 { print x }").kind, ErrorKind::Type);
    assert_eq!(
        fail("print (9223372036854775807 + 1)").kind,
        ErrorKind::Type
    );
}

#[test]
fn if_else_and_scopes() {
    assert_eq!(
        run("let x = 5\nif $x > 3 {\n  print grand\n} else {\n  print petit\n}"),
        "grand\n"
    );
    assert_eq!(
        run("let x = 2\nif $x > 3 { print a } else if $x == 2 { print b } else { print c }"),
        "b\n"
    );
    // une variable déclarée dans un bloc n'en sort pas
    assert_eq!(
        fail("if true { let y = 1 }\nprint $y").kind,
        ErrorKind::Name
    );
}

#[test]
fn for_loops() {
    assert_eq!(run("for i in [1, 2, 3] { print $i }"), "1\n2\n3\n");
    assert_eq!(
        run("let mut s = 0\nfor i in [1, 2, 3] { s = $s + $i }\nprint $s"),
        "6\n"
    );
    assert_eq!(fail("for c in \"abc\" { print $c }").kind, ErrorKind::Type);
}

#[test]
fn structured_pipeline() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("petit.txt"), vec![0u8; 10]).unwrap();
    std::fs::write(d.path().join("gros.iso"), vec![0u8; 3000]).unwrap();
    std::fs::write(d.path().join("moyen.iso"), vec![0u8; 1500]).unwrap();
    let out = run_in(
        "ls . | where size > 1kb and name != \"x\" | sort size --desc | select name | first 5 | length",
        Mode::Interactive,
        Some(d.path()),
        false,
    )
    .unwrap();
    assert_eq!(out, "2\n");
    let out = run_in(
        "let f = ls . | where size > 1kb | sort size\nprint $f.name",
        Mode::Interactive,
        Some(d.path()),
        false,
    )
    .unwrap();
    assert_eq!(out, "moyen.iso\ngros.iso\n");
    let out = run_in(
        "for f in (ls .) {\n  if $f.size < 100b { print \"petit : $f.name\" }\n}",
        Mode::Interactive,
        Some(d.path()),
        false,
    )
    .unwrap();
    assert_eq!(out, "petit : petit.txt\n");
}

#[test]
#[cfg(unix)]
fn external_commands_receive_exact_arguments() {
    // l'argument dangereux reste UN argument : rien n'est exécuté
    let out = run("let f = \"a b; echo PIRATE\"\nprintf \"[%s]\\n\" $f x");
    assert_eq!(out, "[a b; echo PIRATE]\n[x]\n");
    // capture de la sortie et passage vers un builtin
    assert_eq!(
        run("let l = printf \"a\\nb\\n\" | lines | length\nprint $l"),
        "2\n"
    );
    // une valeur envoyée sur stdin d'un programme externe
    assert_eq!(run("[\"z\", \"a\"] | sort | cat"), "a\nz\n");
}

#[test]
#[cfg(unix)]
fn external_failure_stops_script() {
    let e = fail("^false\nprint jamais");
    assert_eq!(e.kind, ErrorKind::Command);
    assert!(e.span.is_some());
    assert_eq!(
        fail("commande-qui-nexiste-pas-vxs").kind,
        ErrorKind::Command
    );
    assert_eq!(fail("printf %s [1, 2]").kind, ErrorKind::Type);
}

#[test]
fn script_without_needs_runs_like_bash_unless_strict() {
    // sans needs : tous les droits, comme un shell classique
    assert_eq!(
        run_in("echo salut", Mode::Script, None, false).unwrap(),
        "salut\n"
    );
    // mode strict : refusé
    let e = exec("echo salut", Mode::Script, |it| it.strict = true).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission);
    // `needs all` passe aussi en mode strict
    assert_eq!(
        exec("needs all\necho salut", Mode::Script, |it| it.strict = true).unwrap(),
        "salut\n"
    );
}

#[test]
fn needs_block_restricts() {
    let e = run_in(
        "needs {\n    read .\n}\necho salut",
        Mode::Script,
        None,
        false,
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission);
    assert_eq!(
        run_in(
            "needs {\n    run echo\n}\necho salut",
            Mode::Script,
            None,
            false
        )
        .unwrap(),
        "salut\n"
    );
    // une erreur garde le bon numéro de ligne
    let src = "needs {\n    read .\n}\nprint $nope";
    let e = run_in(src, Mode::Script, None, false).unwrap_err();
    assert!(e.render(src, "s").contains(":4:"), "{}", e.render(src, "s"));
}

#[test]
#[cfg(unix)]
fn needs_grants_exactly_what_is_declared() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("docs")).unwrap();
    std::fs::create_dir(d.path().join("secret")).unwrap();
    let ok = "# script\nneeds: fs.read ./docs, proc.exec [echo]\nls ./docs\necho ok";
    assert_eq!(
        run_in(ok, Mode::Script, Some(d.path()), false).unwrap(),
        "ok\n"
    );
    for bad in ["ls ./secret", "ls ./docs/../secret", "printf x"] {
        let src = format!("needs: fs.read ./docs, proc.exec [echo]\n{bad}");
        let e = run_in(&src, Mode::Script, Some(d.path()), false).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Permission, "{bad}");
    }
    let e = run_in("needs: disk.format /\nprint 1", Mode::Script, None, false).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Syntax);
    assert!(e.span.is_some());
}

#[test]
fn dry_run_does_not_execute() {
    let d = tempfile::tempdir().unwrap();
    let out = run_in(
        "touch \"nouveau fichier\"",
        Mode::Interactive,
        Some(d.path()),
        true,
    )
    .unwrap();
    assert_eq!(out, "[DRY] touch 'nouveau fichier'\n");
    assert!(!d.path().join("nouveau fichier").exists());
}

#[test]
fn syntax_error_prevents_any_execution() {
    let d = tempfile::tempdir().unwrap();
    let e = run_in("touch fait\nif {", Mode::Interactive, Some(d.path()), false).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Syntax);
    assert!(!d.path().join("fait").exists());
}

#[test]
fn error_rendering_points_to_line() {
    let src = "let a = 1\nprint $b";
    let r = fail(src).render(src, "s.vxs");
    assert!(r.contains("s.vxs:2:7"), "{r}");
}
