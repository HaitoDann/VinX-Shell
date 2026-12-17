//! Audit entrées hostiles n°2 : analyser un source qui contient beaucoup de
//! `"$( … )"` prend un temps quadratique. Pour chaque interpolation,
//! `concat_parts` (src/parser.rs) fabrique une copie du source précédée
//! d'autant d'espaces que son décalage dans le fichier, puis la relexe en
//! entier : 6 000 interpolations (≈ 48 Ko) prennent des secondes, 40 000
//! (≈ 320 Ko) plus de 15 s en release, rien qu'à l'analyse (`vxs check`).
//! Viole P13 (épuisement par une donnée).
#![cfg(target_os = "linux")]

use std::time::Duration;

#[test]
fn analyse_lineaire_des_interpolations() {
    let d = tempfile::tempdir().unwrap();
    let m = 6_000;
    let items = vec!["\"$(1)\""; m].join(", ");
    std::fs::write(
        d.path().join("s.vxs"),
        format!("let x = [{items}]\nprint ($x -> length)\n"),
    )
    .unwrap();
    // témoin : le même nombre de chaînes sans interpolation
    let plain = vec!["\"a\""; m].join(", ");
    std::fs::write(
        d.path().join("t.vxs"),
        format!("let x = [{plain}]\nprint ($x -> length)\n"),
    )
    .unwrap();
    let t = lancer(d.path(), &["check", "t.vxs"], None, Duration::from_secs(20));
    assert!(
        t.duree < Duration::from_secs(5),
        "témoin trop lent : {:?}",
        t.duree
    );
    let r = lancer(d.path(), &["check", "s.vxs"], None, Duration::from_secs(20));
    assert!(
        r.duree < Duration::from_secs(5),
        "48 Ko de source analysés en {:?} (témoin sans interpolation : {:?}), tué : {}",
        r.duree,
        t.duree,
        r.tue_par_le_test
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
