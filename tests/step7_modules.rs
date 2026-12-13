//! Étape 7 : modules (`use`), paramètres facultatifs et options, `main`.

mod common;
use common::{exec, fail, run};
use std::path::Path;
use vxs::{ErrorKind, Mode, Value};

/// Exécute `src` comme le script `dir/main.vxs`, avec ces arguments.
fn script(dir: &Path, src: &str, args: &[&str]) -> Result<String, vxs::VxsError> {
    let dir = dir.to_path_buf();
    let args: Vec<Value> = args.iter().map(|a| Value::String(a.to_string())).collect();
    exec(src, Mode::Script, move |it| {
        it.cwd = dir.clone();
        it.script_dir = Some(dir);
        it.script_name = Some("main.vxs".into());
        it.set_var("args", Value::List(args));
    })
}

fn write(dir: &Path, name: &str, src: &str) {
    let p = dir.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, src).unwrap();
}

#[test]
fn use_loads_functions_relative_to_the_module() {
    let d = tempfile::tempdir().unwrap();
    write(
        d.path(),
        "lib/a.vxs",
        "use ./b.vxs\ndef double(x: int) { $x * 2 }\ndef quad(x: int) { double (double $x) }",
    );
    write(d.path(), "lib/b.vxs", "def un() { 1 }");
    write(
        d.path(),
        "lib/c.vxs",
        "use ./b.vxs\ndef deux() { (un) + (un) }",
    );
    // a et c importent tous deux b : chargé une seule fois, sans conflit
    let out = script(
        d.path(),
        "use ./lib/a.vxs\nuse ./lib/c.vxs\nprint (quad 3) (deux) (un)",
        &[],
    )
    .unwrap();
    assert_eq!(out, "12 2 1\n");
}

#[test]
fn module_errors() {
    let d = tempfile::tempdir().unwrap();
    write(d.path(), "cycle1.vxs", "use ./cycle2.vxs\ndef a() { 1 }");
    write(d.path(), "cycle2.vxs", "use ./cycle1.vxs\ndef b() { 2 }");
    let e = script(d.path(), "use ./cycle1.vxs", &[]).unwrap_err();
    assert!(e.message.contains("circulaire"), "{}", e.message);

    write(d.path(), "actif.vxs", "def a() { 1 }\nprint \"chargé\"");
    let e = script(d.path(), "use ./actif.vxs", &[]).unwrap_err();
    assert!(e.message.contains("que des `def`"), "{}", e.message);
    assert!(
        e.message.contains("actif.vxs:2"),
        "le message situe l'erreur dans le module : {}",
        e.message
    );

    write(d.path(), "droits.vxs", "needs all\ndef a() { 1 }");
    assert!(script(d.path(), "use ./droits.vxs", &[])
        .unwrap_err()
        .message
        .contains("needs"));

    write(d.path(), "x1.vxs", "def f() { 1 }");
    write(d.path(), "x2.vxs", "def f() { 2 }");
    let e = script(d.path(), "use ./x1.vxs\nuse ./x2.vxs", &[]).unwrap_err();
    assert!(e.message.contains("déjà définie"), "{}", e.message);
    let e = script(d.path(), "use ./x1.vxs\ndef f() { 3 }", &[]).unwrap_err();
    assert!(e.message.contains("déjà définie"), "{}", e.message);

    assert_eq!(
        script(d.path(), "use ./absent.vxs", &[]).unwrap_err().kind,
        ErrorKind::Io
    );
    assert_eq!(
        script(d.path(), "use ./notes.txt", &[]).unwrap_err().kind,
        ErrorKind::Syntax
    );
    assert_eq!(
        script(d.path(), "if true { use ./x1.vxs }", &[])
            .unwrap_err()
            .kind,
        ErrorKind::Syntax
    );
}

#[test]
fn module_check_hook_can_refuse() {
    let d = tempfile::tempdir().unwrap();
    write(d.path(), "m.vxs", "def f() { 1 }");
    let dir = d.path().to_path_buf();
    let e = exec("use ./m.vxs", Mode::Script, move |it| {
        it.script_dir = Some(dir);
        it.module_check = Some(Box::new(|_, _| {
            Err(vxs::VxsError::new(
                ErrorKind::Permission,
                "module non validé",
            ))
        }));
    })
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission);
}

#[test]
fn optional_params_and_options() {
    let src = "def f(a: int, b: int = 10, --plus, --fois: int = 1) {\n\
               let mut r = ($a + $b) * $fois\n\
               if $plus { r = $r + 1 }\n\
               $r\n}\n";
    assert_eq!(run(&format!("{src}f 1")), "11\n");
    assert_eq!(run(&format!("{src}f 1 2")), "3\n");
    assert_eq!(run(&format!("{src}f 1 --plus")), "12\n");
    assert_eq!(run(&format!("{src}f 1 2 --fois 3 --plus")), "10\n");
    assert_eq!(run(&format!("{src}f --fois 2 1")), "22\n");
    assert_eq!(fail(&format!("{src}f")).kind, ErrorKind::Syntax);
    assert_eq!(fail(&format!("{src}f 1 2 3")).kind, ErrorKind::Syntax);
    assert!(fail(&format!("{src}f 1 --rien")).message.contains("--plus"));
    assert!(fail(&format!("{src}f 1 --fois"))
        .message
        .contains("attend une valeur"));
    assert_eq!(
        fail(&format!("{src}f 1 --fois \"x\"")).kind,
        ErrorKind::Type
    );
    // un obligatoire après un facultatif est refusé
    assert_eq!(fail("def g(a = 1, b) { 1 }").kind, ErrorKind::Syntax);
}

#[test]
fn main_receives_typed_arguments() {
    let d = tempfile::tempdir().unwrap();
    let src =
        "# Dit bonjour.\ndef main(nom: string, fois: int = 1, --crier, --fin: string = \"!\") {\n\
               let mut t = \"Bonjour $nom$fin\"\n\
               if $crier { t = ($t -> upper) }\n\
               [1, 2, 3] -> first $fois -> each { print $t }\n}\n";
    assert_eq!(script(d.path(), src, &["Ana"]).unwrap(), "Bonjour Ana!\n");
    assert_eq!(
        script(d.path(), src, &["Ana", "2", "--crier", "--fin=?"]).unwrap(),
        "BONJOUR ANA?\nBONJOUR ANA?\n"
    );
    assert_eq!(
        script(d.path(), src, &["--fin", ".", "Bob"]).unwrap(),
        "Bonjour Bob.\n"
    );
    assert_eq!(
        script(d.path(), src, &["Ana", "deux"]).unwrap_err().kind,
        ErrorKind::Type
    );
    assert!(script(d.path(), src, &[])
        .unwrap_err()
        .message
        .contains("argument"));
    assert!(script(d.path(), src, &["Ana", "--vite"])
        .unwrap_err()
        .message
        .contains("--help"));
    let help = script(d.path(), src, &["--help"]).unwrap();
    assert!(
        help.starts_with("Usage : vxs main.vxs <nom> [fois] [options]"),
        "{help}"
    );
    assert!(help.contains("Dit bonjour."));
    assert!(help.contains("--crier"));
    assert!(
        help.contains("--fin <string>        (défaut : !)"),
        "{help}"
    );
    // un chemin est relatif au dossier courant
    let out = script(d.path(), "def main(p: path) { print $p }", &["sous/x"]).unwrap();
    assert_eq!(
        out.trim(),
        d.path().join("sous").join("x").to_string_lossy()
    );
}

#[test]
fn check_follows_modules() {
    let d = tempfile::tempdir().unwrap();
    write(d.path(), "m.vxs", "def f(a, --o: int = 1) { $a }");
    let resolve = |_: &str| vxs::highlight::CommandKind::Unknown;
    let r = vxs::check::check_in(
        "use ./m.vxs\nf 1 --o 2\nf\nf 1 --x",
        d.path(),
        d.path(),
        &resolve,
        d.path(),
    );
    let msgs: Vec<&str> = r.diagnostics.iter().map(|x| x.message.as_str()).collect();
    assert_eq!(msgs.len(), 2, "{msgs:?}");
    assert!(msgs.iter().any(|m| m.contains("attend 1")), "{msgs:?}");
    assert!(msgs.iter().any(|m| m.contains("--x")), "{msgs:?}");
    let r = vxs::check::check_in("use ./absent.vxs", d.path(), d.path(), &resolve, d.path());
    assert!(r.has_errors());
}
