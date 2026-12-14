//! Différences entre systèmes (Linux, Windows) regroupées en un seul endroit.

use std::path::{Path, PathBuf};

/// Dossier personnel : `$HOME`, ou `%USERPROFILE%` sous Windows.
pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| {
            if cfg!(windows) {
                std::env::var_os("USERPROFILE")
            } else {
                None
            }
        })
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }))
}

/// Dossier des données d'état de VXS (historique, journal) :
/// `$XDG_STATE_HOME/vxs` ou `~/.local/state/vxs` sous Linux,
/// `%LOCALAPPDATA%\vxs` sous Windows.
pub fn state_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("vxs"));
    }
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(base.join("vxs"))
}

/// Dossier de configuration : `$XDG_CONFIG_HOME/vxs` ou `~/.config/vxs`
/// sous Linux, `%APPDATA%\\vxs` sous Windows.
pub fn config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("vxs"));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("vxs"))
}

/// Sous Windows, `canonicalize` renvoie `\\?\C:\…` : on retire ce préfixe
/// pour afficher et comparer des chemins ordinaires.
pub fn strip_verbatim(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            if !rest.starts_with("UNC") {
                return PathBuf::from(rest.to_string());
            }
        }
    }
    p
}

/// Vrai si `p` est un fichier exécutable. Sous Windows, essaie aussi les
/// extensions de `%PATHEXT%` (`.exe`, `.bat`, `.cmd`…).
pub fn find_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        if p.is_file() {
            return true;
        }
        let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        exts.split(';').filter(|e| !e.is_empty()).any(|e| {
            let mut s = p.as_os_str().to_owned();
            s.push(e);
            Path::new(&s).is_file()
        })
    }
}

/// Nom de commande tel qu'on le tape, à partir d'un nom de fichier
/// (`git.exe` → `git` sous Windows).
pub fn command_name(file: &str) -> String {
    if cfg!(windows) {
        let lower = file.to_ascii_lowercase();
        for ext in [".exe", ".bat", ".cmd", ".com"] {
            if lower.ends_with(ext) {
                return file[..file.len() - ext.len()].to_string();
            }
        }
    }
    file.to_string()
}

/// Espace disque du volume qui contient `path` : (total, libre) en octets.
#[cfg(target_os = "linux")]
pub fn disk_space(path: &Path) -> std::io::Result<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    // SAFETY : `c` est une chaîne C valide et `st` une zone mémoire réservée.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let block = st.f_frsize as u64;
    Ok((st.f_blocks as u64 * block, st.f_bavail as u64 * block))
}

#[cfg(windows)]
pub fn disk_space(path: &Path) -> std::io::Result<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let (mut free, mut total, mut _all_free) = (0u64, 0u64, 0u64);
    // SAFETY : `wide` se termine par 0 ; les pointeurs visent des u64 valides.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, &mut _all_free) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok((total, free))
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn disk_space(_path: &Path) -> std::io::Result<(u64, u64)> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "non disponible sur ce système",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_is_absolute() {
        assert!(home_dir().is_absolute());
    }

    #[test]
    fn command_names() {
        assert_eq!(command_name("ls"), "ls");
        if cfg!(windows) {
            assert_eq!(command_name("git.EXE"), "git");
        }
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_prefix_removed() {
        assert_eq!(
            strip_verbatim(PathBuf::from(r"\\?\C:\a")),
            PathBuf::from(r"C:\a")
        );
    }
}
