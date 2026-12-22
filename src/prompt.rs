//! Invite (prompt) de VinX : utilisateur, machine, dossier, branche git,
//! résultat et durée de la dernière commande.
//!
//! Personnalisable dans `config.vxs` avec une fonction `prompt()`, qui peut
//! s'appuyer sur `prompt-info` :
//!
//! ```vxs
//! def prompt() {
//!     let p = (prompt-info)
//!     "$p.dir > "
//! }
//! ```

use crate::interpreter::Interpreter;
use crate::value::Value;
use std::path::Path;

/// Informations affichées par l'invite.
pub struct Info {
    pub user: String,
    pub host: String,
    pub dir: String,
    pub git: Option<String>,
    pub status: i64,
    pub duration_ms: i64,
    pub root: bool,
}

pub fn info(it: &Interpreter) -> Info {
    let cwd = it.cwd();
    let dir = match cwd.strip_prefix(&it.home) {
        Ok(rel) if rel.as_os_str().is_empty() => "~".to_string(),
        Ok(rel) => format!("~{}{}", std::path::MAIN_SEPARATOR, rel.display()),
        Err(_) => cwd.display().to_string(),
    };
    Info {
        user: std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_else(|_| "?".into()),
        host: hostname(),
        dir,
        git: git_branch(cwd),
        status: it.last_status,
        duration_ms: it.last_duration_ms,
        root: is_root(),
    }
}

impl Info {
    pub fn to_value(&self) -> Value {
        Value::Record(vec![
            ("user".into(), Value::String(self.user.clone())),
            ("host".into(), Value::String(self.host.clone())),
            ("dir".into(), Value::String(self.dir.clone())),
            (
                "git".into(),
                self.git.clone().map_or(Value::Nothing, Value::String),
            ),
            ("status".into(), Value::Int(self.status)),
            ("duration".into(), Value::Duration(self.duration_ms)),
            ("root".into(), Value::Bool(self.root)),
        ])
    }

    /// `ana@vinx ~/projets (main) ✗1 3s ❯ `
    pub fn render(&self, color: bool) -> String {
        let c = |code: &str, s: &str| {
            if color {
                format!("\x1b[{code}m{s}\x1b[0m")
            } else {
                s.to_string()
            }
        };
        let mut out = format!(
            "{} {}",
            c("1;32", &format!("{}@{}", self.user, self.host)),
            c("1;34", &self.dir)
        );
        if let Some(b) = &self.git {
            out.push(' ');
            out.push_str(&c("35", &format!("({b})")));
        }
        if self.status != 0 {
            out.push(' ');
            out.push_str(&c("1;31", &format!("✗{}", self.status)));
        }
        if self.duration_ms >= 2000 {
            out.push(' ');
            let d = if self.duration_ms < 60_000 {
                format!("{:.1}s", self.duration_ms as f64 / 1000.0)
            } else {
                crate::value::human_duration(self.duration_ms / 1000 * 1000)
            };
            out.push_str(&c("33", &d));
        }
        let mark = if self.root { "#" } else { "❯" };
        out.push(' ');
        out.push_str(&c(if self.status != 0 { "1;31" } else { "1;36" }, mark));
        out.push(' ');
        out
    }
}

/// Couleurs, sauf si `NO_COLOR` est défini ou si `TERM=dumb`.
pub fn color_enabled() -> bool {
    std::env::var_os("NO_COLOR").is_none() && std::env::var("TERM").map_or(true, |t| t != "dumb")
}

pub fn hostname() -> String {
    for f in ["/proc/sys/kernel/hostname", "/etc/hostname"] {
        if let Ok(h) = std::fs::read_to_string(f) {
            let h = h.trim();
            if !h.is_empty() {
                return h.to_string();
            }
        }
    }
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "?".into())
}

fn is_root() -> bool {
    #[cfg(target_os = "linux")]
    {
        // SAFETY : geteuid n'a pas de précondition.
        unsafe { libc::geteuid() == 0 }
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Branche git du dossier, lue dans `.git/HEAD` sans lancer git.
pub fn git_branch(start: &Path) -> Option<String> {
    let mut dir = Some(start);
    while let Some(d) = dir {
        let dotgit = d.join(".git");
        let gitdir = if dotgit.is_dir() {
            Some(dotgit)
        } else if dotgit.is_file() {
            // dépôt annexe (worktree, sous-module) : « gitdir: chemin »
            std::fs::read_to_string(&dotgit)
                .ok()
                .and_then(|s| s.strip_prefix("gitdir:").map(|p| d.join(p.trim())))
        } else {
            None
        };
        if let Some(g) = gitdir {
            let head = std::fs::read_to_string(g.join("HEAD")).ok()?;
            let head = head.trim();
            return Some(match head.strip_prefix("ref: refs/heads/") {
                Some(b) => b.to_string(),
                None => head.chars().take(7).collect(),
            });
        }
        dir = d.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_without_color() {
        let mut i = Info {
            user: "ana".into(),
            host: "vinx".into(),
            dir: "~/projets".into(),
            git: Some("main".into()),
            status: 0,
            duration_ms: 10,
            root: false,
        };
        assert_eq!(i.render(false), "ana@vinx ~/projets (main) ❯ ");
        i.status = 2;
        i.duration_ms = 3500;
        i.git = None;
        assert_eq!(i.render(false), "ana@vinx ~/projets ✗2 3.5s ❯ ");
        i.duration_ms = 125_400;
        assert_eq!(i.render(false), "ana@vinx ~/projets ✗2 2min 5s ❯ ");
        assert!(i.render(true).contains("\x1b[1;31m✗2"));
    }

    #[test]
    fn git_branch_is_read_from_head() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join(".git")).unwrap();
        std::fs::write(d.path().join(".git/HEAD"), "ref: refs/heads/dev\n").unwrap();
        std::fs::create_dir_all(d.path().join("a/b")).unwrap();
        assert_eq!(git_branch(&d.path().join("a/b")).as_deref(), Some("dev"));
        std::fs::write(d.path().join(".git/HEAD"), "0123456789abcdef\n").unwrap();
        assert_eq!(git_branch(d.path()).as_deref(), Some("0123456"));
    }
}
