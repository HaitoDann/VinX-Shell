//! Audit secrets n°10 : `vxs install` (comme `vxs add` et `vxs remove`)
//! suit un lien symbolique `vxs_modules` présent dans le projet
//! (`src/pkg.rs:260-278`, `install_dir`) : le dossier cible `<lien>/<nom>`
//! est supprimé avec `remove_dir_all`, puis le module y est écrit. Un
//! projet piégé fait effacer et réécrire un dossier hors du projet.
//! Viole P12 (« n'écrivent que dans vxs_modules/<nom> »).

#![cfg(unix)]

use std::path::Path;
use std::process::Command;

fn vxs(d: &Path, home: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(args)
        .current_dir(d)
        .env("HOME", home)
        .env("XDG_STATE_HOME", home.join("state"))
        .env("VXS_AUDIT_LOG", home.join("audit.log"))
        .env("VXS_UNDO", "0")
        .output()
        .unwrap()
}

fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .args(["-c", "user.email=a@b", "-c", "user.name=a"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .is_ok_and(|s| s.success())
}

#[test]
fn install_suit_un_lien_vxs_modules_hors_du_projet() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    // un dépôt de module local (pas de réseau)
    let src = root.join("src/outils");
    std::fs::create_dir_all(&src).unwrap();
    if !git(&src, &["init", "-q"]) {
        eprintln!("git absent : test impossible");
        return;
    }
    std::fs::write(src.join("outils.vxs"), "def salut() { print \"salut\" }\n").unwrap();
    assert!(git(&src, &["add", "."]) && git(&src, &["commit", "-qm", "init"]));
    // un vxs.lock honnête, produit dans un projet propre
    let propre = root.join("propre");
    std::fs::create_dir(&propre).unwrap();
    let o = vxs(&propre, root, &["add", "--yes", src.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    // le projet piégé : même vxs.lock, et vxs_modules -> ../victime
    let victime = root.join("victime/outils");
    std::fs::create_dir_all(&victime).unwrap();
    std::fs::write(victime.join("precieux.txt"), "données").unwrap();
    let piege = root.join("piege");
    std::fs::create_dir(&piege).unwrap();
    std::fs::copy(propre.join("vxs.lock"), piege.join("vxs.lock")).unwrap();
    std::os::unix::fs::symlink("../victime", piege.join("vxs_modules")).unwrap();
    let _ = vxs(&piege, root, &["install"]);
    // le bon comportement : rien hors du projet n'est effacé ni écrit
    assert!(
        victime.join("precieux.txt").exists(),
        "vxs install a effacé un dossier hors du projet"
    );
    assert!(
        !victime.join("outils.vxs").exists(),
        "vxs install a écrit le module hors du projet"
    );
}
