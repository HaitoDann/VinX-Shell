//! Modules intégrés « pour faire plus » : web (`http`), base de données
//! (`sqlite`), archives (`archive`) et questions dans le terminal
//! (`input`, `confirm`, `choose`).
//!
//! Chacun passe par les permissions de `needs` :
//! - `http` : `web hôte` (ou `net`) ; les requêtes qui modifient (POST, PUT,
//!   PATCH, DELETE) sont journalisées et simulées en `--dry-run` ;
//! - `sqlite` : `read` sur le fichier pour lire, `write` pour modifier ; les
//!   valeurs passent en paramètres liés, jamais collées dans le SQL ;
//! - `archive` : `read` sur les sources, `write` sur la destination ; une
//!   archive ne peut rien écrire hors du dossier d'extraction.

use crate::builtins::{max_args, split, to_path, BArg, BuiltinFn};
use crate::error::{ErrorKind, Result, Span, VxsError};
use crate::interpreter::Interpreter;
use crate::value::Value;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

pub const NAMES: &[&str] = &[
    "exists",
    "disk",
    "prompt-info",
    "http",
    "sqlite",
    "archive",
    "input",
    "confirm",
    "choose",
    "secret",
    "reveal",
];

pub fn lookup(name: &str) -> Option<BuiltinFn> {
    Some(match name {
        "secret" => secret,
        "reveal" => reveal,
        "http" => http,
        "prompt-info" => prompt_info,
        "exists" => exists,
        "disk" => disk,
        "sqlite" => sqlite,
        "archive" => archive,
        "input" => input,
        "confirm" => confirm,
        "choose" => choose,
        _ => return None,
    })
}

fn usage(u: &str) -> VxsError {
    VxsError::new(ErrorKind::Syntax, format!("usage : {u}"))
}

fn text(v: &(Value, Span), what: &str) -> Result<String> {
    match &v.0 {
        Value::String(s) => Ok(s.clone()),
        // un secret (jeton dans l'URL…) est utilisable ; le journal le masque
        Value::Secret(s) => Ok(s.expose().to_string()),
        other => Err(VxsError::at(
            ErrorKind::Type,
            format!("{what} : texte attendu, reçu {}", other.type_name()),
            v.1,
        )),
    }
}

fn shown(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

// =====================================================================
// http
// =====================================================================

/// Taille maximale d'une réponse JSON décodée par `http`.
const MAX_JSON: usize = 16 << 20;

const HTTP_USAGE: &str =
    "http get|post|put|patch|delete URL [corps] [--headers {…}] [--full] [--timeout 30s]";

/// `http get URL`, `http post URL corps`… Une réponse JSON est décodée.
/// Un code d'erreur (4xx, 5xx) lève une erreur, sauf avec `--full` qui
/// renvoie `{status, headers, body}`.
fn http(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut timeout = std::time::Duration::from_secs(30);
    let mut full = false;
    let mut vals = Vec::new();
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        match a {
            BArg::Val(v, s) => vals.push((v, s)),
            BArg::Flag(f, s) => match f.as_str() {
                "full" => full = true,
                "headers" => match args.next() {
                    Some(BArg::Val(Value::Record(r), _)) => {
                        headers = r.into_iter().map(|(k, v)| (k, v.expose_text())).collect()
                    }
                    _ => {
                        return Err(VxsError::at(
                            ErrorKind::Syntax,
                            "--headers attend un record, ex. --headers {Authorization: $jeton}",
                            s,
                        ))
                    }
                },
                "timeout" => match args.next() {
                    Some(BArg::Val(Value::Duration(ms), _)) if ms > 0 => {
                        timeout = std::time::Duration::from_millis(ms as u64)
                    }
                    _ => {
                        return Err(VxsError::at(
                            ErrorKind::Syntax,
                            "--timeout attend une durée, ex. --timeout 10s",
                            s,
                        ))
                    }
                },
                _ => {
                    return Err(VxsError::at(
                        ErrorKind::Syntax,
                        format!("`http` ne connaît pas l'option --{f}"),
                        s,
                    ))
                }
            },
        }
    }
    let (method, url, body) = match vals.as_slice() {
        [m, u] => (text(m, "méthode")?, u.clone(), None),
        [m, u, b] => (text(m, "méthode")?, u.clone(), Some(b.0.clone())),
        _ => return Err(usage(HTTP_USAGE)),
    };
    let method = method.to_ascii_uppercase();
    if !["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"].contains(&method.as_str()) {
        return Err(usage(HTTP_USAGE));
    }
    if body.is_some() && matches!(method.as_str(), "GET" | "HEAD") {
        return Err(VxsError::new(
            ErrorKind::Syntax,
            format!("`http {}` n'envoie pas de corps", method.to_lowercase()),
        ));
    }
    let url_text = text(&url, "URL")?;
    let parsed = url::Url::parse(&url_text)
        .map_err(|e| VxsError::at(ErrorKind::Syntax, format!("URL invalide : {e}"), url.1))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(VxsError::at(
            ErrorKind::Syntax,
            "seules les URL http:// et https:// sont acceptées",
            url.1,
        ));
    }
    let host = parsed.host_str().unwrap_or_default().to_string();
    let r = it.policy.check_web(&host);
    it.denied(r)?;

    let send = move |it: &mut Interpreter| -> Result<Value> {
        // Les redirections sont suivies à la main : chaque site visité doit
        // être autorisé dans needs (sinon un site permis pourrait renvoyer
        // vers n'importe quel autre). Seuls GET et HEAD sont redirigés.
        let mut url_now = url_text.clone();
        let mut hops = 0;
        let resp = loop {
            let host_now = url::Url::parse(&url_now)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_default();
            let local = matches!(
                host_now.as_str(),
                "localhost" | "127.0.0.1" | "::1" | "[::1]"
            );
            // jamais au-delà de la limite `time` de needs (audit, entrees-04)
            let timeout = match it.deadline() {
                Some(d) => timeout.min(d.saturating_duration_since(std::time::Instant::now())),
                None => timeout,
            };
            let agent = ureq::AgentBuilder::new()
                .timeout(timeout)
                .redirects(0)
                .try_proxy_from_env(!local)
                .build();
            let mut req = agent.request(&method, &url_now);
            for (k, v) in &headers {
                req = req.set(k, v);
            }
            let resp = match &body {
                None | Some(Value::Nothing) => req.call(),
                Some(Value::String(s)) => req.send_string(s),
                Some(v @ (Value::Record(_) | Value::List(_))) => req
                    .set("Content-Type", "application/json")
                    .send_string(&serde_json::to_string(&v.to_json_exposed()).unwrap_or_default()),
                Some(v) => req.send_string(&v.expose_text()),
            };
            let resp = match resp {
                Ok(r) => r,
                Err(ureq::Error::Status(_, r)) => r,
                Err(e) => {
                    return Err(VxsError::new(
                        ErrorKind::Command,
                        format!("http {method} {url_now} : {e}"),
                    ))
                }
            };
            let redirect = matches!(resp.status(), 301 | 302 | 303 | 307 | 308)
                && matches!(method.as_str(), "GET" | "HEAD");
            let Some(next) = resp.header("location").filter(|_| redirect) else {
                break resp;
            };
            hops += 1;
            if hops > 5 {
                return Err(VxsError::new(
                    ErrorKind::Command,
                    format!("http {url_text} : trop de redirections"),
                ));
            }
            let next = url::Url::parse(&url_now)
                .and_then(|base| base.join(next))
                .map_err(|e| {
                    VxsError::new(ErrorKind::Command, format!("redirection invalide : {e}"))
                })?;
            if !matches!(next.scheme(), "http" | "https") {
                return Err(VxsError::new(
                    ErrorKind::Permission,
                    format!("refusé : redirection vers {next}"),
                ));
            }
            let r = it.policy.check_web(next.host_str().unwrap_or_default());
            it.denied(r)?;
            url_now = next.to_string();
        };
        let status = resp.status();
        let names = resp.headers_names();
        let hdrs: Vec<(String, Value)> = names
            .iter()
            .filter_map(|n| {
                resp.header(n)
                    .map(|v| (n.to_ascii_lowercase(), Value::String(v.to_string())))
            })
            .collect();
        let is_json = resp.content_type().contains("json");
        let mut raw = String::new();
        resp.into_reader()
            .take(50 * 1024 * 1024)
            .read_to_string(&mut raw)
            .map_err(|e| VxsError::new(ErrorKind::Io, format!("lecture de la réponse : {e}")))?;
        // décoder du JSON prend bien plus de mémoire que le texte : au-delà
        // de 16 Mo, erreur claire plutôt qu'un VXS à court de mémoire
        // (audit, entrees-09)
        if is_json && raw.len() > MAX_JSON {
            return Err(VxsError::new(
                ErrorKind::Io,
                format!(
                    "réponse JSON trop grosse pour être décodée ({} Mo, limite 16 Mo)",
                    raw.len() >> 20
                ),
            ));
        }
        let body = if is_json {
            Value::from_json_str(&raw).unwrap_or(Value::String(raw))
        } else {
            Value::String(raw)
        };
        if full {
            return Ok(Value::Record(vec![
                ("status".into(), Value::Int(status as i64)),
                ("headers".into(), Value::Record(hdrs)),
                ("body".into(), body),
            ]));
        }
        if status >= 400 {
            // le corps de la réponse va dans `$err.body`, pas dans le message
            // (qui est écrit dans le journal d'audit)
            let mut e = VxsError::new(
                ErrorKind::Command,
                format!("http {method} {url_text} : code {status} (réponse dans $err.body)"),
            );
            e.payload = Some(Box::new(Value::Record(vec![
                ("status".into(), Value::Int(status as i64)),
                ("url".into(), Value::String(url_text.to_string())),
                ("body".into(), body),
            ])));
            return Err(e);
        }
        Ok(body)
    };
    // lire ne modifie rien : seules les requêtes qui écrivent sont journalisées
    // et simulées en dry-run
    let m = vals[0].0.to_string().to_ascii_uppercase();
    if matches!(m.as_str(), "GET" | "HEAD") {
        send(it)
    } else {
        let shown_url = vals[1].0.to_string();
        it.act(&format!("http {}", m.to_lowercase()), &[shown_url], send)
    }
}

// =====================================================================
// sqlite
// =====================================================================

fn to_sql(v: &Value, span: Span) -> Result<rusqlite::types::Value> {
    use rusqlite::types::Value as S;
    Ok(match v {
        Value::Nothing => S::Null,
        Value::Bool(b) => S::Integer(*b as i64),
        Value::Int(i) => S::Integer(*i),
        Value::Float(f) => S::Real(*f),
        Value::Size(s) => S::Integer(*s as i64),
        Value::Duration(ms) => S::Integer(*ms),
        Value::Date(d) => S::Integer(*d),
        Value::String(s) => S::Text(s.clone()),
        Value::Path(p) => S::Text(shown(p)),
        other => {
            return Err(VxsError::at(
                ErrorKind::Type,
                format!(
                    "une valeur {} ne peut pas être un paramètre SQL",
                    other.type_name()
                ),
                span,
            ))
        }
    })
}

fn from_sql(v: rusqlite::types::ValueRef) -> Value {
    use rusqlite::types::ValueRef as R;
    match v {
        R::Null => Value::Nothing,
        R::Integer(i) => Value::Int(i),
        R::Real(f) => Value::Float(f),
        R::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        R::Blob(b) => Value::String(format!("<{} octets>", b.len())),
    }
}

fn sql_err(e: rusqlite::Error) -> VxsError {
    let msg = e.to_string();
    if msg.contains("not authorized") || msg.contains("authorization denied") {
        return VxsError::new(
            ErrorKind::Permission,
            "refusé : `sqlite` ne travaille que sur le fichier donné (ATTACH et VACUUM INTO sont interdits)",
        );
    }
    VxsError::new(ErrorKind::Command, format!("sqlite : {msg}"))
}

/// Une requête ne touche qu'au fichier autorisé : `ATTACH` (et
/// `VACUUM INTO`, qui écrit un autre fichier) ouvriraient d'autres
/// fichiers sans passer par `needs`.
fn secure(conn: &mut rusqlite::Connection) -> Result<()> {
    use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
    conn.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
        AuthAction::Attach { .. } | AuthAction::Detach { .. } => Authorization::Deny,
        // nom de fichier donné par un paramètre `?` : l'action arrive sans nom
        AuthAction::Unknown { code, .. }
            if code == rusqlite::ffi::SQLITE_ATTACH || code == rusqlite::ffi::SQLITE_DETACH =>
        {
            Authorization::Deny
        }
        _ => Authorization::Allow,
    }))
    .map_err(sql_err)
}

/// Interrompt une requête qui dépasse `time` ou reçoit Ctrl-C
/// (audit, entrees-03).
fn limit_time(conn: &mut rusqlite::Connection, deadline: Option<std::time::Instant>) -> Result<()> {
    conn.progress_handler(
        1000,
        Some(move || {
            deadline.is_some_and(|d| std::time::Instant::now() >= d)
                || crate::interpreter::INTERRUPTED.load(std::sync::atomic::Ordering::Relaxed)
        }),
    )
    .map_err(sql_err)
}

fn run_query(
    conn: &rusqlite::Connection,
    sql: &str,
    params: &[rusqlite::types::Value],
) -> Result<Value> {
    run_query_inner(conn, sql, params).map_err(|e| {
        if e.message.contains("interrupt") {
            VxsError::new(
                ErrorKind::Timeout,
                "limite de temps de `time` (needs) dépassée",
            )
        } else {
            e
        }
    })
}

fn run_query_inner(
    conn: &rusqlite::Connection,
    sql: &str,
    params: &[rusqlite::types::Value],
) -> Result<Value> {
    let mut stmt = conn.prepare(sql).map_err(sql_err)?;
    let cols: Vec<String> = stmt.column_names().map(|c| c.to_string()).collect();
    if cols.is_empty() {
        let n = stmt
            .execute(rusqlite::params_from_iter(params))
            .map_err(sql_err)?;
        return Ok(Value::Record(vec![(
            "changes".into(),
            Value::Int(n as i64),
        )]));
    }
    let mut rows = stmt
        .query(rusqlite::params_from_iter(params))
        .map_err(sql_err)?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().map_err(sql_err)? {
        let mut rec = Vec::with_capacity(cols.len());
        for (i, c) in cols.iter().enumerate() {
            rec.push((c.clone(), from_sql(row.get_ref(i).map_err(sql_err)?)));
        }
        out.push(Value::Record(rec));
    }
    Ok(Value::List(out))
}

/// `sqlite base.db "SELECT … WHERE nom = ?" $nom` : les `?` reçoivent les
/// valeurs qui suivent, sans jamais être collées dans le texte SQL.
fn sqlite(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("sqlite", args, &[])?;
    let [db, sql, params @ ..] = vals.as_slice() else {
        return Err(usage(
            "sqlite fichier.db \"requête SQL avec des ?\" valeurs…",
        ));
    };
    let path = to_path(it, &db.0, db.1)?;
    let sql_text = text(sql, "requête")?;
    let params: Vec<rusqlite::types::Value> = params
        .iter()
        .map(|(v, s)| to_sql(v, *s))
        .collect::<Result<_>>()?;
    it.check_read(&path)?;

    // une requête qui ne fait que lire s'exécute sur une connexion en lecture seule
    let deadline = it.deadline();
    if path.exists() {
        // sans droit d'écriture (ou en simulation), la base est ouverte
        // « immuable » : SQLite ne crée alors ni -wal ni -shm à côté
        // (audit, entrees-06)
        let immutable = it.dry_run || it.check_write(&path).is_err();
        let mut conn = if immutable {
            let uri = format!(
                "file:{}?immutable=1",
                path.to_string_lossy()
                    .replace('%', "%25")
                    .replace('?', "%3f")
                    .replace('#', "%23")
            );
            rusqlite::Connection::open_with_flags(
                uri,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
            )
        } else {
            rusqlite::Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        }
        .map_err(sql_err)?;
        secure(&mut conn)?;
        limit_time(&mut conn, deadline)?;
        let readonly = conn
            .prepare(&sql_text)
            .map_err(|e| sql_err(e).with_span(sql.1))?
            .readonly();
        if readonly {
            return run_query(&conn, &sql_text, &params);
        }
    }
    it.check_write(&path)?;
    let first_line: String = sql_text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect();
    it.act("sqlite", &[shown(&path), first_line], move |_| {
        let mut conn = rusqlite::Connection::open(&path).map_err(sql_err)?;
        secure(&mut conn)?;
        limit_time(&mut conn, deadline)?;
        run_query(&conn, &sql_text, &params)
    })
}

// =====================================================================
// archive
// =====================================================================

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Zip,
    Tar,
    TarGz,
}

fn kind_of(p: &Path) -> Result<Kind> {
    let n = p
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if n.ends_with(".zip") {
        Ok(Kind::Zip)
    } else if n.ends_with(".tar.gz") || n.ends_with(".tgz") {
        Ok(Kind::TarGz)
    } else if n.ends_with(".tar") {
        Ok(Kind::Tar)
    } else {
        Err(VxsError::new(
            ErrorKind::Syntax,
            format!(
                "format d'archive inconnu : {} (.zip, .tar, .tar.gz, .tgz)",
                p.display()
            ),
        ))
    }
}

fn aio(p: &Path, e: impl std::fmt::Display) -> VxsError {
    VxsError::new(ErrorKind::Io, format!("{} : {e}", p.display()))
}

/// Fichiers à archiver : (chemin sur le disque, nom dans l'archive).
fn collect(src: &Path, name: &str, out: &mut Vec<(PathBuf, String)>) -> Result<()> {
    let meta = std::fs::symlink_metadata(src).map_err(|e| aio(src, e))?;
    if meta.file_type().is_symlink() {
        return Ok(()); // les liens ne sont pas suivis
    }
    if meta.is_dir() {
        out.push((src.to_path_buf(), format!("{name}/")));
        let mut entries: Vec<_> = std::fs::read_dir(src)
            .map_err(|e| aio(src, e))?
            .filter_map(|e| e.ok())
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            collect(
                &e.path(),
                &format!("{name}/{}", e.file_name().to_string_lossy()),
                out,
            )?;
        }
    } else {
        out.push((src.to_path_buf(), name.to_string()));
    }
    Ok(())
}

fn create(dest: &Path, kind: Kind, files: &[(PathBuf, String)]) -> Result<()> {
    let f = std::fs::File::create(dest).map_err(|e| aio(dest, e))?;
    match kind {
        Kind::Zip => {
            let mut z = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (path, name) in files {
                if name.ends_with('/') {
                    z.add_directory(name.trim_end_matches('/'), opts)
                        .map_err(|e| aio(dest, e))?;
                } else {
                    z.start_file(name, opts).map_err(|e| aio(dest, e))?;
                    let mut src = std::fs::File::open(path).map_err(|e| aio(path, e))?;
                    std::io::copy(&mut src, &mut z).map_err(|e| aio(path, e))?;
                }
            }
            z.finish().map_err(|e| aio(dest, e))?;
        }
        Kind::Tar | Kind::TarGz => {
            let w: Box<dyn Write> = if kind == Kind::TarGz {
                Box::new(flate2::write::GzEncoder::new(
                    f,
                    flate2::Compression::default(),
                ))
            } else {
                Box::new(f)
            };
            let mut t = tar::Builder::new(w);
            t.follow_symlinks(false);
            for (path, name) in files {
                if name.ends_with('/') {
                    t.append_dir(name.trim_end_matches('/'), path)
                        .map_err(|e| aio(dest, e))?;
                } else {
                    t.append_path_with_name(path, name)
                        .map_err(|e| aio(dest, e))?;
                }
            }
            t.into_inner()
                .map_err(|e| aio(dest, e))?
                .flush()
                .map_err(|e| aio(dest, e))?;
        }
    }
    Ok(())
}

/// Chemin sûr d'une entrée d'archive : relatif, sans `..`.
fn safe_entry(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::Normal(x) => out.push(x),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Contenu d'une archive : (nom, taille, dossier ?, lien ?).
fn entries(file: &Path, kind: Kind) -> Result<Vec<(String, u64, bool, bool)>> {
    let f = std::fs::File::open(file).map_err(|e| aio(file, e))?;
    let mut out = Vec::new();
    match kind {
        Kind::Zip => {
            let mut z = zip::ZipArchive::new(f).map_err(|e| aio(file, e))?;
            for i in 0..z.len() {
                let e = z.by_index(i).map_err(|e| aio(file, e))?;
                let name = e.name().map_err(|e| aio(file, e))?.to_string();
                out.push((name, e.size(), e.is_dir(), e.is_symlink()));
            }
        }
        Kind::Tar | Kind::TarGz => {
            let r: Box<dyn Read> = if kind == Kind::TarGz {
                Box::new(flate2::read::GzDecoder::new(f))
            } else {
                Box::new(f)
            };
            let mut t = tar::Archive::new(r);
            for e in t.entries().map_err(|e| aio(file, e))? {
                let e = e.map_err(|e| aio(file, e))?;
                let ty = e.header().entry_type();
                let name = e
                    .path()
                    .map_err(|e| aio(file, e))?
                    .to_string_lossy()
                    .into_owned();
                out.push((
                    name,
                    e.size(),
                    ty.is_dir(),
                    ty.is_symlink() || ty.is_hard_link(),
                ));
            }
        }
    }
    Ok(out)
}

/// Un lien déjà présent dans la destination ferait écrire ailleurs.
fn no_link_inside(dest: &Path, rel: &Path) -> Result<()> {
    let mut p = dest.to_path_buf();
    for c in rel.components() {
        p.push(c);
        if std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(VxsError::new(
                ErrorKind::Permission,
                format!(
                    "refusé : {} est un lien, l'extraction écrirait ailleurs",
                    p.display()
                ),
            ));
        }
    }
    Ok(())
}

fn extract(file: &Path, kind: Kind, dest: &Path, force: bool) -> Result<usize> {
    // vérifie tout avant d'écrire quoi que ce soit
    for (name, _, _, link) in entries(file, kind)? {
        if link {
            return Err(VxsError::new(
                ErrorKind::Permission,
                format!("refusé : l'archive contient un lien ({name})"),
            ));
        }
        let Some(rel) = safe_entry(&name) else {
            return Err(VxsError::new(
                ErrorKind::Permission,
                format!("refusé : chemin dangereux dans l'archive ({name})"),
            ));
        };
        no_link_inside(dest, &rel)?;
        if !force && dest.join(&rel).is_file() {
            return Err(VxsError::new(
                ErrorKind::Io,
                format!("{} existe déjà : ajoutez --force", dest.join(rel).display()),
            ));
        }
    }
    std::fs::create_dir_all(dest).map_err(|e| aio(dest, e))?;
    let f = std::fs::File::open(file).map_err(|e| aio(file, e))?;
    let mut count = 0;
    let mut write_entry = |rel: PathBuf, is_dir: bool, r: &mut dyn Read| -> Result<()> {
        no_link_inside(dest, &rel)?;
        let target = dest.join(rel);
        if is_dir {
            std::fs::create_dir_all(&target).map_err(|e| aio(&target, e))?;
            return Ok(());
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| aio(parent, e))?;
        }
        let mut out = std::fs::File::create(&target).map_err(|e| aio(&target, e))?;
        std::io::copy(r, &mut out).map_err(|e| aio(&target, e))?;
        count += 1;
        Ok(())
    };
    match kind {
        Kind::Zip => {
            let mut z = zip::ZipArchive::new(f).map_err(|e| aio(file, e))?;
            for i in 0..z.len() {
                let mut e = z.by_index(i).map_err(|e| aio(file, e))?;
                let name = e.name().map_err(|e| aio(file, e))?.to_string();
                let rel = safe_entry(&name).ok_or_else(|| aio(file, "chemin dangereux"))?;
                let is_dir = e.is_dir();
                write_entry(rel, is_dir, &mut e)?;
            }
        }
        Kind::Tar | Kind::TarGz => {
            let r: Box<dyn Read> = if kind == Kind::TarGz {
                Box::new(flate2::read::GzDecoder::new(f))
            } else {
                Box::new(f)
            };
            let mut t = tar::Archive::new(r);
            for e in t.entries().map_err(|e| aio(file, e))? {
                let mut e = e.map_err(|e| aio(file, e))?;
                let name = e
                    .path()
                    .map_err(|e| aio(file, e))?
                    .to_string_lossy()
                    .into_owned();
                let rel = safe_entry(&name).ok_or_else(|| aio(file, "chemin dangereux"))?;
                let ty = e.header().entry_type();
                if ty.is_dir() || ty.is_file() {
                    write_entry(rel, ty.is_dir(), &mut e)?;
                }
            }
        }
    }
    Ok(count)
}

/// `archive create dest.zip source…`, `archive extract x.zip dossier`,
/// `archive list x.zip`. Formats : .zip, .tar, .tar.gz/.tgz.
fn archive(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("archive", args, &["force"])?;
    let force = flags.iter().any(|f| f == "force");
    const U: &str = "archive create dest.zip source…  |  archive extract fichier.zip dossier  |  archive list fichier.zip";
    let Some(action) = vals.first() else {
        return Err(usage(U));
    };
    let paths: Vec<PathBuf> = vals[1..]
        .iter()
        .map(|(v, s)| to_path(it, v, *s))
        .collect::<Result<_>>()?;
    match text(action, "action")?.as_str() {
        "list" => {
            let [file] = paths.as_slice() else {
                return Err(usage(U));
            };
            it.check_read(file)?;
            let list = entries(file, kind_of(file)?)?;
            Ok(Value::List(
                list.into_iter()
                    .map(|(name, size, dir, link)| {
                        let ty = if dir {
                            "dir"
                        } else if link {
                            "symlink"
                        } else {
                            "file"
                        };
                        Value::Record(vec![
                            ("name".into(), Value::String(name)),
                            ("type".into(), Value::String(ty.into())),
                            ("size".into(), Value::Size(size)),
                        ])
                    })
                    .collect(),
            ))
        }
        "create" => {
            let [dest, sources @ ..] = paths.as_slice() else {
                return Err(usage(U));
            };
            if sources.is_empty() {
                return Err(usage(U));
            }
            let kind = kind_of(dest)?;
            for s in sources {
                it.check_read(s)?;
            }
            it.check_write(dest)?;
            if dest.exists() && !force {
                return Err(VxsError::new(
                    ErrorKind::Io,
                    format!("{} existe déjà : ajoutez --force", dest.display()),
                ));
            }
            let logged: Vec<String> = paths.iter().map(|p| shown(p)).collect();
            let (dest, sources) = (dest.clone(), sources.to_vec());
            it.act("archive create", &logged, move |_| {
                let mut files = Vec::new();
                for s in &sources {
                    let name = s
                        .file_name()
                        .map_or("racine".into(), |n| n.to_string_lossy().into_owned());
                    collect(s, &name, &mut files)?;
                }
                create(&dest, kind, &files)?;
                Ok(Value::Nothing)
            })
        }
        "extract" => {
            let [file, dest] = paths.as_slice() else {
                return Err(usage(U));
            };
            let kind = kind_of(file)?;
            it.check_read(file)?;
            it.check_write(dest)?;
            let (file, dest) = (file.clone(), dest.clone());
            it.act(
                "archive extract",
                &[shown(&file), shown(&dest)],
                move |_| extract(&file, kind, &dest, force).map(|n| Value::Int(n as i64)),
            )
        }
        other => Err(VxsError::at(
            ErrorKind::Syntax,
            format!("action inconnue `{other}` ({U})"),
            action.1,
        )),
    }
}

// =====================================================================
// questions dans le terminal
// =====================================================================

fn ask(it: &mut Interpreter, prompt: &str) -> Result<String> {
    it.prompt(prompt)?;
    let mut line = String::new();
    let n = it
        .input
        .read_line(&mut line)
        .map_err(|e| VxsError::new(ErrorKind::Io, e.to_string()))?;
    if n == 0 {
        return Err(VxsError::new(
            ErrorKind::Io,
            "aucune réponse : l'entrée standard est fermée",
        ));
    }
    Ok(line.trim_end_matches(['\n', '\r']).to_string())
}

/// Lit une réponse sans l'afficher (mot de passe), si c'est un terminal.
fn ask_secret(it: &mut Interpreter, prompt: &str) -> Result<String> {
    use std::io::IsTerminal;
    if !it.interactive_input || !std::io::stdin().is_terminal() {
        return ask(it, prompt);
    }
    use crossterm::event::{read, Event, KeyCode, KeyEventKind, KeyModifiers};
    it.prompt(prompt)?;
    crossterm::terminal::enable_raw_mode()
        .map_err(|e| VxsError::new(ErrorKind::Io, e.to_string()))?;
    let mut s = String::new();
    let r = loop {
        match read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => match k.code {
                KeyCode::Enter => break Ok(()),
                KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                    break Err(VxsError::new(ErrorKind::Interrupted, "interrompu (Ctrl-C)"))
                }
                KeyCode::Char(c) => s.push(c),
                KeyCode::Backspace => {
                    s.pop();
                }
                _ => {}
            },
            Ok(_) => {}
            Err(e) => break Err(VxsError::new(ErrorKind::Io, e.to_string())),
        }
    };
    let _ = crossterm::terminal::disable_raw_mode();
    println!();
    r.map(|_| s)
}

/// `secret "texte"`, `… -> secret`, `secret --env NOM`, `secret --ask "Question"` :
/// crée une valeur secrète, jamais affichée ni écrite dans le journal.
fn secret(it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("secret", args, &["env", "ask"])?;
    max_args("secret", &vals, 1)?;
    let given = vals.first().map(|(v, s)| (v.clone(), *s));
    let txt = |v: Value, s: Span| -> Result<String> {
        match v {
            Value::String(t) => Ok(t),
            Value::Secret(x) => Ok(x.expose().to_string()),
            other => Err(VxsError::at(
                ErrorKind::Type,
                format!("`secret` attend du texte, reçu {}", other.type_name()),
                s,
            )),
        }
    };
    let value = if flags.iter().any(|f| f == "env") {
        let Some((v, s)) = given else {
            return Err(VxsError::new(ErrorKind::Syntax, "usage : secret --env NOM"));
        };
        let name = txt(v, s)?;
        if !it.policy.env_allowed(&name) {
            let r = Err(VxsError::at(
                ErrorKind::Permission,
                format!("refusé : la variable d'environnement {name} n'est pas autorisée (ajoutez `env {name}` dans needs)"),
                s,
            ));
            return it.denied(r).map(|_| Value::Nothing);
        }
        std::env::var(&name).map_err(|_| {
            VxsError::at(
                ErrorKind::Name,
                format!("variable d'environnement {name} absente"),
                s,
            )
        })?
    } else if flags.iter().any(|f| f == "ask") {
        let prompt = match given {
            Some((v, s)) => format!("{} ", txt(v, s)?),
            None => "Secret : ".into(),
        };
        ask_secret(it, &prompt)?
    } else {
        match (given, input) {
            (Some((v, s)), _) => txt(v, s)?,
            (None, Value::Nothing) => {
                return Err(VxsError::new(
                    ErrorKind::Syntax,
                    "usage : secret \"texte\" | … -> secret | secret --env NOM | secret --ask \"Question\"",
                ))
            }
            (None, v) => txt(v, Span::default())?,
        }
    };
    Ok(Value::Secret(crate::value::Secret::new(value)))
}

/// `$s -> reveal` : le texte d'un secret, pour une commande qui attend du
/// texte. Il reste masqué dans tout ce que VXS affiche ou journalise.
fn reveal(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    split("reveal", args, &[])?;
    match input {
        Value::Secret(s) => Ok(Value::String(s.expose().to_string())),
        other => Err(VxsError::new(
            ErrorKind::Type,
            format!("`reveal` attend un secret, reçu {}", other.type_name()),
        )),
    }
}

/// `input "Votre nom ?" [--secret]` : lit une ligne.
fn input(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("input", args, &["secret"])?;
    max_args("input", &vals, 1)?;
    let prompt = vals
        .first()
        .map(|v| format!("{} ", v.0))
        .unwrap_or_else(|| "> ".into());
    let answer = if flags.iter().any(|f| f == "secret") {
        ask_secret(it, &prompt)?
    } else {
        ask(it, &prompt)?
    };
    Ok(Value::String(answer))
}

/// `confirm "Supprimer ?"` : vrai pour o/oui/y/yes ; non par défaut.
fn confirm(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("confirm", args, &[])?;
    max_args("confirm", &vals, 1)?;
    let q = vals
        .first()
        .map(|v| v.0.to_string())
        .unwrap_or_else(|| "Continuer ?".into());
    for _ in 0..3 {
        match ask(it, &format!("{q} [o/N] "))?
            .trim()
            .to_lowercase()
            .as_str()
        {
            "o" | "oui" | "y" | "yes" => return Ok(Value::Bool(true)),
            "" | "n" | "non" | "no" => return Ok(Value::Bool(false)),
            _ => it.emit("répondez o (oui) ou n (non)")?,
        }
    }
    Err(VxsError::new(ErrorKind::User, "pas de réponse valide"))
}

/// `[a, b, c] -> choose "Lequel ?"` : menu numéroté, renvoie l'élément choisi.
fn choose(it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("choose", args, &[])?;
    max_args("choose", &vals, 1)?;
    let Value::List(items) = input else {
        return Err(VxsError::new(
            ErrorKind::Type,
            format!(
                "`choose` attend une liste en entrée, reçu {}",
                input.type_name()
            ),
        ));
    };
    if items.is_empty() {
        return Err(VxsError::new(
            ErrorKind::User,
            "`choose` : la liste est vide",
        ));
    }
    if let Some(q) = vals.first() {
        it.emit(&q.0.to_string())?;
    }
    for (i, v) in items.iter().enumerate() {
        let label = match v {
            Value::Record(_) => v
                .get("name")
                .map(|n| n.to_string())
                .unwrap_or_else(|_| v.to_string()),
            _ => v.to_string(),
        };
        it.emit(&format!("  {}. {label}", i + 1))?;
    }
    for _ in 0..3 {
        let a = ask(it, &format!("Choix (1-{}) : ", items.len()))?;
        if let Ok(n) = a.trim().parse::<usize>() {
            if (1..=items.len()).contains(&n) {
                return Ok(items[n - 1].clone());
            }
        }
        it.emit("numéro invalide")?;
    }
    Err(VxsError::new(ErrorKind::User, "pas de choix valide"))
}

/// `prompt-info` : {user, host, dir, git, status, duration, root}, pour
/// écrire sa propre fonction `prompt()`.
fn prompt_info(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("prompt-info", args, &[])?;
    max_args("prompt-info", &vals, 0)?;
    Ok(crate::prompt::info(it).to_value())
}

/// `exists chemin` : vrai si le fichier ou le dossier existe.
fn exists(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("exists", args, &[])?;
    let [(v, s)] = vals.as_slice() else {
        return Err(usage("exists chemin"));
    };
    let p = to_path(it, v, *s)?;
    it.check_read(&p)?;
    Ok(Value::Bool(std::fs::symlink_metadata(&p).is_ok()))
}

/// `disk [chemin]` : {total, free, used, percent} du disque qui contient le chemin.
fn disk(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("disk", args, &[])?;
    max_args("disk", &vals, 1)?;
    let p = match vals.first() {
        Some((v, s)) => to_path(it, v, *s)?,
        None => it.cwd.clone(),
    };
    it.check_read(&p)?;
    let (total, free) =
        crate::platform::disk_space(&p).map_err(|e| crate::error::io_error(&p, &e))?;
    let used = total.saturating_sub(free);
    let percent = if total == 0 {
        0.0
    } else {
        (used as f64 * 1000.0 / total as f64).round() / 10.0
    };
    Ok(Value::Record(vec![
        ("total".into(), Value::Size(total)),
        ("free".into(), Value::Size(free)),
        ("used".into(), Value::Size(used)),
        ("percent".into(), Value::Float(percent)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_entries_must_stay_inside() {
        assert_eq!(safe_entry("a/b.txt"), Some(PathBuf::from("a/b.txt")));
        assert_eq!(safe_entry("./a"), Some(PathBuf::from("a")));
        assert!(safe_entry("../etc/passwd").is_none());
        assert!(safe_entry("/etc/passwd").is_none());
        assert!(safe_entry("a/../../b").is_none());
    }
}
