//! Journal d'audit : chaque action qui modifie le système (programme
//! externe, écriture de fichier) et chaque refus de permission y est
//! inscrit, une ligne JSON par événement (format « JSON Lines »).
//!
//! Le journal est *fail-closed* : si l'entrée « start » ne peut pas être
//! écrite, l'action n'est pas exécutée.
//!
//! Emplacement : `$VXS_AUDIT_LOG`, sinon `$XDG_STATE_HOME/vxs/audit.log`,
//! sinon `~/.local/state/vxs/audit.log` (Linux) ou `%LOCALAPPDATA%\vxs\audit.log`
//! (Windows).

use crate::error::{ErrorKind, Result, VxsError};
use serde_json::json;
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub struct Audit {
    path: PathBuf,
    script: String,
    counter: u64,
    /// Préfixe des identifiants (tâches parallèles).
    tag: String,
}

pub fn default_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VXS_AUDIT_LOG") {
        return Some(PathBuf::from(p));
    }
    Some(crate::platform::state_dir()?.join("audit.log"))
}

fn user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "?".into())
}

fn uid() -> Option<u32> {
    #[cfg(unix)]
    // SAFETY: getuid ne peut pas échouer.
    return Some(unsafe { libc::getuid() });
    #[cfg(not(unix))]
    None
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

impl Audit {
    pub fn new(path: PathBuf, script: impl Into<String>) -> Self {
        // identifiants uniques même si le système réutilise un pid
        let run = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_micros() as u64 & 0xff_ffff);
        Audit {
            path,
            script: script.into(),
            counter: 0,
            tag: format!("{run:x}."),
        }
    }

    /// Début d'une exécution : qui, où, quoi (empreinte du code) et avec
    /// quels droits.
    pub fn run_started(&self, code: &[u8], needs: Option<&str>) -> Result<()> {
        use sha2::Digest;
        let sha = format!("{:x}", sha2::Sha256::digest(code));
        let script = std::fs::canonicalize(&self.script).map_or_else(
            |_| self.script.clone(),
            |p| p.to_string_lossy().into_owned(),
        );
        self.write(json!({
            "ts": now(), "phase": "run", "script": script, "sha256": sha,
            "needs": needs.unwrap_or("(aucun : tous les droits)"),
            "user": user(), "uid": uid(), "host": crate::prompt::hostname(),
            "pid": std::process::id(),
        }))
    }

    /// Copie pour une tâche parallèle, avec ses propres identifiants.
    pub fn for_worker(&self, n: usize) -> Audit {
        Audit {
            path: self.path.clone(),
            script: self.script.clone(),
            counter: 0,
            tag: format!("{}p{n}.", self.tag),
        }
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    fn write(&self, entry: serde_json::Value) -> Result<()> {
        let fail = |e: std::io::Error| {
            VxsError::new(
                ErrorKind::Io,
                format!(
                    "journal d'audit inaccessible ({}) : {e} — action annulée",
                    self.path.display()
                ),
            )
        };
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(fail)?;
        }
        let mut opts = std::fs::OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&self.path).map_err(fail)?;
        // un secret n'est jamais écrit dans le journal
        // masqué valeur par valeur, avant la mise en JSON : l'échappement
        // JSON ne cache plus le secret, et les champs du journal eux-mêmes
        // (action, phase, id…) ne sont jamais masqués (audit, secrets-01/05)
        let mut entry = entry;
        mask_values(&mut entry);
        let mut line = entry.to_string();
        line.push('\n');
        f.write_all(line.as_bytes()).map_err(fail)
    }

    /// Inscrit le début d'une action ; renvoie son identifiant.
    pub fn start(
        &mut self,
        action: &str,
        args: &[String],
        cwd: &std::path::Path,
    ) -> Result<String> {
        self.counter += 1;
        let id = format!("{}-{}{}", std::process::id(), self.tag, self.counter);
        self.write(json!({
            "ts": now(), "id": id, "phase": "start", "script": self.script,
            "action": action, "args": args, "cwd": cwd.to_string_lossy(),
        }))?;
        Ok(id)
    }

    /// Inscrit le résultat d'une action.
    pub fn end(&self, id: &str, outcome: std::result::Result<(), &VxsError>) -> Result<()> {
        let entry = match outcome {
            Ok(()) => json!({"ts": now(), "id": id, "phase": "end", "status": "ok"}),
            Err(e) => {
                json!({"ts": now(), "id": id, "phase": "end", "status": "error", "error": e.message})
            }
        };
        self.write(entry)
    }

    /// Inscrit un refus de permission.
    pub fn denied(&self, message: &str) -> Result<()> {
        self.write(json!({"ts": now(), "phase": "denied", "script": self.script, "error": message}))
    }
}

/// Masque les secrets dans les textes d'une valeur JSON (pas dans les clés).
fn mask_values(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::String(s) => {
            if let std::borrow::Cow::Owned(m) = crate::value::mask(s) {
                *s = m;
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(mask_values),
        serde_json::Value::Object(o) => {
            for (k, val) in o.iter_mut() {
                if !matches!(
                    k.as_str(),
                    "action"
                        | "phase"
                        | "id"
                        | "ts"
                        | "pid"
                        | "status"
                        | "script"
                        | "sha256"
                        | "user"
                        | "uid"
                        | "host"
                ) {
                    mask_values(val);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(p: &std::path::Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(p)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn start_end_and_denied() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub/audit.log");
        let mut a = Audit::new(p.clone(), "test.vxs");
        let id = a.start("rm", &["/tmp/x y".into()], d.path()).unwrap();
        a.end(&id, Ok(())).unwrap();
        let err = VxsError::new(ErrorKind::Io, "boom");
        let id2 = a.start("cp", &[], d.path()).unwrap();
        a.end(&id2, Err(&err)).unwrap();
        a.denied("refusé : x").unwrap();
        let e = read(&p);
        assert_eq!(e.len(), 5);
        assert_eq!(e[0]["action"], "rm");
        assert_eq!(e[0]["args"][0], "/tmp/x y");
        assert_eq!(e[0]["script"], "test.vxs");
        assert_eq!(e[1]["status"], "ok");
        assert_eq!(e[1]["id"], e[0]["id"]);
        assert_eq!(e[3]["error"], "boom");
        assert_eq!(e[4]["phase"], "denied");
        assert_ne!(id, id2);
    }

    #[cfg(unix)]
    #[test]
    fn log_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.log");
        Audit::new(p.clone(), "s").denied("x").unwrap();
        assert_eq!(p.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn unwritable_log_fails_closed() {
        // le « dossier » parent est en fait un fichier : impossible d'y écrire
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("fichier"), "").unwrap();
        let mut a = Audit::new(d.path().join("fichier/sous/audit.log"), "s");
        assert_eq!(
            a.start("rm", &[], d.path()).unwrap_err().kind,
            ErrorKind::Io
        );
    }
}
