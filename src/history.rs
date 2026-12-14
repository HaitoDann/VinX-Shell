//! Historique structuré du REPL : chaque commande est notée avec son
//! dossier, sa date, sa durée et son statut (0 = réussie, 130 = Ctrl-C…).
//!
//! Fichier JSON Lines privé (mode 600) : `$VXS_HISTORY_FILE`, sinon
//! `~/.local/state/vxs/history.jsonl` (`%LOCALAPPDATA%\vxs\history.jsonl`
//! sous Windows). Les secrets connus y sont masqués. Le fichier est
//! raccourci de moitié au-delà de 20 000 entrées.

use crate::builtins::{split, BArg};
use crate::error::{ErrorKind, Result, VxsError};
use crate::interpreter::Interpreter;
use crate::value::Value;
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 20_000;

pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VXS_HISTORY_FILE") {
        return Some(PathBuf::from(p));
    }
    Some(crate::platform::state_dir()?.join("history.jsonl"))
}

/// Ajoute une commande à l'historique (les erreurs d'écriture sont ignorées :
/// l'historique ne doit jamais empêcher de travailler).
pub fn record(
    file: &Path,
    command: &str,
    dir: &Path,
    start_secs: f64,
    duration_ms: i64,
    status: i64,
) {
    let entry = json!({
        "ts": start_secs,
        "command": crate::value::mask(command),
        "dir": dir.to_string_lossy(),
        "duration_ms": duration_ms,
        "status": status,
    });
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    if let Ok(mut f) = opts.open(file) {
        let _ = writeln!(f, "{entry}");
    }
    // de temps en temps : garde les entrées les plus récentes
    if file.metadata().is_ok_and(|m| m.len() > 4_000_000) {
        if let Ok(text) = std::fs::read_to_string(file) {
            let lines: Vec<&str> = text.lines().collect();
            if lines.len() > MAX_ENTRIES {
                let keep = lines[lines.len() - MAX_ENTRIES / 2..].join("\n") + "\n";
                let _ = std::fs::write(file, keep);
            }
        }
    }
}

/// Entrées de l'historique, des plus anciennes aux plus récentes.
pub fn entries(file: &Path) -> Vec<Value> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return vec![];
    };
    text.lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .map(|e| {
            Value::Record(vec![
                (
                    "date".into(),
                    Value::Date(e["ts"].as_f64().unwrap_or(0.0) as i64),
                ),
                (
                    "command".into(),
                    Value::String(e["command"].as_str().unwrap_or_default().to_string()),
                ),
                (
                    "dir".into(),
                    Value::Path(PathBuf::from(e["dir"].as_str().unwrap_or_default())),
                ),
                (
                    "duration".into(),
                    Value::Duration(e["duration_ms"].as_i64().unwrap_or(0)),
                ),
                (
                    "status".into(),
                    Value::Int(e["status"].as_i64().unwrap_or(0)),
                ),
            ])
        })
        .collect()
}

/// `history [n] [--here] [--failed]` : l'historique structuré du REPL
/// ({date, command, dir, duration, status}), du plus ancien au plus récent.
pub fn history(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("history", args, &["here", "failed"])?;
    crate::builtins::max_args("history", &vals, 1)?;
    let n = match vals.first() {
        None => None,
        Some((Value::Int(n), _)) if *n >= 0 => Some(*n as usize),
        Some((v, s)) => {
            return Err(VxsError::at(
                ErrorKind::Type,
                format!(
                    "`history` attend un nombre d'entrées, reçu {}",
                    v.type_name()
                ),
                *s,
            ))
        }
    };
    let Some(file) = path() else {
        return Ok(Value::List(vec![]));
    };
    it.check_read(&file)?;
    let here = flags.iter().any(|f| f == "here");
    let failed = flags.iter().any(|f| f == "failed");
    let cwd = Value::Path(it.cwd.clone());
    let mut rows: Vec<Value> = entries(&file)
        .into_iter()
        .filter(|r| !here || r.get("dir").is_ok_and(|d| d == cwd))
        .filter(|r| !failed || r.get("status").is_ok_and(|s| s != Value::Int(0)))
        .collect();
    if let Some(n) = n {
        rows = rows.split_off(rows.len().saturating_sub(n));
    }
    Ok(Value::List(rows))
}
