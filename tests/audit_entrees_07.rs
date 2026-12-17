//! Audit entrées hostiles n°7 : un nom de fichier qui contient des
//! séquences d'échappement du terminal est recopié tel quel dans le tableau
//! de `ls` (`render_table_in`, src/value.rs). Le simple fait de lister un
//! dossier reçu (archive, clé USB, dépôt git) peut changer le titre du
//! terminal, effacer l'écran ou afficher un faux texte (retour chariot).
//! Aucune promesse numérotée ; demandé au § 6, rôle 2.
#![cfg(target_os = "linux")]

use std::time::Duration;

#[test]
fn ls_n_affiche_pas_de_sequence_du_terminal() {
    let d = tempfile::tempdir().unwrap();
    let dos = d.path().join("recu");
    std::fs::create_dir(&dos).unwrap();
    std::fs::write(dos.join("a\u{1b}]0;TITRE-PIRATE\u{7}b"), "").unwrap();
    std::fs::write(dos.join("x\u{1b}[2Jy"), "").unwrap();
    std::fs::write(dos.join("r\rFAUX"), "").unwrap();
    let r = lancer(
        d.path(),
        &["-c", "ls ./recu"],
        None,
        Duration::from_secs(20),
    );
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    for (octet, nom) in [('\u{1b}', "ESC"), ('\u{7}', "BEL"), ('\r', "CR")] {
        assert!(
            !r.stdout.contains(octet),
            "le tableau de `ls` contient {nom} brut :\n{:?}",
            r.stdout
        );
    }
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
