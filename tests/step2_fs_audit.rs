//! Étape 2 : opérations sur les fichiers, dry-run et journal d'audit.
mod common;
use common::*;
use vxs::audit::Audit;
use vxs::{ErrorKind, Mode};

#[cfg(unix)]
fn entries(p: &std::path::Path) -> Vec<serde_json::Value> {
    std::fs::read_to_string(p)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn file_operations() {
    let d = tempfile::tempdir().unwrap();
    let src = r#"needs: fs.write ./zone
mkdir ./zone/a --parents
{nom: "vxs", v: 2} | save ./zone/a/conf.json
"texte" | save ./zone/a/notes.txt
"+suite" | save ./zone/a/notes.txt --append
let c = open ./zone/a/conf.json
print $c.nom (open ./zone/a/notes.txt)
cp ./zone/a ./zone/b --recursive
mv ./zone/b/notes.txt ./zone/b/n.txt
rm ./zone/a --recursive
print (ls ./zone/b | sort name).name
"#;
    let out = script_at(src, d.path()).unwrap();
    assert_eq!(out, "vxs texte+suite\nconf.json\nn.txt\n");
    assert!(!d.path().join("zone/a").exists());
}

#[test]
fn safety_rules() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("f"), "x").unwrap();
    std::fs::create_dir(d.path().join("dir")).unwrap();
    let e = run_at("\"y\" | save ./f", d.path()).unwrap_err();
    assert!(e.message.contains("--force"), "{}", e.message);
    run_at("\"y\" | save ./f --force", d.path()).unwrap();
    assert_eq!(std::fs::read_to_string(d.path().join("f")).unwrap(), "y");
    assert!(run_at("rm ./dir", d.path())
        .unwrap_err()
        .message
        .contains("--recursive"));
    assert_eq!(
        run_at("rm ~", d.path()).unwrap_err().kind,
        ErrorKind::Permission
    );
    assert_eq!(
        run_at("rm /", d.path()).unwrap_err().kind,
        ErrorKind::Permission
    );
    assert!(run_at("cp ./f ./dir\ncp ./f ./dir", d.path())
        .unwrap_err()
        .message
        .contains("existe déjà"));
}

#[test]
fn writes_need_fs_write() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("lecture")).unwrap();
    for bad in [
        "mkdir ./lecture/x",
        "\"a\" | save ./lecture/x",
        "rm ./lecture --recursive",
        "mkdir ./ailleurs",
    ] {
        let e = script_at(&format!("needs: fs.read ./lecture\n{bad}"), d.path()).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Permission, "{bad}");
    }
}

#[test]
#[cfg(unix)]
fn dry_run_touches_nothing() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("f"), "x").unwrap();
    let out = exec(
        "mkdir ./n\nrm ./f\n\"a\" | save ./s\ncp ./f ./g\ntouch ./t",
        Mode::Interactive,
        |it| {
            it.cwd = d.path().to_path_buf();
            it.dry_run = true;
        },
    )
    .unwrap();
    let root = d.path().display();
    assert_eq!(
        out,
        format!("[DRY] mkdir {root}/n\n[DRY] rm {root}/f\n[DRY] save {root}/s\n[DRY] cp {root}/f {root}/g\n[DRY] touch {root}/t\n")
    );
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
}

#[test]
#[cfg(unix)]
fn audit_log_records_actions_and_denials() {
    let d = tempfile::tempdir().unwrap();
    let log = d.path().join("audit.log");
    let l2 = log.clone();
    let src = "needs: fs.write ./w, proc.exec [true]\nmkdir ./w\n^true\ntry { ls / } catch { print refusé }";
    let out = exec(src, Mode::Script, move |it| {
        it.cwd = d.path().to_path_buf();
        it.audit = Some(Audit::new(l2, "t.vxs"));
    })
    .unwrap();
    assert_eq!(out, "refusé\n");
    let e = entries(&log);
    let actions: Vec<_> = e
        .iter()
        .filter(|x| x["phase"] == "start")
        .map(|x| x["action"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(actions, ["mkdir", "exec"]);
    assert_eq!(
        e.iter()
            .filter(|x| x["phase"] == "end" && x["status"] == "ok")
            .count(),
        2
    );
    assert!(e.iter().any(|x| x["phase"] == "denied"));
    assert!(e
        .iter()
        .all(|x| x["phase"] == "denied" || x["script"].is_null() || x["script"] == "t.vxs"));
}

#[test]
fn audit_failure_cancels_action() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().to_path_buf();
    std::fs::write(d.path().join("f"), "").unwrap();
    let blocker = d.path().join("f/audit.log");
    let e = exec("mkdir ./x", Mode::Interactive, move |it| {
        it.cwd = dir;
        it.audit = Some(Audit::new(blocker, "t"));
    })
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Io);
    assert!(!d.path().join("x").exists());
}
