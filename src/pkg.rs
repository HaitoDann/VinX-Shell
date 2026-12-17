//! Gestionnaire de modules : `vxs add`, `vxs install`, `vxs remove`,
//! `vxs modules`.
//!
//! Un module est un dépôt git contenant `nom.vxs` (ou `mod.vxs`). Il est
//! installé dans `vxs_modules/nom/` du projet et noté dans `vxs.lock` avec
//! le commit exact et l'empreinte SHA-256 de ses fichiers : `vxs install`
//! réinstalle exactement la même chose, ou refuse.
//!
//! Avant d'installer, VXS affiche ce que le module fera (le bloc `needs`
//! déduit de son code par `vxs check`) et demande confirmation.

use crate::error::{ErrorKind, Result, VxsError};
use crate::modules::{is_package_name, package_entry, MODULES_DIR};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Fichier de verrouillage du projet.
pub const LOCK: &str = "vxs.lock";

/// Entrée du fichier de verrouillage.
#[derive(Debug, Clone, PartialEq)]
pub struct Locked {
    pub source: String,
    /// Version demandée (`@v1.2`), s'il y en a une.
    pub version: Option<String>,
    pub commit: String,
    pub sha256: String,
}

fn err(msg: impl Into<String>) -> VxsError {
    VxsError::new(ErrorKind::User, msg)
}

/// Lit `vxs.lock` (vide s'il n'existe pas).
pub fn read_lock(project: &Path) -> Result<BTreeMap<String, Locked>> {
    let p = project.join(LOCK);
    let text = match std::fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(err(format!("lecture de {} : {e}", p.display()))),
    };
    let v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| err(format!("{} illisible : {e}", p.display())))?;
    let mut out = BTreeMap::new();
    if let Some(m) = v["modules"].as_object() {
        for (name, e) in m {
            let s = |k: &str| e[k].as_str().map(str::to_string);
            match (s("source"), s("commit"), s("sha256")) {
                (Some(source), Some(commit), Some(sha256)) if is_package_name(name) => {
                    out.insert(
                        name.clone(),
                        Locked {
                            source,
                            version: s("version"),
                            commit,
                            sha256,
                        },
                    );
                }
                _ => return Err(err(format!("{} : entrée `{name}` invalide", p.display()))),
            }
        }
    }
    Ok(out)
}

fn write_lock(project: &Path, lock: &BTreeMap<String, Locked>) -> Result<()> {
    let modules: serde_json::Map<String, serde_json::Value> = lock
        .iter()
        .map(|(n, l)| {
            (
                n.clone(),
                serde_json::json!({
                    "source": l.source, "version": l.version,
                    "commit": l.commit, "sha256": l.sha256,
                }),
            )
        })
        .collect();
    let text = serde_json::to_string_pretty(&serde_json::json!({ "modules": modules })).unwrap();
    let p = project.join(LOCK);
    std::fs::write(&p, text + "\n").map_err(|e| err(format!("écriture de {} : {e}", p.display())))
}

/// `source[@version]` → (source, version, nom du module).
pub fn parse_spec(spec: &str) -> Result<(String, Option<String>, String)> {
    // `@` après le dernier `/` : une version (les URL ssh ont `git@hôte:`)
    let cut = spec.rfind(['/', '\\']).unwrap_or(0);
    let (source, version) = match spec[cut..].rfind('@') {
        Some(i) => (&spec[..cut + i], Some(spec[cut + i + 1..].to_string())),
        None => (spec, None),
    };
    if let Some(v) = &version {
        if v.is_empty() || v.starts_with('-') || v.contains(char::is_whitespace) {
            return Err(err(format!("version invalide : `{v}`")));
        }
    }
    if source.starts_with('-') || source.starts_with("ext::") || source.contains("::") {
        return Err(err(format!("source refusée : `{source}`")));
    }
    let name = source
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\', ':'])
        .next()
        .unwrap_or("")
        .trim_end_matches(".git")
        .to_lowercase()
        .replace('.', "-");
    let name = name.strip_prefix("vxs-").unwrap_or(&name).to_string();
    if !is_package_name(&name) {
        return Err(err(format!(
            "nom de module invalide `{name}` (lettres minuscules, chiffres, - et _)"
        )));
    }
    Ok((source.to_string(), version, name))
}

fn git(args: &[&str], dir: Option<&Path>) -> Result<String> {
    let mut c = Command::new("git");
    // pas de transport `ext::` (exécution de commandes), pas d'invite
    c.args([
        "-c",
        "protocol.ext.allow=never",
        "-c",
        "protocol.file.allow=user",
    ]);
    if let Some(d) = dir {
        c.arg("-C").arg(d);
    }
    c.args(args).env("GIT_TERMINAL_PROMPT", "0");
    let out = c
        .output()
        .map_err(|e| err(format!("git est nécessaire pour les modules : {e}")))?;
    if !out.status.success() {
        return Err(err(format!(
            "git {} : {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Récupère un module dans un dossier temporaire, sans `.git`.
/// Rend (dossier, commit).
fn fetch(source: &str, rev: Option<&str>, tmp: &Path) -> Result<String> {
    let dest = tmp.to_string_lossy().into_owned();
    git(
        &[
            "clone",
            "--quiet",
            "--no-recurse-submodules",
            "--",
            source,
            &dest,
        ],
        None,
    )?;
    if let Some(r) = rev {
        git(&["checkout", "--quiet", "--detach", r], Some(tmp))?;
    }
    let commit = git(&["rev-parse", "HEAD"], Some(tmp))?;
    std::fs::remove_dir_all(tmp.join(".git"))
        .map_err(|e| err(format!("nettoyage de .git : {e}")))?;
    Ok(commit)
}

/// Fichiers d'un module (chemins relatifs triés). Les liens symboliques
/// sont refusés : un module ne doit pas pointer ailleurs sur la machine.
fn files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let entries = std::fs::read_dir(&d).map_err(|e| err(format!("{} : {e}", d.display())))?;
        for e in entries {
            let e = e.map_err(|e| err(e.to_string()))?;
            let t = e.file_type().map_err(|e| err(e.to_string()))?;
            let p = e.path();
            if t.is_symlink() {
                return Err(err(format!(
                    "lien symbolique refusé dans le module : {}",
                    p.strip_prefix(dir).unwrap_or(&p).display()
                )));
            }
            if t.is_dir() {
                todo.push(p);
            } else {
                out.push(p.strip_prefix(dir).unwrap_or(&p).to_path_buf());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Empreinte de tout le contenu d'un module (noms et octets).
pub fn digest(dir: &Path) -> Result<String> {
    let mut h = Sha256::new();
    for f in files(dir)? {
        let rel = f.to_string_lossy().replace('\\', "/");
        let data = std::fs::read(dir.join(&f)).map_err(|e| err(e.to_string()))?;
        h.update((rel.len() as u64).to_le_bytes());
        h.update(rel.as_bytes());
        h.update((data.len() as u64).to_le_bytes());
        h.update(&data);
    }
    Ok(format!("{:x}", h.finalize()))
}

/// Ce que le module demandera : `needs` déduit de chacun de ses fichiers.
pub fn needs_of(dir: &Path, home: &Path) -> Result<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    for f in files(dir)? {
        if f.extension().is_none_or(|e| e != "vxs") {
            continue;
        }
        let p = dir.join(&f);
        let src = std::fs::read_to_string(&p).map_err(|e| err(e.to_string()))?;
        let r = crate::check::check_in(
            &src,
            dir,
            home,
            &crate::highlight::default_resolver,
            p.parent().unwrap_or(dir),
        );
        if let Some(n) = r.suggested_needs {
            for l in n.lines() {
                let l = l.trim();
                if !l.is_empty() && l != "needs {" && l != "}" && !lines.iter().any(|x| x == l) {
                    lines.push(l.to_string());
                }
            }
        }
    }
    Ok(lines)
}

/// Dossier temporaire supprimé à la fin.
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp() -> Result<Temp> {
    let p = std::env::temp_dir().join(format!(
        "vxs-module-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    Ok(Temp(p))
}

/// Déplace (ou copie) un dossier téléchargé à sa place définitive.
/// Refuse un dossier de modules remplacé par un lien : l'installation ou la
/// suppression se ferait ailleurs que dans le projet (audit, secrets-10).
fn no_link(path: &Path) -> Result<()> {
    let mut p = path.to_path_buf();
    for _ in 0..2 {
        if p.symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
        {
            return Err(err(format!(
                "{} est un lien symbolique : refusé",
                p.display()
            )));
        }
        if !p.pop() {
            break;
        }
    }
    Ok(())
}

fn install_dir(from: &Path, to: &Path) -> Result<()> {
    no_link(to)?;
    if to.exists() {
        std::fs::remove_dir_all(to).map_err(|e| err(format!("{} : {e}", to.display())))?;
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|e| err(e.to_string()))?;
    }
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // autre disque : copie
    for f in files(from)? {
        let dst = to.join(&f);
        if let Some(p) = dst.parent() {
            std::fs::create_dir_all(p).map_err(|e| err(e.to_string()))?;
        }
        std::fs::copy(from.join(&f), &dst).map_err(|e| err(e.to_string()))?;
    }
    Ok(())
}

/// Ce qu'une installation va faire, montré avant confirmation.
pub struct Plan {
    pub name: String,
    pub source: String,
    pub version: Option<String>,
    pub commit: String,
    pub needs: Vec<String>,
    tmp: Temp,
}

/// Télécharge un module et prépare son installation (rien n'est encore
/// installé).
pub fn prepare(spec: &str, home: &Path) -> Result<Plan> {
    let (source, version, name) = parse_spec(spec)?;
    let tmp = temp()?;
    let commit = fetch(&source, version.as_deref(), &tmp.0)?;
    let entry = package_entry(&tmp.0, &name, &|p| p.exists());
    if !entry.exists() {
        return Err(err(format!(
            "{source} n'est pas un module VXS : ni {name}.vxs ni mod.vxs à la racine"
        )));
    }
    let needs = needs_of(&tmp.0, home)?;
    Ok(Plan {
        name,
        source,
        version,
        commit,
        needs,
        tmp,
    })
}

/// Installe un module préparé et met `vxs.lock` à jour.
pub fn commit(plan: Plan, project: &Path) -> Result<Locked> {
    let sha256 = digest(&plan.tmp.0)?;
    install_dir(&plan.tmp.0, &project.join(MODULES_DIR).join(&plan.name))?;
    let mut lock = read_lock(project)?;
    let l = Locked {
        source: plan.source,
        version: plan.version,
        commit: plan.commit,
        sha256,
    };
    lock.insert(plan.name, l.clone());
    write_lock(project, &lock)?;
    Ok(l)
}

/// `vxs install` : installe exactement ce que dit `vxs.lock`. Rend, pour
/// chaque module, s'il a fallu le (ré)installer.
pub fn install(project: &Path) -> Result<Vec<(String, bool)>> {
    let lock = read_lock(project)?;
    if lock.is_empty() {
        return Err(err(format!(
            "pas de {LOCK} dans ce dossier (ajoutez un module avec vxs add)"
        )));
    }
    let mut done = Vec::new();
    for (name, l) in &lock {
        let dir = project.join(MODULES_DIR).join(name);
        if dir.exists() && digest(&dir)? == l.sha256 {
            done.push((name.clone(), false));
            continue;
        }
        let tmp = temp()?;
        let commit = fetch(&l.source, Some(&l.commit), &tmp.0)?;
        let sha = digest(&tmp.0)?;
        if commit != l.commit || sha != l.sha256 {
            return Err(err(format!(
                "{name} : le contenu téléchargé ne correspond pas à {LOCK} (commit {commit}, empreinte {sha}) : installation refusée"
            )));
        }
        install_dir(&tmp.0, &dir)?;
        done.push((name.clone(), true));
    }
    Ok(done)
}

/// `vxs remove nom`.
pub fn remove(project: &Path, name: &str) -> Result<()> {
    let mut lock = read_lock(project)?;
    if lock.remove(name).is_none() {
        return Err(err(format!("module `{name}` absent de {LOCK}")));
    }
    let dir = project.join(MODULES_DIR).join(name);
    no_link(&dir)?;
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| err(format!("{} : {e}", dir.display())))?;
    }
    write_lock(project, &lock)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs() {
        let (s, v, n) = parse_spec("https://github.com/ana/vxs-outils.git@v1.2").unwrap();
        assert_eq!(
            (s.as_str(), v.as_deref(), n.as_str()),
            (
                "https://github.com/ana/vxs-outils.git",
                Some("v1.2"),
                "outils"
            )
        );
        let (s, v, n) = parse_spec("git@github.com:ana/web.tools").unwrap();
        assert_eq!(
            (s.as_str(), v, n.as_str()),
            ("git@github.com:ana/web.tools", None, "web-tools")
        );
        let (_, v, n) = parse_spec(r"C:\Users\ana\vxs-salut@v1").unwrap();
        assert_eq!((v.as_deref(), n.as_str()), (Some("v1"), "salut"));
        assert!(parse_spec("ext::sh -c touch% /tmp/x").is_err());
        assert!(parse_spec("--upload-pack=x").is_err());
        assert!(parse_spec("https://h/x@-n").is_err());
    }
}
