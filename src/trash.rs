//! Corbeille transactionnelle : `vxs undo` annule la dernière exécution.
//!
//! Chaque exécution (un script, `vxs -c`, ou une ligne du REPL) qui modifie
//! des fichiers reçoit son propre dossier dans la corbeille, avec un journal
//! des opérations :
//!
//! - `rm` : l'élément est déplacé dans la corbeille au lieu d'être effacé ;
//! - `mv` : le déplacement est noté (et la destination écrasée est gardée) ;
//! - `cp --force` et `save --force` : l'ancien contenu est gardé ;
//! - `save --append` : la taille d'origine est notée ;
//! - un fichier créé (`cp`, `save`) est noté, pour être retiré.
//!
//! `vxs undo` rejoue ce journal à l'envers. Rien n'est écrasé : si un chemin
//! a été réoccupé ou modifié depuis, l'opération est sautée et signalée.
//!
//! Réglages (variables d'environnement) :
//! - `VXS_UNDO=0` désactive la corbeille ;
//! - `VXS_TRASH_DAYS` : durée de conservation en jours (défaut 7) ;
//! - `VXS_TRASH_MAX` : taille maximale (défaut `1gb`) ; un élément plus gros
//!   est supprimé définitivement, avec un avertissement ;
//! - `VXS_TRASH_RUNS` : nombre d'exécutions gardées (défaut 50) ;
//! - `VXS_TRASH_DIR` : emplacement (défaut : `~/.local/state/vxs/trash`,
//!   `%LOCALAPPDATA%\vxs\trash` sous Windows).

use crate::error::{ErrorKind, Result, VxsError};
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct Config {
    pub dir: PathBuf,
    pub days: u64,
    pub max_bytes: u64,
    pub max_runs: usize,
}

impl Config {
    /// Réglages lus dans l'environnement ; `None` si la corbeille est
    /// désactivée ou sans emplacement possible.
    pub fn from_env() -> Option<Config> {
        if std::env::var("VXS_UNDO").is_ok_and(|v| v == "0") {
            return None;
        }
        let dir = match std::env::var_os("VXS_TRASH_DIR") {
            Some(d) => PathBuf::from(d),
            None => crate::platform::state_dir()?.join("trash"),
        };
        let num = |k: &str| {
            std::env::var(k)
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
        };
        Some(Config {
            dir,
            days: num("VXS_TRASH_DAYS").unwrap_or(7),
            max_bytes: std::env::var("VXS_TRASH_MAX")
                .ok()
                .and_then(|v| crate::parser::parse_size(v.trim()))
                .unwrap_or(1_000_000_000),
            max_runs: num("VXS_TRASH_RUNS").unwrap_or(50) as usize,
        })
    }
}

/// Corbeille d'une session : un dossier par exécution, créé au premier besoin.
pub struct Trash {
    cfg: Config,
    script: String,
    run: Option<Run>,
}

struct Run {
    dir: PathBuf,
    journal: std::fs::File,
    items: u32,
    bytes: u64,
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

fn io_err(what: &Path, e: std::io::Error) -> VxsError {
    VxsError::new(
        ErrorKind::Io,
        format!("corbeille ({}) : {e} — action annulée", what.display()),
    )
}

/// Taille totale d'un fichier ou d'un dossier (sans suivre les liens).
pub fn tree_size(p: &Path) -> u64 {
    let Ok(m) = p.symlink_metadata() else {
        return 0;
    };
    if m.is_dir() {
        std::fs::read_dir(p)
            .map(|rd| rd.flatten().map(|e| tree_size(&e.path())).sum())
            .unwrap_or(0)
    } else {
        m.len()
    }
}

/// Empreinte d'un chemin créé : (taille, nombre d'éléments, contenu).
/// Le contenu est le SHA-256 d'un fichier, la cible d'un lien, vide pour
/// un dossier : une modification ultérieure est ainsi détectée.
fn fingerprint(p: &Path) -> (u64, u64, String) {
    fn walk(p: &Path, acc: &mut (u64, u64)) {
        let Ok(m) = p.symlink_metadata() else { return };
        acc.1 += 1;
        if m.is_dir() {
            if let Ok(rd) = std::fs::read_dir(p) {
                for e in rd.flatten() {
                    walk(&e.path(), acc);
                }
            }
        } else {
            acc.0 += m.len();
        }
    }
    let mut acc = (0, 0);
    walk(p, &mut acc);
    let content = match p.symlink_metadata() {
        Ok(m) if m.is_file() => std::fs::File::open(p)
            .and_then(|mut f| {
                use sha2::Digest;
                let mut h = sha2::Sha256::new();
                std::io::copy(&mut f, &mut h)?;
                Ok(format!("{:x}", h.finalize()))
            })
            .unwrap_or_default(),
        Ok(m) if m.file_type().is_symlink() => std::fs::read_link(p)
            .map(|t| t.to_string_lossy().into_owned())
            .unwrap_or_default(),
        // dossier : noms, contenus et cibles de liens de tout l'arbre
        // (audit, secrets-07)
        Ok(m) if m.is_dir() => tree_digest(p),
        _ => String::new(),
    };
    (acc.0, acc.1, content)
}

/// SHA-256 d'un dossier : chaque chemin relatif, avec le contenu de chaque
/// fichier ou la cible de chaque lien.
fn tree_digest(root: &Path) -> String {
    use sha2::Digest;
    fn walk(root: &Path, p: &Path, out: &mut Vec<(String, String)>) {
        let Ok(rd) = std::fs::read_dir(p) else { return };
        for e in rd.flatten() {
            let path = e.path();
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            let Ok(m) = path.symlink_metadata() else {
                continue;
            };
            if m.is_dir() {
                out.push((rel, "d".into()));
                walk(root, &path, out);
            } else {
                let (_, _, c) = fingerprint(&path);
                out.push((rel, c));
            }
        }
    }
    let mut items = Vec::new();
    walk(root, root, &mut items);
    items.sort();
    let mut h = sha2::Sha256::new();
    for (name, c) in items {
        h.update(name.as_bytes());
        h.update([0]);
        h.update(c.as_bytes());
        h.update([0]);
    }
    format!("{:x}", h.finalize())
}

/// Copie récursive (liens recopiés comme liens).
pub fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    let meta = src.symlink_metadata()?;
    if meta.is_dir() {
        std::fs::create_dir(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            copy_tree(&entry.path(), &dst.join(entry.file_name()))?;
        }
        Ok(())
    } else if meta.file_type().is_symlink() {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(std::fs::read_link(src)?, dst)
        }
        #[cfg(not(unix))]
        {
            std::fs::copy(src, dst).map(|_| ())
        }
    } else {
        std::fs::copy(src, dst).map(|_| ())
    }
}

fn remove_tree(p: &Path) -> std::io::Result<()> {
    if p.symlink_metadata()?.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

/// Déplace `src` vers `dst` ; entre deux disques, copie puis supprime.
fn move_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            copy_tree(src, dst)?;
            remove_tree(src)
        }
    }
}

fn private_dir(p: &Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(p)
}

impl Trash {
    pub fn new(cfg: Config, script: impl Into<String>) -> Trash {
        Trash {
            cfg,
            script: script.into(),
            run: None,
        }
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Termine l'exécution en cours : la suivante aura son propre dossier
    /// (le REPL appelle ceci après chaque ligne).
    pub fn end_run(&mut self) {
        self.run = None;
    }

    fn run(&mut self, cwd: &Path) -> Result<&mut Run> {
        if self.run.is_none() {
            purge(&self.cfg, None);
            let name = format!("{:015}-{}", now_ms(), std::process::id());
            let dir = self.cfg.dir.join(&name);
            private_dir(&dir.join("items")).map_err(|e| io_err(&dir, e))?;
            let meta = json!({
                "script": self.script,
                "cwd": cwd.to_string_lossy(),
                "ts": now_ms() as f64 / 1000.0,
            });
            std::fs::write(dir.join("meta.json"), meta.to_string()).map_err(|e| io_err(&dir, e))?;
            let journal = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("journal.jsonl"))
                .map_err(|e| io_err(&dir, e))?;
            self.run = Some(Run {
                dir,
                journal,
                items: 0,
                bytes: 0,
            });
        }
        Ok(self.run.as_mut().unwrap())
    }

    fn record(&mut self, cwd: &Path, mut entry: serde_json::Value) -> Result<()> {
        // dossier réel de chaque chemin, pour refuser à l'annulation un
        // dossier remplacé depuis par un lien (audit, secrets-09)
        for key in ["path", "from", "to"] {
            if let Some(p) = entry[key].as_str() {
                let real = real_parent(Path::new(p));
                entry[format!("{key}_dir")] = json!(real.to_string_lossy());
            }
        }
        let run = self.run(cwd)?;
        let mut line = entry.to_string();
        line.push('\n');
        run.journal
            .write_all(line.as_bytes())
            .and_then(|_| run.journal.sync_data())
            .map_err(|e| io_err(&run.dir, e))
    }

    /// Réserve un emplacement dans la corbeille pour `size` octets.
    /// `None` si l'élément est trop gros pour la corbeille.
    fn slot(&mut self, cwd: &Path, size: u64) -> Result<Option<(PathBuf, String)>> {
        let max = self.cfg.max_bytes;
        let run = self.run(cwd)?;
        if size > max {
            return Ok(None);
        }
        run.items += 1;
        run.bytes += size;
        let store = format!("items/{}", run.items);
        let _ = std::fs::write(run.dir.join("size"), run.bytes.to_string());
        Ok(Some((run.dir.join(&store), store)))
    }

    /// `rm` : déplace `path` dans la corbeille au lieu de l'effacer.
    pub fn remove(&mut self, path: &Path, cwd: &Path) -> Result<()> {
        let size = tree_size(path);
        match self.slot(cwd, size)? {
            Some((dest, store)) => {
                // noté d'abord : un arrêt brutal laisse un journal exploitable
                self.record(
                    cwd,
                    json!({"op": "stash", "path": path.to_string_lossy(), "store": store}),
                )?;
                move_tree(path, &dest).map_err(|e| crate::error::io_error(path, &e))
            }
            None => {
                self.lost(path, cwd, size)?;
                remove_tree(path).map_err(|e| crate::error::io_error(path, &e))
            }
        }
    }

    fn lost(&mut self, path: &Path, cwd: &Path, size: u64) -> Result<()> {
        eprintln!(
            "vxs : attention : {} ({}) dépasse la taille de la corbeille : supprimé définitivement, sans annulation possible",
            path.display(),
            crate::value::human_size(size)
        );
        self.record(cwd, json!({"op": "lost", "path": path.to_string_lossy()}))
    }

    /// Avant d'écraser `path` (`cp --force`, `save --force`, `mv --force`) :
    /// garde une copie de l'ancien contenu. `in_place` : le fichier sera
    /// réécrit sur place (ses droits sont gardés), on en garde une copie ;
    /// sinon il est déplacé dans la corbeille.
    pub fn before_overwrite(&mut self, path: &Path, cwd: &Path, in_place: bool) -> Result<()> {
        let Ok(meta) = path.symlink_metadata() else {
            return Ok(());
        };
        let size = tree_size(path);
        let Some((dest, store)) = self.slot(cwd, size)? else {
            return self.lost(path, cwd, size);
        };
        if in_place && meta.is_file() {
            std::fs::copy(path, &dest).map_err(|e| io_err(path, e))?;
            self.record(
                cwd,
                json!({"op": "overwritten", "path": path.to_string_lossy(), "store": store}),
            )
        } else {
            self.record(
                cwd,
                json!({"op": "stash", "path": path.to_string_lossy(), "store": store}),
            )?;
            move_tree(path, &dest).map_err(|e| io_err(path, e))
        }
    }

    /// `mv a b` : noté pour pouvoir remettre `b` en `a`.
    pub fn moved(&mut self, from: &Path, to: &Path, cwd: &Path) -> Result<()> {
        self.record(
            cwd,
            json!({"op": "moved", "from": from.to_string_lossy(), "to": to.to_string_lossy()}),
        )
    }

    /// Un fichier ou dossier créé par l'exécution (retiré par `undo` s'il
    /// n'a pas changé depuis).
    pub fn created(&mut self, path: &Path, cwd: &Path) -> Result<()> {
        let (size, count, content) = fingerprint(path);
        self.record(
            cwd,
            json!({"op": "created", "path": path.to_string_lossy(), "size": size, "count": count, "content": content}),
        )
    }

    /// `save --append` : la taille avant ajout, et l'empreinte après.
    pub fn appended(&mut self, path: &Path, before: u64, cwd: &Path) -> Result<()> {
        let after = path.metadata().map_or(0, |m| m.len());
        let (_, _, content) = fingerprint(path);
        self.record(
            cwd,
            json!({"op": "appended", "path": path.to_string_lossy(), "len": before, "after": after, "content": content}),
        )
    }

    /// Un fichier réécrit sur place : son empreinte après l'écriture, pour
    /// ne pas écraser à l'annulation une modification faite depuis
    /// (audit, secrets-06).
    pub fn written(&mut self, path: &Path, cwd: &Path) -> Result<()> {
        let (_, _, content) = fingerprint(path);
        self.record(
            cwd,
            json!({"op": "written", "path": path.to_string_lossy(), "content": content}),
        )
    }
}

/// Une exécution gardée dans la corbeille.
#[derive(Debug, Clone)]
pub struct RunInfo {
    pub dir: PathBuf,
    pub script: String,
    pub cwd: String,
    pub ts: f64,
    pub ops: usize,
    pub bytes: u64,
}

/// Exécutions de la corbeille, de la plus récente à la plus ancienne.
pub fn runs(cfg: &Config) -> Vec<RunInfo> {
    let Ok(rd) = std::fs::read_dir(&cfg.dir) else {
        return vec![];
    };
    let mut v: Vec<RunInfo> = rd
        .flatten()
        .filter(|e| e.path().join("journal.jsonl").exists())
        .map(|e| {
            let dir = e.path();
            let meta: serde_json::Value = std::fs::read_to_string(dir.join("meta.json"))
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default();
            let ops = std::fs::read_to_string(dir.join("journal.jsonl")).map_or(0, |t| {
                t.lines()
                    .filter(|l| !l.trim().is_empty() && !l.contains("\"op\":\"written\""))
                    .count()
            });
            RunInfo {
                script: meta["script"].as_str().unwrap_or("?").to_string(),
                cwd: meta["cwd"].as_str().unwrap_or("?").to_string(),
                ts: meta["ts"].as_f64().unwrap_or(0.0),
                bytes: std::fs::read_to_string(dir.join("size"))
                    .ok()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0),
                ops,
                dir,
            }
        })
        .collect();
    v.sort_by(|a, b| b.dir.file_name().cmp(&a.dir.file_name()));
    v
}

/// Applique la rétention : âge, nombre d'exécutions, taille totale.
pub fn purge(cfg: &Config, keep: Option<&Path>) {
    let all = runs(cfg);
    let now = now_ms() as f64 / 1000.0;
    let mut total = 0u64;
    for (i, r) in all.iter().enumerate() {
        if keep == Some(r.dir.as_path()) {
            continue;
        }
        total += r.bytes;
        let too_old = now - r.ts > cfg.days as f64 * 86_400.0;
        if too_old || i >= cfg.max_runs || total > cfg.max_bytes {
            let _ = std::fs::remove_dir_all(&r.dir);
        }
    }
}

/// Résultat d'une annulation : une ligne par opération.
pub struct UndoReport {
    pub done: Vec<String>,
    pub skipped: Vec<String>,
}

/// Annule une exécution (journal rejoué à l'envers). Avec `dry`, décrit
/// seulement ce qui serait fait. Le dossier de l'exécution est retiré si
/// tout a pu être annulé.
/// Dossier parent d'un chemin, liens résolus.
fn real_parent(path: &Path) -> PathBuf {
    crate::permissions::resolve(path.parent().unwrap_or(Path::new("/")))
}

/// Vrai si un dossier noté au moment de l'action ne mène plus au même
/// endroit (remplacé par un lien, par exemple).
fn moved_dir(e: &serde_json::Value, key: &str) -> bool {
    match (e[key].as_str(), e[format!("{key}_dir")].as_str()) {
        (Some(p), Some(dir)) => real_parent(Path::new(p)) != Path::new(dir),
        _ => false,
    }
}

pub fn undo(run: &RunInfo, dry: bool) -> Result<UndoReport> {
    let text =
        std::fs::read_to_string(run.dir.join("journal.jsonl")).map_err(|e| io_err(&run.dir, e))?;
    let entries: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let mut rep = UndoReport {
        done: vec![],
        skipped: vec![],
    };
    let s = |v: &serde_json::Value, k: &str| PathBuf::from(v[k].as_str().unwrap_or_default());
    for (i, e) in entries.iter().enumerate().rev() {
        let path = s(e, "path");
        if e["op"] == "written" {
            continue;
        }
        let shown = path.display().to_string();
        if dry {
            // simulation : chaque étape dépend des précédentes, on la décrit
            rep.done.push(match e["op"].as_str().unwrap_or("") {
                "stash" => format!("restaurer {shown}"),
                "overwritten" => format!("remettre l'ancien contenu de {shown}"),
                "moved" => format!(
                    "remettre {} en {}",
                    s(e, "to").display(),
                    s(e, "from").display()
                ),
                "created" => format!("retirer {shown} (créé par l'exécution), s'il n'a pas changé"),
                "appended" => format!("retirer l'ajout à {shown}, s'il n'a pas changé"),
                "written" => continue,
                "lost" => format!("{shown} : supprimé définitivement (trop gros), rien à faire"),
                other => format!("opération inconnue `{other}`"),
            });
            continue;
        }
        if ["path", "from", "to"].iter().any(|k| moved_dir(e, k)) {
            rep.skipped.push(format!(
                "{shown} : un dossier du chemin a changé (lien ?) depuis : non restauré"
            ));
            continue;
        }
        let (ok, msg) = match e["op"].as_str().unwrap_or("") {
            "stash" => {
                let src = run.dir.join(e["store"].as_str().unwrap_or("?"));
                if path.symlink_metadata().is_ok() {
                    (
                        false,
                        format!(
                            "{shown} existe à nouveau : non restauré (gardé dans {})",
                            src.display()
                        ),
                    )
                } else {
                    match move_tree(&src, &path) {
                        Ok(()) => (true, format!("restauré : {shown}")),
                        Err(err) => (false, format!("{shown} : {err}")),
                    }
                }
            }
            "overwritten" => {
                let src = run.dir.join(e["store"].as_str().unwrap_or("?"));
                let after = entries[i + 1..]
                    .iter()
                    .find(|w| w["op"] == "written" && w["path"] == e["path"]);
                let changed = after
                    .is_some_and(|w| w["content"].as_str() != Some(fingerprint(&path).2.as_str()));
                let link = path
                    .symlink_metadata()
                    .is_ok_and(|m| m.file_type().is_symlink());
                if changed || link {
                    rep.skipped
                        .push(format!("{shown} a été modifié depuis : gardé"));
                    continue;
                }
                // réécrit sur place : les droits du fichier sont gardés
                match std::fs::read(&src).and_then(|b| std::fs::write(&path, b)) {
                    Ok(()) => (true, format!("ancien contenu remis : {shown}")),
                    Err(err) => (false, format!("{shown} : {err}")),
                }
            }
            "moved" => {
                let (from, to) = (s(e, "from"), s(e, "to"));
                if from.symlink_metadata().is_ok() {
                    (
                        false,
                        format!(
                            "{} existe à nouveau (recréé depuis) : il est gardé, et {} reste où il est ; comparez-les puis déplacez à la main",
                            from.display(),
                            to.display()
                        ),
                    )
                } else if to.symlink_metadata().is_err() {
                    (
                        false,
                        format!(
                            "{} n'existe plus (déplacé ou supprimé depuis) : rien à remettre en {}",
                            to.display(),
                            from.display()
                        ),
                    )
                } else {
                    match move_tree(&to, &from) {
                        Ok(()) => (true, format!("remis en place : {}", from.display())),
                        Err(err) => (false, format!("{} : {err}", to.display())),
                    }
                }
            }
            "created" => {
                let (size, count, content) = fingerprint(&path);
                let same = path.symlink_metadata().is_ok()
                    && e["size"].as_u64() == Some(size)
                    && e["count"].as_u64() == Some(count)
                    && e["content"].as_str() == Some(content.as_str());
                if path.symlink_metadata().is_err() {
                    (true, format!("déjà absent : {shown}"))
                } else if !same {
                    (false, format!("{shown} a été modifié depuis : gardé"))
                } else {
                    match remove_tree(&path) {
                        Ok(()) => (true, format!("retiré : {shown}")),
                        Err(err) => (false, format!("{shown} : {err}")),
                    }
                }
            }
            "appended" => {
                let len = e["len"].as_u64().unwrap_or(0);
                let cur = path.metadata().map_or(u64::MAX, |m| m.len());
                let same_content = e["content"]
                    .as_str()
                    .is_none_or(|c| c == fingerprint(&path).2);
                if Some(cur) != e["after"].as_u64() || !same_content {
                    (false, format!("{shown} a été modifié depuis : ajout gardé"))
                } else {
                    match std::fs::OpenOptions::new()
                        .write(true)
                        .open(&path)
                        .and_then(|f| f.set_len(len))
                    {
                        Ok(()) => (true, format!("ajout retiré : {shown}")),
                        Err(err) => (false, format!("{shown} : {err}")),
                    }
                }
            }
            "lost" => (
                false,
                format!("{shown} avait été supprimé définitivement (trop gros)"),
            ),
            other => (false, format!("opération inconnue `{other}`")),
        };
        if ok {
            rep.done.push(msg);
        } else {
            rep.skipped.push(msg);
        }
    }
    if !dry {
        if rep.skipped.is_empty() {
            let _ = std::fs::remove_dir_all(&run.dir);
        } else {
            // ce qui reste ne sera pas rejoué une seconde fois
            let _ = std::fs::rename(
                run.dir.join("journal.jsonl"),
                run.dir.join("journal.undone"),
            );
        }
    }
    Ok(rep)
}
