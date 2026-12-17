//! Audit entrées hostiles n°4 : un serveur web lent garde VXS 30 s (le délai
//! par défaut de `http`) alors que le script déclare `time 2s`. `http`
//! (src/extras.rs) donne à ureq son propre délai sans tenir compte de la
//! limite de `needs`, et chaque redirection repart avec un délai neuf.
//! Viole P6.
#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::time::Duration;

#[test]
fn http_lent_respecte_time() {
    let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = srv.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for c in srv.incoming() {
            let Ok(mut c) = c else { continue };
            std::thread::spawn(move || {
                let mut b = [0u8; 4096];
                let _ = c.read(&mut b);
                // en-têtes, puis un octet toutes les secondes
                let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 60\r\n\r\n");
                for _ in 0..60 {
                    if c.write_all(b"x").is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
        }
    });
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("s.vxs"),
        format!("needs {{\n    web 127.0.0.1\n    time 2s\n}}\nprint (http get http://127.0.0.1:{port}/)\n"),
    )
    .unwrap();
    let r = lancer(d.path(), &["s.vxs"], None, Duration::from_secs(20));
    assert!(
        !r.tue_par_le_test && r.duree < Duration::from_secs(8),
        "`time 2s` ignoré par http : {:?} (tué par le test : {})\n{}",
        r.duree,
        r.tue_par_le_test,
        r.stderr
    );
}

// --- outil commun à ce fichier : lancer vxs avec une limite de temps
// (et, au besoin, de mémoire virtuelle) sans jamais bloquer le test.
#[allow(dead_code)]
struct Sortie {
    code: Option<i32>,
    signal: Option<i32>,
    tue_par_le_test: bool,
    duree: std::time::Duration,
    stdout: String,
    stderr: String,
}

#[allow(dead_code)]
fn lancer(
    dir: &std::path::Path,
    args: &[&str],
    memoire_ko: Option<u64>,
    tuer_apres: std::time::Duration,
) -> Sortie {
    use std::io::Read;
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Command, Stdio};
    let vxs = env!("CARGO_BIN_EXE_vxs");
    let mut cmd = match memoire_ko {
        Some(ko) => {
            let mut c = Command::new("bash");
            c.arg("-c")
                .arg(format!("ulimit -v {ko}; exec \"$0\" \"$@\""))
                .arg(vxs);
            c
        }
        None => Command::new(vxs),
    };
    let mut child = cmd
        .args(args)
        .current_dir(dir)
        .env("VXS_AUDIT_LOG", dir.join("audit.log"))
        .env("VXS_UNDO", "0")
        .env("VXS_LANG", "fr")
        .env("VXS_PAGER", "0")
        .env_remove("VXS_STRICT")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("lancement de vxs");
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let t_out = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out.read_to_end(&mut b);
        b
    });
    let t_err = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = err.read_to_end(&mut b);
        b
    });
    let debut = std::time::Instant::now();
    let mut tue = false;
    let statut = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if debut.elapsed() > tuer_apres {
            let _ = child.kill();
            tue = true;
            break child.wait().unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let duree = debut.elapsed();
    Sortie {
        code: statut.code(),
        signal: statut.signal(),
        tue_par_le_test: tue,
        duree,
        stdout: String::from_utf8_lossy(&t_out.join().unwrap()).into_owned(),
        stderr: String::from_utf8_lossy(&t_err.join().unwrap()).into_owned(),
    }
}
