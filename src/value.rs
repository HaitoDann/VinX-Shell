//! Valeurs typées de VXS. Une valeur n'est jamais redécoupée : convertie
//! en argument de programme externe, elle donne exactement un argument.

use crate::error::{ErrorKind, Result, VxsError};
use std::cmp::Ordering;
use std::fmt;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Nothing,
    Bool(bool),
    Int(i64),
    Float(f64),
    /// Taille en octets.
    Size(u64),
    String(String),
    Path(PathBuf),
    /// Durée en millisecondes (`30s`, `5min`, `7d`).
    Duration(i64),
    /// Instant, en secondes depuis 1970 (UTC) ; affiché en heure locale.
    Date(i64),
    List(Vec<Value>),
    /// Champs ordonnés.
    Record(Vec<(String, Value)>),
    /// Texte confidentiel : jamais affiché ni journalisé (`******`).
    Secret(Secret),
    /// Bloc `{ |x| … }` : appelé par `where`, `call` ou une fonction.
    Closure(Closure),
}

/// Une closure garde une copie des variables visibles à sa création ; elle
/// n'a pas d'autres droits que ceux du script.
#[derive(Clone)]
pub struct Closure(pub std::sync::Arc<(crate::ast::ClosureDef, Vec<(String, Value)>)>);

impl PartialEq for Closure {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for Closure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "closure |{}|", self.0 .0.params.join(", "))
    }
}

/// Valeur d'un secret. Son texte n'est lisible que par [`Secret::expose`]
/// (programmes externes, `http`, `reveal`) ; partout ailleurs il est masqué.
#[derive(Clone, PartialEq)]
pub struct Secret(std::sync::Arc<String>);

impl Secret {
    pub fn new(s: String) -> Secret {
        register_secret(&s);
        Secret(std::sync::Arc::new(s))
    }
    /// Secret construit avec un autre (`"Bearer $jeton"`) : déjà masqué par
    /// sa partie secrète, il n'est pas enregistré une seconde fois.
    pub fn derived(s: String) -> Secret {
        Secret(std::sync::Arc::new(s))
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
    /// Affichage : seules les parties secrètes sont masquées ; si aucune ne
    /// l'est (secret très court), tout est masqué.
    pub fn shown(&self) -> String {
        match mask(&self.0) {
            std::borrow::Cow::Owned(m) => m,
            std::borrow::Cow::Borrowed(_) => MASK.to_string(),
        }
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Secret(******)")
    }
}

/// Texte affiché à la place d'un secret.
pub const MASK: &str = "******";

static SECRETS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
static ANY_SECRET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Retient un secret pour le masquer dans toute sortie (affichage, erreurs,
/// journal d'audit). Les secrets de moins de 3 caractères ne sont pas
/// masqués dans le texte (trop de faux positifs), mais restent des secrets.
pub fn register_secret(s: &str) {
    if s.chars().count() < 3 {
        return;
    }
    let mut v = SECRETS.lock().unwrap_or_else(|e| e.into_inner());
    if !v.iter().any(|x| x == s) {
        v.push(s.to_string());
        // les plus longs d'abord : un secret qui en contient un autre
        v.sort_by_key(|x| std::cmp::Reverse(x.len()));
    }
    ANY_SECRET.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Remplace dans `text` tout secret connu par `******`.
pub fn mask(text: &str) -> std::borrow::Cow<'_, str> {
    if !ANY_SECRET.load(std::sync::atomic::Ordering::Relaxed) {
        return std::borrow::Cow::Borrowed(text);
    }
    let v = SECRETS.lock().unwrap_or_else(|e| e.into_inner());
    if !v.iter().any(|s| text.contains(s.as_str())) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = text.to_string();
    for s in v.iter() {
        if out.contains(s.as_str()) {
            out = out.replace(s.as_str(), MASK);
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Affichage d'un décimal : toujours avec un point (`1.0`), arrondi à 15
/// chiffres significatifs (`0.1 + 0.2` → `0.3`).
pub fn format_float(x: f64) -> String {
    if !x.is_finite() {
        return x.to_string();
    }
    let rounded: f64 = format!("{x:.14e}").parse().unwrap_or(x);
    let s = rounded.to_string();
    if s.contains(['.', 'e', 'E']) {
        s
    } else {
        format!("{s}.0")
    }
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Nothing => "nothing",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Size(_) => "size",
            Value::String(_) => "string",
            Value::Path(_) => "path",
            Value::Duration(_) => "duration",
            Value::Date(_) => "date",
            Value::List(_) => "list",
            Value::Closure(_) => "closure",
            Value::Record(_) => "record",
            Value::Secret(_) => "secret",
        }
    }

    pub fn get(&self, field: &str) -> Result<Value> {
        match self {
            Value::Record(fields) => fields
                .iter()
                .find(|(k, _)| k == field)
                .map(|(_, v)| v.clone())
                .or_else(|| {
                    // `.ext`, `.stem`, `.parent` d'une ligne de `ls` : tirés de `.path`
                    match fields.iter().find(|(k, _)| k == "path") {
                        Some((_, Value::Path(p))) if matches!(field, "ext" | "stem" | "parent") => {
                            path_field(p, field)
                        }
                        _ => None,
                    }
                })
                .ok_or_else(|| {
                    let known: Vec<&str> = fields.iter().map(|(k, _)| k.as_str()).collect();
                    let hint = crate::suggest::hint(field, &known, ".");
                    // une longue liste (variables d'environnement) n'est pas
                    // recopiée : illisible, et bavarde sur l'environnement
                    if known.len() > 12 {
                        return VxsError::new(
                            ErrorKind::Name,
                            format!("champ `{field}` absent ({} champs){hint}", known.len()),
                        );
                    }
                    VxsError::new(
                        ErrorKind::Name,
                        format!(
                            "champ `{field}` absent (champs : {}){hint}",
                            known.join(", ")
                        ),
                    )
                }),
            // `$l.0`, `$l.-1` : élément par sa position
            Value::List(items) if field.parse::<i64>().is_ok() => {
                let i: i64 = field.parse().unwrap_or(0);
                let n = items.len() as i64;
                let at = if i < 0 { n + i } else { i };
                if (0..n).contains(&at) {
                    Ok(items[at as usize].clone())
                } else {
                    Err(VxsError::new(
                        ErrorKind::Name,
                        format!(
                            "position {i} hors de la liste ({n} éléments) ; `?` pour obtenir null"
                        ),
                    ))
                }
            }
            Value::List(items) => Ok(Value::List(
                items.iter().map(|v| v.get(field)).collect::<Result<_>>()?,
            )),
            Value::Path(p) => path_field(p, field).ok_or_else(|| {
                VxsError::new(
                    ErrorKind::Name,
                    format!(
                        "un chemin n'a pas de champ `{field}` (champs : name, stem, ext, parent)"
                    ),
                )
            }),
            Value::String(_) => Err(VxsError::new(
                ErrorKind::Type,
                format!(
                    "impossible de lire le champ `{field}` d'un texte ; pour coller du texte après une variable, écrivez {}",
                    format_args!("\"${{x}}.{field}\"")
                ),
            )),
            other => Err(VxsError::new(
                ErrorKind::Type,
                format!(
                    "impossible de lire le champ `{field}` d'une valeur de type {}",
                    other.type_name()
                ),
            )),
        }
    }

    /// Conversion en argument de programme externe : exactement un argument.
    pub fn to_arg(&self) -> Result<String> {
        match self {
            Value::String(s) => Ok(s.clone()),
            Value::Path(p) => Ok(p.to_string_lossy().into_owned()),
            Value::Int(i) => Ok(i.to_string()),
            Value::Float(f) => Ok(format_float(*f)),
            Value::Size(b) => Ok(b.to_string()),
            Value::Bool(b) => Ok(b.to_string()),
            // programmes externes : secondes (`sleep 1.5`), date ISO 8601
            Value::Duration(ms) => Ok(if ms % 1000 == 0 { (ms / 1000).to_string() } else { format!("{}", *ms as f64 / 1000.0) }),
            Value::Date(_) => Ok(self.to_string().replace(' ', "T")),
            // un programme externe reçoit le vrai texte (le journal, lui, le masque)
            Value::Secret(s) => Ok(s.expose().to_string()),
            other => Err(VxsError::new(
                ErrorKind::Type,
                format!(
                    "une valeur de type {} ne peut pas être passée à un programme externe ; convertissez-la explicitement",
                    other.type_name()
                ),
            )),
        }
    }

    /// Texte envoyé sur l'entrée standard d'un programme externe.
    pub fn to_stdin(&self) -> Result<String> {
        match self {
            Value::Nothing => Ok(String::new()),
            Value::List(items) => {
                let mut s = String::new();
                for i in items {
                    s.push_str(&i.to_arg()?);
                    s.push('\n');
                }
                Ok(s)
            }
            v => v.to_arg(),
        }
    }

    /// Comparaison d'ordre (`<`, `>`, `sort`) : seulement entre types compatibles.
    pub fn compare(&self, other: &Value) -> Result<Ordering> {
        use Value::*;
        let ord = match (self, other) {
            (Int(a), Int(b)) => a.cmp(b),
            (Size(a), Size(b)) => a.cmp(b),
            (String(a), String(b)) => a.cmp(b),
            (Path(a), Path(b)) => a.cmp(b),
            (Bool(a), Bool(b)) => a.cmp(b),
            (Duration(a), Duration(b)) => a.cmp(b),
            (Date(a), Date(b)) => a.cmp(b),
            (Int(a), Float(b)) => (*a as f64).partial_cmp(b).unwrap_or(Ordering::Equal),
            (Float(a), Int(b)) => a.partial_cmp(&(*b as f64)).unwrap_or(Ordering::Equal),
            (Float(a), Float(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
            _ => {
                return Err(VxsError::new(
                    ErrorKind::Type,
                    format!(
                        "impossible de comparer {} et {}",
                        self.type_name(),
                        other.type_name()
                    ),
                ))
            }
        };
        Ok(ord)
    }

    /// Égalité : toujours définie ; les nombres int/float se comparent entre eux.
    pub fn equals(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Int(a), Value::Float(b)) | (Value::Float(b), Value::Int(a)) => {
                (*a as f64) == *b
            }
            (Value::Secret(a), Value::String(b)) | (Value::String(b), Value::Secret(a)) => {
                a.expose() == b
            }
            _ => self == other,
        }
    }

    /// Rendu pour l'affichage (tableaux pour les listes de records).
    pub fn render(&self) -> String {
        match self {
            Value::List(items)
                if !items.is_empty() && items.iter().all(|v| matches!(v, Value::Record(_))) =>
            {
                render_table(items)
            }
            Value::List(items) => items
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join("\n"),
            Value::Record(fields) => {
                let w = fields
                    .iter()
                    .map(|(k, _)| k.chars().count())
                    .max()
                    .unwrap_or(0);
                fields
                    .iter()
                    .map(|(k, v)| format!("{k:<w$} : {}", visible(&v.to_string())))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            v => v.to_string(),
        }
    }
}

/// `1h 30min`, `45s`, `250ms`…
pub fn human_duration(ms: i64) -> String {
    if ms == 0 {
        return "0s".into();
    }
    let sign = if ms < 0 { "-" } else { "" };
    let mut rest = ms.unsigned_abs();
    let mut parts = Vec::new();
    for (unit, size) in [
        ("d", 86_400_000u64),
        ("h", 3_600_000),
        ("min", 60_000),
        ("s", 1000),
        ("ms", 1),
    ] {
        if rest >= size {
            parts.push(format!("{}{unit}", rest / size));
            rest %= size;
        }
    }
    format!("{sign}{}", parts.join(" "))
}

/// Date en heure locale : `2026-12-13 15:42`.
pub fn format_date(secs: i64) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_opt(secs, 0) {
        chrono::LocalResult::Single(d) | chrono::LocalResult::Ambiguous(d, _) => {
            d.format("%Y-%m-%d %H:%M").to_string()
        }
        chrono::LocalResult::None => secs.to_string(),
    }
}

/// `30s`, `500ms`, `5min`, `2h`, `7d`, `1.5h` → millisecondes.
pub fn parse_duration_ms(w: &str) -> Option<i64> {
    let split = w.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let (num, unit) = w.split_at(split);
    let mult: f64 = match unit {
        "ms" => 1.0,
        "s" | "sec" => 1000.0,
        "min" => 60_000.0,
        "h" => 3_600_000.0,
        "d" => 86_400_000.0,
        "w" => 604_800_000.0,
        _ => return None,
    };
    let n: f64 = num.parse().ok()?;
    Some((n * mult).round() as i64)
}

pub fn human_size(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

/// Largeur disponible pour un tableau : celle du terminal, sinon illimitée.
fn table_width() -> usize {
    use std::io::IsTerminal;
    if let Ok(w) = std::env::var("VXS_TABLE_WIDTH") {
        return w.parse().unwrap_or(usize::MAX);
    }
    if std::io::stdout().is_terminal() {
        if let Ok((w, _)) = crossterm::terminal::size() {
            return w as usize;
        }
    }
    usize::MAX
}

fn render_table(rows: &[Value]) -> String {
    render_table_in(rows, table_width())
}

/// Tableau complet, sans masquer de colonne (vue navigable du REPL).
pub fn render_table_wide(rows: &[Value]) -> String {
    render_table_in(rows, usize::MAX)
}

/// Caractères de contrôle rendus visibles (`\e`, `\n`…) dans un tableau ou
/// un record : un nom de fichier ne pilote pas le terminal (audit,
/// entrees-07). Les valeurs elles-mêmes ne changent pas.
fn visible(s: &str) -> String {
    if !s.chars().any(char::is_control) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\x1b' => out.push_str("\\e"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn render_table_in(rows: &[Value], max: usize) -> String {
    let mut cols: Vec<String> = Vec::new();
    for r in rows {
        if let Value::Record(f) = r {
            for (k, _) in f {
                if !cols.contains(k) {
                    cols.push(k.clone());
                }
            }
        }
    }
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            cols.iter()
                .map(|c| {
                    r.get(c)
                        .map(|v| visible(&v.to_string()))
                        .unwrap_or_default()
                })
                .collect()
        })
        .collect();
    let widths: Vec<usize> = cols
        .iter()
        .enumerate()
        .map(|(i, c)| {
            cells
                .iter()
                .map(|row| row[i].chars().count())
                .chain([c.chars().count()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    // Dans un terminal, on garde les colonnes qui tiennent dans la largeur.
    let mut keep = cols.len();
    let mut used = 0;
    for (i, w) in widths.iter().enumerate() {
        used += w + if i > 0 { 2 } else { 0 };
        if i > 0 && used > max {
            keep = i;
            break;
        }
    }
    let hidden: Vec<String> = cols.split_off(keep);
    let cells: Vec<Vec<String>> = cells
        .into_iter()
        .map(|mut r| {
            r.truncate(keep);
            r
        })
        .collect();
    let widths = &widths[..keep];
    let line = |vals: &[String]| {
        vals.iter()
            .zip(widths)
            .map(|(v, w)| format!("{v:<w$}"))
            .collect::<Vec<_>>()
            .join("  ")
            .trim_end()
            .to_string()
    };
    let mut out = vec![
        line(&cols),
        widths
            .iter()
            .map(|w| "─".repeat(*w))
            .collect::<Vec<_>>()
            .join("  "),
    ];
    out.extend(cells.iter().map(|r| line(r)));
    if !hidden.is_empty() {
        out.push(format!(
            "({} colonne(s) masquée(s) faute de place : {} — voir avec `select`)",
            hidden.len(),
            hidden.join(", ")
        ));
    }
    out.join("\n")
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Nothing => write!(f, ""),
            Value::Closure(c) => write!(f, "{{ |{}| … }}", c.0 .0.params.join(", ")),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => f.write_str(&format_float(*x)),
            Value::Size(b) => write!(f, "{}", human_size(*b)),
            Value::String(s) => write!(f, "{s}"),
            Value::Path(p) => write!(f, "{}", p.display()),
            Value::Duration(ms) => write!(f, "{}", human_duration(*ms)),
            Value::Date(secs) => write!(f, "{}", format_date(*secs)),
            Value::Secret(s) => write!(f, "{}", s.shown()),
            Value::List(items) => {
                write!(f, "[")?;
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", v.debug_repr())?;
                }
                write!(f, "]")
            }
            Value::Record(fields) => {
                write!(f, "{{")?;
                for (i, (k, v)) in fields.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{k}: {}", v.debug_repr())?;
                }
                write!(f, "}}")
            }
        }
    }
}

impl Value {
    /// Représentation dans une liste ou un record : les chaînes gardent leurs guillemets.
    fn debug_repr(&self) -> String {
        match self {
            Value::String(s) => format!("{s:?}"),
            Value::Nothing => "null".into(),
            v => v.to_string(),
        }
    }
}

/// Champs d'un chemin : `name` (a.tar.gz), `stem` (a.tar), `ext` (gz, en
/// minuscules, sans point ; vide s'il n'y en a pas), `parent`.
pub fn path_field(p: &std::path::Path, field: &str) -> Option<Value> {
    let s = |o: Option<&std::ffi::OsStr>| {
        o.map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    Some(match field {
        "name" => Value::String(s(p.file_name())),
        "stem" => Value::String(s(p.file_stem())),
        "ext" => Value::String(s(p.extension()).to_lowercase()),
        "parent" => Value::Path(p.parent().map(|x| x.to_path_buf()).unwrap_or_default()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(pairs: &[(&str, Value)]) -> Value {
        Value::Record(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        )
    }

    #[test]
    fn to_arg_is_single_argument() {
        assert_eq!(
            Value::String("a b; rm -rf /".into()).to_arg().unwrap(),
            "a b; rm -rf /"
        );
        assert_eq!(Value::Size(2048).to_arg().unwrap(), "2048");
        assert!(Value::List(vec![]).to_arg().is_err());
        assert!(rec(&[]).to_arg().is_err());
    }

    #[test]
    fn field_access() {
        let r = rec(&[
            ("name", Value::String("a".into())),
            ("size", Value::Size(3)),
        ]);
        assert_eq!(r.get("size").unwrap(), Value::Size(3));
        assert_eq!(r.get("nope").unwrap_err().kind, ErrorKind::Name);
        let l = Value::List(vec![r.clone(), r]);
        assert_eq!(
            l.get("size").unwrap(),
            Value::List(vec![Value::Size(3), Value::Size(3)])
        );
        assert_eq!(Value::Int(1).get("x").unwrap_err().kind, ErrorKind::Type);
    }

    #[test]
    fn compare_and_equality() {
        assert_eq!(
            Value::Size(1).compare(&Value::Size(2)).unwrap(),
            Ordering::Less
        );
        assert_eq!(
            Value::Int(2).compare(&Value::Float(1.5)).unwrap(),
            Ordering::Greater
        );
        assert!(Value::Size(1).compare(&Value::String("a".into())).is_err());
        assert!(Value::Int(1).equals(&Value::Float(1.0)));
        assert!(!Value::Int(1).equals(&Value::String("1".into())));
    }

    #[test]
    fn display() {
        assert_eq!(human_size(1_500_000), "1.5 MB");
        assert_eq!(human_size(12), "12 B");
        let l = Value::List(vec![
            Value::String("a".into()),
            Value::Int(1),
            Value::Nothing,
        ]);
        assert_eq!(l.to_string(), "[\"a\", 1, null]");
        let t = Value::List(vec![rec(&[
            ("n", Value::String("x".into())),
            ("s", Value::Size(5)),
        ])])
        .render();
        assert_eq!(t, "n  s\n─  ───\nx  5 B");
    }

    #[test]
    fn stdin_of_list_is_lines() {
        let l = Value::List(vec![Value::String("a".into()), Value::Int(2)]);
        assert_eq!(l.to_stdin().unwrap(), "a\n2\n");
    }
}

// ---- conversion JSON ----

impl Value {
    /// JSON pour l'affichage ou un fichier : les secrets sont masqués.
    pub fn to_json(&self) -> serde_json::Value {
        self.to_json_with(false)
    }

    /// JSON envoyé à un service autorisé (`http`) : les secrets sont lisibles.
    pub fn to_json_exposed(&self) -> serde_json::Value {
        self.to_json_with(true)
    }

    /// Texte d'une valeur pour un service autorisé : un secret est lisible.
    pub fn expose_text(&self) -> String {
        match self {
            Value::Secret(s) => s.expose().to_string(),
            other => other.to_string(),
        }
    }

    fn to_json_with(&self, expose: bool) -> serde_json::Value {
        use serde_json::Value as J;
        match self {
            Value::Secret(s) if expose => J::String(s.expose().to_string()),
            Value::Secret(_) => J::String(MASK.into()),
            Value::Closure(c) => J::String(Value::Closure(c.clone()).to_string()),
            Value::Nothing => J::Null,
            Value::Bool(b) => J::Bool(*b),
            Value::Int(i) => J::from(*i),
            Value::Float(f) => serde_json::Number::from_f64(*f).map_or(J::Null, J::Number),
            Value::Size(b) => J::from(*b),
            Value::String(s) => J::String(s.clone()),
            Value::Path(p) => J::String(p.to_string_lossy().into_owned()),
            Value::Duration(_) => J::String(self.to_string()),
            // ISO 8601 avec secondes et fuseau : lisible par tous les outils
            Value::Date(d) => {
                use chrono::TimeZone;
                match chrono::Local.timestamp_opt(*d, 0).earliest() {
                    Some(t) => J::String(t.to_rfc3339_opts(chrono::SecondsFormat::Secs, false)),
                    None => J::String(self.to_string()),
                }
            }
            Value::List(l) => J::Array(l.iter().map(|v| v.to_json_with(expose)).collect()),
            Value::Record(r) => J::Object(
                r.iter()
                    .map(|(k, v)| (k.clone(), v.to_json_with(expose)))
                    .collect(),
            ),
        }
    }

    pub fn to_json_string(&self) -> String {
        serde_json::to_string_pretty(&self.to_json()).unwrap_or_default()
    }

    pub fn from_json(j: serde_json::Value) -> Value {
        use serde_json::Value as J;
        match j {
            J::Null => Value::Nothing,
            J::Bool(b) => Value::Bool(b),
            J::Number(n) => n
                .as_i64()
                .map(Value::Int)
                .unwrap_or_else(|| Value::Float(n.as_f64().unwrap_or(0.0))),
            J::String(s) => Value::String(s),
            J::Array(a) => Value::List(a.into_iter().map(Value::from_json).collect()),
            J::Object(o) => Value::Record(
                o.into_iter()
                    .map(|(k, v)| (k, Value::from_json(v)))
                    .collect(),
            ),
        }
    }

    pub fn from_json_str(s: &str) -> Result<Value> {
        serde_json::from_str(s)
            .map(Value::from_json)
            .map_err(|e| VxsError::new(ErrorKind::Type, format!("JSON invalide : {e}")))
    }
}

#[cfg(test)]
mod json_tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let v = Value::Record(vec![
            (
                "a".into(),
                Value::List(vec![Value::Int(1), Value::Float(1.5), Value::Nothing]),
            ),
            ("b".into(), Value::String("x".into())),
            ("c".into(), Value::Bool(true)),
        ]);
        assert_eq!(Value::from_json_str(&v.to_json_string()).unwrap(), v);
        assert_eq!(Value::Size(10).to_json(), serde_json::json!(10));
        assert!(Value::from_json_str("{").is_err());
    }
}
