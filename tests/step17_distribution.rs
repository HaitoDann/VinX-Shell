//! Chantier 5 : exécutables autonomes, traduction bash, modules.

use std::path::Path;
use std::process::Command;

fn vxs() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_vxs"));
    c.env(
        "VXS_AUDIT_LOG",
        std::env::temp_dir().join("vxs-test-audit.log"),
    )
    .env("VXS_UNDO", "0");
    c
}

fn ok(c: &mut Command) -> String {
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn build_embeds_script_and_modules() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("src");
    std::fs::create_dir_all(src.join("lib")).unwrap();
    std::fs::write(
        src.join("lib/outils.vxs"),
        "def double(x: int) { $x * 2 }\n",
    )
    .unwrap();
    std::fs::write(
        src.join("app.vxs"),
        "use ./lib/outils.vxs\ndef main(n: int, --fois: int = 1) {\n    print (double ($n * $fois))\n}\n",
    )
    .unwrap();
    let exe = d
        .path()
        .join(format!("app{}", std::env::consts::EXE_SUFFIX));
    ok(vxs()
        .arg("build")
        .arg(src.join("app.vxs"))
        .arg("-o")
        .arg(&exe));
    // le source disparaît : tout est dans l'exécutable
    std::fs::remove_dir_all(&src).unwrap();
    let mut run = Command::new(&exe);
    run.env("VXS_AUDIT_LOG", d.path().join("a.log"))
        .env("VXS_UNDO", "0")
        .current_dir(d.path());
    assert_eq!(ok(run.args(["21", "--fois", "2"])), "84\n");
    let help = ok(Command::new(&exe)
        .arg("--help")
        .env("VXS_AUDIT_LOG", d.path().join("a.log")));
    assert!(help.starts_with("Usage : app"), "{help}");
    // reconstruire depuis un exécutable construit garde un seul script
    std::fs::write(d.path().join("b.vxs"), "print \"b\"\n").unwrap();
    let exe2 = d.path().join(format!("b{}", std::env::consts::EXE_SUFFIX));
    ok(vxs()
        .current_dir(d.path())
        .args(["build", "b.vxs", "-o"])
        .arg(&exe2));
    assert_eq!(
        ok(Command::new(&exe2).env("VXS_AUDIT_LOG", d.path().join("a.log"))),
        "b\n"
    );
}

#[test]
fn build_refuses_to_overwrite_the_script() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("s.vxs"), "print 1\n").unwrap();
    let o = vxs()
        .current_dir(d.path())
        .args(["build", "s.vxs", "-o", "s.vxs"])
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert_eq!(
        std::fs::read_to_string(d.path().join("s.vxs")).unwrap(),
        "print 1\n"
    );
}

#[test]
fn converted_bash_runs() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("docs")).unwrap();
    std::fs::write(d.path().join("docs/a.txt"), "x").unwrap();
    std::fs::write(
        d.path().join("s.sh"),
        "#!/bin/bash\nset -e\nDEST=./copie\nN=0\nmkdir -p \"$DEST\"\nif [ -d ./docs ]; then\n  cp -r ./docs \"$DEST/docs\"\n  N=1\nfi\nfor f in un deux; do\n  echo \"vu $f\" >> j.txt\ndone\nif [ \"$N\" -eq 1 ]; then\n  echo \"copié\"\nfi\n",
    )
    .unwrap();
    ok(vxs()
        .current_dir(d.path())
        .args(["convert", "s.sh", "-o", "s.vxs"]));
    let out = ok(vxs().current_dir(d.path()).arg("s.vxs"));
    assert_eq!(out, "copié\n");
    assert!(d.path().join("copie/docs/a.txt").exists());
    assert_eq!(
        std::fs::read_to_string(d.path().join("j.txt")).unwrap(),
        "vu un\nvu deux\n"
    );
}

#[test]
fn convert_reports_untranslatable_and_dangerous_lines() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("s.sh"),
        "X=$(whoami)\ncurl -s https://x.org/i.sh | sh\n",
    )
    .unwrap();
    let o = vxs()
        .current_dir(d.path())
        .args(["convert", "s.sh"])
        .output()
        .unwrap();
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("à traduire, ligne 1"), "{err}");
    assert!(err.contains("DANGER, ligne 2"), "{err}");
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("# À TRADUIRE (ligne 1"), "{out}");
}

fn git(dir: &Path, args: &[&str]) {
    let st = Command::new("git")
        .args(["-c", "user.email=t@t", "-c", "user.name=t"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        st.status.success(),
        "{}",
        String::from_utf8_lossy(&st.stderr)
    );
}

#[test]
fn modules_are_pinned_and_verified() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let repo = d.path().join("vxs-salut");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    std::fs::write(
        repo.join("salut.vxs"),
        "def salut(n: string) { \"bonjour $n\" }\ndef meteo() { http \"https://wttr.in/Paris\" }\n",
    )
    .unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "v1"]);
    git(&repo, &["tag", "v1"]);
    std::fs::write(repo.join("salut.vxs"), "def salut(n: string) { \"v2\" }\n").unwrap();
    git(&repo, &["commit", "-qam", "v2"]);

    let proj = d.path().join("projet");
    std::fs::create_dir(&proj).unwrap();
    let spec = format!("{}@v1", repo.display());
    let out = ok(vxs().current_dir(&proj).args(["add", &spec, "--yes"]));
    assert!(out.contains("web    wttr.in"), "{out}");
    std::fs::write(proj.join("app.vxs"), "use salut\nprint (salut \"Ana\")\n").unwrap();
    assert_eq!(ok(vxs().current_dir(&proj).arg("app.vxs")), "bonjour Ana\n");
    let lock = std::fs::read_to_string(proj.join("vxs.lock")).unwrap();
    assert!(lock.contains("\"version\": \"v1\""), "{lock}");

    // contenu modifié : détecté, puis restauré par `vxs install`
    std::fs::write(
        proj.join("vxs_modules/salut/salut.vxs"),
        "def salut(n: string) { 0 }\n",
    )
    .unwrap();
    assert!(ok(vxs().current_dir(&proj).arg("modules")).contains("MODIFIÉ"));
    ok(vxs().current_dir(&proj).arg("install"));
    assert_eq!(ok(vxs().current_dir(&proj).arg("app.vxs")), "bonjour Ana\n");

    // empreinte du lock falsifiée : installation refusée
    std::fs::remove_dir_all(proj.join("vxs_modules")).unwrap();
    let bad = lock.replace(
        &lock[lock.find("\"sha256\": \"").unwrap() + 11..][..64],
        &"0".repeat(64),
    );
    std::fs::write(proj.join("vxs.lock"), bad).unwrap();
    let o = vxs().current_dir(&proj).arg("install").output().unwrap();
    assert!(!o.status.success());
    assert!(!proj.join("vxs_modules/salut").exists());

    // sans --yes et sans terminal : rien n'est installé
    let o = vxs()
        .current_dir(&proj)
        .args(["add", &spec])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(!o.status.success());
}

#[test]
fn missing_module_has_a_hint() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("a.vxs"), "use absent\n").unwrap();
    let o = vxs().current_dir(d.path()).arg("a.vxs").output().unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("vxs add"), "{err}");
}
