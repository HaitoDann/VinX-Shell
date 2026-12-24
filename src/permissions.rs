//! Permissions déclarées en tête de script :
//!
//! ```text
//! needs: fs.read ~/docs, fs.write ~/backup, proc.exec [git, gzip], net.none
//! ```
//!
//! Règles : un script sans `needs:` n'a aucun droit. `fs.write` implique
//! `fs.read` sur le même dossier. Les chemins sont *canonisés* (liens et `..`
//! résolus) avant comparaison, pour que `~/docs/../.ssh` ne passe pas.
//! Limite actuelle : un programme externe autorisé n'est pas confiné
//! (le réseau ou les fichiers qu'il touche ne sont pas contrôlés).

use crate::error::{ErrorKind, Result, Span, VxsError};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub enum Capability {
    FsRead(PathBuf),
    FsWrite(PathBuf),
    /// Programmes autorisés ; `*` autorise tout.
    ProcExec(Vec<String>),
    NetNone,
    NetAll,
    /// Variables d'environnement transmises en plus du minimum ; `*` = toutes.
    Env(Vec<String>),
    /// Durée maximale du script et de chaque programme externe.
    Time(std::time::Duration),
    /// Mémoire maximale d'un programme externe, en octets (Linux).
    Memory(u64),
    /// `needs all` : tous les droits, comme un shell classique.
    All,
    /// `web api.exemple.fr, *.exemple.org` : sites joignables par `http`.
    Web(Vec<String>),
}

/// Variables d'environnement toujours transmises aux programmes externes
/// d'un script : le strict nécessaire pour qu'ils fonctionnent.
pub const BASE_ENV: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LANGUAGE",
    "TERM",
    "TZ",
    "TMPDIR",
    "COLORTERM",
    "NO_COLOR",
    // Windows
    "SYSTEMROOT",
    "WINDIR",
    "PATHEXT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "COMSPEC",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "SYSTEMDRIVE",
    "USERNAME",
    "COMPUTERNAME",
    "NUMBER_OF_PROCESSORS",
];

/// Durée : `500ms`, `30s`, `5m`, `2h`, `1d`.
pub fn parse_duration(w: &str) -> Option<std::time::Duration> {
    let split = w.find(|c: char| !c.is_ascii_digit())?;
    let (n, unit) = w.split_at(split);
    let n: u64 = n.parse().ok()?;
    let ms = match unit {
        "ms" => n,
        "s" => n * 1000,
        "m" | "min" => n * 60_000,
        "h" => n * 3_600_000,
        "d" => n * 86_400_000,
        _ => return None,
    };
    Some(std::time::Duration::from_millis(ms))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Policy {
    unrestricted: bool,
    caps: Vec<Capability>,
}

impl Policy {
    /// Tous les droits (REPL).
    pub fn unrestricted() -> Self {
        Policy {
            unrestricted: true,
            caps: vec![],
        }
    }
    /// Aucun droit (script sans `needs:`).
    pub fn deny_all() -> Self {
        Policy {
            unrestricted: false,
            caps: vec![],
        }
    }
    pub fn from_caps(caps: Vec<Capability>) -> Self {
        let unrestricted = caps.contains(&Capability::All);
        Policy { unrestricted, caps }
    }
    pub fn is_unrestricted(&self) -> bool {
        self.unrestricted
    }
    pub fn capabilities(&self) -> &[Capability] {
        &self.caps
    }

    pub fn check_read(&self, path: &Path) -> Result<()> {
        if self.unrestricted {
            return Ok(());
        }
        let real = resolve(path);
        let ok = self.caps.iter().any(|c| match c {
            Capability::FsRead(p) | Capability::FsWrite(p) => real.starts_with(p),
            _ => false,
        });
        if ok {
            Ok(())
        } else {
            Err(denied(format!(
                "lecture de {} (ajoutez `read …` dans needs)",
                real.display()
            )))
        }
    }

    pub fn check_write(&self, path: &Path) -> Result<()> {
        if self.unrestricted {
            return Ok(());
        }
        let real = resolve(path);
        let ok = self
            .caps
            .iter()
            .any(|c| matches!(c, Capability::FsWrite(p) if real.starts_with(p)));
        if ok {
            Ok(())
        } else {
            Err(denied(format!(
                "écriture dans {} (ajoutez `write …` dans needs)",
                real.display()
            )))
        }
    }

    /// Une variable d'environnement est-elle visible pour ce script ?
    /// `setenv NOM …` : un script confiné doit avoir déclaré `env NOM`, et ne
    /// peut jamais changer `PATH`, `LD_*`, `DYLD_*` (ce qui détournerait les
    /// programmes autorisés par `run`).
    pub fn env_settable(&self, name: &str) -> bool {
        if self.unrestricted {
            return true;
        }
        let upper = name.to_ascii_uppercase();
        if upper == "PATH" || upper.starts_with("LD_") || upper.starts_with("DYLD_") {
            return false;
        }
        self.caps
            .iter()
            .any(|c| matches!(c, Capability::Env(l) if l.iter().any(|v| v == "*" || v == name)))
    }

    pub fn env_allowed(&self, name: &str) -> bool {
        if self.unrestricted {
            return true;
        }
        let upper = name.to_ascii_uppercase();
        BASE_ENV.contains(&upper.as_str())
            || upper.starts_with("LC_")
            || self
                .caps
                .iter()
                .any(|c| matches!(c, Capability::Env(l) if l.iter().any(|v| v == "*" || v == name)))
    }

    pub fn time_limit(&self) -> Option<std::time::Duration> {
        self.caps.iter().find_map(|c| match c {
            Capability::Time(d) => Some(*d),
            _ => None,
        })
    }

    pub fn memory_limit(&self) -> Option<u64> {
        self.caps.iter().find_map(|c| match c {
            Capability::Memory(m) => Some(*m),
            _ => None,
        })
    }

    pub fn check_exec(&self, program: &str) -> Result<()> {
        if self.unrestricted {
            return Ok(());
        }
        let ok = self.caps.iter().any(|c| match c {
            Capability::ProcExec(list) => list.iter().any(|p| p == "*" || p == program),
            _ => false,
        });
        if ok {
            Ok(())
        } else {
            Err(denied(format!(
                "exécution de `{program}` (ajoutez `run {program}` dans needs)"
            )))
        }
    }
}

impl Policy {
    /// `http` peut-il joindre ce site ? (`web hôte`, `web *.domaine` ou `net`)
    pub fn check_web(&self, host: &str) -> Result<()> {
        if self.unrestricted || self.caps.contains(&Capability::NetAll) {
            return Ok(());
        }
        let host = host.to_ascii_lowercase();
        let ok = self.caps.iter().any(|c| match c {
            Capability::Web(list) => list.iter().any(|h| {
                let h = h.to_ascii_lowercase();
                h == "*"
                    || h == host
                    || h.strip_prefix("*.")
                        .is_some_and(|d| host == d || host.ends_with(&format!(".{d}")))
            }),
            _ => false,
        });
        if ok {
            Ok(())
        } else {
            Err(denied(format!(
                "accès web à {host} (ajoutez `web {host}` dans needs)"
            )))
        }
    }
}

fn denied(msg: String) -> VxsError {
    VxsError::new(ErrorKind::Permission, format!("refusé : {msg}"))
}

/// Normalise un chemin sans toucher au disque (`a/./b/../c` → `a/c`).
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// Chemin réel : canonise la plus longue partie existante (liens résolus),
/// puis ajoute le reste normalisé. Fonctionne pour des fichiers à créer.
///
/// Un lien symbolique cassé (cible pas encore créée) est suivi lui aussi :
/// sinon le contrôle verrait `dossier/lien` alors que l'écriture créerait la
/// cible ailleurs (audit, confinement-01).
pub fn resolve(path: &Path) -> PathBuf {
    let mut abs = normalize(path);
    let mut existing = abs.clone();
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    let mut hops = 0;
    loop {
        let is_link = std::fs::symlink_metadata(&existing)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if is_link && existing.canonicalize().is_err() && hops < 40 {
            if let Ok(target) = std::fs::read_link(&existing) {
                hops += 1;
                let base = existing.parent().map(Path::to_path_buf).unwrap_or_default();
                let mut next = normalize(&base.join(target));
                for part in rest.iter().rev() {
                    next.push(part);
                }
                abs = next;
                existing = abs.clone();
                rest.clear();
                continue;
            }
        }
        if let Ok(c) = existing.canonicalize() {
            let mut out = crate::platform::strip_verbatim(c);
            for part in rest.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (
            existing.file_name().map(|s| s.to_os_string()),
            existing.parent(),
        ) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                existing = parent.to_path_buf();
            }
            _ => return abs,
        }
    }
}

/// Développe `~` et rend absolu par rapport à `cwd`.
pub fn expand(path: &str, cwd: &Path, home: &Path) -> PathBuf {
    let p = if path == "~" {
        home.to_path_buf()
    } else if let Some(rest) = path.strip_prefix("~/").or_else(|| {
        if cfg!(windows) {
            path.strip_prefix("~\\")
        } else {
            None
        }
    }) {
        home.join(rest)
    } else {
        PathBuf::from(path)
    };
    normalize(&cwd.join(p))
}

/// Cherche la déclaration des permissions, première instruction du script :
/// `needs { read ~/a … }`, `needs all` ou l'ancienne ligne `needs: …`.
/// Renvoie (permissions sous forme `fs.read …, proc.exec […]`, position) et
/// le source où la déclaration est remplacée par des espaces.
pub fn extract_needs(src: &str) -> (Option<(String, Span)>, String) {
    let mut offset = 0;
    for line in src.split_inclusive('\n') {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            offset += line.len();
            continue;
        }
        let lead = line.len() - line.trim_start().len();
        // ancienne forme : `needs: a, b`
        if let Some(rest) = t.strip_prefix("needs:") {
            let end = offset + line.trim_end_matches(['\n', '\r']).len();
            return (
                Some((rest.trim().to_string(), Span::new(offset + lead, end))),
                blank(src, offset, end),
            );
        }
        let Some(rest) = t.strip_prefix("needs") else {
            break;
        };
        let rest = rest.trim_start();
        // `needs all`
        if rest == "all" || rest.starts_with("all ") || rest.starts_with("all#") {
            let end = offset + line.trim_end_matches(['\n', '\r']).len();
            return (
                Some(("all".into(), Span::new(offset + lead, end))),
                blank(src, offset, end),
            );
        }
        // `needs { … }`, sur une ou plusieurs lignes
        if rest.starts_with('{') {
            let open = offset + line.find('{').unwrap();
            let Some(close) = src[open..].find('}').map(|i| open + i) else {
                return (
                    Some(("{".into(), Span::new(offset + lead, src.len()))),
                    blank(src, offset, src.len()),
                );
            };
            let items: Vec<String> = src[open + 1..close]
                .split(['\n', ';'])
                .map(|l| l.split('#').next().unwrap_or("").trim())
                .filter(|l| !l.is_empty())
                .map(translate_need)
                .collect();
            return (
                Some((items.join(", "), Span::new(offset + lead, close + 1))),
                blank(src, offset, close + 1),
            );
        }
        break;
    }
    (None, src.to_string())
}

/// Remplace une zone par des espaces en gardant les retours à la ligne
/// (les numéros de ligne des erreurs restent justes).
fn blank(src: &str, from: usize, to: usize) -> String {
    let mut out = String::with_capacity(src.len());
    out.push_str(&src[..from]);
    out.extend(
        src[from..to]
            .chars()
            .map(|c| if c == '\n' { '\n' } else { ' ' }),
    );
    out.push_str(&src[to..]);
    out
}

/// Une ligne du bloc `needs { … }` vers la forme `fs.read …, proc.exec […]`.
fn translate_need(line: &str) -> String {
    let (verb, arg) = line
        .split_once(char::is_whitespace)
        .map_or((line, ""), |(a, b)| (a, b.trim()));
    let list = || {
        arg.split(',')
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
    };
    match verb {
        "read" => list()
            .iter()
            .map(|p| format!("fs.read {p}"))
            .collect::<Vec<_>>()
            .join(", "),
        "write" => list()
            .iter()
            .map(|p| format!("fs.write {p}"))
            .collect::<Vec<_>>()
            .join(", "),
        "run" => format!("proc.exec [{}]", list().join(", ")),
        "env" => format!("env [{}]", list().join(", ")),
        "web" => format!("web [{}]", list().join(", ")),
        "net" if arg.is_empty() => "net.all".into(),
        _ => line.to_string(),
    }
}

/// Analyse le contenu d'une ligne `needs:`.
pub fn parse_needs(body: &str, cwd: &Path, home: &Path) -> Result<Vec<Capability>> {
    // découpe sur les virgules hors crochets
    let mut items = Vec::new();
    let (mut depth, mut cur) = (0i32, String::new());
    for c in body.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            ',' if depth == 0 => {
                items.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    items.push(cur);

    let mut caps = Vec::new();
    for item in items.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let (name, arg) = item
            .split_once(char::is_whitespace)
            .map_or((item, ""), |(a, b)| (a, b.trim()));
        let need_path = || -> Result<PathBuf> {
            if arg.is_empty() || arg.contains(char::is_whitespace) {
                return Err(VxsError::new(
                    ErrorKind::Syntax,
                    format!("`{name}` attend un seul chemin"),
                ));
            }
            Ok(resolve(&expand(arg, cwd, home)))
        };
        caps.push(match name {
            "fs.read" => Capability::FsRead(need_path()?),
            "fs.write" => Capability::FsWrite(need_path()?),
            "proc.exec" => {
                let inner = arg.strip_prefix('[').and_then(|a| a.strip_suffix(']')).unwrap_or(arg);
                let list: Vec<String> = inner.split([',', ' ']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
                if list.is_empty() {
                    return Err(VxsError::new(ErrorKind::Syntax, "`run` attend une liste de programmes, ex. run git, ls"));
                }
                Capability::ProcExec(list)
            }
            "all" if arg.is_empty() => Capability::All,
            "web" => {
                let inner = arg.strip_prefix('[').and_then(|a| a.strip_suffix(']')).unwrap_or(arg);
                let list: Vec<String> = inner.split([',', ' ']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
                let valid =
                    |h: &String| h == "*" || h.trim_start_matches("*.").chars().all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c));
                if list.is_empty() || !list.iter().all(valid) {
                    return Err(VxsError::new(ErrorKind::Syntax, "`web` attend des noms de sites, ex. web api.meteo.fr, *.exemple.org"));
                }
                Capability::Web(list)
            }
            "net.none" if arg.is_empty() => Capability::NetNone,
            "net.all" if arg.is_empty() => Capability::NetAll,
            "env" => {
                let inner = arg.strip_prefix('[').and_then(|a| a.strip_suffix(']')).unwrap_or(arg);
                let list: Vec<String> = inner.split([',', ' ']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
                if list.is_empty() || list.iter().any(|v| v != "*" && !v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
                    return Err(VxsError::new(ErrorKind::Syntax, "`env` attend des noms de variables, ex. env AWS_PROFILE, EDITOR"));
                }
                Capability::Env(list)
            }
            "time" => Capability::Time(
                parse_duration(arg).ok_or_else(|| VxsError::new(ErrorKind::Syntax, "`time` attend une durée, ex. time 30s, time 5min"))?,
            ),
            "memory" => Capability::Memory(
                crate::parser::parse_size(arg)
                    .filter(|b| *b > 0)
                    .ok_or_else(|| VxsError::new(ErrorKind::Syntax, "`memory` attend une taille, ex. memory 512mb"))?,
            ),
            _ => {
                return Err(VxsError::new(
                    ErrorKind::Syntax,
                    format!("permission inconnue `{item}` (connues : read, write, run, web, net, env, time, memory, all)"),
                ))
            }
        });
    }
    let has = |c: &Capability| {
        caps.iter()
            .any(|x| std::mem::discriminant(x) == std::mem::discriminant(c))
    };
    if has(&Capability::NetNone) && has(&Capability::NetAll) {
        return Err(VxsError::new(
            ErrorKind::Syntax,
            "net.none et net sont contradictoires",
        ));
    }
    Ok(caps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_keeps_offsets() {
        let src = "# titre\nneeds: net.none\nprint 1\n";
        let (needs, rest) = extract_needs(src);
        let (body, span) = needs.unwrap();
        assert_eq!(body, "net.none");
        assert_eq!(&src[span.start..span.end], "needs: net.none");
        assert_eq!(rest.len(), src.len());
        assert!(rest.contains("print 1") && !rest.contains("needs"));
        assert!(extract_needs("print 1\nneeds: net.none").0.is_none());
    }

    #[test]
    fn parse_all_kinds() {
        let d = tempfile::tempdir().unwrap();
        let caps = parse_needs(
            "fs.read ., fs.write ~/out, proc.exec [git, ls], net.none",
            d.path(),
            d.path(),
        )
        .unwrap();
        let root = crate::platform::strip_verbatim(d.path().canonicalize().unwrap());
        assert_eq!(caps[0], Capability::FsRead(root.clone()));
        assert_eq!(caps[1], Capability::FsWrite(root.join("out")));
        assert_eq!(
            caps[2],
            Capability::ProcExec(vec!["git".into(), "ls".into()])
        );
        assert_eq!(caps[3], Capability::NetNone);
    }

    #[test]
    fn env_time_memory() {
        let d = Path::new("/");
        let caps = parse_needs("env [AWS_PROFILE, EDITOR], time 30s, memory 512mb", d, d).unwrap();
        let p = Policy::from_caps(caps);
        assert!(p.env_allowed("PATH") && p.env_allowed("LC_ALL") && p.env_allowed("AWS_PROFILE"));
        assert!(!p.env_allowed("GITHUB_TOKEN"));
        assert_eq!(p.time_limit(), Some(std::time::Duration::from_secs(30)));
        assert_eq!(p.memory_limit(), Some(512_000_000));
        assert!(Policy::deny_all().env_allowed("HOME"));
        assert!(!Policy::deny_all().env_allowed("SECRET"));
        assert!(Policy::unrestricted().env_allowed("SECRET"));
        assert!(Policy::from_caps(parse_needs("env *", d, d).unwrap()).env_allowed("SECRET"));
        assert!(parse_needs("time vite", d, d).is_err());
        assert!(parse_needs("env [A-B]", d, d).is_err());
        assert_eq!(
            parse_duration("500ms"),
            Some(std::time::Duration::from_millis(500))
        );
        assert_eq!(
            parse_duration("2h"),
            Some(std::time::Duration::from_secs(7200))
        );
    }

    #[test]
    fn parse_errors() {
        let d = Path::new("/");
        assert!(parse_needs("fs.read", d, d).is_err());
        assert!(parse_needs("disk.format /", d, d).is_err());
        assert!(parse_needs("proc.exec []", d, d).is_err());
        assert!(parse_needs("net.none, net.all", d, d).is_err());
    }

    #[test]
    fn checks_and_dotdot_escape() {
        let d = tempfile::tempdir().unwrap();
        let root = resolve(d.path());
        std::fs::create_dir(root.join("docs")).unwrap();
        std::fs::create_dir(root.join("secret")).unwrap();
        let p =
            Policy::from_caps(parse_needs("fs.read docs, proc.exec [git]", &root, &root).unwrap());
        assert!(p.check_read(&root.join("docs/a.txt")).is_ok());
        assert!(p.check_read(&root.join("docs/../secret")).is_err());
        assert_eq!(
            p.check_write(&root.join("docs/a")).unwrap_err().kind,
            ErrorKind::Permission
        );
        assert!(p.check_exec("git").is_ok());
        assert!(p.check_exec("curl").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escape_blocked() {
        let d = tempfile::tempdir().unwrap();
        let root = resolve(d.path());
        std::fs::create_dir(root.join("docs")).unwrap();
        std::fs::create_dir(root.join("secret")).unwrap();
        std::os::unix::fs::symlink(root.join("secret"), root.join("docs/lien")).unwrap();
        let p = Policy::from_caps(parse_needs("fs.read docs", &root, &root).unwrap());
        assert!(p.check_read(&root.join("docs/lien/x")).is_err());
    }

    #[test]
    fn deny_all_and_unrestricted() {
        assert!(Policy::deny_all().check_exec("ls").is_err());
        assert!(Policy::deny_all().check_read(Path::new("/tmp")).is_err());
        assert!(Policy::unrestricted().check_write(Path::new("/")).is_ok());
        assert!(
            Policy::from_caps(vec![Capability::ProcExec(vec!["*".into()])])
                .check_exec("x")
                .is_ok()
        );
    }

    #[test]
    fn write_implies_read() {
        let d = tempfile::tempdir().unwrap();
        let root = resolve(d.path());
        let p = Policy::from_caps(vec![Capability::FsWrite(root.clone())]);
        assert!(p.check_read(&root.join("x")).is_ok());
    }

    #[test]
    fn expand_tilde() {
        let e = expand("~/a/../b", Path::new("/cwd"), Path::new("/home/u"));
        assert_eq!(e, PathBuf::from("/home/u/b"));
        assert_eq!(
            expand("x", Path::new("/cwd"), Path::new("/h")),
            PathBuf::from("/cwd/x")
        );
    }
}
