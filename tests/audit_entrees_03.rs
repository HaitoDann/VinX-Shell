//! Audit entrées hostiles n°3 : une base SQLite piégée (une vue récursive
//! sans fin) bloque VXS indéfiniment, malgré `time 2s` dans `needs`. La
//! requête tourne dans `run_query` (src/extras.rs) sans jamais consulter la
//! limite de temps ni Ctrl-C (pas de `progress_handler`). Viole P6 et P13.
#![cfg(target_os = "linux")]

use std::time::Duration;

#[test]
fn vue_sqlite_sans_fin_respecte_time() {
    let d = tempfile::tempdir().unwrap();
    // préparation (sans needs) : la base « reçue » de l'attaquant
    let prep = lancer(
        d.path(),
        &[
            "-c",
            "sqlite ./piege.db \"CREATE VIEW v AS WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) AS n FROM c\"",
        ],
        None,
        Duration::from_secs(20),
    );
    assert_eq!(prep.code, Some(0), "préparation : {}", prep.stderr);
    std::fs::write(
        d.path().join("s.vxs"),
        "needs {\n    read ./piege.db\n    time 2s\n}\nprint (sqlite ./piege.db \"SELECT n FROM v\")\n",
    )
    .unwrap();
    let r = lancer(d.path(), &["s.vxs"], None, Duration::from_secs(15));
    assert!(
        !r.tue_par_le_test && r.duree < Duration::from_secs(8),
        "`time 2s` ignoré : toujours en cours après {:?} (tué par le test : {})",
        r.duree,
        r.tue_par_le_test
    );
    assert!(r.stderr.contains("time"), "{}", r.stderr);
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
