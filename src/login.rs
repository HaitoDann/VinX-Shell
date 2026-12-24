//! VXS comme shell par défaut (`chsh`) : session de connexion et commandes
//! envoyées par d'autres programmes.
//!
//! - **Connexion** (`-l`, ou nom lancé par `login`/`sshd` qui commence par
//!   `-`) : les réglages écrits pour sh (`/etc/profile`, `~/.profile` : PATH,
//!   langue…) sont exécutés par `/bin/sh` et les variables obtenues sont
//!   reprises par VXS.
//! - **Relais vers sh** : `git push` vers ce serveur, `scp`, `rsync`, VS Code
//!   à distance… lancent `vxs -c "<commande sh>"` par ssh, sans terminal.
//!   Une telle commande qui n'est pas du VXS valide, ou qui appelle un des
//!   programmes serveur de ces outils, est confiée à `/bin/sh` (et inscrite
//!   au journal d'audit).

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Programmes que les clients ssh lancent côté serveur, en syntaxe sh.
const SSH_HELPERS: &[&str] = &[
    "git-upload-pack",
    "git-receive-pack",
    "git-upload-archive",
    "git-lfs-authenticate",
    "git-lfs-transfer",
    "scp",
    "rsync",
    "sftp-server",
    "/usr/lib/openssh/sftp-server",
    "/usr/libexec/openssh/sftp-server",
    "internal-sftp",
];

/// Variables propres au shell, jamais reprises.
const SKIPPED: &[&str] = &["PWD", "OLDPWD", "SHLVL", "_", "PS1", "PS2", "PS4", "IFS"];

/// Vrai si VXS a été lancé comme shell de connexion.
pub fn is_login(argv0: &str, args: &[String]) -> bool {
    argv0.starts_with('-')
        || args
            .iter()
            .take_while(|a| *a != "-c")
            .any(|a| a == "-l" || a == "--login")
}

/// Exécute `/etc/profile` et `~/.profile` avec `/bin/sh` et renvoie les
/// variables d'environnement qui en résultent (ou rien en cas d'échec : la
/// session s'ouvre quand même). Les messages d'erreur du profil restent
/// visibles.
pub fn profile_env() -> Vec<(String, String)> {
    if !cfg!(unix) || !std::path::Path::new("/bin/sh").exists() {
        return vec![];
    }
    const MARK: &str = "\u{1}VXS-ENV\u{1}";
    let script = format!(
        "[ -r /etc/profile ] && . /etc/profile; \
         [ -n \"$HOME\" ] && [ -r \"$HOME/.profile\" ] && . \"$HOME/.profile\"; \
         printf '{MARK}'; env -0"
    );
    let Ok(mut child) = Command::new("/bin/sh")
        .args(["-c", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
    else {
        return vec![];
    };
    let mut out = child.stdout.take().expect("stdout");
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        buf
    });
    // un profil bloqué n'empêche pas d'ouvrir la session
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!("vxs : ~/.profile n'a pas fini en 10 s, réglages ignorés");
                return vec![];
            }
        }
    }
    let buf = reader.join().unwrap_or_default();
    parse_env(&buf, MARK.as_bytes())
}

/// Lit la sortie de `env -0` qui suit la marque.
fn parse_env(buf: &[u8], mark: &[u8]) -> Vec<(String, String)> {
    let Some(pos) = buf.windows(mark.len()).rposition(|w| w == mark) else {
        return vec![];
    };
    buf[pos + mark.len()..]
        .split(|b| *b == 0)
        .filter_map(|entry| {
            let entry = std::str::from_utf8(entry).ok()?;
            let (k, v) = entry.split_once('=')?;
            let valid = !k.is_empty()
                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !SKIPPED.contains(&k);
            valid.then(|| (k.to_string(), v.to_string()))
        })
        .collect()
}

/// Vrai si la commande `-c` doit être confiée à `/bin/sh` : lancée par ssh
/// sans terminal, et soit invalide en VXS, soit adressée à un programme
/// serveur de git/scp/rsync/sftp (dont la syntaxe est celle de sh).
pub fn needs_sh(code: &str, over_ssh: bool, has_terminal: bool) -> bool {
    if !over_ssh || has_terminal || !cfg!(unix) {
        return false;
    }
    let first = code.split_whitespace().next().unwrap_or("");
    let first = first.trim_matches(|c| c == '\'' || c == '"');
    SSH_HELPERS.contains(&first) || looks_like_sh(code) || crate::parser::parse(code).is_err()
}

/// Ligne écrite pour sh, même si elle se lit aussi en VXS (avec un autre
/// sens) : `a && b`, `a || b`, `cmd > fichier`, `ls | grep x`, `echo $HOME`.
/// Les guillemets sont respectés : `print "a && b"` reste du VXS.
pub fn looks_like_sh(code: &str) -> bool {
    let mut words: Vec<String> = Vec::new();
    let (mut cur, mut quote) = (String::new(), None::<char>);
    for c in code.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                cur.push('Q'); // mot entre guillemets : jamais un opérateur
            }
            None if c.is_whitespace() => {
                if !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(c),
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    // une comparaison VXS (`where .size > 1mb`, `if $n > 3 { … }`)
    let vxs_start = words.first().is_some_and(|w| {
        matches!(
            w.as_str(),
            "if" | "let" | "while" | "for" | "match" | "print" | "def" | "try"
        )
    }) || words
        .iter()
        .any(|w| matches!(w.as_str(), "where" | "->" | "{"));
    words.iter().enumerate().any(|(i, w)| {
        let w = w.as_str();
        if w.contains("&&") || w.contains("||") || w.contains("$(") || w.contains('`') {
            return true;
        }
        // `$HOME`, `$PATH` : une variable sh (VXS écrit `$env.HOME`)
        if let Some(v) = w.strip_prefix('$') {
            let name: String = v
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if name.len() > 1
                && name
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
            {
                return true;
            }
        }
        if !vxs_start
            && (matches!(w, ">" | ">>" | "<" | "2>" | "2>&1" | "&>")
                || (i > 0
                    && (w.starts_with('>') || w.starts_with("2>"))
                    && w.len() > 1
                    && !w.starts_with(">=")))
        {
            return true;
        }
        // `a | grep x` : après `|`, un programme que VXS ne connaît pas
        w == "|"
            && words.get(i + 1).is_some_and(|n| {
                !n.starts_with(['!', '^'])
                    && !matches!(n.as_str(), "where" | "each")
                    && crate::builtins::lookup(n).is_none()
            })
    })
}

/// Vrai si VXS a été lancé par une connexion ssh.
pub fn over_ssh() -> bool {
    std::env::var_os("SSH_CONNECTION").is_some() || std::env::var_os("SSH_CLIENT").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lignes_sh_par_ssh() {
        for l in [
            "test -d /tmp || echo absent",
            "echo a && echo b",
            "df -h / > /tmp/df.txt",
            "cd /tmp && ls",
            "ls -la /tmp | grep x",
            "echo $HOME",
            "echo $(date)",
            "uname 2>/dev/null",
        ] {
            assert!(looks_like_sh(l), "{l}");
        }
        for l in [
            "ls",
            "uptime",
            "print \"a && b > c\"",
            "ls /var/log | where .size > 1mb",
            "if $n > 3 { print gros }",
            "print $env.HOME",
            "ls . | length",
        ] {
            assert!(!looks_like_sh(l), "{l}");
        }
    }

    #[test]
    fn login_detection() {
        assert!(is_login("-vxs", &[]));
        assert!(is_login("vxs", &["-l".into()]));
        assert!(!is_login("vxs", &["-c".into(), "-l".into()]));
        assert!(!is_login("/usr/bin/vxs", &[]));
    }

    #[test]
    fn env_parsing() {
        let buf = b"bruit du profil\x01M\x01PATH=/a:/b\0LANG=fr_FR.UTF-8\0PWD=/x\0bad-name=1\0MULTI=l1\nl2\0";
        let env = parse_env(buf, b"\x01M\x01");
        assert_eq!(
            env,
            vec![
                ("PATH".into(), "/a:/b".into()),
                ("LANG".into(), "fr_FR.UTF-8".into()),
                ("MULTI".into(), "l1\nl2".into()),
            ]
        );
        assert!(parse_env(b"rien", b"\x01M\x01").is_empty());
    }

    #[test]
    fn sh_relay_only_over_ssh_without_terminal() {
        if !cfg!(unix) {
            return;
        }
        let git = "git-upload-pack '/srv/depot.git'";
        assert!(needs_sh(git, true, false));
        assert!(!needs_sh(git, false, false));
        assert!(!needs_sh(git, true, true));
        assert!(needs_sh(
            "rsync --server -vlogDtpre.iLsfxCIvu . /tmp/x",
            true,
            false
        ));
        assert!(needs_sh("if [ -d x ]; then echo; fi", true, false));
        assert!(!needs_sh("print 42", true, false));
        assert!(!needs_sh("ls ~ -> where .size > 1mb", true, false));
    }
}
