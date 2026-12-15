//! Contrôle des tâches du REPL : Ctrl-Z suspend le programme au premier
//! plan, `jobs` liste les tâches, `fg` en reprend une au premier plan,
//! `bg` la laisse continuer en arrière-plan.
//!
//! Fonctionnement (Unix, comme bash) : le REPL a son propre groupe de
//! processus et ignore Ctrl-Z ; chaque commande externe lancée au premier
//! plan reçoit son groupe et le terminal. Ctrl-Z arrête ce groupe, VXS le
//! voit, reprend le terminal et range la tâche dans sa table.
//!
//! Seulement dans le REPL interactif : un script n'est jamais suspendu
//! par ce mécanisme. Sous Windows, la console ne sait pas suspendre un
//! programme : `jobs` est vide, `fg` et `bg` l'expliquent.

// Les messages passent par la traduction (sans effet en français).
macro_rules! eprintln { ($($t:tt)*) => { ::std::eprintln!("{}", crate::i18n::tr(&format!($($t)*))) } }

use crate::builtins::BArg;
use crate::error::{ErrorKind, Result, Span, VxsError};
use crate::interpreter::Interpreter;
use crate::value::Value;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Vrai quand le REPL a activé le contrôle des tâches.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::SeqCst)
}

/// Une tâche suspendue ou en arrière-plan.
pub struct Job {
    pub id: usize,
    pub pgid: i32,
    pub command: String,
    pub children: Vec<(String, Child, Span)>,
    pub running: bool,
    /// Réglages du terminal du programme au moment où il a été suspendu.
    #[cfg(unix)]
    modes: Option<libc::termios>,
}

/// Les tâches du REPL ; la dernière est la « tâche courante » (`fg` seul).
#[derive(Default)]
pub struct Table {
    jobs: Vec<Job>,
    warned_exit: bool,
}

impl Table {
    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    fn next_id(&self) -> usize {
        (1..)
            .find(|i| !self.jobs.iter().any(|j| j.id == *i))
            .unwrap_or(1)
    }

    /// Range une tâche suspendue ; renvoie son numéro.
    pub fn add(
        &mut self,
        pgid: i32,
        command: String,
        children: Vec<(String, Child, Span)>,
    ) -> usize {
        let id = self.next_id();
        self.warned_exit = false;
        self.jobs.push(Job {
            id,
            pgid,
            command,
            children,
            running: false,
            #[cfg(unix)]
            modes: sys::terminal_modes(),
        });
        id
    }

    fn take(&mut self, id: Option<usize>) -> Result<Job> {
        let pos = match id {
            Some(n) => self.jobs.iter().position(|j| j.id == n).ok_or_else(|| {
                VxsError::new(
                    ErrorKind::Command,
                    format!("aucune tâche n°{n} (voir `jobs`)"),
                )
            })?,
            None => self.jobs.len().checked_sub(1).ok_or_else(|| {
                VxsError::new(
                    ErrorKind::Command,
                    "aucune tâche (Ctrl-Z suspend un programme)",
                )
            })?,
        };
        Ok(self.jobs.remove(pos))
    }

    /// À la sortie du REPL : la première fois, prévient s'il reste des
    /// tâches suspendues (et renvoie faux) ; ensuite, les termine.
    pub fn may_exit(&mut self) -> bool {
        if self.jobs.iter().any(|j| !j.running) && !self.warned_exit {
            self.warned_exit = true;
            eprintln!(
                "vxs : il reste des tâches suspendues (`jobs` pour les voir) ; `exit` encore pour quitter quand même"
            );
            return false;
        }
        for j in &self.jobs {
            sys::hang_up(j.pgid);
        }
        true
    }

    /// Avant chaque invite : annonce les tâches d'arrière-plan terminées ou
    /// arrêtées (par exemple parce qu'elles voulaient lire le clavier).
    pub fn reap(&mut self) {
        let mut i = 0;
        while i < self.jobs.len() {
            let j = &mut self.jobs[i];
            if j.running {
                let mut done = true;
                let mut failed = None;
                for (name, c, _) in j.children.iter_mut() {
                    match c.try_wait() {
                        Ok(Some(st)) if !st.success() && failed.is_none() => {
                            failed = Some(format!("`{name}` a échoué (code {})", code(&st)));
                        }
                        Ok(Some(_)) => {}
                        _ => done = false,
                    }
                }
                if done {
                    match failed {
                        Some(f) => eprintln!("[{}] terminé : {f}", j.id),
                        None => eprintln!("[{}] terminé  {}", j.id, j.command),
                    }
                    self.jobs.remove(i);
                    continue;
                }
                if j.children.iter().any(|(_, c, _)| sys::stopped(c.id())) {
                    drain(&j.children);
                    j.running = false;
                    eprintln!(
                        "[{}] arrêté  {}  (`fg {}` pour le reprendre)",
                        j.id, j.command, j.id
                    );
                }
            }
            i += 1;
        }
    }
}

fn code(st: &std::process::ExitStatus) -> String {
    st.code().map_or("signal".to_string(), |c| c.to_string())
}

/// Vrai si le programme a été arrêté par Ctrl-C.
pub fn by_ctrl_c(st: &std::process::ExitStatus) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        st.signal() == Some(libc::SIGINT)
    }
    #[cfg(not(unix))]
    {
        let _ = st;
        false
    }
}

/// Consomme les avis d'arrêt en attente (un par processus du groupe).
fn drain(children: &[(String, Child, Span)]) {
    for (_, c, _) in children {
        sys::stopped(c.id());
    }
}

/// Vrai si l'un des programmes vient d'être suspendu (Ctrl-Z) ; les avis
/// des autres membres du groupe sont alors consommés.
pub fn any_stopped(children: &[(String, Child, Span)], done: &[bool]) -> bool {
    let hit = children
        .iter()
        .zip(done)
        .any(|((_, c, _), d)| !d && sys::stopped(c.id()));
    if hit {
        drain(children);
    }
    hit
}

/// Comme [`any_stopped`], pour un seul programme.
pub fn any_stopped_one(child: &Child) -> bool {
    sys::stopped(child.id())
}

pub use sys::{enable, prepare, set_group, take_terminal};

/// Le programme suspendu est rangé dans la table, VXS reprend la main.
pub fn suspend(
    it: &mut Interpreter,
    pgid: i32,
    command: String,
    children: Vec<(String, Child, Span)>,
) -> Value {
    let modes = sys::terminal_modes();
    take_terminal();
    let id = it.jobs.add(pgid, command.clone(), children);
    #[cfg(unix)]
    if let Some(j) = it.jobs.jobs.last_mut() {
        j.modes = modes;
    }
    #[cfg(not(unix))]
    let _ = modes;
    eprintln!(
        "\n[{id}] suspendu  {command}  (`fg` pour le reprendre, `bg` pour le laisser continuer)"
    );
    Value::Nothing
}

fn job_number(cmd: &str, args: Vec<BArg>) -> Result<Option<usize>> {
    let (vals, _) = crate::builtins::split(cmd, args, &[])?;
    crate::builtins::max_args(cmd, &vals, 1)?;
    match vals.into_iter().next().map(|(v, _)| v) {
        None => Ok(None),
        Some(Value::Int(n)) if n > 0 => Ok(Some(n as usize)),
        Some(v) => {
            let s = v.to_arg().unwrap_or_default();
            s.trim_start_matches('%').parse().map(Some).map_err(|_| {
                VxsError::new(
                    ErrorKind::Type,
                    format!("{cmd} : numéro de tâche attendu, reçu `{s}`"),
                )
            })
        }
    }
}

fn unsupported(cmd: &str) -> Result<()> {
    if cfg!(windows) {
        return Err(VxsError::new(
            ErrorKind::Command,
            format!("{cmd} : la console Windows ne sait pas suspendre un programme"),
        ));
    }
    Ok(())
}

/// `jobs` : la liste des tâches.
pub fn jobs(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = crate::builtins::split("jobs", args, &[])?;
    crate::builtins::max_args("jobs", &vals, 0)?;
    it.jobs.reap();
    Ok(Value::List(
        it.jobs
            .jobs
            .iter()
            .map(|j| {
                Value::Record(vec![
                    ("id".into(), Value::Int(j.id as i64)),
                    (
                        "state".into(),
                        Value::String(if j.running { "en cours" } else { "suspendu" }.into()),
                    ),
                    ("command".into(), Value::String(j.command.clone())),
                    ("pid".into(), Value::Int(j.pgid as i64)),
                ])
            })
            .collect(),
    ))
}

/// `bg [n]` : la tâche continue en arrière-plan.
pub fn bg(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    unsupported("bg")?;
    let id = job_number("bg", args)?;
    let mut job = it.jobs.take(id)?;
    let r = sys::resume(job.pgid);
    job.running = true;
    eprintln!("[{}] {} &", job.id, job.command);
    it.jobs.jobs.push(job);
    r.map(|_| Value::Nothing)
}

/// `fg [n]` : la tâche revient au premier plan ; VXS attend sa fin.
pub fn fg(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    unsupported("fg")?;
    let id = job_number("fg", args)?;
    let mut job = it.jobs.take(id)?;
    eprintln!("{}", job.command);
    #[cfg(unix)]
    sys::give_terminal(job.pgid, job.modes.as_ref());
    if let Err(e) = sys::resume(job.pgid) {
        take_terminal();
        return Err(e);
    }
    let n = job.children.len();
    let mut statuses: Vec<Option<std::process::ExitStatus>> = vec![None; n];
    loop {
        for (i, (_, c, _)) in job.children.iter_mut().enumerate() {
            if statuses[i].is_none() {
                statuses[i] = c
                    .try_wait()
                    .map_err(|e| VxsError::new(ErrorKind::Io, e.to_string()))?;
            }
        }
        if statuses.iter().all(|s| s.is_some()) {
            break;
        }
        let done: Vec<bool> = statuses.iter().map(|s| s.is_some()).collect();
        if any_stopped(&job.children, &done) {
            let (pgid, command, children, id) = (job.pgid, job.command, job.children, job.id);
            let modes = sys::terminal_modes();
            take_terminal();
            let mut back = Job {
                id,
                pgid,
                command: command.clone(),
                children,
                running: false,
                #[cfg(unix)]
                modes: None,
            };
            #[cfg(unix)]
            {
                back.modes = modes;
            }
            #[cfg(not(unix))]
            let _ = modes;
            back.running = false;
            it.jobs.jobs.push(back);
            eprintln!("\n[{id}] suspendu  {command}");
            return Ok(Value::Nothing);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    take_terminal();
    let last = n - 1;
    for (i, ((name, _, _), st)) in job.children.iter().zip(&statuses).enumerate() {
        let st = st.expect("terminé");
        if by_ctrl_c(&st) {
            return Err(VxsError::new(
                ErrorKind::Interrupted,
                format!("`{name}` interrompu (Ctrl-C)"),
            ));
        }
        if !st.success() && (i == last || !crate::interpreter::killed_by_sigpipe(&st)) {
            return Err(VxsError::program_failed(name, &st));
        }
    }
    Ok(Value::Nothing)
}

#[cfg(unix)]
mod sys {
    use super::ENABLED;
    use crate::error::{ErrorKind, Result, VxsError};
    use std::sync::atomic::Ordering;
    use std::sync::Mutex;

    /// Réglages du terminal du REPL, rétablis quand il reprend la main.
    static SHELL_MODES: Mutex<Option<libc::termios>> = Mutex::new(None);

    /// Active le contrôle des tâches si l'entrée est un terminal.
    pub fn enable() -> bool {
        // SAFETY: appels système simples sur le descripteur 0 et le processus courant.
        unsafe {
            if libc::isatty(0) == 0 {
                return false;
            }
            // attendre d'être au premier plan (lancé depuis un autre shell en `&`)
            loop {
                let fg = libc::tcgetpgrp(0);
                if fg < 0 {
                    return false;
                }
                if fg == libc::getpgrp() {
                    break;
                }
                libc::kill(-libc::getpgrp(), libc::SIGTTIN);
            }
            for s in [libc::SIGTSTP, libc::SIGTTIN, libc::SIGTTOU] {
                libc::signal(s, libc::SIG_IGN);
            }
            if libc::getpgrp() != libc::getpid() {
                libc::setpgid(0, 0);
            }
            libc::tcsetpgrp(0, libc::getpgrp());
        }
        *SHELL_MODES.lock().unwrap_or_else(|e| e.into_inner()) = terminal_modes();
        ENABLED.store(true, Ordering::SeqCst);
        true
    }

    pub fn terminal_modes() -> Option<libc::termios> {
        // SAFETY: termios est une structure C simple, remplie par tcgetattr.
        unsafe {
            let mut t: libc::termios = std::mem::zeroed();
            (libc::tcgetattr(0, &mut t) == 0).then_some(t)
        }
    }

    /// Le programme qui va être lancé aura son groupe (`pgid` 0 : le sien)
    /// et, au premier plan, le terminal. À appeler avant tout autre
    /// `pre_exec` (le confinement seccomp vient après).
    pub fn prepare(cmd: &mut std::process::Command, pgid: i32) {
        if !super::enabled() {
            return;
        }
        use std::os::unix::process::CommandExt;
        // SAFETY: n'utilise que des appels système autorisés après fork.
        unsafe {
            cmd.pre_exec(move || {
                libc::setpgid(0, pgid);
                libc::tcsetpgrp(0, libc::getpgrp());
                for s in [libc::SIGTSTP, libc::SIGTTIN, libc::SIGTTOU] {
                    libc::signal(s, libc::SIG_DFL);
                }
                Ok(())
            });
        }
    }

    /// Côté VXS, juste après le lancement (évite une course avec l'enfant).
    pub fn set_group(pid: u32, pgid: i32) {
        if !super::enabled() {
            return;
        }
        let pgid = if pgid == 0 { pid as i32 } else { pgid };
        // SAFETY: appels système simples.
        unsafe {
            libc::setpgid(pid as i32, pgid);
            libc::tcsetpgrp(0, pgid);
        }
    }

    pub fn give_terminal(pgid: i32, modes: Option<&libc::termios>) {
        // SAFETY: appels système simples ; `modes` vient de tcgetattr.
        unsafe {
            if let Some(m) = modes {
                libc::tcsetattr(0, libc::TCSADRAIN, m);
            }
            libc::tcsetpgrp(0, pgid);
        }
    }

    /// VXS reprend le terminal et ses réglages.
    pub fn take_terminal() {
        if !super::enabled() {
            return;
        }
        // SAFETY: appels système simples.
        unsafe {
            libc::tcsetpgrp(0, libc::getpgrp());
            if let Some(m) = SHELL_MODES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                libc::tcsetattr(0, libc::TCSADRAIN, m);
            }
        }
    }

    /// Vrai si le processus vient d'être suspendu ; ne consomme que
    /// l'avis d'arrêt (la fin du programme reste à lire par `Child`).
    pub fn stopped(pid: u32) -> bool {
        // SAFETY: siginfo_t est rempli par waitid.
        unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            let r = libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &mut info,
                libc::WSTOPPED | libc::WNOHANG,
            );
            r == 0 && info.si_pid() != 0
        }
    }

    pub fn resume(pgid: i32) -> Result<()> {
        // SAFETY: envoi d'un signal à un groupe que VXS a créé.
        if unsafe { libc::kill(-pgid, libc::SIGCONT) } != 0 {
            return Err(VxsError::new(
                ErrorKind::Command,
                format!(
                    "impossible de reprendre la tâche : {}",
                    std::io::Error::last_os_error()
                ),
            ));
        }
        Ok(())
    }

    pub fn hang_up(pgid: i32) {
        // SAFETY: signaux envoyés à un groupe que VXS a créé.
        unsafe {
            libc::kill(-pgid, libc::SIGHUP);
            libc::kill(-pgid, libc::SIGCONT);
        }
    }
}

#[cfg(not(unix))]
mod sys {
    use crate::error::Result;

    pub fn enable() -> bool {
        false
    }
    pub fn terminal_modes() -> Option<()> {
        None
    }
    pub fn prepare(_cmd: &mut std::process::Command, _pgid: i32) {}
    pub fn set_group(_pid: u32, _pgid: i32) {}
    pub fn take_terminal() {}
    pub fn stopped(_pid: u32) -> bool {
        false
    }
    pub fn resume(_pgid: i32) -> Result<()> {
        Ok(())
    }
    pub fn hang_up(_pgid: i32) {}
}
