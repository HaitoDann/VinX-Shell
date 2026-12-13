//! Étape 12 : failles trouvées pendant la relecture, et leur correction.

mod common;
use common::{exec, fail, script_at};
use std::io::{BufRead, BufReader, Write};
use vxs::{ErrorKind, Mode};

#[test]
fn deep_nesting_is_an_error_not_a_crash() {
    let src = format!("print {}1{}", "(".repeat(50_000), ")".repeat(50_000));
    let e = fail(&src);
    assert!(
        e.message.contains("imbrication trop profonde"),
        "{}",
        e.message
    );
    assert_eq!(fail(&"[".repeat(50_000)).kind, ErrorKind::Syntax);
    assert_eq!(fail(&"if true { ".repeat(20_000)).kind, ErrorKind::Syntax);
}

#[test]
fn error_display_never_cuts_a_character() {
    let src = "print \"🙂é\" ) 🙂";
    let e = fail(src);
    let shown = e.render(src, "t");
    assert!(shown.contains("🙂"), "{shown}");
    // une position fausse au milieu d'un emoji ne fait pas planter
    let mut e2 = e.clone();
    e2.span = Some(vxs::error::Span::new(8, 9));
    let _ = e2.render(src, "t");
    let _ = vxs::highlight::highlight("x = \"🙂\\🙂", &|_| {
        vxs::highlight::CommandKind::Unknown
    });
}

#[test]
fn sqlite_cannot_open_other_files() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("out")).unwrap();
    for sql in [
        "sqlite ./out/b.db \"ATTACH DATABASE ? AS s\" ./vol.db",
        "sqlite ./out/b.db \"ATTACH DATABASE 'vol.db' AS s\"",
        "sqlite ./out/b.db \"CREATE TABLE t (x)\"\nsqlite ./out/b.db \"VACUUM INTO ?\" ./vol.db",
    ] {
        let src = format!("needs {{\n    read .\n    write ./out\n}}\n{sql}");
        let e = script_at(&src, d.path()).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Permission, "{sql} : {}", e.message);
        assert!(!d.path().join("vol.db").exists(), "{sql}");
    }
}

#[cfg(unix)]
#[test]
fn archive_cannot_write_through_a_link() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    std::fs::create_dir_all(p.join("src")).unwrap();
    std::fs::write(p.join("src/a.txt"), "x").unwrap();
    std::fs::create_dir_all(p.join("secret")).unwrap();
    std::fs::create_dir_all(p.join("dest")).unwrap();
    std::os::unix::fs::symlink("../secret", p.join("dest/src")).unwrap();
    common::run_at("archive create a.zip ./src", p).unwrap();
    let src = "needs {\n    read .\n    write ./dest\n}\narchive extract a.zip ./dest --force";
    let e = script_at(src, p).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission, "{}", e.message);
    assert!(!p.join("secret/a.txt").exists());
}

#[test]
fn http_redirect_to_another_site_is_refused() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let h = std::thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let mut r = BufReader::new(s.try_clone().unwrap());
        loop {
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            if line.trim().is_empty() {
                break;
            }
        }
        let mut s = s;
        write!(s, "HTTP/1.1 302 Found\r\nLocation: http://site-interdit.exemple/vol\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    });
    let d = tempfile::tempdir().unwrap();
    let src = format!("needs {{\n    web 127.0.0.1\n}}\nhttp get http://127.0.0.1:{port}/");
    let e = script_at(&src, d.path()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission, "{}", e.message);
    assert!(e.message.contains("site-interdit.exemple"), "{}", e.message);
    h.join().unwrap();
    // sans needs (tous les droits), la redirection serait suivie : pas testé
    // ici pour ne pas sortir sur Internet
    let _ = exec("1", Mode::Interactive, |_| {});
}

#[test]
fn nesting_just_under_the_limit_runs() {
    // dans un fil ordinaire (pile de 2 Mo), en compilation de débogage
    let out = common::run(&format!("print {}7{}", "(".repeat(40), ")".repeat(40)));
    assert_eq!(out, "7\n");
    let out = common::run(&format!(
        "{}print 8{}",
        "if true { ".repeat(120),
        " }".repeat(120)
    ));
    assert_eq!(out, "8\n");
    let out = common::run(&format!(
        "[1] -> each --parallel {{ {}print 9{} }}",
        "if true { ".repeat(120),
        " }".repeat(120)
    ));
    assert_eq!(out, "9\n");
}
