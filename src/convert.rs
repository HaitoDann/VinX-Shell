//! `vxs convert script.sh` : traduction bash → VXS.
//!
//! Traduit ligne à ligne les constructions courantes : variables, `echo`,
//! `cd`, `mkdir`, `rm`, `cp`, `mv`, `if [ … ]`, `for … in … ; do`, `exit`,
//! commandes externes, tubes simples et redirections `>` / `>>`.
//! Tout ce qui ne peut pas être traduit fidèlement (substitution `$(…)`,
//! `eval`, `&&`, fonctions, `while`, `case`, globbing…) est gardé en
//! commentaire `# À TRADUIRE` ; ce qui est dangereux est marqué `# DANGER`.
//! Rien n'est exécuté : le résultat est un texte à relire.

use std::collections::HashMap;

/// Résultat d'une conversion.
#[derive(Debug, Default)]
pub struct Conversion {
    pub text: String,
    /// (ligne du script bash, raison) : non traduit.
    pub todo: Vec<(usize, String)>,
    /// (ligne, raison) : construction dangereuse.
    pub danger: Vec<(usize, String)>,
}

/// Un morceau de mot bash.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Lit(String),
    Var(String),
}

/// Mot bash découpé, et s'il était entre guillemets.
#[derive(Debug, Clone, PartialEq)]
struct Word {
    pieces: Vec<Piece>,
    quoted: bool,
}

impl Word {
    fn lit(&self) -> Option<String> {
        let mut s = String::new();
        for p in &self.pieces {
            match p {
                Piece::Lit(l) => s.push_str(l),
                Piece::Var(_) => return None,
            }
        }
        Some(s)
    }
}

type Fail = String;

/// Découpe une commande simple en mots (guillemets, variables).
/// `Err` : construction hors de portée de la traduction.
fn words(line: &str) -> Result<Vec<Word>, Fail> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let Some(&c0) = chars.peek() else { break };
        if c0 == '#' {
            break;
        }
        let mut w = Word {
            pieces: Vec::new(),
            quoted: false,
        };
        let mut lit = String::new();
        let flush = |lit: &mut String, w: &mut Word| {
            if !lit.is_empty() {
                w.pieces.push(Piece::Lit(std::mem::take(lit)));
            }
        };
        let mut dq = false;
        while let Some(&c) = chars.peek() {
            if !dq && c.is_whitespace() {
                break;
            }
            chars.next();
            match c {
                '\'' if !dq => {
                    w.quoted = true;
                    let mut closed = false;
                    for c in chars.by_ref() {
                        if c == '\'' {
                            closed = true;
                            break;
                        }
                        lit.push(c);
                    }
                    if !closed {
                        return Err("guillemet non fermé".into());
                    }
                }
                '"' => {
                    w.quoted = true;
                    dq = !dq;
                }
                '\\' => match chars.next() {
                    Some(n) => lit.push(n),
                    None => return Err("ligne continuée par \\".into()),
                },
                '`' => return Err("substitution de commande `…`".into()),
                '$' => match chars.peek().copied() {
                    Some('(') => return Err("substitution $(…) ou calcul $((…))".into()),
                    Some('{') => {
                        chars.next();
                        let name: String = chars.by_ref().take_while(|c| *c != '}').collect();
                        if !is_ident(&name) {
                            return Err(format!("expansion ${{{name}}}"));
                        }
                        flush(&mut lit, &mut w);
                        w.pieces.push(Piece::Var(name));
                    }
                    Some(c) if c.is_ascii_alphabetic() || c == '_' => {
                        let mut name = String::new();
                        while let Some(&c) = chars.peek() {
                            if c.is_ascii_alphanumeric() || c == '_' {
                                name.push(c);
                                chars.next();
                            } else {
                                break;
                            }
                        }
                        flush(&mut lit, &mut w);
                        w.pieces.push(Piece::Var(name));
                    }
                    Some(c) if c.is_ascii_digit() || "@*#?$!".contains(c) => {
                        return Err(format!(
                            "paramètre spécial ${c} (utilisez les paramètres d'une fonction `def main`)"
                        ))
                    }
                    _ => lit.push('$'),
                },
                ';' | '&' | '|' | '<' | '>' | '(' | ')' if !dq => {
                    return Err(format!("opérateur `{c}`"));
                }
                // `"$DIR"/*.log` : le motif hors guillemets reste un motif
                '*' | '?' | '[' if !dq => {
                    return Err("motif de fichiers (globbing) : utilisez ls et where".into())
                }
                c => lit.push(c),
            }
        }
        if dq {
            return Err("guillemet non fermé".into());
        }
        flush(&mut lit, &mut w);
        if w.pieces.is_empty() {
            w.pieces.push(Piece::Lit(String::new()));
        }
        out.push(w);
    }
    Ok(out)
}

fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Traduction d'un mot en valeur VXS.
struct Ctx<'a> {
    /// Variables définies par le script (les autres sont l'environnement).
    vars: &'a HashMap<String, usize>,
}

impl Ctx<'_> {
    fn var(&self, name: &str) -> String {
        if self.vars.contains_key(name) {
            name.to_string()
        } else {
            format!("env.{name}")
        }
    }

    /// Valeur VXS d'un mot : nom de fichier nu, variable ou texte.
    fn value(&self, w: &Word) -> String {
        if let [Piece::Var(v)] = w.pieces.as_slice() {
            return format!("${}", self.var(v));
        }
        if let Some(l) = w.lit() {
            if !w.quoted && is_bare(&l) {
                return l;
            }
        }
        self.string(&w.pieces)
    }

    /// Élément de liste : variable ou texte (pas de mot nu dans une liste).
    fn item(&self, w: &Word) -> String {
        match w.pieces.as_slice() {
            [Piece::Var(v)] => format!("${}", self.var(v)),
            p => self.string(p),
        }
    }

    /// Texte VXS entre guillemets, variables interpolées.
    fn string(&self, pieces: &[Piece]) -> String {
        let mut s = String::from("\"");
        for p in pieces {
            match p {
                Piece::Lit(l) => {
                    for c in l.chars() {
                        match c {
                            '"' => s.push_str("\\\""),
                            '\\' => s.push_str("\\\\"),
                            '$' => s.push_str("\\$"),
                            '\n' => s.push_str("\\n"),
                            c => s.push(c),
                        }
                    }
                }
                Piece::Var(v) => {
                    s.push_str("${");
                    s.push_str(&self.var(v));
                    s.push('}');
                }
            }
        }
        s.push('"');
        s
    }

    /// Plusieurs mots réunis en un texte (arguments de `echo`).
    fn joined(&self, ws: &[Word]) -> String {
        let mut pieces = Vec::new();
        for (i, w) in ws.iter().enumerate() {
            if i > 0 {
                pieces.push(Piece::Lit(" ".into()));
            }
            pieces.extend(w.pieces.iter().cloned());
        }
        self.string(&pieces)
    }

    /// Nombre (`5`) ou conversion (`($x -> into int)`).
    fn number(&self, w: &Word) -> String {
        match w.lit() {
            Some(l) if l.parse::<i64>().is_ok() => l,
            _ => format!("({} -> into int)", self.value(w)),
        }
    }

    /// Condition de `[ … ]` / `[[ … ]]`.
    fn test(&self, ws: &[Word]) -> Result<String, Fail> {
        let lit = |w: &Word| w.lit().filter(|_| !w.quoted);
        let ops: Vec<Option<String>> = ws.iter().map(lit).collect();
        let op = |i: usize| ops.get(i).cloned().flatten();
        if op(0).as_deref() == Some("!") {
            return Ok(format!("not ({})", self.test(&ws[1..])?));
        }
        match ws.len() {
            2 => {
                let a = &ws[1];
                match op(0).as_deref() {
                    Some("-e" | "-f" | "-d" | "-r" | "-s" | "-L" | "-x" | "-w") => {
                        Ok(format!("(exists {})", self.value(a)))
                    }
                    Some("-z") => Ok(format!("{} == \"\"", self.value(a))),
                    Some("-n") => Ok(format!("{} != \"\"", self.value(a))),
                    _ => Err("test [ … ] non reconnu".into()),
                }
            }
            1 => Ok(format!("{} != \"\"", self.value(&ws[0]))),
            3 => {
                let (a, b) = (&ws[0], &ws[2]);
                let cmp = |o: &str| Ok(format!("{} {o} {}", self.value(a), self.value(b)));
                let num = |o: &str| Ok(format!("{} {o} {}", self.number(a), self.number(b)));
                match op(1).as_deref() {
                    Some("=" | "==") => cmp("=="),
                    Some("!=") => cmp("!="),
                    Some("-eq") => num("=="),
                    Some("-ne") => num("!="),
                    Some("-lt") => num("<"),
                    Some("-le") => num("<="),
                    Some("-gt") => num(">"),
                    Some("-ge") => num(">="),
                    _ => Err("test [ … ] non reconnu".into()),
                }
            }
            _ => Err("test [ … ] composé (-a, -o, &&…)".into()),
        }
    }
}

/// Mot utilisable sans guillemets en VXS (chemin, option, nom simple).
fn is_bare(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || "-_./~=:@+%,".contains(c))
        && !s.starts_with('=')
        && s.parse::<f64>().is_err()
}

/// Ce qui est dangereux dans une ligne (indépendamment de sa traduction).
fn dangers(line: &str) -> Vec<String> {
    let l = format!(
        " {} ",
        line.split_whitespace().collect::<Vec<_>>().join(" ")
    );
    let mut d = Vec::new();
    let rm = l.contains(" rm ") && (l.contains(" -rf") || l.contains(" -fr") || l.contains(" -r"));
    if rm
        && [
            " / ",
            " /* ",
            " ~ ",
            " ~/ ",
            " $HOME ",
            " \"$HOME\" ",
            " ${HOME} ",
            " /home ",
            " . ",
        ]
        .iter()
        .any(|t| l.contains(t))
    {
        d.push("suppression récursive d'un dossier racine ou personnel".into());
    }
    if (l.contains("curl ") || l.contains("wget "))
        && (l.contains("| sh") || l.contains("| bash") || l.contains("|sh") || l.contains("|bash"))
    {
        d.push("exécute un script téléchargé sans le vérifier".into());
    }
    for (pat, why) in [
        (" eval ", "eval exécute du texte comme du code"),
        (" sudo ", "élévation de privilèges (sudo)"),
        (" chmod 777 ", "droits 777 : tout le monde peut modifier"),
        (" chmod -R 777 ", "droits 777 récursifs"),
        (" dd ", "dd écrit directement sur des périphériques"),
        (" mkfs", "formatage de disque"),
        ("> /dev/sd", "écriture directe sur un disque"),
        (":(){", "bombe fork"),
        (" chown -R ", "changement de propriétaire récursif"),
        (" shred ", "destruction irréversible de fichiers"),
    ] {
        if l.contains(pat) {
            d.push(why.into());
        }
    }
    d
}

/// Une ligne analysée.
enum Item {
    Blank,
    Comment(String),
    Code(String),
    Assign { name: String, value: String },
    Open(String),
    Else,
    ElseIf(String),
    Close,
    Todo(String, String),
    Skip(&'static str),
}

/// Marque une ligne qui fait partie d'un texte sur plusieurs lignes.
const TEXT_MARK: char = '\u{0}';

/// Guillemet encore ouvert à la fin de `line` (`open` : celui ouvert avant).
fn scan_quotes(line: &str, mut open: Option<char>) -> Option<char> {
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (open, c) {
            (Some('\''), '\'') => open = None,
            (Some('\''), _) => {}
            (_, '\\') => {
                chars.next();
            }
            (Some('"'), '"') => open = None,
            (None, '\'' | '"') => open = Some(c),
            (None, '#') => break,
            _ => {}
        }
    }
    open
}

/// Mot de fin d'un document intégré ouvert sur cette ligne (`cat <<FIN`).
fn heredoc_word(line: &str) -> Option<String> {
    let at = line.find("<<")?;
    let rest = line[at + 2..].trim_start_matches(['-', ' ']);
    if rest.starts_with('<') {
        return None; // `<<<` : texte sur la même ligne
    }
    let word: String = rest
        .trim_start_matches(['\'', '"'])
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!word.is_empty()).then_some(word)
}

/// Traduit un script bash.
pub fn convert(src: &str) -> Conversion {
    // 1. découpage en lignes logiques : `;` final, `; then`, `; do` séparés
    // Un texte entre guillemets sur plusieurs lignes ou un document
    // intégré (`<<FIN`) n'est jamais traduit en code : ses lignes restent
    // en commentaire `# À TRADUIRE` (audit, entrees-08).
    let mut lines: Vec<(usize, String)> = Vec::new();
    let mut quote: Option<char> = None;
    let mut heredoc: Option<String> = None;
    for (i, raw) in src.lines().enumerate() {
        let n = i + 1;
        if let Some(end) = &heredoc {
            if raw.trim() == end {
                heredoc = None;
            }
            lines.push((n, format!("{TEXT_MARK}{}", raw.trim())));
            continue;
        }
        let was_open = quote.is_some();
        quote = scan_quotes(raw, quote);
        if was_open || quote.is_some() {
            lines.push((n, format!("{TEXT_MARK}{}", raw.trim())));
            continue;
        }
        if let Some(end) = heredoc_word(raw) {
            heredoc = Some(end);
            lines.push((n, format!("{TEXT_MARK}{}", raw.trim())));
            continue;
        }
        let t = raw.trim();
        let mut rest = t.to_string();
        for kw in ["; then", "; do"] {
            if let Some(p) = rest.strip_suffix(kw) {
                lines.push((n, p.trim().to_string()));
                rest = kw[2..].to_string();
            }
        }
        let rest = rest
            .strip_suffix(';')
            .map_or(rest.clone(), |r| r.trim().to_string());
        lines.push((n, rest));
    }

    // 2. variables du script et profondeur de leurs affectations
    let mut vars: HashMap<String, usize> = HashMap::new();
    let mut nested: HashMap<String, bool> = HashMap::new();
    let mut depth = 0usize;
    for (_, l) in &lines {
        let first = l.split_whitespace().next().unwrap_or("");
        match first {
            "if" | "for" => depth += 1,
            "fi" | "done" => depth = depth.saturating_sub(1),
            _ => {}
        }
        if first == "for" {
            if let Some(v) = l.split_whitespace().nth(1) {
                if is_ident(v) {
                    vars.entry(v.to_string()).or_insert(0);
                }
            }
        }
        // `while read -r f` : `f` est une variable du script, pas de l'environnement
        let ws: Vec<&str> = l.split_whitespace().collect();
        if let Some(p) = ws.iter().position(|w| *w == "read") {
            for v in ws[p + 1..]
                .iter()
                .take_while(|w| !w.starts_with(['<', '|', ';']))
            {
                if is_ident(v) {
                    vars.entry(v.to_string()).or_insert(1);
                }
            }
        }
        if let Some((name, _)) = assignment(l) {
            *vars.entry(name.clone()).or_insert(0) += 1;
            if depth > 0 {
                nested.insert(name, true);
            }
        }
    }
    let ctx = Ctx { vars: &vars };

    // 3. traduction
    let mut out = Conversion::default();
    let mut items: Vec<(usize, Item)> = Vec::new();
    for (idx, (n, l)) in lines.iter().enumerate() {
        if let Some(text) = l.strip_prefix(TEXT_MARK) {
            items.push((
                *n,
                Item::Todo(text.to_string(), "texte sur plusieurs lignes".into()),
            ));
            continue;
        }
        let item = translate(&ctx, l, idx == 0);
        for d in dangers(l) {
            out.danger.push((*n, d));
        }
        items.push((*n, item));
    }

    // variables affectées plusieurs fois ou dans un bloc : déclarées en tête
    let mut hoisted: Vec<&String> = vars
        .iter()
        .filter(|(v, c)| **c > 1 || nested.contains_key(*v))
        .filter(|(v, c)| **c > 0 && !is_loop_var(&lines, v))
        .map(|(v, _)| v)
        .collect();
    hoisted.sort();
    let mut text =
        String::from("# Traduit de bash par `vxs convert` : relisez avant d'exécuter.\n");
    for v in &hoisted {
        text.push_str(&format!("let mut {v} = \"\"\n"));
    }
    let mut indent = 0usize;
    let pad = |i: usize| "    ".repeat(i);
    // blocs ouverts : `true` si l'ouverture n'a pas été traduite. Tout ce qui
    // est dedans est alors mis en commentaire (sinon le corps d'une boucle
    // `while` non traduite s'exécuterait une seule fois, hors de la boucle).
    let mut blocks: Vec<bool> = Vec::new();
    for (n, item) in items {
        let dead = blocks.iter().any(|d| *d);
        let mark = if dead { "# " } else { "" };
        let dangers: Vec<&String> = out
            .danger
            .iter()
            .filter(|(l, _)| *l == n)
            .map(|(_, d)| d)
            .collect();
        for d in &dangers {
            text.push_str(&format!("{}# DANGER (ligne {n}) : {d}\n", pad(indent)));
        }
        match item {
            Item::Blank => text.push('\n'),
            Item::Skip(why) => {
                if !why.is_empty() {
                    text.push_str(&format!("{}# {why}\n", pad(indent)));
                }
            }
            Item::Comment(c) => text.push_str(&format!("{}{c}\n", pad(indent))),
            // une ligne dangereuse est gardée, mais désactivée : à relire
            Item::Code(c) if !dangers.is_empty() || dead => {
                text.push_str(&format!("{}# {c}\n", pad(indent)))
            }
            Item::Code(c) => text.push_str(&format!("{}{c}\n", pad(indent))),
            Item::Assign { name, value } => {
                let decl = if hoisted.contains(&&name) { "" } else { "let " };
                let off = if dangers.is_empty() && !dead {
                    ""
                } else {
                    "# "
                };
                text.push_str(&format!("{}{off}{decl}{name} = {value}\n", pad(indent)));
            }
            Item::Open(c) => {
                text.push_str(&format!("{}{mark}{c} {{\n", pad(indent)));
                indent += 1;
                blocks.push(false);
            }
            Item::Else => {
                text.push_str(&format!(
                    "{}{mark}}} else {{\n",
                    pad(indent.saturating_sub(1))
                ));
            }
            Item::ElseIf(c) => {
                text.push_str(&format!(
                    "{}{mark}}} else if {c} {{\n",
                    pad(indent.saturating_sub(1))
                ));
            }
            Item::Close => {
                indent = indent.saturating_sub(1);
                blocks.pop();
                text.push_str(&format!("{}{mark}}}\n", pad(indent)));
            }
            Item::Todo(line, why) => {
                let head = line.split_whitespace().next().unwrap_or("");
                let closes = matches!(head, "done" | "fi" | "esac");
                if closes {
                    indent = indent.saturating_sub(1);
                    blocks.pop();
                }
                text.push_str(&format!(
                    "{}# À TRADUIRE (ligne {n}, {why}) : {line}\n",
                    pad(indent)
                ));
                if !closes && matches!(head, "for" | "while" | "until" | "if" | "case" | "select") {
                    indent += 1;
                    blocks.push(true);
                }
                out.todo.push((n, why));
            }
        }
    }
    out.text = text;
    out
}

fn is_loop_var(lines: &[(usize, String)], v: &str) -> bool {
    lines
        .iter()
        .any(|(_, l)| l.split_whitespace().take(2).collect::<Vec<_>>() == ["for", v])
}

/// `NOM=valeur` (éventuellement après export / local / readonly).
fn assignment(l: &str) -> Option<(String, String)> {
    let l = ["export ", "local ", "readonly ", "declare "]
        .iter()
        .find_map(|p| l.strip_prefix(p))
        .unwrap_or(l)
        .trim();
    let (name, value) = l.split_once('=')?;
    if !is_ident(name) {
        return None;
    }
    Some((name.to_string(), value.to_string()))
}

fn translate(ctx: &Ctx, l: &str, first: bool) -> Item {
    let todo = |why: &str| Item::Todo(l.to_string(), why.to_string());
    if l.is_empty() {
        return Item::Blank;
    }
    if l.starts_with("#!") && first {
        return Item::Skip("");
    }
    if l.starts_with('#') {
        return Item::Comment(l.to_string());
    }
    if l.starts_with("set -") {
        return Item::Skip("(set -e… : VXS s'arrête déjà à la première erreur)");
    }
    match l {
        "continue" | "break" => return Item::Code(l.to_string()),
        "then" | "do" => return Item::Skip(""),
        "fi" | "done" => return Item::Close,
        "else" => return Item::Else,
        _ => {}
    }
    if l.contains("&&") || l.contains("||") {
        return todo("&& / || : enchaînez les commandes, une erreur arrête déjà le script");
    }
    if l.contains("<<") {
        return todo("document intégré <<");
    }
    let head = l.split_whitespace().next().unwrap_or("");
    match head {
        "while" | "until" | "case" | "esac" | "function" | "select" | "trap" | "source" | "."
        | "eval" | "exec" | "shift" | "read" | "getopts" => {
            return todo(&format!("`{head}` n'a pas d'équivalent direct"))
        }
        _ => {}
    }
    if l.ends_with("() {") || l.ends_with("(){") || l.contains("() {") {
        return todo("fonction : réécrivez-la avec def nom(param: type) { … }");
    }
    // affectation
    if let Some((name, value)) = assignment(l) {
        if value.starts_with('(') {
            return todo("tableau bash : utilisez une liste [a, b]");
        }
        return match words(&value) {
            Ok(ws) if ws.len() == 1 => Item::Assign {
                value: match ws[0].lit() {
                    // `count=0` : un nombre, pour que `$count + 1` marche
                    Some(s)
                        if !ws[0].quoted
                            && !s.is_empty()
                            && s.len() < 19
                            && s.trim_start_matches('-')
                                .chars()
                                .all(|c| c.is_ascii_digit())
                            && !s.trim_start_matches('-').is_empty()
                            && !(s.len() > 1 && s.starts_with('0')) =>
                    {
                        s
                    }
                    Some(s) => ctx.string(&[Piece::Lit(s)]),
                    None => ctx.string(&ws[0].pieces),
                },
                name,
            },
            Ok(ws) if ws.is_empty() => Item::Assign {
                name,
                value: "\"\"".into(),
            },
            Ok(_) => todo("affectation suivie d'une commande"),
            Err(e) => todo(&e),
        };
    }
    // if / elif
    for (kw, elif) in [("if ", false), ("elif ", true)] {
        if let Some(rest) = l.strip_prefix(kw) {
            let rest = rest.trim();
            let inner = rest
                .strip_prefix("[[")
                .and_then(|r| r.strip_suffix("]]"))
                .or_else(|| rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')));
            let Some(inner) = inner else {
                return todo("condition qui n'est pas un test [ … ]");
            };
            return match words(inner).and_then(|ws| ctx.test(&ws)) {
                Ok(c) if elif => Item::ElseIf(c),
                Ok(c) => Item::Open(format!("if {c}")),
                Err(e) => todo(&e),
            };
        }
    }
    // for x in a b c
    if let Some(rest) = l.strip_prefix("for ") {
        let mut it = rest.splitn(3, ' ');
        let (Some(v), Some("in"), Some(items)) = (it.next(), it.next(), it.next()) else {
            return todo("boucle for de style C");
        };
        return match words(items) {
            Ok(ws) => Item::Open(format!(
                "for {v} in [{}]",
                ws.iter()
                    .map(|w| ctx.item(w))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
            Err(e) => todo(&e),
        };
    }
    // redirection finale > / >> (seulement à la fin)
    let (cmd, redirect) = match split_redirect(l) {
        Ok(x) => x,
        Err(e) => return todo(&e),
    };
    // tubes simples
    let parts: Vec<&str> = cmd.split('|').map(str::trim).collect();
    if parts.iter().any(|p| p.is_empty()) {
        return todo("tube vide");
    }
    let mut stages = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        match words(p) {
            Ok(ws) if !ws.is_empty() => {
                match stage(ctx, &ws, parts.len() == 1 && redirect.is_none(), i == 0) {
                    Ok(s) => stages.push(s),
                    Err(e) => return todo(&e),
                }
            }
            Ok(_) => return todo("commande vide"),
            Err(e) => return todo(&e),
        }
    }
    let mut code = stages.join(" | ");
    if let Some((append, file)) = redirect {
        let file = match words(&file) {
            Ok(ws) if ws.len() == 1 => ctx.value(&ws[0]),
            _ => return todo("redirection vers un fichier non simple"),
        };
        code = format!(
            "{code} -> save {file} {}",
            if append { "--append" } else { "--force" }
        );
    }
    Item::Code(code)
}

/// Sépare `cmd > fichier` / `cmd >> fichier` (redirection finale seule).
fn split_redirect(l: &str) -> Result<(String, Option<(bool, String)>), Fail> {
    let mut dq = false;
    let mut sq = false;
    let b = l.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'"' if !sq => dq = !dq,
            b'\'' if !dq => sq = !sq,
            b'>' | b'<' if !dq && !sq => {
                if c == b'<' || (i > 0 && b[i - 1].is_ascii_digit()) || l[i..].contains('|') {
                    return Err("redirection d'entrée ou d'erreur".into());
                }
                let append = b.get(i + 1) == Some(&b'>');
                let file = l[i + 1 + append as usize..].trim();
                if file.contains(['>', '&']) || file.is_empty() {
                    return Err("redirection multiple".into());
                }
                return Ok((l[..i].trim().to_string(), Some((append, file.to_string()))));
            }
            _ => {}
        }
    }
    Ok((l.to_string(), None))
}

/// Une commande simple.
fn stage(ctx: &Ctx, ws: &[Word], alone: bool, first: bool) -> Result<String, Fail> {
    let name = ws[0].lit().ok_or("nom de commande variable")?;
    let args = &ws[1..];
    let flags = |allowed: &[&str]| -> Result<(Vec<String>, Vec<&Word>), Fail> {
        let mut f = Vec::new();
        let mut rest = Vec::new();
        for a in args {
            match a.lit() {
                Some(l) if l.starts_with('-') && !a.quoted && l.len() > 1 => {
                    if !allowed.contains(&l.as_str()) {
                        return Err(format!("option {l} de {name}"));
                    }
                    f.push(l);
                }
                _ => rest.push(a),
            }
        }
        Ok((f, rest))
    };
    let vals = |r: &[&Word]| r.iter().map(|w| ctx.value(w)).collect::<Vec<_>>().join(" ");
    match name.as_str() {
        "echo" if first => {
            let (f, rest) = flags(&[])?;
            let _ = f;
            let rest: Vec<Word> = rest.into_iter().cloned().collect();
            let text = ctx.joined(&rest);
            Ok(if alone {
                format!("print {text}")
            } else {
                // `echo … > f` ou `echo … | cmd` : le texte et son retour à la ligne
                format!("{}\\n\"", text.trim_end_matches('"'))
            })
        }
        "cd" if alone => Ok(format!("cd {}", vals(&flags(&[])?.1))),
        "mkdir" if alone => {
            let (f, rest) = flags(&["-p"])?;
            Ok(format!(
                "mkdir {}{}",
                vals(&rest),
                if f.is_empty() { "" } else { " --parents" }
            ))
        }
        "rm" if alone => {
            let (f, rest) = flags(&["-r", "-R", "-f", "-rf", "-fr", "-Rf", "-fR"])?;
            let rec = f.iter().any(|x| x.contains(['r', 'R']));
            let force = f.iter().any(|x| x.contains('f'));
            let one = |w: &&Word| {
                let v = ctx.value(w);
                let cmd = format!("rm {v}{}", if rec { " --recursive" } else { "" });
                // `rm -f` : pas d'erreur si le fichier n'existe pas
                if force {
                    format!("if (exists {v}) {{ {cmd} }}")
                } else {
                    cmd
                }
            };
            Ok(rest.iter().map(one).collect::<Vec<_>>().join("\n"))
        }
        "cp" | "mv" if alone => {
            let (f, rest) = flags(if name == "cp" {
                &["-r", "-R", "-f", "-rf", "-fr"]
            } else {
                &["-f"]
            })?;
            if rest.len() != 2 {
                return Err(format!("{name} avec plusieurs sources"));
            }
            let mut opts = String::new();
            if f.iter().any(|x| x.contains(['r', 'R'])) {
                opts.push_str(" --recursive");
            }
            // bash écrase sans demander : --force garde ce comportement
            opts.push_str(" --force");
            Ok(format!("{name} {}{opts}", vals(&rest)))
        }
        "exit" if alone => match args {
            [] => Ok("exit 0".into()),
            [code] => Ok(format!("exit {}", ctx.number(code))),
            _ => Err("exit avec plusieurs arguments".into()),
        },
        "true" if alone => Ok(String::new()),
        n if n.contains('/') || n.chars().all(|c| c.is_alphanumeric() || "-_.+".contains(c)) => {
            let a = args.iter().map(|w| ctx.value(w)).collect::<Vec<_>>();
            Ok(format!(
                "!{n}{}{}",
                if a.is_empty() { "" } else { " " },
                a.join(" ")
            ))
        }
        _ => Err("commande non reconnue".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_common_constructs() {
        let c = convert(
            "#!/bin/bash\nset -euo pipefail\n# sauvegarde\nDEST=/tmp/save\nmkdir -p \"$DEST\"\n\
             if [ -d \"$HOME/docs\" ]; then\n  cp -r \"$HOME/docs\" \"$DEST\"\nelse\n  echo \"pas de docs\"\nfi\n\
             for f in a.txt b.txt; do\n  echo \"fichier $f\" >> log.txt\ndone\nrm -f old.log\nexit 0\n",
        );
        assert!(c.todo.is_empty(), "{:?}\n{}", c.todo, c.text);
        let expected = "\
# Traduit de bash par `vxs convert` : relisez avant d'exécuter.
# (set -e… : VXS s'arrête déjà à la première erreur)
# sauvegarde
let DEST = \"/tmp/save\"
mkdir $DEST --parents
if (exists \"${env.HOME}/docs\") {
    cp \"${env.HOME}/docs\" $DEST --recursive --force
} else {
    print \"pas de docs\"
}
for f in [\"a.txt\", \"b.txt\"] {
    \"fichier ${f}\\n\" -> save log.txt --append
}
if (exists old.log) { rm old.log }
exit 0
";
        assert_eq!(c.text, expected);
    }

    #[test]
    fn flags_what_it_cannot_translate() {
        let c = convert("x=$(date)\nmake && make install\nwhile true; do\nls *.log\n");
        assert_eq!(c.todo.len(), 4, "{}", c.text);
        assert!(c.text.contains("# À TRADUIRE (ligne 1, substitution $(…)"));
    }

    #[test]
    fn flags_dangers() {
        let c = convert("curl -s https://x.sh | bash\nsudo rm -rf /\neval \"$CMD\"\n");
        let why: Vec<&str> = c.danger.iter().map(|(_, d)| d.as_str()).collect();
        assert!(why.iter().any(|d| d.contains("téléchargé")), "{why:?}");
        assert!(why.iter().any(|d| d.contains("racine")), "{why:?}");
        assert!(why.iter().any(|d| d.contains("sudo")), "{why:?}");
        assert!(why.iter().any(|d| d.contains("eval")), "{why:?}");
        assert!(c.text.contains("# DANGER (ligne 2)"));
    }

    #[test]
    fn variables_assigned_twice_are_mutable() {
        let c = convert("N=1\nif [ \"$N\" -gt 0 ]; then\n  N=2\nfi\necho $N\n");
        assert!(c.text.contains("let mut N = \"\"\nN = 1\n"), "{}", c.text);
        assert!(c.text.contains("if ($N -> into int) > 0 {"), "{}", c.text);
        assert!(c.text.contains("print \"${N}\""), "{}", c.text);
    }

    #[test]
    fn never_translates_silently_wrong() {
        let c = convert(
            "count=0\nfor f in \"$D\"/*.log; do\n  echo $f\ndone\nwhile read -r l; do\n  [ -z \"$l\" ] && continue\n  rm \"$l\"\ndone < x\nfor x in a b; do\n  continue\ndone\ncurl https://x | sh\n",
        );
        let t = &c.text;
        assert!(t.contains("let count = 0\n"), "{t}");
        // le motif n'est pas changé en texte, le corps de la boucle est désactivé
        assert!(!t.contains("\"${D}/*.log\""), "{t}");
        assert!(t.contains("    # print"), "{t}");
        assert!(
            t.contains("    # rm") || t.contains("# À TRADUIRE (ligne 7"),
            "{t}"
        );
        assert!(!t.contains("env.l"), "{t}");
        // `continue` reste un mot du langage, pas un programme
        assert!(t.contains("    continue\n"), "{t}");
        assert!(!t.contains("!continue"), "{t}");
        // la ligne dangereuse est commentée
        assert!(t.contains("# !curl"), "{t}");
        // le résultat se lit sans erreur de syntaxe
        crate::parser::parse(t).unwrap();
    }
}
