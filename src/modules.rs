//! Modules : où trouver le fichier d'un `use`, et exécutables autonomes
//! (`vxs build`).
//!
//! `use ./outils.vxs` désigne un fichier ; `use nom` (un nom seul) désigne
//! un module installé par `vxs add`, rangé dans `vxs_modules/nom/` du
//! projet (cherché dans le dossier du script puis ses parents).
//!
//! `vxs build script.vxs` produit une copie de l'exécutable `vxs` à la fin
//! de laquelle sont ajoutés le script et tous les modules qu'il importe.
//! Au lancement, l'exécutable trouve ce contenu et l'exécute : aucun fichier
//! n'est extrait sur le disque.

use crate::error::{ErrorKind, Result, VxsError};
use crate::{parser, permissions};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Dossier des modules installés, dans un projet.
pub const MODULES_DIR: &str = "vxs_modules";

/// Vrai pour `use nom` (module installé) plutôt qu'un chemin.
pub fn is_package_name(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 64
        && path
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        && path.starts_with(|c: char| c.is_ascii_alphanumeric())
}

/// Fichier d'entrée d'un module installé : `nom.vxs`, sinon `mod.vxs`.
pub fn package_entry(dir: &Path, name: &str, exists: &dyn Fn(&Path) -> bool) -> PathBuf {
    let main = dir.join(format!("{name}.vxs"));
    if exists(&main) {
        return main;
    }
    let m = dir.join("mod.vxs");
    if exists(&m) {
        return m;
    }
    main
}

/// Fichier désigné par `use path`, depuis le dossier `base`.
pub fn resolve_use(
    path: &str,
    base: &Path,
    home: &Path,
    exists: &dyn Fn(&Path) -> bool,
) -> PathBuf {
    if !is_package_name(path) {
        return permissions::expand(path, base, home);
    }
    let mut dir = Some(base);
    while let Some(d) = dir {
        let p = d.join(MODULES_DIR).join(path);
        let entry = package_entry(&p, path, exists);
        if exists(&entry) {
            return entry;
        }
        dir = d.parent();
    }
    // absent : le message d'erreur montrera où il était attendu
    base.join(MODULES_DIR)
        .join(path)
        .join(format!("{path}.vxs"))
}

/// Message d'aide quand un module installé est introuvable.
pub fn missing_hint(path: &str) -> String {
    if is_package_name(path) {
        " (module non installé : `vxs add <dépôt git>` ou `vxs install`)".to_string()
    } else {
        String::new()
    }
}

/// Script et modules importés, chemins absolus → contenu.
pub fn collect(script: &Path, home: &Path) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![script.to_path_buf()];
    while let Some(p) = todo.pop() {
        let key = permissions::resolve(&p);
        if out.contains_key(&key) {
            continue;
        }
        let bytes = std::fs::read(&p).map_err(|e| {
            VxsError::new(
                ErrorKind::Io,
                format!("impossible de lire {} : {e}", p.display()),
            )
        })?;
        let src = String::from_utf8_lossy(&bytes).into_owned();
        let (_, body) = permissions::extract_needs(&src);
        let program = parser::parse(&body).map_err(|e| VxsError {
            message: e.render(&src, &p.display().to_string()),
            ..e
        })?;
        let dir = key.parent().unwrap_or(Path::new("/")).to_path_buf();
        for st in &program.stmts {
            if let crate::ast::Stmt::Use { path, .. } = st {
                todo.push(resolve_use(path, &dir, home, &|q| q.exists()));
            }
        }
        out.insert(key, bytes);
    }
    Ok(out)
}

// ------------------------------------------------------ exécutable autonome

const MAGIC: &[u8; 8] = b"VXSBLD01";

/// Contenu embarqué dans un exécutable produit par `vxs build`.
pub struct Embedded {
    /// Nom du script (messages d'erreur, audit).
    pub name: String,
    /// Dossier du script lors de la construction (clé des modules).
    pub dir: PathBuf,
    pub script: String,
    pub files: BTreeMap<PathBuf, Vec<u8>>,
}

/// Lit le contenu embarqué de l'exécutable courant, s'il y en a un.
/// Seuls les 16 derniers octets sont lus au démarrage d'un `vxs` ordinaire.
pub fn embedded() -> Option<Embedded> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(std::env::current_exe().ok()?).ok()?;
    let len = f.seek(SeekFrom::End(0)).ok()?;
    let mut tail = [0u8; 16];
    f.seek(SeekFrom::Start(len.checked_sub(16)?)).ok()?;
    f.read_exact(&mut tail).ok()?;
    if &tail[8..] != MAGIC {
        return None;
    }
    let n = u64::from_le_bytes(tail[..8].try_into().ok()?);
    f.seek(SeekFrom::Start(len.checked_sub(16)?.checked_sub(n)?))
        .ok()?;
    let mut payload = vec![0u8; usize::try_from(n).ok()?];
    f.read_exact(&mut payload).ok()?;
    decode(&payload)
}

/// Sépare l'exécutable de son contenu embarqué.
fn split_payload(data: &[u8]) -> Option<(&[u8], &[u8])> {
    if data.len() < 16 || &data[data.len() - 8..] != MAGIC {
        return None;
    }
    let n = u64::from_le_bytes(data[data.len() - 16..data.len() - 8].try_into().ok()?) as usize;
    let start = data.len().checked_sub(16)?.checked_sub(n)?;
    Some((&data[..start], &data[start..data.len() - 16]))
}

fn decode(payload: &[u8]) -> Option<Embedded> {
    let v: serde_json::Value = serde_json::from_slice(payload).ok()?;
    let hex = |s: &str| -> Option<Vec<u8>> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
            .collect()
    };
    let mut files = BTreeMap::new();
    for f in v["files"].as_array()? {
        files.insert(
            PathBuf::from(f["path"].as_str()?),
            hex(f["data"].as_str()?)?,
        );
    }
    let main = PathBuf::from(v["main"].as_str()?);
    let script = String::from_utf8_lossy(files.get(&main)?).into_owned();
    Some(Embedded {
        name: v["name"].as_str()?.to_string(),
        dir: main.parent()?.to_path_buf(),
        script,
        files,
    })
}

/// `vxs build script.vxs [-o sortie]` : écrit l'exécutable, rend son chemin.
pub fn build(script: &Path, out: Option<&Path>, home: &Path) -> Result<(PathBuf, usize)> {
    let files = collect(script, home)?;
    let main = permissions::resolve(script);
    let name = script
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "script.vxs".into());
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let payload = serde_json::json!({
        "name": name,
        "main": main.display().to_string(),
        "files": files.iter().map(|(p, b)| serde_json::json!({
            "path": p.display().to_string(), "data": hex(b)
        })).collect::<Vec<_>>(),
    })
    .to_string();
    let exe = std::env::current_exe()
        .map_err(|e| VxsError::new(ErrorKind::Io, format!("exécutable vxs introuvable : {e}")))?;
    let data = std::fs::read(&exe)
        .map_err(|e| VxsError::new(ErrorKind::Io, format!("lecture de {} : {e}", exe.display())))?;
    // un exécutable déjà construit ne garde que la partie vxs
    let base = split_payload(&data).map_or(&data[..], |(b, _)| b);
    let out = match out {
        Some(o) => o.to_path_buf(),
        None => {
            let stem = script.file_stem().unwrap_or_default().to_string_lossy();
            PathBuf::from(format!("{stem}{}", std::env::consts::EXE_SUFFIX))
        }
    };
    if permissions::resolve(&out) == permissions::resolve(script) {
        return Err(VxsError::new(
            ErrorKind::User,
            "la sortie remplacerait le script : choisissez un autre nom avec -o",
        ));
    }
    let mut bytes = Vec::with_capacity(base.len() + payload.len() + 16);
    bytes.extend_from_slice(base);
    bytes.extend_from_slice(payload.as_bytes());
    bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    bytes.extend_from_slice(MAGIC);
    std::fs::write(&out, &bytes).map_err(|e| {
        VxsError::new(
            ErrorKind::Io,
            format!("écriture de {} : {e}", out.display()),
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755));
    }
    Ok((out, files.len() - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_round_trip() {
        let payload = br#"{"name":"a.vxs","main":"/x/a.vxs","files":[{"path":"/x/a.vxs","data":"7072696e742031"}]}"#;
        let mut data = b"ELF...".to_vec();
        data.extend_from_slice(payload);
        data.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        data.extend_from_slice(MAGIC);
        let (exe, p) = split_payload(&data).unwrap();
        assert_eq!(exe, b"ELF...");
        let e = decode(p).unwrap();
        assert_eq!(e.script, "print 1");
        assert_eq!(e.dir, PathBuf::from("/x"));
        assert!(split_payload(b"pas un exe construit").is_none());
    }

    #[test]
    fn package_names() {
        assert!(is_package_name("outils-web"));
        assert!(!is_package_name("./outils.vxs"));
        assert!(!is_package_name("Outils"));
        assert!(!is_package_name("../x"));
        assert!(!is_package_name("-x"));
    }
}
