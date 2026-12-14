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
//! En plus, un filtre **seccomp** (Linux x86_64 et arm64) interdit au
//! programme les appels système qui permettraient de sortir du cadre
//! (ptrace, modules du noyau, mount, bpf, io_uring…) et, sans droit
//! réseau, toute socket Internet (TCP **et UDP**, que Landlock ne filtre pas).
//!
//! Sous Windows, le programme est créé suspendu, placé dans un **Job
//! Object** (limite mémoire de `needs`, interface restreinte), puis relancé.
//! Les fichiers et le réseau n'y sont pas confinés par le noyau.
//!
//! Limites connues : les sockets Unix restent permises. Sur un noyau sans
//! Landlock, le confinement des fichiers est inactif et un avertissement
//! est affiché (voir la commande `sandbox`).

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
    (
        abi.is_some(),
        abi.is_some_and(|v| v >= 4) || seccomp_active(),
        abi,
    )
}

/// Vrai si les appels système des programmes confinés sont filtrés (seccomp).
pub fn seccomp_active() -> bool {
    #[cfg(target_os = "linux")]
    {
        seccomp::program(false).is_some()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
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

/// Sous Windows, la limite mémoire est appliquée par le Job Object.
#[cfg(windows)]
pub fn limit_memory(_cmd: &mut std::process::Command, _bytes: u64) {}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn limit_memory(_cmd: &mut std::process::Command, _bytes: u64) {
    warn_once("`memory` (needs) n'est appliqué que sous Linux et Windows");
}

#[cfg(not(target_os = "linux"))]
pub fn abi_version() -> Option<i32> {
    None
}

/// Hors de Linux et de Windows : pas de confinement noyau.
#[cfg(not(any(target_os = "linux", windows)))]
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

/// Après le lancement : rien à faire hors de Windows.
#[cfg(not(windows))]
pub fn after_spawn(
    _child: &std::process::Child,
    _policy: &crate::permissions::Policy,
) -> crate::error::Result<()> {
    Ok(())
}

#[cfg(windows)]
pub use windows::{after_spawn, confine};

/// Windows : Job Object. Le programme est créé suspendu (il ne peut rien
/// lancer avant d'être enfermé), placé dans le Job, puis relancé.
#[cfg(windows)]
mod windows {
    use crate::error::{ErrorKind, Result, VxsError};
    use crate::permissions::Policy;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicUIRestrictions,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
        JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS,
        JOB_OBJECT_UILIMIT_EXITWINDOWS, JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES,
        JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
        JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    use windows_sys::Win32::System::Threading::{
        OpenThread, ResumeThread, CREATE_SUSPENDED, THREAD_SUSPEND_RESUME,
    };

    fn err(what: &str) -> VxsError {
        VxsError::new(
            ErrorKind::Permission,
            format!(
                "confinement impossible ({what}) : {}",
                std::io::Error::last_os_error()
            ),
        )
    }

    /// Avant le lancement : le programme démarre suspendu.
    pub fn confine(
        cmd: &mut std::process::Command,
        policy: &Policy,
        _cwd: &std::path::Path,
    ) -> Result<()> {
        if !policy.is_unrestricted() {
            super::warn_once("sous Windows, les programmes externes sont placés dans un Job Object (mémoire, interface) ; leurs fichiers et leur réseau ne sont pas confinés par le noyau");
            cmd.creation_flags(CREATE_SUSPENDED);
        }
        Ok(())
    }

    /// Relance tous les fils d'exécution du processus `pid`.
    unsafe fn resume(pid: u32) -> bool {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut resumed = false;
        let mut ok = Thread32First(snap, &mut entry) != 0;
        while ok {
            if entry.th32OwnerProcessID == pid {
                let t = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                if !t.is_null() {
                    resumed |= ResumeThread(t) != u32::MAX;
                    CloseHandle(t);
                }
            }
            ok = Thread32Next(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
        resumed
    }

    unsafe fn enclose(child: &std::process::Child, policy: &Policy) -> Result<()> {
        let job: HANDLE = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return Err(err("CreateJobObject"));
        }
        let r = (|| {
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
            if let Some(m) = policy.memory_limit() {
                info.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PROCESS_MEMORY;
                info.ProcessMemoryLimit = m as usize;
            }
            if SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) == 0
            {
                return Err(err("limites"));
            }
            let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
                UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                    | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                    | JOB_OBJECT_UILIMIT_EXITWINDOWS
                    | JOB_OBJECT_UILIMIT_GLOBALATOMS
                    | JOB_OBJECT_UILIMIT_HANDLES
                    | JOB_OBJECT_UILIMIT_READCLIPBOARD
                    | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                    | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
            };
            if SetInformationJobObject(
                job,
                JobObjectBasicUIRestrictions,
                &ui as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
            ) == 0
            {
                return Err(err("interface"));
            }
            if AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE) == 0 {
                return Err(err("AssignProcessToJobObject"));
            }
            Ok(())
        })();
        // le Job reste actif tant que le programme y est
        CloseHandle(job);
        r
    }

    /// Après le lancement : enferme le programme dans le Job, puis le relance.
    /// En cas d'échec, le programme (encore suspendu) est arrêté.
    pub fn after_spawn(child: &std::process::Child, policy: &Policy) -> Result<()> {
        if policy.is_unrestricted() {
            return Ok(());
        }
        unsafe {
            enclose(child, policy)?;
            if !resume(child.id()) {
                return Err(err("ResumeThread"));
            }
        }
        Ok(())
    }
}

/// Filtre seccomp-bpf : liste d'appels système interdits (réponse EPERM).
#[cfg(target_os = "linux")]
pub mod seccomp {
    /// Instruction BPF (`struct sock_filter`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct Insn {
        code: u16,
        jt: u8,
        jf: u8,
        k: u32,
    }

    #[repr(C)]
    struct Prog {
        len: u16,
        filter: *const Insn,
    }

    const LD_W_ABS: u16 = 0x20; // BPF_LD | BPF_W | BPF_ABS
    const JEQ_K: u16 = 0x15; // BPF_JMP | BPF_JEQ | BPF_K
    const JSET_K: u16 = 0x45; // BPF_JMP | BPF_JSET | BPF_K
    const RET_K: u16 = 0x06; // BPF_RET | BPF_K
    const RET_ALLOW: u32 = 0x7fff_0000;
    const RET_KILL: u32 = 0x8000_0000;
    const RET_EPERM: u32 = 0x0005_0000 | libc::EPERM as u32;

    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xC000_003E; // AUDIT_ARCH_X86_64
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xC000_00B7; // AUDIT_ARCH_AARCH64

    fn i(code: u16, jt: u8, jf: u8, k: u32) -> Insn {
        Insn { code, jt, jf, k }
    }

    /// Appels système interdits à un programme confiné : ils permettent
    /// d'observer ou modifier d'autres processus, de changer le noyau ou
    /// les montages, ou de contourner les autres filtres (io_uring).
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    pub fn denied() -> Vec<i64> {
        let mut v = vec![
            libc::SYS_ptrace,
            libc::SYS_process_vm_readv,
            libc::SYS_process_vm_writev,
            libc::SYS_kexec_load,
            libc::SYS_kexec_file_load,
            libc::SYS_init_module,
            libc::SYS_finit_module,
            libc::SYS_delete_module,
            libc::SYS_mount,
            libc::SYS_umount2,
            libc::SYS_pivot_root,
            libc::SYS_swapon,
            libc::SYS_swapoff,
            libc::SYS_reboot,
            libc::SYS_bpf,
            libc::SYS_perf_event_open,
            libc::SYS_userfaultfd,
            libc::SYS_keyctl,
            libc::SYS_add_key,
            libc::SYS_request_key,
            libc::SYS_setns,
            libc::SYS_unshare,
            libc::SYS_open_by_handle_at,
            libc::SYS_name_to_handle_at,
            libc::SYS_acct,
            libc::SYS_settimeofday,
            libc::SYS_clock_settime,
            libc::SYS_clock_adjtime,
            libc::SYS_adjtimex,
            libc::SYS_quotactl,
            libc::SYS_syslog,
            libc::SYS_io_uring_setup,
            libc::SYS_io_uring_enter,
            libc::SYS_io_uring_register,
            libc::SYS_open_tree,
            libc::SYS_move_mount,
            libc::SYS_fsopen,
            libc::SYS_fsconfig,
            libc::SYS_fsmount,
            libc::SYS_fspick,
            libc::SYS_mount_setattr,
        ];
        #[cfg(target_arch = "x86_64")]
        v.extend([
            libc::SYS_iopl,
            libc::SYS_ioperm,
            libc::SYS_modify_ldt,
            libc::SYS_uselib,
        ]);
        v
    }

    /// Le programme BPF ; `None` si le noyau ne connaît pas seccomp ou si
    /// l'architecture n'est pas prise en charge.
    pub fn program(net_allowed: bool) -> Option<Vec<Insn>> {
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            let _ = net_allowed;
            None
        }
        #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
        {
            // PR_GET_SECCOMP renvoie -1 (EINVAL) si seccomp est absent
            if unsafe { libc::prctl(libc::PR_GET_SECCOMP) } < 0 {
                return None;
            }
            Some(build(net_allowed))
        }
    }

    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    pub fn build(net_allowed: bool) -> Vec<Insn> {
        let mut p = vec![
            // mauvaise architecture (ex. appels 32 bits) : arrêt du programme
            i(LD_W_ABS, 0, 0, 4),
            i(JEQ_K, 1, 0, ARCH),
            i(RET_K, 0, 0, RET_KILL),
            i(LD_W_ABS, 0, 0, 0),
        ];
        // x86_64 : l'ABI x32 (numéros ≥ 0x40000000) contournerait la liste
        #[cfg(target_arch = "x86_64")]
        p.extend([i(JSET_K, 0, 1, 0x4000_0000), i(RET_K, 0, 0, RET_EPERM)]);
        #[cfg(not(target_arch = "x86_64"))]
        let _ = JSET_K;
        for nr in denied() {
            p.push(i(JEQ_K, 0, 1, nr as u32));
            p.push(i(RET_K, 0, 0, RET_EPERM));
        }
        if !net_allowed {
            // socket(AF_INET | AF_INET6 | AF_PACKET, …) : refusée (TCP et UDP)
            p.extend([
                i(JEQ_K, 0, 8, libc::SYS_socket as u32),
                i(LD_W_ABS, 0, 0, 16), // args[0] (32 bits de poids faible)
                i(JEQ_K, 0, 1, libc::AF_INET as u32),
                i(RET_K, 0, 0, RET_EPERM),
                i(JEQ_K, 0, 1, libc::AF_INET6 as u32),
                i(RET_K, 0, 0, RET_EPERM),
                i(JEQ_K, 0, 1, libc::AF_PACKET as u32),
                i(RET_K, 0, 0, RET_EPERM),
                i(RET_K, 0, 0, RET_ALLOW),
            ]);
        }
        p.push(i(RET_K, 0, 0, RET_ALLOW));
        p
    }

    /// Installe le filtre dans le processus courant (enfant, avant exec).
    /// Sans allocation : utilisable entre fork et exec.
    pub fn install(filter: &[Insn]) -> std::io::Result<()> {
        let prog = Prog {
            len: filter.len() as u16,
            filter: filter.as_ptr(),
        };
        unsafe {
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::prctl(
                libc::PR_SET_SECCOMP,
                libc::SECCOMP_MODE_FILTER,
                &prog as *const Prog,
            ) != 0
            {
                return Err(std::io::Error::last_os_error());
            }
        }
        Ok(())
    }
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
        let net_allowed = policy.capabilities().contains(&Capability::NetAll);
        let filter = super::seccomp::program(net_allowed);
        if filter.is_none() {
            warn_once("seccomp est absent de ce noyau : les appels système des programmes externes ne sont pas filtrés");
        }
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
                // après Landlock : seccomp (aucune allocation ici, entre fork et exec)
                if let Some(f) = &filter {
                    super::seccomp::install(f)?;
                }
                Ok(())
            });
        }
        Ok(())
    }
}
