//! Étape 8 : http, sqlite, archive, questions dans le terminal.

mod common;
use common::{exec, fail, run_at, script_at};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use vxs::{ErrorKind, Mode};

/// Petit serveur HTTP local : répond `n` fois, renvoie les requêtes reçues.
fn server(n: usize) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    let h = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for _ in 0..n {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut first = String::new();
            r.read_line(&mut first).unwrap();
            let mut len = 0;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            let path = first.split_whitespace().nth(1).unwrap().to_string();
            let (status, ctype, resp) = match path.as_str() {
                "/json" => (
                    "200 OK",
                    "application/json",
                    r#"{"nom": "vxs", "version": 8}"#.to_string(),
                ),
                "/absent" => ("404 Not Found", "text/plain", "rien".to_string()),
                _ => (
                    "200 OK",
                    "text/plain",
                    format!("reçu {}", String::from_utf8_lossy(&body)),
                ),
            };
            let mut s = s;
            write!(s, "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp}", resp.len())
                .unwrap();
            seen.push(format!(
                "{} {}",
                first.trim(),
                String::from_utf8_lossy(&body)
            ));
        }
        seen
    });
    (url, h)
}

#[test]
fn http_requests() {
    let (url, h) = server(4);
    let d = tempfile::tempdir().unwrap();
    let src = format!(
        "needs {{\n    web 127.0.0.1\n}}\nlet r = (http get {url}/json)\nprint $r.nom $r.version\n\
         print (http post {url}/echo {{a: 1}})\n\
         try {{ http get {url}/absent }} catch e {{ print \"erreur\" }}\n\
         print (http get {url}/absent --full).status"
    );
    let out = script_at(&src, d.path()).unwrap();
    assert_eq!(out, "vxs 8\nreçu {\"a\":1}\nerreur\n404\n");
    let seen = h.join().unwrap();
    assert!(seen[1].starts_with("POST /echo"));
}

#[test]
fn http_is_checked_and_simulated() {
    let d = tempfile::tempdir().unwrap();
    // site non autorisé
    let e = script_at(
        "needs {\n    web api.exemple.com\n}\nhttp get http://autre.com/",
        d.path(),
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission);
    assert!(e.message.contains("web autre.com"), "{}", e.message);
    // sous-domaines avec *.
    let e = script_at(
        "needs {\n    web *.exemple.com\n}\nhttp get http://exemple.org/",
        d.path(),
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission);
    // en dry-run, un POST n'est pas envoyé
    let out = exec(
        "http post http://127.0.0.1:9/x \"corps\"",
        Mode::Interactive,
        |it| it.dry_run = true,
    )
    .unwrap();
    assert!(out.starts_with("[DRY] http post"), "{out}");
    assert_eq!(fail("http get ftp://x.com/").kind, ErrorKind::Syntax);
    assert_eq!(fail("http fetch http://x.com/").kind, ErrorKind::Syntax);
}

#[test]
fn sqlite_reads_and_writes_safely() {
    let d = tempfile::tempdir().unwrap();
    let src = r#"sqlite notes.db "CREATE TABLE notes (id INTEGER, texte TEXT)"
sqlite notes.db "INSERT INTO notes VALUES (?, ?)" 1 "bonjour"
let n = (sqlite notes.db "INSERT INTO notes VALUES (?, ?)" 2 "x'); DROP TABLE notes; --")
print $n.changes
sqlite notes.db "SELECT * FROM notes WHERE id > ? ORDER BY id" 0 -> each { .texte }"#;
    let out = run_at(src, d.path()).unwrap();
    assert_eq!(
        out,
        "changes : 0\nchanges : 1\n1\nbonjour\nx'); DROP TABLE notes; --\n"
    );

    // lecture seule : un SELECT n'a besoin que de read
    let ro = "needs {\n    read .\n}\nsqlite notes.db \"SELECT count(*) AS n FROM notes\" -> each { .n }";
    assert_eq!(script_at(ro, d.path()).unwrap(), "2\n");
    let rw = "needs {\n    read .\n}\nsqlite notes.db \"DELETE FROM notes\"";
    assert_eq!(
        script_at(rw, d.path()).unwrap_err().kind,
        ErrorKind::Permission
    );
    assert_eq!(
        run_at("sqlite notes.db \"SELEC\"", d.path())
            .unwrap_err()
            .kind,
        ErrorKind::Command
    );
}

#[test]
fn archives_round_trip() {
    for ext in ["zip", "tar.gz", "tar"] {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("docs/sous")).unwrap();
        std::fs::write(d.path().join("docs/a.txt"), "A").unwrap();
        std::fs::write(d.path().join("docs/sous/b.txt"), "B").unwrap();
        let src = format!(
            "archive create save.{ext} docs\narchive list save.{ext} -> where .type == \"file\" -> length\n\
             archive extract save.{ext} restaure"
        );
        let out = run_at(&src, d.path()).unwrap();
        assert_eq!(out, "2\n2\n", "{ext}");
        assert_eq!(
            std::fs::read_to_string(d.path().join("restaure/docs/sous/b.txt")).unwrap(),
            "B"
        );
        // jamais d'écrasement sans --force
        let e = run_at(&format!("archive extract save.{ext} restaure"), d.path()).unwrap_err();
        assert!(e.message.contains("--force"), "{}", e.message);
        run_at(
            &format!("archive extract save.{ext} restaure --force"),
            d.path(),
        )
        .unwrap();
        assert!(run_at(&format!("archive create save.{ext} docs"), d.path()).is_err());
    }
}

#[test]
fn archive_refuses_escaping_entries() {
    let d = tempfile::tempdir().unwrap();
    let f = std::fs::File::create(d.path().join("piege.zip")).unwrap();
    let mut z = zip::ZipWriter::new(f);
    z.start_file("../dehors.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    z.write_all(b"x").unwrap();
    z.finish().unwrap();
    let e = run_at("archive extract piege.zip ici", d.path()).unwrap_err();
    assert_eq!(e.kind, ErrorKind::Permission);
    assert!(!d.path().join("dehors.txt").exists());
    assert!(
        !d.path().join("ici").exists(),
        "rien n'est écrit avant la vérification"
    );
}

fn answering(src: &str, answers: &str) -> Result<String, vxs::VxsError> {
    let a = answers.to_string();
    exec(src, Mode::Interactive, move |it| {
        it.input = Box::new(std::io::Cursor::new(a.into_bytes()));
        it.interactive_input = false;
    })
}

#[test]
fn questions() {
    assert_eq!(
        answering("let n = (input \"Nom ?\")\nprint \"salut\" $n", "Ada\n").unwrap(),
        "Nom ? salut Ada\n"
    );
    assert_eq!(
        answering("print (confirm \"Sûr ?\")", "oui\n").unwrap(),
        "Sûr ? [o/N] true\n"
    );
    assert_eq!(
        answering("print (confirm \"Sûr ?\")", "\n").unwrap(),
        "Sûr ? [o/N] false\n"
    );
    let out = answering(
        "print ([\"rouge\", \"vert\"] -> choose \"Couleur\")",
        "5\n2\n",
    )
    .unwrap();
    assert!(out.ends_with("vert\n"), "{out}");
    assert!(
        out.contains("2. vert") && out.contains("numéro invalide"),
        "{out}"
    );
    assert_eq!(
        answering("input \"?\"", "").unwrap_err().kind,
        ErrorKind::Io
    );
}
