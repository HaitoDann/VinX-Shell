//! Audit entrées hostiles n°1 : la limite d'imbrication (128 niveaux, faille
//! n°1 de SECURITE.md) ne s'applique pas aux interpolations `"$( … )"`.
//! `concat_parts` (src/parser.rs) relance un `parse` neuf, à profondeur 0,
//! pour chaque `$( … )`, en recopiant le source précédé d'autant d'espaces que
//! son décalage : un fichier de quelques dizaines de Ko imbriqué fait
//! consommer des Go à `vxs check` comme à l'exécution, jusqu'à l'abandon.
//! Viole P13.
#![cfg(target_os = "linux")]

use std::time::Duration;

fn imbrique(n: usize) -> String {
    format!("print {}1{}\n", "\"$(".repeat(n), ")\"".repeat(n))
}

/// 300 niveaux d'interpolation doivent être refusés comme 300 parenthèses.
#[test]
fn interpolation_imbriquee_respecte_la_limite() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("p.vxs"),
        format!("print {}1{}\n", "(".repeat(300), ")".repeat(300)),
    )
    .unwrap();
    std::fs::write(d.path().join("i.vxs"), imbrique(300)).unwrap();
    let p = lancer(d.path(), &["check", "p.vxs"], None, Duration::from_secs(20));
    assert!(
        format!("{}{}", p.stdout, p.stderr).contains("imbrication trop profonde"),
        "témoin : {}",
        p.stderr
    );
    let i = lancer(d.path(), &["check", "i.vxs"], None, Duration::from_secs(20));
    let tout = format!("{}{}", i.stdout, i.stderr);
    assert!(
        tout.contains("imbrication trop profonde"),
        "300 niveaux de \"$( … )\" acceptés sans erreur (code {:?}) :\n{tout}",
        i.code
    );
}

/// 12 000 niveaux (≈ 70 Ko de source) : VXS doit s'arrêter proprement
/// (erreur de syntaxe), pas épuiser 1,5 Go de mémoire et avorter.
#[test]
fn interpolation_imbriquee_ne_fait_pas_avorter() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("i.vxs"), imbrique(12_000)).unwrap();
    let r = lancer(
        d.path(),
        &["check", "i.vxs"],
        Some(1_500_000),
        Duration::from_secs(25),
    );
    assert!(
        !r.tue_par_le_test && r.signal.is_none() && !r.stderr.contains("memory allocation"),
        "vxs check sur 70 Ko de source : signal {:?}, tué par le test : {}, {:?}\n{}",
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
