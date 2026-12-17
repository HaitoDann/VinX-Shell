//! Audit entrées hostiles n°9 : `http` borne la réponse à 50 Mo pour
//! protéger la mémoire, mais une réponse JSON de 40 Mo (`[1,1,1,…]`) devient
//! plusieurs Go une fois décodée (≈ 190 octets par élément : serde_json puis
//! `Value::from_json`, src/value.rs). Avec 3 Go de mémoire virtuelle, VXS
//! avorte (« memory allocation … failed »). Viole P13.
#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::time::Duration;

#[test]
fn reponse_json_sous_la_limite_ne_fait_pas_avorter() {
    let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = srv.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut corps = Vec::with_capacity(40 << 20);
        corps.push(b'[');
        for _ in 0..(20 << 20) - 1 {
            corps.extend_from_slice(b"1,");
        }
        corps.extend_from_slice(b"1]");
        for c in srv.incoming() {
            let Ok(mut c) = c else { continue };
            let mut b = [0u8; 4096];
            let _ = c.read(&mut b);
            let _ = c.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
                    corps.len()
                )
                .as_bytes(),
            );
            let _ = c.write_all(&corps);
        }
    });
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("s.vxs"),
        format!("needs {{\n    web 127.0.0.1\n}}\nprint (http get http://127.0.0.1:{port}/ -> length)\n"),
    )
    .unwrap();
    let r = lancer(
        d.path(),
        &["s.vxs"],
        Some(3_000_000),
        Duration::from_secs(28),
    );
    assert!(
        !r.tue_par_le_test && r.signal.is_none() && !r.stderr.contains("memory allocation"),
        "réponse de 40 Mo (< 50 Mo) : signal {:?}, tué par le test : {}, {:?}\n{}",
        r.signal,
        r.tue_par_le_test,
        r.duree,
        r.stderr.chars().take(300).collect::<String>()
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
