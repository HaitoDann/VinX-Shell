//! Audit entrées hostiles n°6 : lire une base SQLite en mode WAL avec
//! seulement `read` crée deux fichiers (`base-wal`, `base-shm`) à côté
//! d'elle, hors de tout `write`, et même en `--dry-run`. La connexion
//! « lecture seule » de `sqlite` (src/extras.rs) ne demande pas à SQLite
//! de ne rien créer (`immutable` / `readonly_shm`). Viole P2 et P7.
#![cfg(target_os = "linux")]

use std::time::Duration;

fn base_wal(dir: &std::path::Path) {
    std::fs::create_dir(dir.join("ro")).unwrap();
    // préparation sans needs : une base en mode WAL, refermée proprement
    let prep = lancer(
        dir,
        &[
            "-c",
            "sqlite ./ro/w.db \"PRAGMA journal_mode=WAL\"\nsqlite ./ro/w.db \"CREATE TABLE t (x)\"\nsqlite ./ro/w.db \"INSERT INTO t VALUES ('ok')\"",
        ],
        None,
        Duration::from_secs(20),
    );
    assert_eq!(prep.code, Some(0), "préparation : {}", prep.stderr);
    std::fs::write(
        dir.join("s.vxs"),
        "needs {\n    read ./ro\n}\nprint (sqlite ./ro/w.db \"SELECT x FROM t\")\n",
    )
    .unwrap();
}

fn contenu(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir.join("ro"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn lecture_sqlite_ne_cree_rien_hors_de_write() {
    let d = tempfile::tempdir().unwrap();
    base_wal(d.path());
    assert_eq!(contenu(d.path()), ["w.db"], "préparation");
    let r = lancer(d.path(), &["s.vxs"], None, Duration::from_secs(20));
    assert!(r.stdout.contains("ok"), "{}{}", r.stdout, r.stderr);
    assert_eq!(
        contenu(d.path()),
        ["w.db"],
        "fichiers créés dans ./ro alors que le script n'a que `read ./ro`"
    );
}

#[test]
fn dry_run_sqlite_ne_cree_rien() {
    let d = tempfile::tempdir().unwrap();
    base_wal(d.path());
    let _ = lancer(
        d.path(),
        &["--dry-run", "s.vxs"],
        None,
        Duration::from_secs(20),
    );
    assert_eq!(contenu(d.path()), ["w.db"], "--dry-run a créé des fichiers");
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
