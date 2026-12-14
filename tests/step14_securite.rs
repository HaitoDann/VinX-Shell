//! Chantier 2 : confinement des programmes (seccomp / Job Objects),
//! corbeille transactionnelle (`vxs undo`) et type `secret`.

mod common;
use common::{exec, run};
use std::sync::{Arc, Mutex};
use vxs::trash::{Config, Trash};
use vxs::{ErrorKind, Mode};

fn trash_in(dir: &std::path::Path) -> Config {
    Config {
        dir: dir.to_path_buf(),
        days: 7,
        max_bytes: 1_000_000,
        max_runs: 50,
    }
}

/// Exécute un script avec une corbeille, dans `dir`.
fn with_trash(src: &str, dir: &std::path::Path, cfg: &Config) -> Result<String, vxs::VxsError> {
    let cfg = cfg.clone();
    exec(src, Mode::Script, |it| {
        it.cwd = dir.to_path_buf();
        it.trash = Some(Arc::new(Mutex::new(Trash::new(cfg, "test.vxs"))));
    })
}

#[test]
fn undo_restores_everything_the_run_changed() {
    let d = tempfile::tempdir().unwrap();
    let t = tempfile::tempdir().unwrap();
    let cfg = trash_in(t.path());
    let w = d.path();
    std::fs::create_dir(w.join("dossier")).unwrap();
    std::fs::write(w.join("dossier/x"), "x").unwrap();
    std::fs::write(w.join("a.txt"), "original").unwrap();
    std::fs::write(w.join("b.txt"), "b").unwrap();
    std::fs::write(w.join("c.txt"), "c").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(w.join("a.txt"), std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    with_trash(
        "rm dossier --recursive\n\
         \"nouveau\" -> save a.txt --force\n\
         \"+ajout\" -> save b.txt --append\n\
         \"neuf\" -> save n.txt\n\
         mv c.txt d.txt\n\
         cp d.txt e.txt\n\
         cp b.txt d.txt --force",
        w,
        &cfg,
    )
    .unwrap();
    assert!(!w.join("dossier").exists());
    assert_eq!(std::fs::read_to_string(w.join("a.txt")).unwrap(), "nouveau");
    let runs = vxs::trash::runs(&cfg);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].ops, 7);
    let rep = vxs::trash::undo(&runs[0], false).unwrap();
    assert!(rep.skipped.is_empty(), "{:?}", rep.skipped);
    assert_eq!(std::fs::read_to_string(w.join("dossier/x")).unwrap(), "x");
    assert_eq!(
        std::fs::read_to_string(w.join("a.txt")).unwrap(),
        "original"
    );
    assert_eq!(std::fs::read_to_string(w.join("b.txt")).unwrap(), "b");
    assert_eq!(std::fs::read_to_string(w.join("c.txt")).unwrap(), "c");
    for gone in ["n.txt", "d.txt", "e.txt"] {
        assert!(!w.join(gone).exists(), "{gone}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = w.join("a.txt").metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "les droits du fichier sont gardés");
    }
    // tout est annulé : la corbeille est vide
    assert!(vxs::trash::runs(&cfg).is_empty());
}

#[test]
fn undo_never_overwrites_a_newer_file() {
    let d = tempfile::tempdir().unwrap();
    let t = tempfile::tempdir().unwrap();
    let cfg = trash_in(t.path());
    std::fs::write(d.path().join("f"), "v1").unwrap();
    with_trash("rm f\n\"créé\" -> save g", d.path(), &cfg).unwrap();
    // l'utilisateur recrée f et modifie g après l'exécution
    std::fs::write(d.path().join("f"), "v2").unwrap();
    std::fs::write(d.path().join("g"), "modifié").unwrap();
    let rep = vxs::trash::undo(&vxs::trash::runs(&cfg)[0], false).unwrap();
    assert_eq!(rep.skipped.len(), 2, "{:?}", rep.done);
    assert_eq!(std::fs::read_to_string(d.path().join("f")).unwrap(), "v2");
    assert_eq!(
        std::fs::read_to_string(d.path().join("g")).unwrap(),
        "modifié"
    );
}

#[test]
fn trash_is_limited_in_size_and_runs() {
    let d = tempfile::tempdir().unwrap();
    let t = tempfile::tempdir().unwrap();
    let mut cfg = trash_in(t.path());
    cfg.max_bytes = 10;
    cfg.max_runs = 2;
    std::fs::write(d.path().join("gros"), "x".repeat(100)).unwrap();
    // trop gros : supprimé définitivement (avec avertissement), sans erreur
    with_trash("rm gros", d.path(), &cfg).unwrap();
    assert!(!d.path().join("gros").exists());
    for i in 0..4 {
        std::fs::write(d.path().join(format!("p{i}")), "p").unwrap();
        with_trash(&format!("rm p{i}"), d.path(), &cfg).unwrap();
    }
    // à la création d'une exécution, les plus anciennes au-delà de 2 sont retirées
    assert!(vxs::trash::runs(&cfg).len() <= 3);
    vxs::trash::purge(&cfg, None);
    assert!(vxs::trash::runs(&cfg).len() <= 2);
}

#[test]
fn dry_run_touches_nothing_and_records_nothing() {
    let d = tempfile::tempdir().unwrap();
    let t = tempfile::tempdir().unwrap();
    let cfg = trash_in(t.path());
    std::fs::write(d.path().join("f"), "x").unwrap();
    let c = cfg.clone();
    exec("rm f", Mode::Script, |it| {
        it.cwd = d.path().to_path_buf();
        it.dry_run = true;
        it.trash = Some(Arc::new(Mutex::new(Trash::new(c, "t"))));
    })
    .unwrap();
    assert!(d.path().join("f").exists());
    assert!(vxs::trash::runs(&cfg).is_empty());
}

#[test]
fn secrets_are_never_shown_or_logged() {
    let d = tempfile::tempdir().unwrap();
    let log = d.path().join("audit.log");
    let src = "let t = (secret \"motdepasse-42\")\n\
               print $t\n\
               print \"jeton : $t\"\n\
               print ({k: $t} -> to json)\n\
               print (\"Bearer $t\" -> describe)\n\
               print ($t == \"motdepasse-42\")\n\
               try { error \"fuite : $t\" } catch e { print $e.message }\n\
               def f(x: secret) { $x -> describe }\n\
               print (f \"autre-secret\")\n\
               \"x\" -> save sortie.txt";
    let l = log.clone();
    let out = exec(src, Mode::Script, |it| {
        it.cwd = d.path().to_path_buf();
        it.audit = Some(vxs::audit::Audit::new(l, "t"));
    })
    .unwrap();
    assert!(!out.contains("motdepasse-42"), "{out}");
    assert!(out.contains("jeton : ******"), "{out}");
    assert!(out.contains("secret\ntrue\n"), "{out}");
    // `reveal` donne le texte à une commande, mais l'affichage reste masqué
    let out2 =
        run("let t = (secret \"abc-xyz\")\nprint ($t -> reveal -> length)\nprint ($t -> reveal)");
    assert_eq!(out2, "7\n******\n");
    let e = exec(
        "let t = (secret \"zz-top-secret\")\nerror \"oups $t\"",
        Mode::Script,
        |_| {},
    )
    .unwrap_err();
    assert!(!e.to_string().contains("top-secret"));
    assert!(!e.render("x", "f").contains("top-secret"));
    // une commande de texte refuse un secret (pas de fuite par conversion)
    let e = exec("secret \"abcdef\" -> upper", Mode::Script, |_| {}).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Type);
}

#[cfg(unix)]
#[test]
fn secrets_reach_programs_but_not_the_audit_log() {
    let d = tempfile::tempdir().unwrap();
    let log = d.path().join("audit.log");
    let l = log.clone();
    let out = exec(
        "let t = (secret \"jeton-tres-secret\")\nlet r = (^printf \"%s\" $t)\nprint ($r == \"jeton-tres-secret\")\n^printf \"%s\" $t -> lines",
        Mode::Script,
        |it| it.audit = Some(vxs::audit::Audit::new(l, "t")),
    )
    .unwrap();
    // le programme a reçu le vrai texte ; ce que VXS affiche est masqué
    assert_eq!(out, "true\n******\n");
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(!text.contains("jeton-tres-secret"), "{text}");
    assert!(text.contains("******"));
}

#[test]
fn secret_from_environment_respects_needs() {
    std::env::set_var("VXS_TEST_JETON", "valeur-env-123");
    let out = run("print (secret --env VXS_TEST_JETON -> describe)");
    assert_eq!(out, "secret\n");
    let e = exec(
        "needs {\n    read .\n}\nsecret --env VXS_TEST_JETON",
        Mode::Script,
        |_| {},
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission);
}

#[cfg(target_os = "linux")]
#[test]
fn seccomp_filter_is_well_formed() {
    let p = vxs::sandbox::seccomp::build(false);
    let q = vxs::sandbox::seccomp::build(true);
    // le refus des sockets réseau ajoute un bloc d'instructions
    assert!(p.len() > q.len());
    assert!(p.len() < 255, "un saut BPF tient sur 8 bits");
}

/// Un programme confiné ne peut pas ouvrir de socket réseau (même UDP,
/// que Landlock ne filtre pas) ni utiliser ptrace/unshare.
#[cfg(target_os = "linux")]
#[test]
fn confined_program_cannot_open_network_sockets() {
    if !vxs::sandbox::seccomp_active()
        || std::process::Command::new("python3")
            .arg("-V")
            .output()
            .is_err()
    {
        eprintln!("seccomp ou python3 absent : test ignoré");
        return;
    }
    let py = "import socket\ntry:\n    socket.socket(socket.AF_INET, socket.SOCK_DGRAM)\n    print('ouvert')\nexcept PermissionError:\n    print('refusé')";
    let src =
        |net: &str| format!("needs {{\n    run python3\n    {net}\n}}\nprint (^python3 -c {py:?})");
    assert_eq!(exec(&src(""), Mode::Script, |_| {}).unwrap(), "refusé\n");
    assert_eq!(exec(&src("net"), Mode::Script, |_| {}).unwrap(), "ouvert\n");
    let unshare = "import ctypes\nprint(ctypes.CDLL(None).unshare(0x10000000))";
    let s = format!("needs {{\n    run python3\n    net\n}}\nprint (^python3 -c {unshare:?})");
    assert_eq!(exec(&s, Mode::Script, |_| {}).unwrap(), "-1\n");
    // sans needs : comme bash, aucun filtre
    assert_eq!(
        exec(&format!("print (^python3 -c {py:?})"), Mode::Script, |_| {}).unwrap(),
        "ouvert\n"
    );
}

/// Windows : un programme confiné est créé suspendu, placé dans un Job
/// Object, puis relancé : il doit fonctionner normalement.
#[cfg(windows)]
#[test]
fn confined_program_runs_inside_a_job_object() {
    let src =
        "needs {\n    run whoami\n    memory 512mb\n}\nprint ((^whoami -> trim -> length) > 0)";
    assert_eq!(exec(src, Mode::Script, |_| {}).unwrap(), "true\n");
    let out = run("print (sandbox).job_object");
    assert_eq!(out, "true\n");
}
