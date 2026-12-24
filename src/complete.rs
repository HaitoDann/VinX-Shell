//! Complétion des noms de champs après `.` dans le REPL.
//!
//! `ls . -> where .si` + Tab propose `.size` : on connaît les champs que
//! produit chaque commande (`ls`, `disk`, `history`…). Les étapes `where`,
//! `sort`, `first`… les gardent, `select` les restreint, `group-by` les
//! remplace par `{group, count, items}`. `open x.csv` lit l'en-tête du
//! fichier ; `$var.` utilise la vraie valeur de la variable.

use std::collections::HashMap;
use std::path::Path;

/// Champs produits par les commandes intégrées (liste de records ou record).
pub fn command_fields(cmd: &str, args: &[&str]) -> Option<Vec<String>> {
    let f: &[&str] = match cmd {
        "ls" => &["name", "type", "size", "modified", "path"],
        "disk" => &["total", "free", "used", "percent"],
        "prompt-info" => &["user", "host", "dir", "git", "status", "duration", "root"],
        "sandbox" => &[
            "enabled",
            "filesystem",
            "network",
            "landlock_abi",
            "syscalls",
            "job_object",
        ],
        "history" => &["date", "command", "dir", "duration", "status"],
        "http" if args.contains(&"--full") => &["status", "headers", "body"],
        "archive" if args.first() == Some(&"list") => &["name", "type", "size"],
        _ => return None,
    };
    Some(f.iter().map(|s| s.to_string()).collect())
}

/// Étapes qui gardent la forme de leur entrée.
const KEEP: &[&str] = &[
    "where", "sort", "first", "last", "skip", "reverse", "uniq", "save", "print",
];

/// Découpe un texte en parties de premier niveau séparées par `->` ou `|`
/// (hors chaînes, parenthèses et accolades).
fn split_stages(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0usize);
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' | '{' | '[' => depth += 1,
                ')' | '}' | ']' => depth -= 1,
                '|' if depth == 0 => {
                    out.push(&text[start..i]);
                    start = i + 1;
                }
                '-' if depth == 0 && b.get(i + 1) == Some(&b'>') => {
                    out.push(&text[start..i]);
                    start = i + 2;
                    i += 1;
                }
                _ => {}
            },
        }
        i += 1;
    }
    out.push(&text[start..]);
    out
}

/// Position du dernier `(` ou `{` non refermé (hors chaînes).
fn innermost_open(text: &str) -> Option<usize> {
    let mut stack = Vec::new();
    let mut quote = None::<char>;
    for (i, c) in text.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' | '{' => stack.push(i),
                ')' | '}' => {
                    stack.pop();
                }
                _ => {}
            },
        }
    }
    stack.pop()
}

/// Mots d'une étape (premier mot = la commande).
fn words(stage: &str) -> Vec<&str> {
    stage.split_whitespace().collect()
}

/// Champs des éléments qui sortent d'une suite d'étapes.
fn fields_of(
    stages: &[&str],
    vars: &HashMap<String, Vec<String>>,
    cwd: &Path,
) -> Option<Vec<String>> {
    let (first, rest) = stages.split_first()?;
    let w = words(first);
    let head = *w.first()?;
    let mut fields = if let Some(v) = head.strip_prefix('$') {
        vars.get(v)?.clone()
    } else if head == "open" {
        let p = w.get(1)?.trim_matches(['"', '\'']);
        csv_header(&crate::permissions::expand(
            p,
            cwd,
            &crate::platform::home_dir(),
        ))?
    } else {
        command_fields(head.trim_start_matches(['^', '!']), &w[1..])?
    };
    for st in rest {
        let w = words(st);
        match w.first().copied() {
            Some(c) if KEEP.contains(&c) => {}
            Some("select") => {
                fields = w[1..]
                    .iter()
                    .map(|f| f.trim_start_matches('.').to_string())
                    .filter(|f| !f.is_empty())
                    .collect();
            }
            Some("group-by") => fields = vec!["group".into(), "count".into(), "items".into()],
            _ => return None,
        }
    }
    Some(fields)
}

/// En-tête d'un fichier CSV ou TSV (première ligne).
fn csv_header(p: &Path) -> Option<Vec<String>> {
    let ext = p.extension()?.to_string_lossy().to_ascii_lowercase();
    let delim = match ext.as_str() {
        "csv" => b',',
        "tsv" => b'\t',
        _ => return None,
    };
    let f = std::fs::File::open(p).ok()?;
    let mut r = csv::ReaderBuilder::new().delimiter(delim).from_reader(f);
    Some(r.headers().ok()?.iter().map(str::to_string).collect())
}

/// Champs disponibles pour un `.champ` tapé à la fin de `before`.
pub fn row_fields(
    before: &str,
    vars: &HashMap<String, Vec<String>>,
    cwd: &Path,
) -> Option<Vec<String>> {
    let mut ctx = before;
    loop {
        let open = innermost_open(ctx);
        let seg = match open {
            Some(i) => &ctx[i + 1..],
            None => ctx,
        };
        let stages = split_stages(seg);
        if stages.len() > 1 {
            // `ls . -> where .si` : champs de l'entrée de l'étape en cours
            return fields_of(&stages[..stages.len() - 1], vars, cwd);
        }
        // première étape d'un bloc : `where (.name -> …)` ou `each { .na`
        // → l'élément vient de l'étape qui contient ce bloc
        let i = open?;
        ctx = &ctx[..i];
        let stages = split_stages(ctx);
        let cur = words(stages.last()?);
        if matches!(cur.first(), Some(&"where") | Some(&"each") | Some(&"sort")) {
            return fields_of(&stages[..stages.len() - 1], vars, cwd);
        }
    }
}

/// Complétion : (début du mot remplacé, propositions). `None` si le mot
/// en cours n'est pas un champ.
pub fn complete_field(
    before: &str,
    vars: &HashMap<String, Vec<String>>,
    cwd: &Path,
) -> Option<(usize, Vec<String>)> {
    let start = before
        .rfind(|c: char| c.is_whitespace() || "(){}[],".contains(c))
        .map_or(0, |i| i + 1);
    let word = &before[start..];
    // `$var.ch`
    if let Some(rest) = word.strip_prefix('$') {
        let (var, partial) = rest.split_once('.')?;
        if partial.contains('.') {
            return None;
        }
        let fields = vars.get(var)?;
        let c = fields
            .iter()
            .filter(|f| f.starts_with(partial))
            .map(|f| format!("${var}.{f}"))
            .collect();
        return Some((start, c));
    }
    // `.ch` (champ de l'élément en cours)
    let partial = word.strip_prefix('.')?;
    if partial.contains(['.', '/', '\\']) {
        return None;
    }
    let fields = row_fields(&before[..start], vars, cwd)?;
    let c = fields
        .into_iter()
        .filter(|f| f.starts_with(partial))
        .map(|f| format!(".{f}"))
        .collect();
    Some((start, c))
}

/// Champs d'une valeur (record, ou liste de records) pour `$var.`.
pub fn value_fields(v: &crate::value::Value) -> Option<Vec<String>> {
    use crate::value::Value;
    match v {
        Value::Record(f) => Some(f.iter().map(|(k, _)| k.clone()).collect()),
        Value::List(items) => {
            let mut out: Vec<String> = Vec::new();
            for r in items.iter().take(50) {
                let Value::Record(f) = r else { return None };
                for (k, _) in f {
                    if !out.contains(k) {
                        out.push(k.clone());
                    }
                }
            }
            (!out.is_empty()).then_some(out)
        }
        _ => None,
    }
}

/// Options connues d'une commande intégrée, tirées de son aide.
pub fn option_candidates(command: &str, prefix: &str) -> Vec<String> {
    let Some((_, usage, _, _)) = crate::help::COMMANDS.iter().find(|(n, ..)| *n == command) else {
        return vec![];
    };
    let mut out: Vec<String> = usage
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .filter(|w| w.starts_with("--") && w.len() > 2 && w.starts_with(prefix))
        .map(|w| w.to_string())
        .collect();
    out.sort();
    out.dedup();
    out
}

pub fn pairs(c: Vec<String>) -> Vec<Candidate> {
    c.into_iter()
        .map(|s| Candidate {
            display: s.clone(),
            replacement: s,
        })
        .collect()
}

/// Commandes connues : builtins, fonctions, programmes du PATH.
pub fn command_candidates(prefix: &str, functions: &[String]) -> Vec<String> {
    let mut out: Vec<String> = crate::builtins::all_names()
        .map(|s| s.to_string())
        .chain(functions.iter().cloned())
        .collect();
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            if let Ok(rd) = std::fs::read_dir(dir) {
                out.extend(
                    rd.flatten()
                        .map(|e| crate::platform::command_name(&e.file_name().to_string_lossy())),
                );
            }
        }
    }
    out.retain(|c| c.starts_with(prefix));
    out.sort();
    out.dedup();
    out
}

/// Chemins qui complètent `word`, cherchés depuis le dossier courant de VXS
/// (celui de `cd`, pas celui du lancement). Un nom avec des espaces est mis
/// entre guillemets, la seule forme que VXS accepte.
pub fn file_candidates(word: &str, cwd: &std::path::Path) -> Vec<Candidate> {
    let quoted = word.starts_with('"');
    let w = word.trim_matches('"');
    let (dir_part, prefix) = match w.rfind(['/', std::path::MAIN_SEPARATOR]) {
        Some(i) => (&w[..=i], &w[i + 1..]),
        None => ("", w),
    };
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let dir = if dir_part.is_empty() {
        cwd.to_path_buf()
    } else {
        crate::permissions::expand(dir_part, cwd, &home)
    };
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<Candidate> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with(prefix) || (name.starts_with('.') && !prefix.starts_with('.')) {
                return None;
            }
            let is_dir = e.path().is_dir();
            let path = format!("{dir_part}{name}{}", if is_dir { "/" } else { "" });
            let replacement = if quoted || path.contains([' ', '\'', '"', '$', '#']) {
                format!("\"{}\"", path.trim_start_matches('"'))
            } else {
                path
            };
            Some(Candidate {
                display: format!("{name}{}", if is_dir { "/" } else { "" }),
                replacement,
            })
        })
        .collect();
    out.sort_by(|a, b| a.display.cmp(&b.display));
    out
}

/// Une proposition de complétion : ce qui est montré et ce qui est inséré.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub display: String,
    pub replacement: String,
}

/// Complétion de la ligne jusqu'à `pos` (REPL et console de l'IDE) :
/// renvoie le début du mot remplacé et les propositions.
pub fn candidates(
    line: &str,
    pos: usize,
    vars: &[String],
    functions: &[String],
    var_fields: &HashMap<String, Vec<String>>,
    cwd: &Path,
) -> (usize, Vec<Candidate>) {
    let before = &line[..pos];
    let start = before
        .rfind(|c: char| c.is_whitespace() || "|;{(".contains(c))
        .map_or(0, |i| i + 1);
    let word = &before[start..];
    // `.champ` ou `$var.champ` : champs connus de la valeur en cours
    if let Some((at, c)) = complete_field(before, var_fields, cwd) {
        if !c.is_empty() {
            return (at, pairs(c));
        }
    }
    let prev = before[..start].trim_end();
    let command_pos = prev.is_empty()
        || prev.ends_with(['|', ';', '{', '('])
        || prev.ends_with(" =")
        || prev.ends_with("->");
    if let Some(name) = word.strip_prefix('$') {
        let c = vars
            .iter()
            .filter(|v| v.starts_with(name))
            .map(|v| format!("${v}"))
            .collect();
        return (start, pairs(c));
    }
    if word.starts_with("--") {
        // la commande du segment en cours : premier mot après le dernier séparateur
        let seg_start = before[..start]
            .rfind("->")
            .map(|i| i + 2)
            .max(before[..start].rfind(['|', ';', '{', '(']).map(|i| i + 1))
            .unwrap_or(0);
        let cmd = before[seg_start..start]
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_start_matches(['^', '!']);
        let c = option_candidates(cmd, word);
        if !c.is_empty() {
            return (start, pairs(c));
        }
    }
    if command_pos && !word.contains('/') && !word.starts_with(['~', '.', '$', '"']) {
        let mut c = command_candidates(word, functions);
        // après `->`, une commande VXS (ou une fonction) est bien plus
        // probable qu'un programme du PATH : elles passent en tête
        if prev.ends_with("->") {
            c.sort_by_key(|n| !(crate::builtins::lookup(n).is_some() || functions.contains(n)));
        }
        return (start, pairs(c));
    }
    (start, file_candidates(word, cwd))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(before: &str) -> Vec<String> {
        let mut vars = HashMap::new();
        vars.insert(
            "conf".to_string(),
            vec!["host".to_string(), "port".to_string()],
        );
        complete_field(before, &vars, Path::new("."))
            .map(|(_, v)| v)
            .unwrap_or_default()
    }

    #[test]
    fn fields_follow_the_pipeline() {
        assert_eq!(c("ls . -> where .si"), vec![".size"]);
        assert_eq!(c("ls ~ -> sort .m"), vec![".modified"]);
        assert_eq!(
            c("ls . -> where .size > 1mb -> select .name .size -> sort .s"),
            vec![".size"]
        );
        assert_eq!(c("ls . -> group-by .type -> sort .c"), vec![".count"]);
        assert_eq!(c("ls . -> each { print .na"), vec![".name"]);
        assert_eq!(c("ls . -> where (.na"), vec![".name"]);
        assert_eq!(c("history -> where .st"), vec![".status"]);
        assert_eq!(c("print $conf.h"), vec!["$conf.host"]);
        assert_eq!(c("$conf -> select .p"), vec![".port"]);
        // inconnu : rien (pas de fausse proposition)
        assert!(c("^git log -> lines -> where .x").is_empty());
        assert!(c("cd ./sou").is_empty());
    }

    #[test]
    fn csv_header_is_read() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("v.csv"), "ville,montant\nParis,3\n").unwrap();
        let r = complete_field("open v.csv -> where .m", &HashMap::new(), d.path());
        assert_eq!(r.unwrap().1, vec![".montant"]);
    }
}
