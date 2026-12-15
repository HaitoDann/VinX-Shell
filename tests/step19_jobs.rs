//! Contrôle des tâches : Ctrl-Z, `jobs`, `fg`, `bg`.

use std::process::Command;

fn vxs(src: &str) -> (String, String, bool) {
    let out = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(["-c", src])
        .output()
        .expect("vxs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.success(),
    )
}

#[test]
fn sans_terminal_pas_de_taches() {
    let (out, _, ok) = vxs("jobs -> length");
    assert!(ok);
    assert_eq!(out.trim(), "0");
    let (_, err, ok) = vxs("fg");
    assert!(!ok);
    if cfg!(windows) {
        assert!(err.contains("Windows"), "{err}");
    } else {
        assert!(err.contains("aucune tâche"), "{err}");
    }
    let (_, err, ok) = vxs("bg 3");
    assert!(!ok);
    assert!(err.contains("n°3") || err.contains("Windows"), "{err}");
}

/// Session réelle dans un pseudo-terminal : vim/less ne sont pas requis,
/// `sleep` et `cat` suffisent.
#[cfg(target_os = "linux")]
#[test]
fn ctrl_z_fg_bg_dans_un_terminal() {
    if Command::new("python3").arg("-V").output().is_err() {
        eprintln!("python3 absent : test sauté");
        return;
    }
    const DRIVER: &str = r#"
import os, pty, sys, time, select, fcntl, termios, struct, re
exe = sys.argv[1]
pid, fd = pty.fork()
if pid == 0:
    os.environ['VXS_HISTORY_FILE'] = os.devnull
    os.environ['VXS_PAGER'] = '0'
    os.execv(exe, [exe])
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', 40, 120, 0, 0))
out = b''
def rd(t):
    global out
    end = time.time() + t
    while time.time() < end:
        r, _, _ = select.select([fd], [], [], 0.05)
        if r:
            try:
                b = os.read(fd, 4096)
            except OSError:
                return
            out += b
            for _ in range(b.count(b'\x1b[6n')):
                os.write(fd, b'\x1b[1;1R')
rd(1.5)
for s in ['^sleep 30\r', '\x1a', 'jobs -> to json\r', 'bg\r', 'jobs -> to json\r',
          'fg\r', '\x03', 'print (jobs -> length)\r', '^sleep 4 -> ^cat\r', '\x1a',
          'fg\r', 'WAIT', 'print FIN-OK\r', '^false; print JAMAIS\r', '^sleep 50\r', '\x1a', 'exit\r', 'exit\r']:
    if s == 'WAIT':
        rd(4.5)
        continue
    os.write(fd, s.encode())
    rd(1.0)
rd(1.0)
print(re.sub(rb'\x1b\[[0-9;:?]*[a-zA-Z]', b'', out).decode(errors='replace'))
"#;
    let out = Command::new("python3")
        .args(["-c", DRIVER, env!("CARGO_BIN_EXE_vxs")])
        .output()
        .expect("python3");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("[1] suspendu  sleep 30"), "{text}");
    assert!(text.contains("\"state\": \"suspendu\""), "{text}");
    assert!(text.contains("[1] sleep 30 &"), "{text}");
    assert!(text.contains("\"state\": \"en cours\""), "{text}");
    assert!(text.contains("interrompu"), "{text}");
    assert!(text.contains("\n0"), "{text}");
    assert!(text.contains("suspendu  sleep 4 -> cat"), "{text}");
    assert!(text.contains("\nFIN-OK"), "{text}");
    // REPL : échec d'un programme affiché discrètement, la ligne s'arrête
    assert!(text.contains("↳ false : code 1"), "{text}");
    assert!(!text.contains("\nJAMAIS"), "{text}");
    assert!(!text.contains("erreur de commande"), "{text}");
    // le second `exit` quitte vraiment
    assert_eq!(text.matches("encore pour quitter").count(), 1, "{text}");
}

#[test]
fn script_echec_de_programme_reste_une_vraie_erreur() {
    if cfg!(windows) {
        return;
    }
    let (_, err, ok) = vxs("^false\nprint jamais");
    assert!(!ok);
    assert!(err.contains("`false` a échoué (code 1)"), "{err}");
    assert!(!err.contains("jamais"));
}
