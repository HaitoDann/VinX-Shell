//! Audit entrées hostiles n°10 : `open f -> lines` est présenté comme un flux
//! à mémoire constante, mais une seule ligne géante est lue en entier
//! (`read_line`, src/stream.rs : `read_until` sans borne). Un fichier creux
//! de 1,5 Go sans retour à la ligne (0 octet sur le disque) fait avorter VXS,
//! même pour `first 1`. Viole P13.
#![cfg(target_os = "linux")]

use std::time::Duration;

#[test]
fn ligne_geante_ne_fait_pas_avorter() {
    let d = tempfile::tempdir().unwrap();
    let f = std::fs::File::create(d.path().join("creux.txt")).unwrap();
    f.set_len(1_500_000_000).unwrap(); // fichier creux : rien n'est écrit
    drop(f);
    std::fs::write(
        d.path().join("s.vxs"),
        "needs {\n    read ./creux.txt\n}\nopen ./creux.txt -> lines -> first 1 -> length\n",
    )
    .unwrap();
    let r = lancer(
        d.path(),
        &["s.vxs"],
        Some(1_200_000),
        Duration::from_secs(25),
    );
    assert!(
        !r.tue_par_le_test && r.signal.is_none() && !r.stderr.contains("memory allocation"),
        "une ligne de 1,5 Go : signal {:?}, tué par le test : {}\n{}",
        r.signal,
        r.tue_par_le_test,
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
