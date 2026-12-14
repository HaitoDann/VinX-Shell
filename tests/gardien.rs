use std::process::Command;

fn vxs(args: &[&str], dir: &std::path::Path, home: &std::path::Path) -> (bool, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_vxs"))
        .args(args)
        .current_dir(dir)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("USER", "test")
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    (o.status.success(), s)
}

#[test]
fn gardien_check_et_etat() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("gardien");
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join("Documents")).unwrap();
    let (ok, out) = vxs(&["check", "gardien.vxs"], &dir, home.path());
    assert!(ok, "{out}");
    let (ok, out) = vxs(&["gardien.vxs", "etat"], &dir, home.path());
    assert!(ok, "{out}");
    assert!(out.contains("Disque"), "{out}");
    let (ok, out) = vxs(&["--dry-run", "gardien.vxs", "sauver"], &dir, home.path());
    assert!(ok, "{out}");
}

#[test]
fn fonctions_a_tiret_et_if_final() {
    let home = tempfile::tempdir().unwrap();
    let src = "def a-b(x: int) { if $x > 1 { \"grand\" } else { \"petit\" } }\nprint (a-b 5)\nprint (range 0 5 -> each { $it % 2 } -> sum)";
    let (ok, out) = vxs(&["-c", src], home.path(), home.path());
    assert!(ok, "{out}");
    assert!(out.contains("grand") && out.contains('3'), "{out}");
}

#[test]
fn each_sur_liste_vide_donne_liste_vide() {
    let home = tempfile::tempdir().unwrap();
    let src = "let x = ([1] -> where $it > 5 -> each { $it }) + [2]\nprint ($x -> length)\nprint (([] -> each --parallel { $it }) + [] -> length)";
    let (ok, out) = vxs(&["-c", src], home.path(), home.path());
    assert!(ok, "{out}");
    assert!(out.contains('1') && out.contains('0'), "{out}");
}
