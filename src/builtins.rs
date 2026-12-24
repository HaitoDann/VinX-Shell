//! Commandes intégrées, écrites en Rust. Elles reçoivent et renvoient des
//! valeurs typées. Celles qui touchent au système vérifient la permission
//! correspondante avant d'agir.

use crate::error::{ErrorKind, Result, Span, VxsError};
use crate::interpreter::Interpreter;
use crate::value::Value;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Argument déjà évalué.
#[derive(Debug, Clone)]
pub enum BArg {
    Val(Value, Span),
    Flag(String, Span),
}

/// Arguments positionnels et drapeaux séparés.
type Split = (Vec<(Value, Span)>, Vec<String>);

pub type BuiltinFn = fn(&mut Interpreter, Value, Vec<BArg>) -> Result<Value>;

/// Toutes les commandes intégrées, bibliothèque standard comprise.
pub fn all_names() -> impl Iterator<Item = &'static str> {
    NAMES
        .iter()
        .chain(crate::stdlib::NAMES)
        .chain(crate::extras::NAMES)
        .copied()
}

pub const NAMES: &[&str] = &[
    "print", "ls", "cd", "pwd", "sort", "select", "first", "length", "lines", "trim", "describe",
    "mkdir", "rm", "cp", "mv", "save", "open", "from", "to", "error", "exit", "sandbox", "help",
    "clear", "cls", "now", "sleep", "history", "jobs", "fg", "bg", "call", "wasm", "setenv",
    "lock",
];

pub fn lookup(name: &str) -> Option<BuiltinFn> {
    Some(match name {
        "print" => print,
        "ls" => ls,
        "cd" => cd,
        "pwd" => pwd,
        "sort" => sort,
        "select" => select,
        "first" => first,
        "length" => length,
        "call" => call,
        "setenv" => setenv,
        "lock" => lock,
        "wasm" => crate::wasm::wasm,
        "lines" => lines,
        "trim" => trim,
        "describe" => describe,
        "mkdir" => crate::fsops::mkdir,
        "rm" => crate::fsops::rm,
        "cp" => crate::fsops::cp,
        "mv" => crate::fsops::mv,
        "save" => crate::fsops::save,
        "open" => crate::fsops::open,
        "from" => from,
        "to" => to,
        "error" => error,
        "exit" => exit,
        "sandbox" => sandbox,
        "help" => help,
        "clear" | "cls" => clear,
        "now" => now,
        "sleep" => sleep,
        "history" => crate::history::history,
        "jobs" => crate::jobs::jobs,
        "fg" => crate::jobs::fg,
        "bg" => crate::jobs::bg,
        _ => return crate::stdlib::lookup(name).or_else(|| crate::extras::lookup(name)),
    })
}

fn err(msg: impl Into<String>) -> VxsError {
    VxsError::new(ErrorKind::Type, msg)
}

/// Sépare valeurs positionnelles et drapeaux, et refuse les drapeaux inconnus.
pub(crate) fn split(cmd: &str, args: Vec<BArg>, allowed: &[&str]) -> Result<Split> {
    let (mut vals, mut flags) = (Vec::new(), Vec::new());
    for a in args {
        match a {
            BArg::Val(v, s) => vals.push((v, s)),
            BArg::Flag(f, _) if allowed.contains(&f.as_str()) => flags.push(f),
            BArg::Flag(f, s) => {
                return Err(VxsError::at(
                    ErrorKind::Syntax,
                    format!("`{cmd}` ne connaît pas l'option --{f}"),
                    s,
                ))
            }
        }
    }
    Ok((vals, flags))
}

pub(crate) fn max_args(cmd: &str, vals: &[(Value, Span)], n: usize) -> Result<()> {
    if vals.len() > n {
        return Err(VxsError::at(
            ErrorKind::Syntax,
            format!("`{cmd}` accepte au plus {n} argument(s)"),
            vals[n].1,
        ));
    }
    Ok(())
}

pub(crate) fn to_path(it: &Interpreter, v: &Value, span: Span) -> Result<PathBuf> {
    match v {
        Value::Path(p) => Ok(p.clone()),
        Value::String(s) => Ok(it.path_from(s)),
        other => Err(VxsError::at(
            ErrorKind::Type,
            format!("chemin attendu, reçu {}", other.type_name()),
            span,
        )),
    }
}

/// `print a b …` : affiche ses arguments ; sans argument, affiche l'entrée.
fn print(it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("print", args, &["err"])?;
    let text = if vals.is_empty() {
        input.render()
    } else {
        vals.iter()
            .map(|(v, _)| v.render())
            .collect::<Vec<_>>()
            .join(" ")
    };
    // `print --err` : sur la sortie d'erreur (comme `echo … >&2`)
    if flags.iter().any(|f| f == "err") {
        eprintln!("{}", crate::value::mask(&text));
        return Ok(Value::Nothing);
    }
    it.emit(&text)?;
    Ok(Value::Nothing)
}

/// `now` : la date et l'heure actuelles.
fn now(_it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("now", args, &[])?;
    max_args("now", &vals, 0)?;
    let secs = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    Ok(Value::Date(secs))
}

/// `sleep durée` : attend (Ctrl-C et `time` restent actifs).
fn sleep(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("sleep", args, &[])?;
    max_args("sleep", &vals, 1)?;
    let ms = match vals.first() {
        Some((Value::Duration(ms), _)) if *ms >= 0 => *ms as u64,
        Some((v, s)) => {
            return Err(VxsError::at(
                ErrorKind::Type,
                format!(
                    "`sleep` attend une durée (ex. 2s, 5min), reçu {}",
                    v.type_name()
                ),
                *s,
            ))
        }
        None => return Err(err("`sleep` attend une durée, ex. sleep 2s")),
    };
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        it.check_interrupt()?;
        std::thread::sleep(
            (end - std::time::Instant::now()).min(std::time::Duration::from_millis(20)),
        );
    }
    Ok(Value::Nothing)
}

/// `clear` : efface l'écran.
fn clear(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    use std::io::Write;
    let (vals, _) = split("clear", args, &[])?;
    max_args("clear", &vals, 0)?;
    let _ = it.out.write_all(b"\x1b[2J\x1b[3J\x1b[H");
    let _ = it.out.flush();
    Ok(Value::Nothing)
}

/// `ls [chemin] [--all]` : liste de records {name, type, size, modified, path}.
fn ls(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("ls", args, &["all", "recursive"])?;
    max_args("ls", &vals, 1)?;
    let mut dir = match vals.first() {
        Some((v, s)) => to_path(it, v, *s)?,
        None => it.cwd.clone(),
    };
    // `ls *.jpg`, `ls ~/logs/app-?.log` : motif sur le dernier élément
    let pattern = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| n.contains(['*', '?']));
    if pattern.is_some() {
        dir.pop();
    }
    it.check_read(&dir)?;
    let all = flags.iter().any(|f| f == "all");
    let recursive = flags.iter().any(|f| f == "recursive");
    let mut rows = Vec::new();
    // `ls fichier` : la ligne de ce fichier
    if pattern.is_none() && dir.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
        let meta = dir
            .symlink_metadata()
            .map_err(|e| crate::error::io_error(&dir, &e))?;
        let name = dir
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        return Ok(Value::List(vec![ls_row(name, &meta, dir)]));
    }
    list_dir(it, &dir, "", all, recursive, &mut rows)?;
    if let Some(pat) = &pattern {
        rows.retain(|r| {
            let name = match r.get("name") {
                Ok(Value::String(n)) => n,
                _ => return false,
            };
            let base = name.rsplit('/').next().unwrap_or(&name);
            wildcard(pat, base)
        });
    }
    rows.sort_by(|a, b| {
        a.get("name")
            .unwrap()
            .compare(&b.get("name").unwrap())
            .unwrap()
    });
    Ok(Value::List(rows))
}

/// Motif de fichiers : `*` (n'importe quelle suite), `?` (un caractère).
pub(crate) fn wildcard(pat: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pat.chars().collect(), name.chars().collect());
    let (mut i, mut j, mut star, mut mark) = (0, 0, None, 0);
    while j < n.len() {
        if i < p.len() && (p[i] == '?' || p[i] == n[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(s) = star {
            i = s + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// Une ligne de `ls` : {name, type, size, modified, path}.
pub(crate) fn ls_row(shown: String, meta: &std::fs::Metadata, path: PathBuf) -> Value {
    let kind = if meta.is_dir() {
        "dir"
    } else if meta.file_type().is_symlink() {
        "symlink"
    } else {
        "file"
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64);
    Value::Record(vec![
        ("name".into(), Value::String(shown)),
        ("type".into(), Value::String(kind.into())),
        ("size".into(), Value::Size(meta.len())),
        ("modified".into(), Value::Date(modified)),
        ("path".into(), Value::Path(path)),
    ])
}

/// Contenu d'un dossier. Avec `recursive`, les sous-dossiers sont parcourus
/// (sans suivre les liens) et `name` est le chemin relatif (`a/b.txt`) ;
/// un sous-dossier illisible est ignoré.
fn list_dir(
    it: &Interpreter,
    dir: &Path,
    prefix: &str,
    all: bool,
    recursive: bool,
    rows: &mut Vec<Value>,
) -> Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) if !prefix.is_empty() => return Ok(()),
        Err(e) => return Err(crate::error::io_error(dir, &e)),
    };
    for entry in entries {
        it.check_interrupt()?;
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if !all && name.starts_with('.') {
            continue;
        }
        // `DirEntry::metadata` ne suit pas les liens et part du dossier déjà
        // ouvert (fstatat) : plus rapide que de résoudre tout le chemin
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let path = entry.path();
        let shown = format!("{prefix}{name}");
        let is_dir = meta.is_dir();
        rows.push(ls_row(shown.clone(), &meta, path.clone()));
        if recursive && is_dir {
            list_dir(it, &path, &format!("{shown}/"), all, true, rows)?;
        }
    }
    Ok(())
}

fn cd(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("cd", args, &[])?;
    max_args("cd", &vals, 1)?;
    let target = match vals.first() {
        Some((v, s)) => to_path(it, v, *s)?,
        None => it.home.clone(),
    };
    it.check_read(&target)?;
    if !target.is_dir() {
        return Err(VxsError::new(
            ErrorKind::Io,
            format!("{} n'est pas un dossier", target.display()),
        ));
    }
    it.cwd = target;
    Ok(Value::Nothing)
}

fn pwd(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("pwd", args, &[])?;
    max_args("pwd", &vals, 0)?;
    Ok(Value::Path(it.cwd.clone()))
}

fn expect_list(cmd: &str, v: Value) -> Result<Vec<Value>> {
    match v {
        Value::List(l) => Ok(l),
        other => Err(err(format!(
            "`{cmd}` attend une liste en entrée, reçu {}",
            other.type_name()
        ))),
    }
}

fn field_name(cmd: &str, v: &Value, s: Span) -> Result<String> {
    match v {
        // `.champ` ou `champ`
        Value::String(f) => Ok(f.strip_prefix('.').unwrap_or(f).to_string()),
        other => Err(VxsError::at(
            ErrorKind::Type,
            format!("`{cmd}` attend un nom de champ, reçu {}", other.type_name()),
            s,
        )),
    }
}

/// `sort [champ] [--desc]`
fn sort(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("sort", args, &["desc"])?;
    max_args("sort", &vals, 1)?;
    let mut items = expect_list("sort", input)?;
    let field = vals
        .first()
        .map(|(v, s)| field_name("sort", v, *s))
        .transpose()?;
    let key = |v: &Value| -> Result<Value> {
        match &field {
            Some(f) => v.get(f),
            None => Ok(v.clone()),
        }
    };
    let mut keyed = items
        .drain(..)
        .map(|v| Ok((key(&v)?, v)))
        .collect::<Result<Vec<_>>>()?;
    // vérifie que tout est comparable avant de trier
    for w in keyed.windows(2) {
        w[0].0.compare(&w[1].0)?;
    }
    keyed.sort_by(|a, b| a.0.compare(&b.0).unwrap());
    if flags.iter().any(|f| f == "desc") {
        keyed.reverse();
    }
    Ok(Value::List(keyed.into_iter().map(|(_, v)| v).collect()))
}

/// `select champ…` : garde seulement certains champs.
fn select(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("select", args, &[])?;
    let fields = vals
        .iter()
        .map(|(v, s)| field_name("select", v, *s))
        .collect::<Result<Vec<_>>>()?;
    let pick = |v: &Value| -> Result<Value> {
        Ok(Value::Record(
            fields
                .iter()
                .map(|f| Ok((f.clone(), v.get(f)?)))
                .collect::<Result<_>>()?,
        ))
    };
    match input {
        Value::List(items) => Ok(Value::List(items.iter().map(pick).collect::<Result<_>>()?)),
        r @ Value::Record(_) => pick(&r),
        other => Err(err(format!(
            "`select` attend une liste ou un record, reçu {}",
            other.type_name()
        ))),
    }
}

/// `first [n]` : sans n, renvoie le premier élément ; avec n, une liste.
fn first(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("first", args, &[])?;
    max_args("first", &vals, 1)?;
    let items = expect_list("first", input)?;
    match vals.first() {
        None => Ok(items.into_iter().next().unwrap_or(Value::Nothing)),
        Some((Value::Int(n), _)) if *n >= 0 => {
            Ok(Value::List(items.into_iter().take(*n as usize).collect()))
        }
        Some((v, s)) => Err(VxsError::at(
            ErrorKind::Type,
            format!("`first` attend un entier positif, reçu {}", v.type_name()),
            *s,
        )),
    }
}

fn length(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    split("length", args, &[])?;
    match input {
        Value::List(l) => Ok(Value::Int(l.len() as i64)),
        Value::String(s) => Ok(Value::Int(s.chars().count() as i64)),
        Value::Record(r) => Ok(Value::Int(r.len() as i64)),
        other => Err(err(format!(
            "`length` impossible sur {}",
            other.type_name()
        ))),
    }
}

/// `lines` : texte → liste de lignes (passage explicite texte → structuré).
fn lines(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    split("lines", args, &[])?;
    match input {
        Value::String(s) => Ok(Value::List(
            s.lines().map(|l| Value::String(l.to_string())).collect(),
        )),
        other => Err(err(format!(
            "`lines` attend du texte, reçu {}",
            other.type_name()
        ))),
    }
}

fn trim(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("trim", args, &[])?;
    max_args("trim", &vals, 1)?;
    // `trim ":"` : retire ces caractères-là au lieu des espaces
    let chars: Option<Vec<char>> = match vals.first() {
        None => None,
        Some((Value::String(c), _)) => Some(c.chars().collect()),
        Some((v, s)) => {
            return Err(VxsError::at(
                ErrorKind::Type,
                format!(
                    "`trim` attend les caractères à retirer (texte), reçu {}",
                    v.type_name()
                ),
                *s,
            ))
        }
    };
    let one = |s: &str| match &chars {
        None => s.trim().to_string(),
        Some(c) => s.trim_matches(|x| c.contains(&x)).to_string(),
    };
    match input {
        Value::String(s) => Ok(Value::String(one(&s))),
        Value::List(l) => Ok(Value::List(
            l.into_iter()
                .map(|v| match v {
                    Value::String(s) => Ok(Value::String(one(&s))),
                    o => Err(err(format!(
                        "`trim` attend du texte, reçu {}",
                        o.type_name()
                    ))),
                })
                .collect::<Result<_>>()?,
        )),
        other => Err(err(format!(
            "`trim` attend du texte, reçu {}",
            other.type_name()
        ))),
    }
}

/// `describe` : nom du type de l'entrée ou de l'argument.
fn describe(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("describe", args, &[])?;
    let v = vals.into_iter().next().map_or(input, |(v, _)| v);
    Ok(Value::String(v.type_name().into()))
}

/// `from json` : texte → valeur.
fn from(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("from", args, &[])?;
    match vals.as_slice() {
        [(Value::String(f), _)] => match input {
            Value::String(s) => crate::formats::decode(f, &s),
            other => Err(err(format!(
                "`from {f}` attend du texte, reçu {}",
                other.type_name()
            ))),
        },
        _ => Err(VxsError::new(
            ErrorKind::Syntax,
            "usage : from json|csv|tsv|toml|yaml",
        )),
    }
}

/// `to json|csv|tsv|toml|yaml` : valeur → texte.
fn to(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("to", args, &["compact"])?;
    match vals.as_slice() {
        // `to json --compact` : sur une seule ligne (JSON Lines, journaux)
        [(Value::String(f), _)] if f == "json" && flags.iter().any(|x| x == "compact") => Ok(
            Value::String(serde_json::to_string(&input.to_json()).unwrap_or_default()),
        ),
        [(Value::String(f), _)] => crate::formats::encode(f, &input).map(Value::String),
        _ => Err(VxsError::new(
            ErrorKind::Syntax,
            "usage : to json|csv|tsv|toml|yaml",
        )),
    }
}

/// `error "message"` : lève une erreur (attrapable par try).
fn error(_it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("error", args, &[])?;
    let msg = vals
        .iter()
        .map(|(v, _)| v.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    Err(VxsError::new(
        ErrorKind::User,
        if msg.is_empty() {
            "erreur".to_string()
        } else {
            msg
        },
    ))
}

/// `exit [code]` : termine le script (ou le REPL).
fn exit(_it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("exit", args, &[])?;
    max_args("exit", &vals, 1)?;
    let code = match vals.first() {
        None => 0,
        Some((Value::Int(c), _)) if (0..=255).contains(c) => *c as i32,
        Some((v, s)) => {
            return Err(VxsError::at(
                ErrorKind::Type,
                format!("`exit` attend un entier entre 0 et 255, reçu {v}"),
                *s,
            ))
        }
    };
    Err(VxsError::new(ErrorKind::Exit(code), format!("exit {code}")))
}

/// `help [sujet]` : aide en français.
fn help(_it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("help", args, &[])?;
    max_args("help", &vals, 1)?;
    let topic = vals.first().map(|(v, _)| v.to_string());
    crate::help::help(topic.as_deref())
        .map(Value::String)
        .map_err(|m| VxsError::new(ErrorKind::Name, m))
}

/// `sandbox` : état du confinement des programmes externes.
fn sandbox(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    split("sandbox", args, &[])?;
    let (fs, net, abi) = crate::sandbox::status();
    Ok(Value::Record(vec![
        (
            "enabled".into(),
            Value::Bool(it.sandbox && !it.policy.is_unrestricted()),
        ),
        ("filesystem".into(), Value::Bool(fs)),
        ("network".into(), Value::Bool(net)),
        (
            "landlock_abi".into(),
            abi.map_or(Value::Nothing, |v| Value::Int(v as i64)),
        ),
        (
            "syscalls".into(),
            Value::Bool(crate::sandbox::seccomp_active()),
        ),
        ("job_object".into(), Value::Bool(cfg!(windows))),
    ]))
}

/// `call $f a b` ou `a -> call $f` : appelle une closure `{ |x| … }`.
fn call(it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("call", args, &[])?;
    let mut vals = vals.into_iter();
    let (f, span) = match vals.next() {
        Some((Value::Closure(c), s)) => (c, s),
        Some((v, s)) => {
            return Err(VxsError::at(
                ErrorKind::Type,
                format!(
                    "`call` attend une closure {{ |x| … }}, reçu {}",
                    v.type_name()
                ),
                s,
            ))
        }
        None => {
            return Err(VxsError::new(
                ErrorKind::Syntax,
                "usage : call $closure [arguments…]",
            ))
        }
    };
    let mut list: Vec<Value> = vals.map(|(v, _)| v).collect();
    if !matches!(input, Value::Nothing) {
        list.insert(0, input);
    }
    it.call_closure(&f, list, span)
}

/// `setenv NOM valeur` : comme `export NOM=valeur` en bash, pour les
/// programmes lancés ensuite (et `$env`).
fn setenv(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("setenv", args, &[])?;
    let [(Value::String(name), ns), (v, _)] = vals.as_slice() else {
        return Err(VxsError::new(
            ErrorKind::Syntax,
            "usage : setenv NOM valeur",
        ));
    };
    let ok_name = !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ok_name {
        return Err(VxsError::at(
            ErrorKind::Syntax,
            format!("nom de variable invalide `{name}`"),
            *ns,
        ));
    }
    if !it.policy.env_settable(name) {
        let e = VxsError::at(
            ErrorKind::Permission,
            format!("`setenv {name}` refusé : ajoutez `env {name}` dans needs (PATH, LD_* et DYLD_* ne se changent pas dans un script confiné)"),
            *ns,
        );
        return it.denied(Err(e)).map(|_| Value::Nothing);
    }
    let text = v.expose_text();
    if text.contains('\0') {
        return Err(VxsError::new(
            ErrorKind::Type,
            "une variable d'environnement ne peut pas contenir de caractère nul",
        ));
    }
    // SAFETY (édition 2021) : appelé depuis le fil du script ; les tâches
    // parallèles ne modifient pas l'environnement
    std::env::set_var(name, &text);
    it.refresh_env_pub();
    Ok(Value::Nothing)
}

/// `lock nom` : un seul lancement à la fois (cron, systemd). Le verrou est
/// gardé jusqu'à la fin du script, et relâché par le système même si VXS
/// est tué ; un second lancement s'arrête avec une erreur.
fn lock(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("lock", args, &[])?;
    let [(Value::String(name), ns)] = vals.as_slice() else {
        return Err(VxsError::new(ErrorKind::Syntax, "usage : lock nom"));
    };
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
        || name.starts_with('.')
    {
        return Err(VxsError::at(
            ErrorKind::Syntax,
            format!("nom de verrou invalide `{name}` (lettres, chiffres, - _ .)"),
            *ns,
        ));
    }
    let dir = crate::platform::state_dir()
        .ok_or_else(|| VxsError::new(ErrorKind::Io, "dossier d'état introuvable"))?
        .join("locks");
    std::fs::create_dir_all(&dir).map_err(|e| crate::error::io_error(&dir, &e))?;
    let path = dir.join(format!("{name}.lock"));
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| crate::error::io_error(&path, &e))?;
    match f.try_lock() {
        Ok(()) => {
            it.locks.push(f);
            Ok(Value::Nothing)
        }
        Err(std::fs::TryLockError::WouldBlock) => Err(VxsError::at(
            ErrorKind::Command,
            format!("`{name}` est déjà verrouillé : une autre exécution est en cours"),
            *ns,
        )),
        Err(std::fs::TryLockError::Error(e)) => Err(crate::error::io_error(&path, &e)),
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::permissions::Policy;

    fn it() -> Interpreter {
        let mut i = Interpreter::new(Policy::unrestricted());
        i.out = Box::new(std::io::sink());
        i
    }
    fn v(x: Value) -> BArg {
        BArg::Val(x, Span::default())
    }
    fn s(x: &str) -> Value {
        Value::String(x.into())
    }
    fn rec(n: &str, size: u64) -> Value {
        Value::Record(vec![
            ("name".into(), s(n)),
            ("size".into(), Value::Size(size)),
        ])
    }

    #[test]
    fn every_name_is_registered() {
        for n in all_names() {
            assert!(lookup(n).is_some(), "{n}");
        }
        assert!(lookup("curl").is_none());
    }

    #[test]
    fn sort_by_field_desc() {
        let input = Value::List(vec![rec("a", 2), rec("b", 9), rec("c", 5)]);
        let out = sort(
            &mut it(),
            input,
            vec![v(s("size")), BArg::Flag("desc".into(), Span::default())],
        )
        .unwrap();
        assert_eq!(
            out.get("name").unwrap(),
            Value::List(vec![s("b"), s("c"), s("a")])
        );
    }

    #[test]
    fn sort_rejects_mixed_types_and_unknown_flags() {
        assert!(sort(&mut it(), Value::List(vec![Value::Int(1), s("a")]), vec![]).is_err());
        assert!(sort(
            &mut it(),
            Value::List(vec![]),
            vec![BArg::Flag("x".into(), Span::default())]
        )
        .is_err());
    }

    #[test]
    fn select_first_length() {
        let input = Value::List(vec![rec("a", 1), rec("b", 2)]);
        let sel = select(&mut it(), input.clone(), vec![v(s("name"))]).unwrap();
        assert_eq!(
            sel,
            Value::List(vec![
                Value::Record(vec![("name".into(), s("a"))]),
                Value::Record(vec![("name".into(), s("b"))])
            ])
        );
        assert_eq!(
            first(&mut it(), input.clone(), vec![]).unwrap(),
            rec("a", 1)
        );
        assert_eq!(
            first(&mut it(), input.clone(), vec![v(Value::Int(5))]).unwrap(),
            input
        );
        assert_eq!(length(&mut it(), input, vec![]).unwrap(), Value::Int(2));
    }

    #[test]
    fn lines_and_trim() {
        let l = lines(&mut it(), s(" a \nb"), vec![]).unwrap();
        assert_eq!(
            trim(&mut it(), l, vec![]).unwrap(),
            Value::List(vec![s("a"), s("b")])
        );
        assert!(lines(&mut it(), Value::Int(1), vec![]).is_err());
    }

    #[test]
    fn ls_lists_typed_records() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("b.txt"), "12345").unwrap();
        std::fs::write(d.path().join(".cache"), "").unwrap();
        std::fs::create_dir(d.path().join("a")).unwrap();
        let out = ls(
            &mut it(),
            Value::Nothing,
            vec![v(Value::Path(d.path().into()))],
        )
        .unwrap();
        assert_eq!(
            out.get("name").unwrap(),
            Value::List(vec![s("a"), s("b.txt")])
        );
        assert_eq!(
            out.get("type").unwrap(),
            Value::List(vec![s("dir"), s("file")])
        );
        let Value::List(rows) = &out else { panic!() };
        assert_eq!(rows[1].get("size").unwrap(), Value::Size(5));
        let all = ls(
            &mut it(),
            Value::Nothing,
            vec![
                v(Value::Path(d.path().into())),
                BArg::Flag("all".into(), Span::default()),
            ],
        )
        .unwrap();
        assert_eq!(length(&mut it(), all, vec![]).unwrap(), Value::Int(3));
    }

    #[test]
    fn ls_checks_permission() {
        let mut i = it();
        i.policy = Policy::deny_all();
        let e = ls(&mut i, Value::Nothing, vec![v(Value::Path("/".into()))]).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Permission);
    }

    #[test]
    fn cd_and_pwd() {
        let d = tempfile::tempdir().unwrap();
        let mut i = it();
        cd(
            &mut i,
            Value::Nothing,
            vec![v(Value::Path(d.path().into()))],
        )
        .unwrap();
        assert_eq!(
            pwd(&mut i, Value::Nothing, vec![]).unwrap(),
            Value::Path(d.path().into())
        );
        assert!(cd(
            &mut i,
            Value::Nothing,
            vec![v(Value::Path(d.path().join("nope")))]
        )
        .is_err());
    }

    #[test]
    fn describe_types() {
        assert_eq!(
            describe(&mut it(), Value::Size(1), vec![]).unwrap(),
            s("size")
        );
        assert_eq!(
            describe(&mut it(), Value::Nothing, vec![v(Value::List(vec![]))]).unwrap(),
            s("list")
        );
    }
}
