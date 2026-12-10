//! Point d'entrée : `vxs` (REPL), `vxs script.vxs`, `vxs -c "code"`.

use rustyline::completion::{Completer, FilenameCompleter, Pair};
use rustyline::highlight::Highlighter;
use rustyline::hint::Hinter;
use rustyline::history::DefaultHistory;
use rustyline::validate::{ValidationContext, ValidationResult, Validator};
use rustyline::{Editor, Helper};
use std::borrow::Cow;
use std::path::PathBuf;
use std::process::ExitCode;
use vxs::highlight::{default_resolver, highlight, is_incomplete};
use vxs::permissions::Policy;
use vxs::audit::{default_path, Audit};
use vxs::{ErrorKind, Interpreter, Mode, Value};

const USAGE: &str = "\
VXS (VinX Shell) — shell sécurisé à valeurs typées

usage :
  vxs                       lance le REPL
  vxs [options] script.vxs [args…]
  vxs [options] -c \"code\"

options :
  --dry-run   affiche les actions qui modifient le système sans les faire
  -h, --help  affiche cette aide
  -V, --version

journal d'audit : $VXS_AUDIT_LOG, sinon ~/.local/state/vxs/audit.log";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut dry_run = false;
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
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("vxs {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "-c" => match args.next() {
                Some(c) => code = Some(c),
                None => {
                    eprintln!("vxs : -c attend du code");
                    return ExitCode::from(2);
                }
            },
            _ if a.starts_with('-') && a.len() > 1 => {
                eprintln!("vxs : option inconnue {a}\n\n{USAGE}");
                return ExitCode::from(2);
            }
            _ => file = Some(a),
        }
    }

    let mut it = Interpreter::new(Policy::unrestricted());
    it.dry_run = dry_run;
    it.set_var("args", Value::List(rest.into_iter().map(Value::String).collect()));
    let script_name = file.clone().unwrap_or_else(|| if code.is_some() { "<-c>".into() } else { "<repl>".into() });
    match default_path() {
        Some(p) => it.audit = Some(Audit::new(p, script_name)),
        None => {
            eprintln!("vxs : impossible de déterminer l'emplacement du journal d'audit (définissez VXS_AUDIT_LOG)");
            return ExitCode::from(2);
        }
    }

    let (src, name, mode) = match (code, file) {
        (Some(c), _) => (c, "<-c>".to_string(), Mode::Interactive),
        (None, Some(f)) => match std::fs::read_to_string(&f) {
            Ok(s) => (s, f, Mode::Script),
            Err(e) => {
                eprintln!("vxs : impossible de lire {f} : {e}");
                return ExitCode::from(2);
            }
        },
        (None, None) => return repl(it),
    };
    match it.run_source(&src, mode) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if matches!(e.kind, ErrorKind::Exit(_)) => {
            let ErrorKind::Exit(c) = e.kind else { unreachable!() };
            ExitCode::from(c as u8)
        }
        Err(e) => {
            eprintln!("{}", e.render(&src, &name));
            ExitCode::FAILURE
        }
    }
}

struct VxsHelper {
    files: FilenameCompleter,
    functions: Vec<String>,
}

/// Commandes connues : builtins, fonctions, programmes du PATH.
fn command_candidates(prefix: &str, functions: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vxs::builtins::NAMES.iter().map(|s| s.to_string()).chain(functions.iter().cloned()).collect();
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            if let Ok(rd) = std::fs::read_dir(dir) {
                out.extend(rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()));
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
    fn complete(&self, line: &str, pos: usize, ctx: &rustyline::Context<'_>) -> rustyline::Result<(usize, Vec<Pair>)> {
        let before = &line[..pos];
        let start = before.rfind(|c: char| c.is_whitespace() || "|;{(".contains(c)).map_or(0, |i| i + 1);
        let word = &before[start..];
        let prev = before[..start].trim_end();
        let command_pos = prev.is_empty() || prev.ends_with(['|', ';', '{', '(']) || prev.ends_with(" =");
        if command_pos && !word.contains('/') && !word.starts_with(['~', '.', '$', '"']) {
            let c = command_candidates(word, &self.functions);
            return Ok((start, c.into_iter().map(|s| Pair { display: s.clone(), replacement: s }).collect()));
        }
        self.files.complete(line, pos, ctx)
    }
}
impl Hinter for VxsHelper {
    type Hint = String;
}
impl Highlighter for VxsHelper {
    fn highlight<'l>(&self, line: &'l str, _pos: usize) -> Cow<'l, str> {
        Cow::Owned(highlight(line, &default_resolver))
    }
    fn highlight_char(&self, _line: &str, _pos: usize, _forced: bool) -> bool {
        true
    }
}
impl Validator for VxsHelper {
    fn validate(&self, ctx: &mut ValidationContext) -> rustyline::Result<ValidationResult> {
        Ok(if is_incomplete(ctx.input()) { ValidationResult::Incomplete } else { ValidationResult::Valid(None) })
    }
}
impl Helper for VxsHelper {}

fn history_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    let dir = base.join("vxs");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("history"))
}

fn prompt(it: &Interpreter) -> String {
    let cwd = it.cwd();
    let shown = match cwd.strip_prefix(&it.home) {
        Ok(rel) if rel.as_os_str().is_empty() => "~".to_string(),
        Ok(rel) => format!("~/{}", rel.display()),
        Err(_) => cwd.display().to_string(),
    };
    format!("vxs {shown}> ")
}

fn repl(mut it: Interpreter) -> ExitCode {
    let mut rl: Editor<VxsHelper, DefaultHistory> = match Editor::new() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("vxs : terminal indisponible : {e}");
            return ExitCode::FAILURE;
        }
    };
    rl.set_helper(Some(VxsHelper { files: FilenameCompleter::new(), functions: vec![] }));
    let hist = history_path();
    if let Some(h) = &hist {
        let _ = rl.load_history(h);
    }
    println!("VXS {} — tapez `exit` ou Ctrl-D pour quitter.", env!("CARGO_PKG_VERSION"));
    loop {
        match rl.readline(&prompt(&it)) {
            Ok(line) => {
                if line.trim().is_empty() {
                    continue;
                }
                let _ = rl.add_history_entry(line.as_str());
                if line.trim() == "exit" {
                    break;
                }
                match it.run_source(&line, Mode::Interactive) {
                    Err(e) if matches!(e.kind, ErrorKind::Exit(_)) => break,
                    Err(e) => eprintln!("{}", e.render(&line, "<repl>")),
                    Ok(()) => {}
                }
                if let Some(h) = rl.helper_mut() {
                    h.functions = it.function_names();
                }
            }
            Err(rustyline::error::ReadlineError::Interrupted) => continue,
            Err(rustyline::error::ReadlineError::Eof) => break,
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
