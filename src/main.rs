//! Point d'entrée : `vxs` (REPL), `vxs script.vxs`, `vxs -c "code"`,
//! et les sous-commandes `check`, `trust`, `untrust`, `trusted`, `ide`.

// Les messages passent par la traduction (sans effet en français).
macro_rules! println { ($($t:tt)*) => { ::std::println!("{}", vxs::i18n::tr(&format!($($t)*))) } }
macro_rules! eprintln { ($($t:tt)*) => { ::std::eprintln!("{}", vxs::i18n::tr(&format!($($t)*))) } }
macro_rules! print { ($($t:tt)*) => { ::std::print!("{}", vxs::i18n::tr(&format!($($t)*))) } }
macro_rules! eprint { ($($t:tt)*) => { ::std::eprint!("{}", vxs::i18n::tr(&format!($($t)*))) } }

use rustyline::completion::{Completer, Pair};
use rustyline::highlight::Highlighter;
use rustyline::hint::Hinter;
use rustyline::history::DefaultHistory;
use rustyline::validate::{ValidationContext, ValidationResult, Validator};
use rustyline::{Editor, Helper};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use vxs::audit::{default_path, Audit};

// allocateur plus rapide que celui du système (VXS alloue beaucoup de petites valeurs)
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
use vxs::highlight::{default_resolver, highlight_with, is_incomplete, Known};
use vxs::permissions::Policy;
use vxs::trust::Store;
use vxs::{ErrorKind, Interpreter, Mode, Value};

const USAGE: &str = "\
VXS (VinX Shell) — shell sécurisé à valeurs typées

usage :
  vxs                          lance le REPL
  vxs [options] script.vxs [args…]
  vxs [options] -c \"code\"
  vxs check script.vxs         vérifie un script sans l'exécuter
  vxs ide [script.vxs]         éditeur + console (F5 exécuter, F6 simulation)
  vxs trust script.vxs         valide un script après relecture
  vxs untrust script.vxs       retire la validation
  vxs trusted                  liste les scripts validés
  vxs undo [--list] [--dry-run]  annule la dernière exécution (corbeille)
  vxs build script.vxs [-o exe]  exécutable autonome (script et modules inclus)
  vxs convert script.sh [-o x.vxs]  traduit un script bash en VXS
  vxs add <dépôt git>[@version] [--yes]  installe un module (vxs_modules/, vxs.lock)
  vxs install                  installe les modules exactement comme dans vxs.lock
  vxs remove nom               retire un module
  vxs modules                  liste les modules du projet
  vxs chsh [--dry-run]         fait de VXS votre shell par défaut (teste avant)

options :
  --dry-run        affiche les actions qui modifient le système sans les faire
  --profile        affiche à la fin le temps passé sur chaque ligne
  --step           pas à pas : montre chaque instruction et les variables
  --require-trust  refuse les scripts jamais validés (ou VXS_REQUIRE_TRUST=1)
  -l, --login      shell de connexion : reprend les réglages de /etc/profile
                   et ~/.profile (PATH, langue…)
  --no-config      REPL sans fichier de configuration (secours)
  -h, --help       affiche cette aide
  -V, --version

fichiers :
  corbeille (undo)  ~/.local/state/vxs/trash (Windows : %LOCALAPPDATA%\\vxs\\trash) ;
                    VXS_UNDO=0 la désactive, VXS_TRASH_DAYS (7), VXS_TRASH_MAX (1gb),
                    VXS_TRASH_RUNS (50), VXS_TRASH_DIR
  journal d'audit   $VXS_AUDIT_LOG, sinon ~/.local/state/vxs/audit.log
                    (Windows : %LOCALAPPDATA%\\vxs\\audit.log)
  configuration     ~/.config/vxs/config.vxs (Windows : %APPDATA%\\vxs\\config.vxs),
                    chargé au démarrage du REPL après /etc/vxs/config.vxs ;
                    une fonction `prompt()` y personnalise l'invite
                    (voir `help prompt-info`).

Langue : français ou anglais selon le système (LANG) ; VXS_LANG=fr ou en l'impose.
Dans le REPL, tapez `help` pour l'aide.";

const USAGE_EN: &str = "\
VXS (VinX Shell) — secure shell with typed values

usage:
  vxs                          starts the REPL
  vxs [options] script.vxs [args…]
  vxs [options] -c \"code\"
  vxs check script.vxs         checks a script without running it
  vxs ide [script.vxs]         editor + console (F5 run, F6 simulate)
  vxs trust script.vxs         approves a script after review
  vxs untrust script.vxs       removes the approval
  vxs trusted                  lists approved scripts
  vxs undo [--list] [--dry-run]  undoes the last run (trash)
  vxs build script.vxs [-o exe]  standalone executable (script and modules included)
  vxs convert script.sh [-o x.vxs]  translates a bash script to VXS
  vxs add <git repo>[@version] [--yes]  installs a module (vxs_modules/, vxs.lock)
  vxs install                  installs modules exactly as in vxs.lock
  vxs remove name              removes a module
  vxs modules                  lists the project's modules
  vxs chsh [--dry-run]         makes VXS your default shell (tests first)

options:
  --dry-run        shows the actions that modify the system without doing them
  --profile        shows at the end the time spent on each line
  --step           step by step: shows each statement and the variables
  --require-trust  refuses scripts never approved (or VXS_REQUIRE_TRUST=1)
  -l, --login      login shell: takes the settings of /etc/profile
                   and ~/.profile (PATH, language…)
  --no-config      REPL without configuration file (fallback)
  -h, --help       shows this help
  -V, --version

files:
  trash (undo)      ~/.local/state/vxs/trash (Windows: %LOCALAPPDATA%\\vxs\\trash);
                    VXS_UNDO=0 disables it, VXS_TRASH_DAYS (7), VXS_TRASH_MAX (1gb),
                    VXS_TRASH_RUNS (50), VXS_TRASH_DIR
  audit log         $VXS_AUDIT_LOG, else ~/.local/state/vxs/audit.log
                    (Windows: %LOCALAPPDATA%\\vxs\\audit.log)
  configuration     ~/.config/vxs/config.vxs (Windows: %APPDATA%\\vxs\\config.vxs),
                    loaded when the REPL starts, after /etc/vxs/config.vxs;
                    a `prompt()` function there customizes the prompt
                    (see `help prompt-info`).

Language: French or English from the system (LANG); VXS_LANG=fr or en forces it.
In the REPL, type `help` for help.";

fn usage() -> &'static str {
    if vxs::i18n::english() {
        USAGE_EN
    } else {
        USAGE
    }
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("vxs : {msg}");
    ExitCode::from(2)
}

fn exit_code(e: &vxs::VxsError) -> ExitCode {
    match e.kind {
        ErrorKind::Exit(c) => ExitCode::from(c as u8),
        ErrorKind::Interrupted => ExitCode::from(130),
        // codes distincts pour la supervision (cron, systemd) : voir README
        ErrorKind::Syntax => ExitCode::from(2),
        ErrorKind::Permission => ExitCode::from(3),
        ErrorKind::Timeout => ExitCode::from(4),
        _ => ExitCode::FAILURE,
    }
}

fn main() -> ExitCode {
    // VXS tourne sur une pile large : des données ou un code très imbriqués
    // ne la font pas déborder. La mémoire n'est utilisée qu'au besoin.
    std::thread::Builder::new()
        .name("vxs".into())
        .stack_size(256 * 1024 * 1024)
        .spawn(real_main)
        .map(|h| h.join().unwrap_or(ExitCode::FAILURE))
        .unwrap_or_else(|_| real_main())
}

fn real_main() -> ExitCode {
    // shell de connexion : les réglages écrits pour sh (PATH, langue…)
    {
        let raw: Vec<String> = std::env::args().collect();
        if vxs::login::is_login(raw.first().map_or("", String::as_str), &raw[1..]) {
            for (k, v) in vxs::login::profile_env() {
                std::env::set_var(k, v);
            }
        }
    }
    // Ctrl-C ne tue pas VXS : il interrompt l'action en cours.
    let _ = ctrlc::set_handler(|| {
        vxs::interpreter::INTERRUPTED.store(true, std::sync::atomic::Ordering::SeqCst)
    });

    let argv: Vec<String> = std::env::args().skip(1).collect();
    // exécutable produit par `vxs build` : il lance son script
    if let Some(e) = vxs::modules::embedded() {
        return run_embedded(e, argv);
    }
    match argv.first().map(String::as_str) {
        Some("build") => return cmd_build(&argv[1..]),
        Some("convert") => return cmd_convert(&argv[1..]),
        Some("add") => return cmd_add(&argv[1..]),
        Some("install") => return cmd_install(&argv[1..]),
        Some("remove") => return cmd_remove(&argv[1..]),
        Some("modules") => return cmd_modules(&argv[1..]),
        Some("check") => return cmd_check(&argv[1..]),
        Some("trust") => return cmd_trust(&argv[1..], true),
        Some("untrust") => return cmd_trust(&argv[1..], false),
        Some("trusted") => return cmd_trusted(),
        Some("undo") => return cmd_undo(&argv[1..]),
        Some("chsh") => return cmd_chsh(&argv[1..]),
        Some("ide") => {
            return match vxs::ide::run(argv.get(1).map(PathBuf::from)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(e),
            }
        }
        _ => {}
    }

    let mut args = argv.into_iter();
    let mut dry_run = false;
    let mut profile = false;
    let mut step = false;
    let mut no_config = false;
    let mut require_trust = std::env::var("VXS_REQUIRE_TRUST").is_ok_and(|v| v == "1");
    let mut code: Option<String> = None;
    let mut file: Option<String> = None;
    let mut rest = Vec::new();
    while let Some(a) = args.next() {
        if file.is_some() {
            rest.push(a);
            continue;
        }
        match a.as_str() {
            "--dry-run" => dry_run = true,
            "--profile" => profile = true,
            "--step" => step = true,
            "--require-trust" => require_trust = true,
            "--no-config" => no_config = true,
            // shell de connexion (`chsh`, `su -l`) : même comportement
            "-l" | "--login" | "-i" => {}
            "-h" | "--help" => {
                ::std::println!("{}", usage());
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("vxs {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "-c" => match args.next() {
                // git, scp, rsync… par ssh : leur commande est en syntaxe sh
                Some(c)
                    if vxs::login::needs_sh(
                        &c,
                        vxs::login::over_ssh(),
                        std::io::IsTerminal::is_terminal(&std::io::stdin()),
                    ) =>
                {
                    return relay_to_sh(&c);
                }
                Some(c) => code = Some(c),
                None => return fail("-c attend du code"),
            },
            _ if a.starts_with('-') && a.len() > 1 => {
                eprintln!("vxs : option inconnue {a}");
                ::std::eprintln!("\n{}", usage());
                return ExitCode::from(2);
            }
            _ => file = Some(a),
        }
    }

    let mut it = Interpreter::new(Policy::unrestricted());
    it.dry_run = dry_run;
    if profile {
        it.profile = Some(Box::new(vxs::profile::Profile::new()));
    }
    if profile || step {
        // chaque instruction passe par l'interpréteur pour être mesurée ou montrée
        vxs::interpreter::vm::force(Some(false));
    }
    it.set_var(
        "args",
        Value::List(rest.into_iter().map(Value::String).collect()),
    );
    let script_name = file.clone().unwrap_or_else(|| {
        if code.is_some() {
            "<-c>".into()
        } else {
            "<repl>".into()
        }
    });
    if let Some(cfg) = vxs::trash::Config::from_env() {
        it.trash = Some(std::sync::Arc::new(std::sync::Mutex::new(
            vxs::trash::Trash::new(cfg, script_name.clone()),
        )));
    }
    match default_path() {
        Some(p) => it.audit = Some(Audit::new(p, script_name)),
        None => return fail(
            "impossible de déterminer l'emplacement du journal d'audit (définissez VXS_AUDIT_LOG)",
        ),
    }

    let (src, name, mode) = match (code, file) {
        (Some(c), _) => {
            // `vxs -c` n'échappe ni au mode strict ni à --require-trust
            // (retour du testeur admin : `vxs -c "$(cat script)"`)
            let refus = if require_trust {
                Some("--require-trust : du code passé avec -c n'est pas approuvé ; passez un fichier")
            } else if it.strict && vxs::permissions::extract_needs(&c).0.is_none() {
                Some("mode strict : le code passé avec -c doit déclarer ses permissions (needs { … } ou needs all)")
            } else {
                None
            };
            if let Some(msg) = refus {
                if let Some(a) = &it.audit {
                    let _ = a.denied(msg);
                }
                return fail(msg);
            }
            (c, "<-c>".to_string(), Mode::Interactive)
        }
        (None, Some(f)) => match std::fs::read(&f) {
            Ok(bytes) => {
                let verified = Store::open_default()
                    .and_then(|st| st.verify(Path::new(&f), &bytes, require_trust));
                if let Err(e) = verified {
                    if let Some(a) = &it.audit {
                        let _ = a.denied(&e.message);
                    }
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
                // les modules importés passent la même vérification de confiance
                if let Ok(store) = Store::open_default() {
                    it.module_check = Some(Box::new(move |p: &Path, b: &[u8]| {
                        store.verify(p, b, require_trust)
                    }));
                }
                it.script_dir = Some(
                    std::env::current_dir()
                        .unwrap_or_default()
                        .join(Path::new(&f).parent().unwrap_or(Path::new(""))),
                );
                it.script_name = Some(f.clone());
                (
                    String::from_utf8_lossy(&bytes).into_owned(),
                    f,
                    Mode::Script,
                )
            }
            Err(e) => return fail(format!("impossible de lire {f} : {e}")),
        },
        (None, None) => {
            // un script envoyé par l'entrée standard n'a pas été approuvé
            // (audit, secrets-11)
            let piped = !std::io::IsTerminal::is_terminal(&std::io::stdin());
            if piped && it.strict && !require_trust {
                let msg = "mode strict : un script lu sur l'entrée standard n'est pas accepté ; passez un fichier qui déclare needs";
                if let Some(a) = &it.audit {
                    let _ = a.denied(msg);
                }
                return fail(msg);
            }
            if require_trust && piped {
                if let Some(a) = &it.audit {
                    let _ = a.denied("--require-trust : entrée standard refusée");
                }
                return fail(
                    "--require-trust : un script lu sur l'entrée standard n'est pas approuvé ; passez un fichier",
                );
            }
            return repl(it, no_config);
        }
    };
    if let Some(a) = &it.audit {
        let needs = vxs::permissions::extract_needs(&src).0.map(|(n, _)| n);
        let _ = a.run_started(src.as_bytes(), needs.as_deref());
    }
    if step {
        it.step = Some((src.as_str().into(), true));
    }
    let r = it.run_source(&src, mode);
    if let Some(p) = &it.profile {
        eprint!("{}", p.report(&src));
    }
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if matches!(e.kind, ErrorKind::Exit(_)) => exit_code(&e),
        Err(e) => {
            eprintln!("{}", e.render(&src, &name));
            exit_code(&e)
        }
    }
}

/// Programme construit par `vxs build` : tous les arguments vont au script.
fn run_embedded(e: vxs::modules::Embedded, argv: Vec<String>) -> ExitCode {
    let mut it = Interpreter::new(Policy::unrestricted());
    it.set_var(
        "args",
        Value::List(argv.into_iter().map(Value::String).collect()),
    );
    if let Some(cfg) = vxs::trash::Config::from_env() {
        it.trash = Some(std::sync::Arc::new(std::sync::Mutex::new(
            vxs::trash::Trash::new(cfg, e.name.clone()),
        )));
    }
    match default_path() {
        Some(p) => it.audit = Some(Audit::new(p, e.name.clone())),
        None => return fail(
            "impossible de déterminer l'emplacement du journal d'audit (définissez VXS_AUDIT_LOG)",
        ),
    }
    it.script_dir = Some(e.dir.clone());
    it.script_name = Some(e.name.clone());
    it.embedded = Some(std::sync::Arc::new(e.files));
    match it.run_source(&e.script, Mode::Script) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) if matches!(err.kind, ErrorKind::Exit(_)) => exit_code(&err),
        Err(err) => {
            eprintln!("{}", err.render(&e.script, &e.name));
            exit_code(&err)
        }
    }
}

/// Sépare `-o sortie` des autres arguments.
fn take_output(args: &[String]) -> Result<(Vec<String>, Option<PathBuf>), ExitCode> {
    let mut rest = Vec::new();
    let mut out = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "-o" || a == "--output" {
            match it.next() {
                Some(o) => out = Some(PathBuf::from(o)),
                None => return Err(fail("-o attend un nom de fichier")),
            }
        } else {
            rest.push(a.clone());
        }
    }
    Ok((rest, out))
}

/// `vxs build script.vxs [-o exe]`.
fn cmd_build(args: &[String]) -> ExitCode {
    let (rest, out) = match take_output(args) {
        Ok(x) => x,
        Err(c) => return c,
    };
    let [script] = rest.as_slice() else {
        return fail("usage : vxs build script.vxs [-o exécutable]");
    };
    let home = vxs::platform::home_dir();
    match vxs::modules::build(Path::new(script), out.as_deref(), &home) {
        Ok((exe, modules)) => {
            println!(
                "{} créé ({} module(s) inclus). Il s'exécute sans VXS installé : {}",
                exe.display(),
                modules,
                if cfg!(windows) {
                    format!(".\\{}", exe.display())
                } else {
                    format!("./{}", exe.display())
                }
            );
            ExitCode::SUCCESS
        }
        Err(e) => fail(e.message),
    }
}

/// `vxs convert script.sh [-o script.vxs]`.
fn cmd_convert(args: &[String]) -> ExitCode {
    let (rest, out) = match take_output(args) {
        Ok(x) => x,
        Err(c) => return c,
    };
    let [file] = rest.as_slice() else {
        return fail("usage : vxs convert script.sh [-o script.vxs]");
    };
    let src = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => return fail(format!("impossible de lire {file} : {e}")),
    };
    let c = vxs::convert::convert(&src);
    // ce que le script traduit demandera : needs proposé par vxs check
    let cwd = std::env::current_dir().unwrap_or_default();
    let home = vxs::platform::home_dir();
    let report = vxs::check::check(&c.text, &cwd, &home, &default_resolver);
    let mut text = c.text.clone();
    if let Some(n) = &report.suggested_needs {
        let commented: String = n.lines().map(|l| format!("# {l}\n")).collect();
        text = text.replacen(
            "relisez avant d'exécuter.\n",
            &format!(
                "relisez avant d'exécuter.\n# Droits utilisés (décommentez pour les limiter) :\n{commented}"
            ),
            1,
        );
    }
    match &out {
        Some(o) => {
            if o.exists() {
                return fail(format!("{} existe déjà", o.display()));
            }
            if let Err(e) = std::fs::write(o, &text) {
                return fail(format!("écriture de {} : {e}", o.display()));
            }
        }
        None => print!("{text}"),
    }
    eprintln!(
        "vxs convert : {} ligne(s) à traduire à la main, {} construction(s) dangereuse(s)",
        c.todo.len(),
        c.danger.len()
    );
    for (n, why) in &c.todo {
        eprintln!("  à traduire, ligne {n} : {why}");
    }
    for (n, why) in &c.danger {
        eprintln!("  DANGER, ligne {n} : {why}");
    }
    if c.todo.is_empty() && c.danger.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn project_dir() -> PathBuf {
    std::env::current_dir().unwrap_or_default()
}

/// Journalise une opération sur les modules.
fn audited<T>(
    action: &str,
    args: &[String],
    f: impl FnOnce() -> vxs::error::Result<T>,
) -> vxs::error::Result<T> {
    let mut audit = default_path().map(|p| Audit::new(p, format!("vxs {action}")));
    let cwd = project_dir();
    let id = match &mut audit {
        Some(a) => Some(a.start(action, args, &cwd)?),
        None => None,
    };
    let r = f();
    if let (Some(a), Some(id)) = (&audit, id) {
        let _ = a.end(&id, r.as_ref().map(|_| ()));
    }
    r
}

/// `vxs add <dépôt>[@version] [--yes]`.
fn cmd_add(args: &[String]) -> ExitCode {
    let yes = args.iter().any(|a| a == "--yes" || a == "-y");
    let specs: Vec<&String> = args
        .iter()
        .filter(|a| *a != "--yes" && *a != "-y")
        .collect();
    let [spec] = specs.as_slice() else {
        return fail("usage : vxs add <dépôt git>[@version] [--yes]");
    };
    let home = vxs::platform::home_dir();
    println!("Téléchargement de {spec}…");
    let plan = match vxs::pkg::prepare(spec, &home) {
        Ok(p) => p,
        Err(e) => return fail(e.message),
    };
    println!(
        "Module `{}` — commit {}{}",
        plan.name,
        &plan.commit[..12.min(plan.commit.len())],
        plan.version
            .as_deref()
            .map(|v| format!(" (version {v})"))
            .unwrap_or_default()
    );
    if plan.needs.is_empty() {
        println!("Ce module ne touche ni fichiers, ni réseau, ni programmes externes.");
    } else {
        println!("Ce module demandera (le script qui l'utilise devra l'autoriser dans needs) :");
        for n in &plan.needs {
            println!("    {n}");
        }
    }
    if !yes {
        use std::io::IsTerminal;
        if !std::io::stdin().is_terminal() {
            return fail("confirmation impossible sans terminal : relancez avec --yes");
        }
        print!("Installer ? [o/N] ");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        let mut answer = String::new();
        let _ = std::io::stdin().read_line(&mut answer);
        if !matches!(
            answer.trim().to_lowercase().as_str(),
            "o" | "oui" | "y" | "yes"
        ) {
            println!("Installation annulée.");
            return ExitCode::FAILURE;
        }
    }
    let name = plan.name.clone();
    let project = project_dir();
    match audited("add", &[spec.to_string()], || {
        vxs::pkg::commit(plan, &project)
    }) {
        Ok(l) => {
            println!(
                "Installé dans {}/{name}, version épinglée dans {} (commit {}).\nUtilisation : use {name}",
                vxs::modules::MODULES_DIR,
                vxs::pkg::LOCK,
                &l.commit[..12.min(l.commit.len())]
            );
            ExitCode::SUCCESS
        }
        Err(e) => fail(e.message),
    }
}

/// `vxs install` : modules exactement comme dans vxs.lock.
fn cmd_install(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        return fail("usage : vxs install   (pour ajouter un module : vxs add)");
    }
    let project = project_dir();
    match audited("install", &[], || vxs::pkg::install(&project)) {
        Ok(done) => {
            for (name, fetched) in done {
                println!(
                    "  {name} : {}",
                    if fetched {
                        "installé"
                    } else {
                        "déjà à jour"
                    }
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(e.message),
    }
}

/// `vxs remove nom`.
fn cmd_remove(args: &[String]) -> ExitCode {
    let [name] = args else {
        return fail("usage : vxs remove nom");
    };
    let project = project_dir();
    match audited("remove", std::slice::from_ref(name), || {
        vxs::pkg::remove(&project, name)
    }) {
        Ok(()) => {
            println!("{name} retiré");
            ExitCode::SUCCESS
        }
        Err(e) => fail(e.message),
    }
}

/// `vxs modules` : modules du projet et leur état.
fn cmd_modules(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        return fail("usage : vxs modules");
    }
    let project = project_dir();
    let lock = match vxs::pkg::read_lock(&project) {
        Ok(l) => l,
        Err(e) => return fail(e.message),
    };
    if lock.is_empty() {
        println!("Aucun module (vxs add <dépôt git> pour en ajouter).");
    }
    for (name, l) in lock {
        let dir = project.join(vxs::modules::MODULES_DIR).join(&name);
        let state = match vxs::pkg::digest(&dir) {
            Ok(d) if d == l.sha256 => "ok",
            Ok(_) => "MODIFIÉ (vxs install pour restaurer)",
            Err(_) => "absent (vxs install)",
        };
        println!(
            "{name}  {}  {}{}  {state}",
            &l.commit[..12.min(l.commit.len())],
            l.source,
            l.version.map(|v| format!("@{v}")).unwrap_or_default()
        );
    }
    ExitCode::SUCCESS
}

/// `vxs undo [--list] [--dry-run]` : annule la dernière exécution.
fn cmd_undo(args: &[String]) -> ExitCode {
    let list = args.iter().any(|a| a == "--list");
    let dry = args.iter().any(|a| a == "--dry-run");
    if let Some(a) = args.iter().find(|a| *a != "--list" && *a != "--dry-run") {
        return fail(format!(
            "undo : option inconnue {a} (usage : vxs undo [--list] [--dry-run])"
        ));
    }
    let Some(cfg) = vxs::trash::Config::from_env() else {
        return fail("la corbeille est désactivée (VXS_UNDO=0) ou sans emplacement");
    };
    let runs = vxs::trash::runs(&cfg);
    let when = |ts: f64| vxs::value::format_date(ts as i64);
    if list {
        if runs.is_empty() {
            println!("La corbeille est vide.");
        }
        for (i, r) in runs.iter().enumerate() {
            println!(
                "{}{}  {}  ({} opération(s), {})  dans {}",
                if i == 0 { "→ " } else { "  " },
                when(r.ts),
                r.script,
                r.ops,
                vxs::value::human_size(r.bytes),
                r.cwd
            );
        }
        return ExitCode::SUCCESS;
    }
    let Some(run) = runs.first() else {
        println!("Rien à annuler : la corbeille est vide.");
        return ExitCode::SUCCESS;
    };
    println!(
        "{} : {} du {}",
        if dry {
            "Simulation de l'annulation"
        } else {
            "Annulation"
        },
        run.script,
        when(run.ts)
    );
    let mut audit = default_path().map(|p| Audit::new(p, "vxs undo"));
    let cwd = std::env::current_dir().unwrap_or_default();
    let id = match (&mut audit, dry) {
        (Some(a), false) => match a.start("undo", &[run.dir.display().to_string()], &cwd) {
            Ok(id) => Some(id),
            Err(e) => return fail(e.message),
        },
        _ => None,
    };
    let r = vxs::trash::undo(run, dry);
    if let (Some(a), Some(id)) = (&audit, id) {
        let _ = a.end(&id, r.as_ref().map(|_| ()));
    }
    match r {
        Ok(rep) => {
            for l in &rep.done {
                println!("  ✓ {l}");
            }
            for l in &rep.skipped {
                println!("  ✗ {l}");
            }
            if rep.skipped.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => fail(e.message),
    }
}

fn cmd_check(args: &[String]) -> ExitCode {
    let json = args.first().is_some_and(|a| a == "--json");
    let args = if json { &args[1..] } else { args };
    if args.is_empty() || (json && args.len() != 1) {
        return fail("usage : vxs check script.vxs…   ou   vxs check --json script.vxs");
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let home = vxs::platform::home_dir();
    let mut errors = false;
    for f in args {
        let src = match std::fs::read_to_string(f) {
            Ok(s) => s,
            Err(e) => return fail(format!("impossible de lire {f} : {e}")),
        };
        let base = Path::new(f)
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .map_or(cwd.clone(), |d| cwd.join(d));
        let report = vxs::check::check_in(&src, &cwd, &home, &default_resolver, &base);
        errors |= report.has_errors();
        if json {
            println!("{}", report.to_json(&src));
        } else {
            println!("{}", report.render(&src, f));
        }
    }
    if errors {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn cmd_trust(args: &[String], add: bool) -> ExitCode {
    let [f] = args else {
        return fail(if add {
            "usage : vxs trust script.vxs"
        } else {
            "usage : vxs untrust script.vxs"
        });
    };
    let mut store = match Store::open_default() {
        Ok(s) => s,
        Err(e) => return fail(e),
    };
    if !add {
        return match store.untrust(Path::new(f)) {
            Ok(true) => {
                println!("{f} n'est plus validé");
                ExitCode::SUCCESS
            }
            Ok(false) => fail(format!("{f} n'était pas validé")),
            Err(e) => fail(e),
        };
    }
    let src = match std::fs::read_to_string(f) {
        Ok(s) => s,
        Err(e) => return fail(format!("impossible de lire {f} : {e}")),
    };
    let (needs, _) = vxs::permissions::extract_needs(&src);
    match store.trust(Path::new(f)) {
        Ok(hash) => {
            println!("{f} validé (sha256 {})", &hash[..16]);
            match needs {
                Some((n, _)) => println!("permissions accordées : {n}"),
                None => println!("pas de bloc needs : ce script a tous les droits"),
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

fn cmd_trusted() -> ExitCode {
    match Store::open_default() {
        Ok(st) => {
            let list = st.list();
            if list.is_empty() {
                println!("aucun script validé");
            }
            for (path, hash) in list {
                println!("{}  {path}", &hash[..16.min(hash.len())]);
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

struct VxsHelper {
    functions: Vec<String>,
    vars: Vec<String>,
    /// Champs des variables (`$var.` + Tab) et dossier courant (en-têtes CSV).
    var_fields: std::collections::HashMap<String, Vec<String>>,
    cwd: PathBuf,
}

/// Options connues d'une commande intégrée, tirées de son aide.
fn option_candidates(command: &str, prefix: &str) -> Vec<String> {
    let Some((_, usage, _, _)) = vxs::help::COMMANDS.iter().find(|(n, ..)| *n == command) else {
        return vec![];
    };
    let mut out: Vec<String> = usage
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .filter(|w| w.starts_with("--") && w.len() > 2 && w.starts_with(prefix))
        .map(|w| w.to_string())
        .collect();
    out.sort();
    out.dedup();
    out
}

fn pairs(c: Vec<String>) -> Vec<Pair> {
    c.into_iter()
        .map(|s| Pair {
            display: s.clone(),
            replacement: s,
        })
        .collect()
}

/// Commandes connues : builtins, fonctions, programmes du PATH.
fn command_candidates(prefix: &str, functions: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vxs::builtins::all_names()
        .map(|s| s.to_string())
        .chain(functions.iter().cloned())
        .collect();
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            if let Ok(rd) = std::fs::read_dir(dir) {
                out.extend(
                    rd.flatten()
                        .map(|e| vxs::platform::command_name(&e.file_name().to_string_lossy())),
                );
            }
        }
    }
    out.retain(|c| c.starts_with(prefix));
    out.sort();
    out.dedup();
    out
}

impl Completer for VxsHelper {
    type Candidate = Pair;
    fn complete(
        &self,
        line: &str,
        pos: usize,
        ctx: &rustyline::Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Pair>)> {
        let before = &line[..pos];
        let start = before
            .rfind(|c: char| c.is_whitespace() || "|;{(".contains(c))
            .map_or(0, |i| i + 1);
        let word = &before[start..];
        // `.champ` ou `$var.champ` : champs connus de la valeur en cours
        if let Some((at, c)) = vxs::complete::complete_field(before, &self.var_fields, &self.cwd) {
            if !c.is_empty() {
                return Ok((at, pairs(c)));
            }
        }
        let prev = before[..start].trim_end();
        let command_pos = prev.is_empty()
            || prev.ends_with(['|', ';', '{', '('])
            || prev.ends_with(" =")
            || prev.ends_with("->");
        if let Some(name) = word.strip_prefix('$') {
            let c = self
                .vars
                .iter()
                .filter(|v| v.starts_with(name))
                .map(|v| format!("${v}"))
                .collect();
            return Ok((start, pairs(c)));
        }
        if word.starts_with("--") {
            // la commande du segment en cours : premier mot après le dernier séparateur
            let seg_start = before[..start]
                .rfind("->")
                .map(|i| i + 2)
                .max(before[..start].rfind(['|', ';', '{', '(']).map(|i| i + 1))
                .unwrap_or(0);
            let cmd = before[seg_start..start]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_start_matches(['^', '!']);
            let c = option_candidates(cmd, word);
            if !c.is_empty() {
                return Ok((start, pairs(c)));
            }
        }
        if command_pos && !word.contains('/') && !word.starts_with(['~', '.', '$', '"']) {
            let c = command_candidates(word, &self.functions);
            return Ok((
                start,
                c.into_iter()
                    .map(|s| Pair {
                        display: s.clone(),
                        replacement: s,
                    })
                    .collect(),
            ));
        }
        let _ = ctx;
        Ok((start, file_candidates(word, &self.cwd)))
    }
}

/// Chemins qui complètent `word`, cherchés depuis le dossier courant de VXS
/// (celui de `cd`, pas celui du lancement). Un nom avec des espaces est mis
/// entre guillemets, la seule forme que VXS accepte.
fn file_candidates(word: &str, cwd: &std::path::Path) -> Vec<Pair> {
    let quoted = word.starts_with('"');
    let w = word.trim_matches('"');
    let (dir_part, prefix) = match w.rfind(['/', std::path::MAIN_SEPARATOR]) {
        Some(i) => (&w[..=i], &w[i + 1..]),
        None => ("", w),
    };
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let dir = if dir_part.is_empty() {
        cwd.to_path_buf()
    } else {
        vxs::permissions::expand(dir_part, cwd, &home)
    };
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<Pair> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with(prefix) || (name.starts_with('.') && !prefix.starts_with('.')) {
                return None;
            }
            let is_dir = e.path().is_dir();
            let path = format!("{dir_part}{name}{}", if is_dir { "/" } else { "" });
            let replacement = if quoted || path.contains([' ', '\'', '"', '$', '#']) {
                format!("\"{}\"", path.trim_start_matches('"'))
            } else {
                path
            };
            Some(Pair {
                display: format!("{name}{}", if is_dir { "/" } else { "" }),
                replacement,
            })
        })
        .collect();
    out.sort_by(|a, b| a.display.cmp(&b.display));
    out
}
impl Hinter for VxsHelper {
    type Hint = String;
}
impl Highlighter for VxsHelper {
    fn highlight<'l>(&self, line: &'l str, _pos: usize) -> Cow<'l, str> {
        let known = Known {
            vars: Some(&self.vars),
            functions: &self.functions,
        };
        Cow::Owned(highlight_with(line, &default_resolver, &known))
    }
    fn highlight_char(&self, _line: &str, _pos: usize, _forced: bool) -> bool {
        true
    }
}
impl Validator for VxsHelper {
    fn validate(&self, ctx: &mut ValidationContext) -> rustyline::Result<ValidationResult> {
        Ok(if is_incomplete(ctx.input()) {
            ValidationResult::Incomplete
        } else {
            ValidationResult::Valid(None)
        })
    }
}
impl Helper for VxsHelper {}

fn history_path() -> Option<PathBuf> {
    let dir = vxs::platform::state_dir()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("history"))
}

fn prompt(it: &mut Interpreter) -> String {
    if let Some(r) = it.call_function("prompt", vec![]) {
        match r {
            Ok(v) => return v.to_string(),
            Err(e) => eprintln!("vxs : prompt() : {e}"),
        }
    }
    vxs::prompt::info(it).render(vxs::prompt::color_enabled())
}

fn repl(mut it: Interpreter, no_config: bool) -> ExitCode {
    let mut rl: Editor<VxsHelper, DefaultHistory> = match Editor::new() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("vxs : terminal indisponible : {e}");
            return ExitCode::FAILURE;
        }
    };
    rl.set_helper(Some(VxsHelper {
        vars: Vec::new(),
        functions: vec![],
        var_fields: Default::default(),
        cwd: it.cwd.clone(),
    }));
    // grands tableaux : vue navigable (VXS_PAGER=0 pour la désactiver)
    it.pager = true;
    // Ctrl-Z, jobs, fg, bg (Unix ; VXS_JOBS=0 pour désactiver)
    if std::env::var("VXS_JOBS").as_deref() != Ok("0") {
        vxs::jobs::enable();
    }
    let structured = vxs::history::path();
    let hist = history_path();
    if let Some(h) = &hist {
        let _ = rl.load_history(h);
    }
    // configuration du système (/etc/vxs/config.vxs), puis celle de l'utilisateur
    let system = cfg!(unix).then(|| PathBuf::from("/etc/vxs/config.vxs"));
    let user = vxs::platform::config_dir().map(|d| d.join("config.vxs"));
    let configs = if no_config {
        vec![]
    } else {
        vec![system, user]
    };
    for cfg in configs.into_iter().flatten() {
        if let Ok(src) = std::fs::read_to_string(&cfg) {
            if let Err(e) = it.run_source(&src, Mode::Interactive) {
                eprintln!("{}", e.render(&src, &cfg.display().to_string()));
                // la session s'ouvre quand même : on n'est jamais bloqué dehors
                let what = if e.kind == ErrorKind::Syntax {
                    "est ignoré"
                } else {
                    "est ignoré à partir de cette erreur"
                };
                eprintln!(
                    "vxs : {} {what} ; `vxs --no-config` démarre sans configuration",
                    cfg.display()
                );
            }
        }
    }
    if let Some(h) = rl.helper_mut() {
        h.functions = it.function_names();
        h.vars = it.var_names();
        h.var_fields = it.var_fields();
        h.cwd = it.cwd.clone();
    }
    println!(
        "VXS {} — `help` pour l'aide, `exit` ou Ctrl-D pour quitter.",
        env!("CARGO_PKG_VERSION")
    );
    loop {
        it.jobs.reap();
        match rl.readline(&prompt(&mut it)) {
            Ok(line) => {
                if line.trim().is_empty() {
                    continue;
                }
                let _ = rl.add_history_entry(line.as_str());
                if line.trim() == "exit" {
                    if it.jobs.may_exit() {
                        break;
                    }
                    continue;
                }
                vxs::interpreter::INTERRUPTED.store(false, std::sync::atomic::Ordering::SeqCst);
                let started = std::time::Instant::now();
                let started_at = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0.0, |d| d.as_secs_f64());
                let dir = it.cwd.clone();
                let r = it.run_source(&line, Mode::Interactive);
                it.last_duration_ms = started.elapsed().as_millis() as i64;
                // chaque ligne du REPL est une exécution distincte pour `vxs undo`
                if let Some(t) = &it.trash {
                    t.lock().unwrap_or_else(|e| e.into_inner()).end_run();
                }
                it.last_status = match &r {
                    Ok(()) => 0,
                    Err(e) if e.kind == ErrorKind::Interrupted => 130,
                    Err(e) => match e.kind {
                        ErrorKind::Exit(c) => c as i64,
                        _ => e.program_exit().and_then(|p| p.1).map_or(1, i64::from),
                    },
                };
                if let Some(f) = &structured {
                    vxs::history::record(
                        f,
                        line.trim(),
                        &dir,
                        started_at,
                        it.last_duration_ms,
                        it.last_status,
                    );
                }
                match r {
                    Err(e) if matches!(e.kind, ErrorKind::Exit(_)) => {
                        if it.jobs.may_exit() {
                            break;
                        }
                    }
                    Err(e) if e.kind == ErrorKind::Interrupted => eprintln!("^C interrompu"),
                    // un programme qui finit en échec a déjà dit pourquoi :
                    // une ligne discrète suffit (le script, lui, s'arrête net)
                    Err(e) if e.program_exit().is_some() => {
                        let (name, code) = e.program_exit().expect("programme");
                        let code = code.map_or("signal".to_string(), |c| c.to_string());
                        eprintln!("\x1b[2m↳ {name} : code {code}\x1b[0m");
                    }
                    Err(e) => eprintln!("{}", e.render(&line, "<repl>")),
                    Ok(()) => {}
                }
                if let Some(h) = rl.helper_mut() {
                    h.functions = it.function_names();
                    h.vars = it.var_names();
                    h.var_fields = it.var_fields();
                    h.cwd = it.cwd.clone();
                }
            }
            Err(rustyline::error::ReadlineError::Interrupted) => continue,
            Err(rustyline::error::ReadlineError::Eof) => {
                if it.jobs.may_exit() {
                    break;
                }
            }
            Err(e) => {
                eprintln!("vxs : {e}");
                break;
            }
        }
    }
    if let Some(h) = &hist {
        let _ = rl.save_history(h);
    }
    ExitCode::SUCCESS
}

/// Commande sh reçue par ssh (git, scp, rsync…) : confiée à `/bin/sh`,
/// et inscrite au journal d'audit.
fn relay_to_sh(code: &str) -> ExitCode {
    let r = audited("sh", &[code.to_string()], || {
        std::process::Command::new("/bin/sh")
            .args(["-c", code])
            .status()
            .map_err(|e| vxs::error::VxsError::new(ErrorKind::Command, format!("/bin/sh : {e}")))
    });
    match r {
        Ok(st) => ExitCode::from(st.code().unwrap_or(1).clamp(0, 255) as u8),
        Err(e) => fail(e),
    }
}

/// `vxs chsh [--dry-run] [--yes]` : fait de VXS le shell par défaut, après
/// avoir vérifié qu'il démarre bien en shell de connexion.
fn cmd_chsh(args: &[String]) -> ExitCode {
    let dry = args.iter().any(|a| a == "--dry-run");
    let yes = args.iter().any(|a| a == "--yes" || a == "-y");
    if let Some(a) = args
        .iter()
        .find(|a| !matches!(a.as_str(), "--dry-run" | "--yes" | "-y"))
    {
        return fail(format!(
            "chsh : option inconnue {a} (usage : vxs chsh [--dry-run] [--yes])"
        ));
    }
    if cfg!(windows) {
        return fail("chsh : Windows n'a pas de shell de connexion à changer ; lancez `vxs` depuis Windows Terminal (voir INSTALL_WINDOWS.md)");
    }
    let exe = match std::env::current_exe().and_then(|p| p.canonicalize()) {
        Ok(p) => p,
        Err(e) => return fail(format!("chsh : emplacement de vxs introuvable : {e}")),
    };
    let exe_s = exe.display().to_string();
    let old = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
    if old == exe_s {
        println!("VXS est déjà votre shell par défaut ({exe_s}).");
        return ExitCode::SUCCESS;
    }
    // 1. essai : VXS démarre-t-il en shell de connexion ?
    print!("1. essai d'une session de connexion… ");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let test = std::process::Command::new(&exe)
        .args(["-l", "-c", "print \"vxs-ok\""])
        .stdin(std::process::Stdio::null())
        .output();
    match test {
        Ok(o) if String::from_utf8_lossy(&o.stdout).trim() == "vxs-ok" => println!("réussi"),
        Ok(o) => {
            println!("échec");
            eprint!("{}", String::from_utf8_lossy(&o.stderr));
            return fail("chsh : rien n'a été changé");
        }
        Err(e) => {
            return fail(format!(
                "chsh : essai impossible : {e} ; rien n'a été changé"
            ))
        }
    }
    let listed = std::fs::read_to_string("/etc/shells")
        .map(|t| t.lines().any(|l| l.trim() == exe_s))
        .unwrap_or(false);
    println!(
        "2. /etc/shells : {}",
        if listed {
            "VXS y figure déjà"
        } else {
            "VXS sera ajouté (sudo, mot de passe demandé)"
        }
    );
    println!("3. chsh -s {exe_s} (mot de passe demandé)");
    println!("   pour revenir en arrière : chsh -s {old}");
    if dry {
        println!("(--dry-run : rien n'a été changé)");
        return ExitCode::SUCCESS;
    }
    if !yes {
        print!("Faire de VXS votre shell par défaut ? [o/N] ");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        let mut answer = String::new();
        let _ = std::io::stdin().read_line(&mut answer);
        if !matches!(answer.trim(), "o" | "O" | "oui" | "y" | "yes") {
            println!("Rien n'a été changé.");
            return ExitCode::SUCCESS;
        }
    }
    let run = |action: &str, prog: &str, argv: &[&str]| {
        let owned: Vec<String> = std::iter::once(prog.to_string())
            .chain(argv.iter().map(|a| a.to_string()))
            .collect();
        audited(action, &owned, || {
            let st = std::process::Command::new(prog)
                .args(argv)
                .status()
                .map_err(|e| {
                    vxs::error::VxsError::new(ErrorKind::Command, format!("{prog} : {e}"))
                })?;
            if st.success() {
                Ok(())
            } else {
                Err(vxs::error::VxsError::new(
                    ErrorKind::Command,
                    format!("`{prog}` a échoué"),
                ))
            }
        })
    };
    if !listed {
        if let Err(e) = run(
            "chsh",
            "sudo",
            &[
                "sh",
                "-c",
                "printf '%s\\n' \"$1\" >> /etc/shells",
                "sh",
                &exe_s,
            ],
        ) {
            return fail(e);
        }
    }
    if let Err(e) = run("chsh", "chsh", &["-s", &exe_s]) {
        return fail(e);
    }
    println!("VXS sera votre shell à la prochaine connexion. Pour revenir : chsh -s {old}");
    ExitCode::SUCCESS
}
