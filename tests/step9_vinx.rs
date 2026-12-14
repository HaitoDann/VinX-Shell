//! Étape 9 : intégration dans VinX OS (invite, shell de connexion).

mod common;
use common::exec;
use vxs::Mode;

#[test]
fn prompt_info_describes_the_session() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join(".git")).unwrap();
    std::fs::write(d.path().join(".git/HEAD"), "ref: refs/heads/vinx\n").unwrap();
    let out = exec(
        "let p = (prompt-info)\nprint $p.dir $p.git $p.status\nprint ($p.duration > 2s)",
        Mode::Interactive,
        |it| {
            it.cwd = d.path().to_path_buf();
            it.home = d.path().to_path_buf();
            it.last_status = 1;
            it.last_duration_ms = 3000;
        },
    )
    .unwrap();
    assert_eq!(out, "~ vinx 1\ntrue\n");
}

#[test]
fn login_flags_are_accepted() {
    let exe = env!("CARGO_BIN_EXE_vxs");
    for args in [
        &["-l", "-c", "print 42"][..],
        &["--login", "-c", "print 42"],
        &["-i", "-c", "print 42"],
    ] {
        let out = std::process::Command::new(exe).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{args:?} : {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout), "42\n");
    }
}
