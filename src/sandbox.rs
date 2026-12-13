//! Confinement des programmes externes par le noyau Linux (Landlock).
//!
//! Sans confinement, `needs:` ne contrôle que ce que fait VXS lui-même :
//! un programme autorisé (`proc.exec [git]`) pourrait lire `~/.ssh` ou
//! ouvrir une connexion réseau. Avec Landlock, le noyau applique au
//! programme lancé les mêmes limites que celles du script :
//!
//! - fichiers : lecture/exécution des dossiers système, plus les chemins
//!   `fs.read` (lecture) et `fs.write` (lecture et écriture) ;
//! - réseau : connexions et écoutes TCP interdites sauf `net.all`.
//!
//! Limites connues : Landlock ne filtre pas l'UDP ni les sockets Unix.
//! Sur un noyau sans Landlock, ou hors de Linux (Windows), le confinement
//! est inactif et un avertissement est affiché (voir la commande `sandbox`).

use std::sync::atomic::{AtomicBool, Ordering};

static WARNED: AtomicBool = AtomicBool::new(false);

fn warn_once(msg: &str) {
    if !WARNED.swap(true, Ordering::Relaxed) {
        eprintln!("vxs : avertissement : {msg}");
    }
}

/// État du confinement, pour la commande `sandbox` :
/// (fichiers confinés, réseau confiné, version de Landlock).
pub fn status() -> (bool, bool, Option<i32>) {
    let abi = abi_version();
    (abi.is_some(), abi.is_some_and(|v| v >= 4), abi)
}

#[cfg(target_os = "linux")]
pub use linux::{abi_version, confine};

/// Limite la mémoire virtuelle d'un programme externe (`needs: memory …`).
#[cfg(target_os = "linux")]
pub fn limit_memory(cmd: &mut std::process::Command, bytes: u64) {
    use std::os::unix::process::CommandExt;
    unsafe {
        cmd.pre_exec(move || {
            let lim = libc::rlimit {
                rlim_cur: bytes as libc::rlim_t,
                rlim_max: bytes as libc::rlim_t,
            };
            if libc::setrlimit(libc::RLIMIT_AS, &lim) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

#[cfg(not(target_os = "linux"))]
pub fn limit_memory(_cmd: &mut std::process::Command, _bytes: u64) {
    warn_once("`memory` (needs) n'est appliqué que sous Linux");
}

#[cfg(not(target_os = "linux"))]
pub fn abi_version() -> Option<i32> {
    None
}

/// Hors de Linux : pas de confinement noyau, seulement les vérifications de VXS.
#[cfg(not(target_os = "linux"))]
pub fn confine(
    _cmd: &mut std::process::Command,
    policy: &crate::permissions::Policy,
    _cwd: &std::path::Path,
) -> crate::error::Result<()> {
    if !policy.is_unrestricted() {
        warn_once("pas de confinement noyau sur ce système : les programmes externes ne sont pas confinés");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
mod linux {
    use super::warn_once;
    use crate::error::{ErrorKind, Result, VxsError};
    use crate::permissions::{Capability, Policy};
    use landlock::{
        Access, AccessFs, AccessNet, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset,
        RulesetAttr, RulesetCreated, RulesetCreatedAttr, ABI,
    };
    use std::path::Path;

    /// Dossiers système lisibles et exécutables par tout programme confiné.
    const SYSTEM_READ: &[&str] = &[
        "/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", "/etc", "/opt", "/proc", "/sys",
        "/dev", "/run",
    ];
    /// Fichiers spéciaux accessibles en écriture.
    const SYSTEM_WRITE: &[&str] = &[
        "/dev/null",
        "/dev/zero",
        "/dev/tty",
        "/dev/pts",
        "/dev/urandom",
        "/dev/random",
    ];

    const TARGET_ABI: ABI = ABI::V4;

    /// Version de Landlock fournie par le noyau (`None` si absent).
    pub fn abi_version() -> Option<i32> {
        // LANDLOCK_CREATE_RULESET_VERSION = 1
        let v = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                std::ptr::null::<u8>(),
                0usize,
                1u32,
            )
        };
        (v > 0).then_some(v as i32)
    }

    fn ll_err(e: impl std::fmt::Display) -> VxsError {
        VxsError::new(
            ErrorKind::Permission,
            format!("confinement impossible : {e}"),
        )
    }

    /// Construit les règles Landlock correspondant à la politique.
    /// `None` : rien à confiner (politique sans restriction).
    pub fn build(policy: &Policy) -> Result<Option<RulesetCreated>> {
        if policy.is_unrestricted() {
            return Ok(None);
        }
        let caps = policy.capabilities();
        let net_allowed = caps.iter().any(|c| matches!(c, Capability::NetAll));
        let read = AccessFs::from_read(TARGET_ABI);
        let all = AccessFs::from_all(TARGET_ABI);

        let mut rs = Ruleset::default()
            .set_compatibility(CompatLevel::BestEffort)
            .handle_access(all)
            .map_err(ll_err)?;
        if !net_allowed {
            rs = rs
                .handle_access(AccessNet::from_all(TARGET_ABI))
                .map_err(ll_err)?;
        }
        let mut created = rs.create().map_err(ll_err)?;
        let add = |created: RulesetCreated, path: &Path, access| -> Result<RulesetCreated> {
            match PathFd::new(path) {
                Ok(fd) => created
                    .add_rule(PathBeneath::new(fd, access))
                    .map_err(ll_err),
                Err(_) => Ok(created), // chemin absent : ignoré
            }
        };
        for p in SYSTEM_READ {
            created = add(created, Path::new(p), read)?;
        }
        for p in SYSTEM_WRITE {
            created = add(created, Path::new(p), all & !AccessFs::Execute)?;
        }
        for c in caps {
            created = match c {
                Capability::FsRead(p) => add(created, p, read)?,
                Capability::FsWrite(p) => add(created, p, all)?,
                _ => created,
            };
        }
        Ok(Some(created))
    }

    /// Applique le confinement au programme qui va être lancé.
    pub fn confine(cmd: &mut std::process::Command, policy: &Policy, _cwd: &Path) -> Result<()> {
        let Some(ruleset) = build(policy)? else {
            return Ok(());
        };
        match abi_version() {
            None => warn_once("Landlock est absent de ce noyau : les programmes externes ne sont pas confinés"),
            Some(v) if v < 4 && !policy.capabilities().contains(&Capability::NetAll) => warn_once(
                "ce noyau ne permet pas de confiner le réseau (Landlock < v4) : net.none n'est pas appliqué aux programmes externes",
            ),
            _ => {}
        }
        let mut slot = Some(ruleset);
        unsafe {
            use std::os::unix::process::CommandExt;
            // Exécuté dans le processus enfant, entre fork et exec.
            cmd.pre_exec(move || {
                if let Some(rs) = slot.take() {
                    rs.restrict_self()
                        .map_err(|e| std::io::Error::other(e.to_string()))?;
                }
                Ok(())
            });
        }
        Ok(())
    }
}
