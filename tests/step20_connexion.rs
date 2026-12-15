//! VXS comme shell par défaut : session de connexion, relais vers sh pour
//! git/scp/rsync par ssh, `vxs chsh`.
#![cfg(unix)]

use std::process::{Command, Stdio};

fn vxs() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_vxs"));
    c.stdin(Stdio::null())
        .env_remove("SSH_CONNECTION")
        .env_remove("SSH_CLIENT");
    c
}

fn out(c: &mut Command) -> (String, String, bool) {
    let o = c.output().expect("vxs");
    (
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
        o.status.success(),
    )
}

#[test]
fn connexion_reprend_le_profil() {
    let home = std::env::temp_dir().join(format!("vxs-login-{}", std::process::id()));
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(
        home.join(".profile"),
        "export VXS_DEPUIS_PROFIL=oui\nexport PATH=\"$HOME/bin:$PATH\"\necho bruit\n",
    )
    .unwrap();
    let (o, e, ok) = out(vxs().env("HOME", &home).args([
        "-l",
        "-c",
        "print $env.VXS_DEPUIS_PROFIL; print ($env.PATH -> contains \"/bin\")",
    ]));
    assert!(ok, "{e}");
    assert_eq!(o, "oui\ntrue\n");
    // sans -l : le profil n'est pas lu (comme bash)
    let (_, _, ok) = out(vxs()
        .env("HOME", &home)
        .args(["-c", "print $env.VXS_DEPUIS_PROFIL"]));
    assert!(!ok);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn commande_sh_par_ssh_relayee() {
    let sh_code = "if [ 1 = 1 ]; then echo relais-sh; fi";
    let (o, e, ok) = out(vxs().env("SSH_CONNECTION", "1 2 3 4").args(["-c", sh_code]));
    assert!(ok, "{e}");
    assert_eq!(o, "relais-sh\n");
    // du VXS valide reste exécuté par VXS
    let (o, _, ok) = out(vxs()
        .env("SSH_CONNECTION", "1 2 3 4")
        .args(["-c", "print (40 + 2)"]));
    assert!(ok);
    assert_eq!(o, "42\n");
    // hors ssh : une erreur de syntaxe reste une erreur
    let (_, e, ok) = out(vxs().args(["-c", sh_code]));
    assert!(!ok);
    assert!(e.contains("syntaxe"), "{e}");
}

#[test]
fn chsh_simulation_ne_change_rien() {
    let (o, e, ok) = out(vxs().env("SHELL", "/bin/sh").args(["chsh", "--dry-run"]));
    assert!(ok, "{e}");
    assert!(
        o.contains("essai d'une session de connexion… réussi"),
        "{o}"
    );
    assert!(
        o.contains("pour revenir en arrière : chsh -s /bin/sh"),
        "{o}"
    );
    assert!(o.contains("rien n'a été changé"), "{o}");
    let (_, e, ok) = out(vxs().args(["chsh", "--nimporte"]));
    assert!(!ok);
    assert!(e.contains("option inconnue"), "{e}");
}
