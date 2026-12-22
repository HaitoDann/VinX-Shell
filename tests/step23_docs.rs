//! Les exemples ```vxs de la documentation s'exécutent sans erreur.

use std::process::{Command, Stdio};

#[test]
fn exemples_de_la_documentation() {
    let root = env!("CARGO_MANIFEST_DIR");
    let docs = [
        "docs/tutoriel.md",
        "docs/depuis-bash.md",
        "docs/en/tutorial.md",
        "docs/en/from-bash.md",
    ];
    let mut n = 0;
    for d in docs {
        let text = std::fs::read_to_string(format!("{root}/{d}"))
            .expect(d)
            .replace("\r\n", "\n");
        for block in text.split("```vxs\n").skip(1) {
            let code = block.split("```").next().unwrap_or("");
            let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
                .args(["-c", code])
                .current_dir(format!("{root}/examples"))
                .env("VXS_UNDO", "0")
                .stdin(Stdio::null())
                .output()
                .expect("vxs");
            assert!(
                o.status.success(),
                "{d} :\n{code}\n{}",
                String::from_utf8_lossy(&o.stderr)
            );
            n += 1;
        }
    }
    assert!(n >= 20, "{n} exemples seulement");
}

#[test]
fn script_de_demonstration() {
    // la démo ouverte par l'installateur Windows : elle tourne, et le refus
    // d'écriture est bien montré
    let root = env!("CARGO_MANIFEST_DIR");
    let home = std::env::temp_dir().join(format!("vxs-demo-{}", std::process::id()));
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(home.join("Documents/photo.jpg"), vec![0u8; 50_000]).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .arg(format!("{root}/examples/demo.vxs"))
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("VXS_UNDO", "0")
        .stdin(Stdio::null())
        .output()
        .expect("vxs");
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(out.contains("photo.jpg"), "{out}");
    assert!(out.contains("bloquée comme prévu"), "{out}");
    assert!(!home.join("vxs-test.txt").exists());
    let _ = std::fs::remove_dir_all(&home);
}

/// L'IDE dans un vrai pseudo-terminal : F5 affiche le tableau de la démo
/// dans la console, une commande tapée dans la console s'exécute.
#[cfg(target_os = "linux")]
#[test]
fn ide_console_et_f5() {
    if Command::new("python3").arg("-V").output().is_err() {
        eprintln!("python3 absent : test sauté");
        return;
    }
    const DRIVER: &str = r#"
import os, pty, sys, time, select, fcntl, termios, struct, re
exe, home, demo = sys.argv[1], sys.argv[2], sys.argv[3]
pid, fd = pty.fork()
if pid == 0:
    os.environ['HOME'] = home
    os.environ['VXS_UNDO'] = '0'
    os.chdir(home)
    os.execv(exe, [exe, 'ide', demo])
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', 34, 110, 0, 0))
out = b''
def rd(t):
    global out
    end = time.time() + t
    while time.time() < end:
        r, _, _ = select.select([fd], [], [], 0.05)
        if r:
            try:
                b = os.read(fd, 65536)
            except OSError:
                return
            out += b
            for _ in range(b.count(b'\x1b[6n')):
                os.write(fd, b'\x1b[1;1R')
rd(1.5)
os.write(fd, b'\x1b[15~')          # F5
rd(3)
os.write(fd, b'\x1bOQ')            # F2 : console
rd(0.3)
os.write(fd, b'print ("CONSOLE-" + "OK")\r')
rd(2.5)
os.write(fd, b'\x11')              # Ctrl-Q
rd(1)
_, st = os.waitpid(pid, 0)
print(re.sub(rb'\x1b\[[0-9;:?]*[a-zA-Z]', b'', out).decode(errors='replace'))
print('STATUT', st)
"#;
    let home = std::env::temp_dir().join(format!("vxs-ide-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(home.join("Documents/grosfichier.bin"), vec![0u8; 300_000]).unwrap();
    let demo = home.join("demo.vxs");
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/examples/demo.vxs"),
        &demo,
    )
    .unwrap();
    let out = Command::new("python3")
        .args([
            "-c",
            DRIVER,
            env!("CARGO_BIN_EXE_vxs"),
            home.to_str().unwrap(),
            demo.to_str().unwrap(),
        ])
        .output()
        .expect("python3");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("grosfichier.bin"),
        "tableau de la démo absent :\n{text}"
    );
    assert!(
        text.contains("CONSOLE-OK"),
        "commande de la console absente :\n{text}"
    );
    assert!(
        text.contains("STATUT 0"),
        "l'IDE ne s'est pas fermé :\n{text}"
    );
    let _ = std::fs::remove_dir_all(&home);
}
