//! Commandes intégrées qui touchent aux fichiers. Chacune :
//! 1. vérifie la permission (`fs.read` / `fs.write`) ;
//! 2. passe par `Interpreter::act`, donc respecte `--dry-run` et le journal.
//!
//! Par sécurité, rien n'est écrasé sans `--force`, `rm` refuse les
//! dossiers sans `--recursive`, et `/` ou le dossier personnel ne peuvent
//! pas être supprimés.

use crate::builtins::{max_args, split, to_path, BArg};
use crate::error::{ErrorKind, Result, VxsError};
use crate::interpreter::Interpreter;
use crate::permissions::resolve;
use crate::value::Value;
use std::path::{Path, PathBuf};

/// Verrou de la corbeille (partagée avec les tâches de `each --parallel`).
fn lock(
    t: &std::sync::Mutex<crate::trash::Trash>,
) -> std::sync::MutexGuard<'_, crate::trash::Trash> {
    t.lock().unwrap_or_else(|e| e.into_inner())
}

fn io(path: &Path, e: std::io::Error) -> VxsError {
    crate::error::io_error(path, &e)
}

/// Copie ou déplacement refusé : accuse le bon côté (la source se lit,
/// c'est donc la destination qui manque ou est protégée).
fn io2(src: &Path, dst: &Path, e: std::io::Error) -> VxsError {
    use std::io::ErrorKind as K;
    let dst_side = match e.kind() {
        K::PermissionDenied => std::fs::File::open(src).is_ok() || src.is_dir(),
        K::NotFound => src.symlink_metadata().is_ok(),
        _ => false,
    };
    if !dst_side {
        return io(src, e);
    }
    let parent = dst.parent().filter(|p| !p.as_os_str().is_empty());
    match (e.kind(), parent) {
        (K::NotFound, Some(p)) if !p.exists() => VxsError::new(
            ErrorKind::Io,
            format!(
                "{} : le dossier de destination {} n'existe pas (créez-le avec mkdir --parents)",
                dst.display(),
                p.display()
            ),
        ),
        (K::PermissionDenied, Some(p)) => {
            let mut err = io(p, e);
            err.message = format!("{} : écriture refusée — {}", dst.display(), err.message);
            err
        }
        _ => io(dst, e),
    }
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn paths(
    it: &Interpreter,
    cmd: &str,
    vals: &[(Value, crate::error::Span)],
) -> Result<Vec<PathBuf>> {
    if vals.is_empty() {
        return Err(VxsError::new(
            ErrorKind::Syntax,
            format!("`{cmd}` attend au moins un chemin"),
        ));
    }
    vals.iter().map(|(v, sp)| to_path(it, v, *sp)).collect()
}

/// `mkdir chemin… [--parents]`
pub fn mkdir(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("mkdir", args, &["parents"])?;
    let parents = flags.iter().any(|f| f == "parents");
    for p in paths(it, "mkdir", &vals)? {
        it.check_write(&p)?;
        it.act("mkdir", &[s(&p)], |it| {
            // dossiers qui n'existent pas encore : `vxs undo` les retirera
            // s'ils n'ont pas changé. Enregistrés du plus profond au plus
            // haut : l'annulation (à rebours) compare d'abord le plus haut,
            // tel qu'il était juste après sa création
            let new_dirs: Vec<PathBuf> = p
                .ancestors()
                .take_while(|a| !a.as_os_str().is_empty() && a.symlink_metadata().is_err())
                .map(Path::to_path_buf)
                .collect();
            let r = if parents {
                std::fs::create_dir_all(&p)
            } else {
                std::fs::create_dir(&p)
            };
            r.map_err(|e| {
                let missing_parent = e.kind() == std::io::ErrorKind::NotFound && !parents;
                let mut err = io(&p, e);
                if missing_parent {
                    err.message += " : ajoutez --parents pour créer aussi les dossiers parents";
                }
                err
            })?;
            if let Some(t) = it.trash.clone() {
                let cwd = it.cwd.clone();
                for d in &new_dirs {
                    lock(&t).created(d, &cwd)?;
                }
            }
            Ok(Value::Nothing)
        })?;
    }
    Ok(Value::Nothing)
}

/// `rm chemin… [--recursive]`
pub fn rm(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("rm", args, &["recursive"])?;
    let recursive = flags.iter().any(|f| f == "recursive");
    for p in paths(it, "rm", &vals)? {
        let real = resolve(&p);
        if real.parent().is_none() || real == resolve(&it.home) {
            return Err(VxsError::new(
                ErrorKind::Permission,
                format!("refusé : suppression de {} interdite", real.display()),
            ));
        }
        it.check_write(&p)?;
        let meta = p.symlink_metadata().map_err(|e| io(&p, e))?;
        if meta.is_dir() && !recursive {
            return Err(VxsError::new(
                ErrorKind::Io,
                format!("{} est un dossier : ajoutez --recursive", p.display()),
            ));
        }
        it.act("rm", &[s(&p)], |it| {
            // avec la corbeille : déplacé, pour `vxs undo`
            if let Some(t) = it.trash.clone() {
                let cwd = it.cwd.clone();
                return lock(&t).remove(&p, &cwd).map(|_| Value::Nothing);
            }
            let r = if meta.is_dir() {
                std::fs::remove_dir_all(&p)
            } else {
                std::fs::remove_file(&p)
            };
            r.map_err(|e| io(&p, e)).map(|_| Value::Nothing)
        })?;
    }
    Ok(Value::Nothing)
}

/// Destination finale : si `dst` est un dossier existant, `dst/nom`.
fn target(src: &Path, dst: &Path) -> Result<PathBuf> {
    if dst.is_dir() {
        let name = src.file_name().ok_or_else(|| {
            VxsError::new(ErrorKind::Io, format!("{} n'a pas de nom", src.display()))
        })?;
        Ok(dst.join(name))
    } else {
        Ok(dst.to_path_buf())
    }
}

fn copy_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    let meta = src.symlink_metadata()?;
    if meta.is_dir() {
        std::fs::create_dir(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            copy_recursive(&entry.path(), &dst.join(entry.file_name()))?;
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

fn src_dst(
    it: &mut Interpreter,
    cmd: &str,
    args: Vec<BArg>,
    extra: &[&str],
) -> Result<(PathBuf, PathBuf, Vec<String>)> {
    let mut allowed = vec!["force"];
    allowed.extend_from_slice(extra);
    let (vals, flags) = split(cmd, args, &allowed)?;
    if vals.len() != 2 {
        return Err(VxsError::new(
            ErrorKind::Syntax,
            format!("usage : {cmd} source destination"),
        ));
    }
    let src = to_path(it, &vals[0].0, vals[0].1)?;
    let dst = to_path(it, &vals[1].0, vals[1].1)?;
    // `mv x ./archives/` : le `/` final veut dire « dans le dossier » ; s'il
    // n'existe pas, erreur (sans `/`, le fichier serait renommé `archives`)
    let raw = vals[1].0.to_string();
    if (raw.ends_with('/') || raw.ends_with('\\')) && !dst.is_dir() {
        return Err(VxsError::at(
            ErrorKind::Io,
            format!(
                "le dossier {} n'existe pas : créez-le d'abord (mkdir {} --parents)",
                dst.display(),
                raw
            ),
            vals[1].1,
        ));
    }
    let dst = target(&src, &dst)?;
    if dst.symlink_metadata().is_ok() && !flags.iter().any(|f| f == "force") {
        return Err(VxsError::new(
            ErrorKind::Io,
            format!(
                "{} existe déjà : ajoutez --force pour l'écraser",
                dst.display()
            ),
        ));
    }
    Ok((src, dst, flags))
}

/// `cp source destination [--recursive] [--force]`
pub fn cp(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (src, dst, flags) = src_dst(it, "cp", args, &["recursive"])?;
    it.check_read(&src)?;
    it.check_write(&dst)?;
    let meta = src.symlink_metadata().map_err(|e| io(&src, e))?;
    if meta.is_dir() && !flags.iter().any(|f| f == "recursive") {
        return Err(VxsError::new(
            ErrorKind::Io,
            format!("{} est un dossier : ajoutez --recursive", src.display()),
        ));
    }
    it.act("cp", &[s(&src), s(&dst)], |it| {
        let trash = it.trash.clone();
        let cwd = it.cwd.clone();
        // un fichier écrasé est réécrit sur place : son ancien contenu est gardé
        let in_place = dst.symlink_metadata().is_ok_and(|m| m.is_file());
        if let Some(t) = &trash {
            lock(t).before_overwrite(&dst, &cwd, true)?;
        }
        if dst.is_dir() {
            std::fs::remove_dir_all(&dst).map_err(|e| io(&dst, e))?;
        }
        copy_recursive(&src, &dst).map_err(|e| io2(&src, &dst, e))?;
        if let Some(t) = &trash {
            if in_place {
                lock(t).written(&dst, &cwd)?;
            } else {
                lock(t).created(&dst, &cwd)?;
            }
        }
        Ok(Value::Nothing)
    })
}

/// `mv source destination [--force]`
pub fn mv(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (src, dst, _) = src_dst(it, "mv", args, &[])?;
    it.check_write(&src)?;
    it.check_write(&dst)?;
    src.symlink_metadata().map_err(|e| io(&src, e))?;
    it.act("mv", &[s(&src), s(&dst)], |it| {
        let Some(t) = it.trash.clone() else {
            return std::fs::rename(&src, &dst)
                .map_err(|e| io2(&src, &dst, e))
                .map(|_| Value::Nothing);
        };
        let cwd = it.cwd.clone();
        let mut t = lock(&t);
        // un fichier écrasé (--force) part dans la corbeille ; s'il ne
        // peut pas l'être, le déplacement n'a pas lieu
        let replaced = dst.symlink_metadata().is_ok_and(|m| !m.is_dir());
        if replaced {
            t.before_overwrite(&dst, &cwd, false)?;
        }
        if let Err(e) = std::fs::rename(&src, &dst) {
            return Err(io2(&src, &dst, e));
        }
        t.moved(&src, &dst, &cwd)?;
        Ok(Value::Nothing)
    })
}

/// `… | save fichier [--append] [--force]` : le texte est écrit tel quel,
/// les autres valeurs en JSON.
pub fn save(it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("save", args, &["append", "force"])?;
    max_args("save", &vals, 1)?;
    let Some((v, sp)) = vals.first() else {
        return Err(VxsError::new(
            ErrorKind::Syntax,
            "usage : … -> save fichier",
        ));
    };
    if matches!(input, Value::Nothing) {
        return Err(VxsError::new(
            ErrorKind::Type,
            "`save` n'a rien reçu : `print` affiche sans rien transmettre ; écrivez \"texte\" -> save fichier (ou \"\" -> save fichier pour un fichier vide)",
        ));
    }
    let p = to_path(it, v, *sp)?;
    let append = flags.iter().any(|f| f == "append");
    if p.exists() && !append && !flags.iter().any(|f| f == "force") {
        return Err(VxsError::new(
            ErrorKind::Io,
            format!("{} existe déjà : ajoutez --force ou --append", p.display()),
        ));
    }
    it.check_write(&p)?;
    let text = match input {
        // un secret réapparu dans un texte (sortie d'un programme) n'est
        // pas écrit en clair (audit, secrets-03)
        Value::String(t) => crate::value::mask(&t).into_owned(),
        Value::Nothing => String::new(),
        // format choisi d'après l'extension (.csv, .yaml, .toml…), JSON sinon
        other => {
            let fmt = p
                .extension()
                .and_then(|e| crate::formats::for_extension(&e.to_string_lossy()))
                .unwrap_or("json");
            crate::value::mask(&crate::formats::encode(fmt, &other)?).into_owned()
        }
    };
    let label = if append { "save --append" } else { "save" };
    it.act(label, &[s(&p)], |it| {
        use std::io::Write;
        let trash = it.trash.clone();
        let cwd = it.cwd.clone();
        let existed = p.symlink_metadata().is_ok();
        let before = p.metadata().map_or(0, |m| m.len());
        if let (Some(t), true, false) = (&trash, existed, append) {
            lock(t).before_overwrite(&p, &cwd, true)?;
        }
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .append(append)
            .truncate(!append)
            .open(&p)
            .map_err(|e| io(&p, e))?;
        f.write_all(text.as_bytes()).map_err(|e| io(&p, e))?;
        drop(f);
        if let Some(t) = &trash {
            match (existed, append) {
                (false, _) => lock(t).created(&p, &cwd)?,
                (true, true) => lock(t).appended(&p, before, &cwd)?,
                (true, false) => lock(t).written(&p, &cwd)?,
            }
        }
        Ok(Value::Nothing)
    })
}

/// `open fichier [--raw]` : `.json` est décodé, le reste donne du texte.
pub fn open(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("open", args, &["raw"])?;
    max_args("open", &vals, 1)?;
    let Some((v, sp)) = vals.first() else {
        return Err(VxsError::new(ErrorKind::Syntax, "usage : open fichier"));
    };
    let p = to_path(it, v, *sp)?;
    it.check_read(&p)?;
    let bytes = std::fs::read(&p).map_err(|e| io(&p, e))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let fmt = p
        .extension()
        .and_then(|e| crate::formats::for_extension(&e.to_string_lossy()));
    if let (Some(fmt), false) = (fmt, flags.iter().any(|f| f == "raw")) {
        return crate::formats::decode(fmt, &text).map_err(|e| VxsError {
            message: format!("{} : {}", p.display(), e.message),
            ..e
        });
    }
    Ok(Value::String(text))
}
