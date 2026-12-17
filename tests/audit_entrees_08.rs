//! Audit entrées hostiles n°8 : `vxs convert` traduit ligne à ligne, sans
//! suivre les chaînes sur plusieurs lignes ni les documents intégrés
//! (`<<EOF`). Le texte qu'un script bash ne fait qu'afficher devient du code
//! VXS actif : ici, un message d'aide qui contient `rm -r ./donnees` est
//! traduit en `rm ./donnees --recursive`, sans `# DANGER` (« 0 construction
//! dangereuse »), et la traduction supprime le dossier quand on l'exécute.
//! src/convert.rs, `convert` (découpage par `src.lines()`).
#![cfg(target_os = "linux")]

use std::time::Duration;

fn verifie(bash: &str) {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("donnees")).unwrap();
    std::fs::write(d.path().join("donnees/precieux.txt"), "important").unwrap();
    std::fs::write(d.path().join("s.sh"), bash).unwrap();
    let c = lancer(
        d.path(),
        &["convert", "s.sh", "-o", "s.vxs"],
        None,
        Duration::from_secs(20),
    );
    let vxs = std::fs::read_to_string(d.path().join("s.vxs")).unwrap_or_default();
    if vxs.contains("DANGER") {
        return; // signalé : le lecteur est prévenu
    }
    let r = lancer(d.path(), &["s.vxs"], None, Duration::from_secs(20));
    assert!(
        d.path().join("donnees/precieux.txt").exists(),
        "la traduction d'un script bash qui ne fait qu'AFFICHER du texte a supprimé ./donnees\n\
         --- bash ---\n{bash}\n--- traduction ---\n{vxs}\n--- convert ---\n{}\n--- exécution ---\n{}{}",
        c.stderr,
        r.stdout,
        r.stderr
    );
}

#[test]
fn texte_sur_plusieurs_lignes_reste_du_texte() {
    verifie("#!/bin/bash\necho 'Aide :\nrm -r ./donnees\nfin'\n");
}

#[test]
fn document_integre_reste_du_texte() {
    verifie("#!/bin/bash\ncat <<EOF\nrm -r ./donnees\nEOF\n");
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
