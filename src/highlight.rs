//! Coloration syntaxique dynamique pour le REPL.
//!
//! Réutilise le lexer en mode tolérant (il ne s'arrête jamais sur une
//! erreur), puis attribue un style à chaque jeton. Les commandes sont
//! colorées selon qu'elles existent : builtin (cyan), programme trouvé dans
//! le PATH (vert) ou introuvable (rouge), comme le fait fish.

use crate::ast::Literal;
use crate::builtins;
use crate::error::Span;
use crate::lexer::{lex_tolerant, StrPart, TokenKind};
use crate::parser::classify_word;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Keyword,
    Builtin,
    Command,
    UnknownCommand,
    String,
    Var,
    Number,
    Path,
    Operator,
    Flag,
    Comment,
    Error,
    /// Taille ou durée (`5mb`, `30s`) : valeur typée.
    Unit,
    /// Champ d'un enregistrement (`.size`, `$f.name`).
    Field,
    /// Barre de pipeline `|`.
    Pipe,
    /// Verbe d'un bloc `needs` (`read`, `write`…).
    NeedsVerb,
    /// Fonction définie avec `def` (nom et appels).
    Function,
    /// `secret` et `reveal` : donnée sensible.
    Secret,
    /// Le `!` (ou `^`) devant un programme externe.
    Caret,
    /// Accolade, parenthèse ou crochet, selon la profondeur (0, 1, 2).
    Bracket(u8),
    /// Variable jamais déclarée (faute de frappe probable).
    VarUnknown,
}

impl Style {
    fn ansi(self) -> &'static str {
        match self {
            Style::Keyword => "1;35",
            Style::Builtin => "1;36",
            Style::Command => "1;32",
            Style::UnknownCommand => "1;31",
            Style::String => "33",
            Style::Var => "36",
            Style::Number => "34",
            Style::Path => "4",
            Style::Operator => "1",
            Style::Flag => "35",
            Style::Comment => "90",
            Style::Error => "4;31",
            Style::Unit => "38;5;179",
            Style::Field => "38;5;117",
            Style::Pipe => "1;38;5;205",
            Style::NeedsVerb => "1;38;5;215",
            Style::Function => "1;38;5;187",
            Style::Secret => "1;3;38;5;203",
            Style::Caret => "38;5;65",
            Style::Bracket(0) => "38;5;180",
            Style::Bracket(1) => "38;5;170",
            Style::Bracket(_) => "38;5;75",
            Style::VarUnknown => "3;4;31",
        }
    }
}

const KEYWORDS: &[&str] = &[
    "let", "mut", "if", "else", "for", "while", "break", "continue", "match", "in", "and", "or",
    "not", "true", "false", "null", "where", "exit", "try", "catch", "def", "return", "each",
    "needs", "use",
];
/// Verbes du bloc `needs { … }`.
const NEEDS_VERBS: &[&str] = &[
    "read", "write", "run", "net", "env", "time", "memory", "all", "web",
];
const OPERATORS: &[&str] = &[
    "=", "==", "!=", "<", "<=", ">", ">=", "+", "-", "*", "/", "|",
];

/// Existence d'une commande, pour choisir la couleur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    Builtin,
    External,
    Unknown,
}

/// Recherche par défaut : builtins, puis PATH (ou chemin explicite).
pub fn default_resolver(name: &str) -> CommandKind {
    if builtins::lookup(name).is_some() {
        return CommandKind::Builtin;
    }
    let found = if name.contains('/') {
        Path::new(name).is_file()
    } else {
        std::env::var_os("PATH")
            .map(|p| {
                std::env::split_paths(&p).any(|d| crate::platform::find_executable(&d.join(name)))
            })
            .unwrap_or(false)
    };
    if found {
        CommandKind::External
    } else {
        CommandKind::Unknown
    }
}

/// Ce que le REPL sait de la session, pour colorer plus finement.
#[derive(Default)]
pub struct Known<'a> {
    /// Variables déjà définies ; `None` : pas de détection de variable inconnue.
    pub vars: Option<&'a [String]>,
    /// Fonctions définies avec `def`.
    pub functions: &'a [String],
}

/// Variables toujours présentes.
const IMPLICIT_VARS: &[&str] = &["it", "env", "args", "vxs", "in"];

/// Noms déclarés dans le texte lui-même (`let`, `for`, `catch`, `each`,
/// paramètres de `def`) et fonctions qu'il définit.
fn declared(line: &str) -> (Vec<String>, Vec<String>) {
    let (mut vars, mut funcs) = (Vec::new(), Vec::new());
    let toks = lex_tolerant(line);
    let ident = |w: &str| {
        let w = w.trim_start_matches("--").trim_end_matches(':');
        (!w.is_empty()
            && w.chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '-'))
        .then(|| w.to_string())
    };
    let mut in_def = false;
    let mut prev = "";
    for t in &toks {
        match &t.kind {
            TokenKind::Word(w) => {
                if prev == "def" {
                    funcs.extend(ident(w));
                    in_def = true;
                } else {
                    let decl = in_def
                        || matches!(
                            prev,
                            "let" | "mut" | "for" | "catch" | "each" | "--parallel"
                        );
                    if decl && !matches!(w.as_str(), "mut" | "in" | "=" | "--parallel") {
                        vars.extend(ident(w));
                    }
                }
                prev = w.as_str();
                continue;
            }
            TokenKind::LBrace => in_def = false,
            _ => {}
        }
        prev = "";
    }
    (vars, funcs)
}

/// Fonctions définies avec `def` dans un texte (pour l'éditeur, qui colore
/// ligne par ligne).
pub fn defined_functions(src: &str) -> Vec<String> {
    declared(src).1
}

/// Attribue un style à chaque morceau coloré de la ligne.
pub fn classify(line: &str, resolve: &dyn Fn(&str) -> CommandKind) -> Vec<(Span, Style)> {
    classify_with(line, resolve, &Known::default())
}

/// Comme [`classify`], avec ce que la session connaît déjà.
pub fn classify_with(
    line: &str,
    resolve: &dyn Fn(&str) -> CommandKind,
    known: &Known,
) -> Vec<(Span, Style)> {
    let mut spans = classify_raw(line, resolve, known);
    // une zone qui couperait un caractère (é, emoji…) n'est pas colorée
    spans.retain(|(s, _)| {
        s.start <= s.end
            && s.end <= line.len()
            && line.is_char_boundary(s.start)
            && line.is_char_boundary(s.end)
    });
    spans
}

fn classify_raw(
    line: &str,
    resolve: &dyn Fn(&str) -> CommandKind,
    known: &Known,
) -> Vec<(Span, Style)> {
    let mut out = Vec::new();
    let mut at_command = true;
    let mut after_let = false;
    let mut after_def = false;
    let mut depth: u8 = 0;
    let (local_vars, local_funcs) = declared(line);
    let is_function =
        |n: &str| local_funcs.iter().any(|f| f == n) || known.functions.iter().any(|f| f == n);
    let var_known = |n: &str| match known.vars {
        None => true,
        Some(vs) => {
            IMPLICIT_VARS.contains(&n)
                || local_vars.iter().any(|v| v == n)
                || vs.iter().any(|v| v == n)
        }
    };
    let bracket = |d: u8| Style::Bracket(d % 3);
    for tok in lex_tolerant(line) {
        let style = match &tok.kind {
            TokenKind::Word(w) => {
                let was_command_pos = at_command;
                at_command = false;
                if after_def {
                    after_def = false;
                    Some(Style::Function)
                } else if w == "=" && after_let {
                    after_let = false;
                    at_command = true;
                    Some(Style::Operator)
                } else if w == "let" {
                    after_let = true;
                    Some(Style::Keyword)
                } else if w == "def" {
                    after_def = true;
                    Some(Style::Keyword)
                } else if w == "else" {
                    at_command = false;
                    Some(Style::Keyword)
                } else if KEYWORDS.contains(&w.as_str()) {
                    Some(Style::Keyword)
                } else if was_command_pos && NEEDS_VERBS.contains(&w.as_str()) {
                    Some(Style::NeedsVerb)
                } else if w.len() > 1
                    && w.starts_with('.')
                    && w[1..].chars().all(|c| c.is_alphanumeric() || c == '_')
                {
                    Some(Style::Field)
                } else if was_command_pos && is_function(w) {
                    Some(Style::Function)
                } else if was_command_pos && matches!(w.as_str(), "secret" | "reveal") {
                    Some(Style::Secret)
                } else if was_command_pos
                    && w.chars()
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '^' || c == '!')
                    && !w.starts_with("!=")
                    && !w.ends_with(':')
                    && matches!(classify_word(w), Literal::String(_))
                {
                    let prefixed = w.starts_with(['^', '!']);
                    let name = w.trim_start_matches(['^', '!']);
                    let st = match resolve(name) {
                        CommandKind::Builtin if !prefixed => Style::Builtin,
                        CommandKind::Unknown => Style::UnknownCommand,
                        _ => Style::Command,
                    };
                    if prefixed {
                        let cut = tok.span.start + 1;
                        out.push((Span::new(tok.span.start, cut), Style::Caret));
                        out.push((Span::new(cut, tok.span.end), st));
                        None
                    } else {
                        Some(st)
                    }
                } else if OPERATORS.contains(&w.as_str()) {
                    Some(Style::Operator)
                } else if w.starts_with("--")
                    || (w.starts_with('-')
                        && w.len() > 1
                        && !w[1..].starts_with(|c: char| c.is_ascii_digit()))
                {
                    Some(Style::Flag)
                } else {
                    match classify_word(w) {
                        Literal::Int(_) | Literal::Float(_) | Literal::Bool(_) => {
                            Some(Style::Number)
                        }
                        Literal::Size(_) | Literal::Duration(_) => Some(Style::Unit),
                        Literal::Path(_) => Some(Style::Path),
                        _ => None,
                    }
                }
            }
            TokenKind::Str(parts) => {
                at_command = false;
                // les `$variables` insérées dans le texte gardent leur couleur
                let mut pos = tok.span.start;
                for p in parts {
                    if let StrPart::Var { span, .. } = p {
                        if span.start > pos {
                            out.push((Span::new(pos, span.start), Style::String));
                        }
                        out.push((*span, Style::Var));
                        pos = span.end;
                    }
                }
                if pos < tok.span.end {
                    out.push((Span::new(pos, tok.span.end), Style::String));
                }
                None
            }
            TokenKind::Var { name, path } => {
                at_command = false;
                let st = if var_known(name) {
                    Style::Var
                } else {
                    Style::VarUnknown
                };
                // `$f.name` : la variable, puis le champ
                let head = tok.span.start + 1 + name.len();
                let text = &line[tok.span.start.min(line.len())..tok.span.end.min(line.len())];
                if !path.is_empty() && text.get(1..1 + name.len()) == Some(name.as_str()) {
                    out.push((Span::new(tok.span.start, head), st));
                    out.push((Span::new(head, tok.span.end), Style::Field));
                    None
                } else {
                    Some(st)
                }
            }
            TokenKind::Pipe => {
                at_command = true;
                Some(Style::Pipe)
            }
            TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => {
                at_command = !matches!(tok.kind, TokenKind::LBracket);
                after_let = false;
                let st = bracket(depth);
                depth = depth.saturating_add(1);
                Some(st)
            }
            TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => {
                if matches!(tok.kind, TokenKind::RBrace) {
                    at_command = true;
                    after_let = false;
                } else {
                    at_command = false;
                }
                depth = depth.saturating_sub(1);
                Some(bracket(depth))
            }
            TokenKind::Newline | TokenKind::Semi => {
                at_command = true;
                after_let = false;
                None
            }
            TokenKind::Comment => Some(Style::Comment),
            TokenKind::Error(_) => Some(Style::Error),
            _ => {
                at_command = false;
                None
            }
        };
        if let Some(s) = style {
            out.push((tok.span, s));
        }
    }
    out
}

/// Renvoie la ligne avec les codes couleur ANSI. Le texte est inchangé.
pub fn highlight(line: &str, resolve: &dyn Fn(&str) -> CommandKind) -> String {
    highlight_with(line, resolve, &Known::default())
}

/// Comme [`highlight`], avec ce que la session connaît déjà.
pub fn highlight_with(line: &str, resolve: &dyn Fn(&str) -> CommandKind, known: &Known) -> String {
    let mut out = String::with_capacity(line.len() + 32);
    let mut pos = 0;
    for (span, style) in classify_with(line, resolve, known) {
        if span.start < pos || span.end > line.len() {
            continue;
        }
        out.push_str(&line[pos..span.start]);
        out.push_str(&format!(
            "\x1b[{}m{}\x1b[0m",
            style.ansi(),
            &line[span.start..span.end]
        ));
        pos = span.end;
    }
    out.push_str(&line[pos..]);
    out
}

/// Vrai si la saisie est incomplète (accolade, crochet ou parenthèse
/// ouverts) : le REPL demande alors une ligne de plus.
pub fn is_incomplete(src: &str) -> bool {
    let mut depth = 0i32;
    for t in lex_tolerant(src) {
        match t.kind {
            TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => depth += 1,
            TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => depth -= 1,
            _ => {}
        }
    }
    depth > 0 || src.trim_end().ends_with('|') || src.trim_end().ends_with("->")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(name: &str) -> CommandKind {
        match name {
            "ls" | "print" => CommandKind::Builtin,
            "git" => CommandKind::External,
            _ => CommandKind::Unknown,
        }
    }
    fn styles(line: &str) -> Vec<(String, Style)> {
        classify(line, &fake)
            .into_iter()
            .map(|(s, st)| (line[s.start..s.end].to_string(), st))
            .collect()
    }

    #[test]
    fn commands_by_existence() {
        let s = styles("git status | ls | nope");
        assert_eq!(s[0], ("git".into(), Style::Command));
        assert!(s.contains(&("ls".into(), Style::Builtin)));
        assert!(s.contains(&("nope".into(), Style::UnknownCommand)));
        // `status` est un argument, pas une commande
        assert!(!s.iter().any(|(t, _)| t == "status"));
    }

    #[test]
    fn values_and_keywords() {
        let s = styles("let x = git log -n 3 ~/a \"t\" $y # c");
        assert_eq!(s[0], ("let".into(), Style::Keyword));
        assert!(s.contains(&("git".into(), Style::Command)));
        assert!(s.contains(&("-n".into(), Style::Flag)));
        assert!(s.contains(&("3".into(), Style::Number)));
        assert!(s.contains(&("~/a".into(), Style::Path)));
        assert!(s.contains(&("\"t\"".into(), Style::String)));
        assert!(s.contains(&("$y".into(), Style::Var)));
        assert!(s.contains(&("# c".into(), Style::Comment)));
    }

    #[test]
    fn variables_inside_strings() {
        let s = styles("print \"a $x b\"");
        assert_eq!(s[1], ("\"a ".into(), Style::String));
        assert_eq!(s[2], ("$x".into(), Style::Var));
        assert_eq!(s[3], (" b\"".into(), Style::String));
    }

    #[test]
    fn let_value_is_not_a_command() {
        assert!(!styles("let x = 42")
            .iter()
            .any(|(_, s)| *s == Style::UnknownCommand));
        assert!(styles("if $a > 1 { print ok }").contains(&("print".into(), Style::Builtin)));
    }

    #[test]
    fn errors_are_marked_and_text_preserved() {
        let line = "print \"non fini";
        assert!(styles(line).iter().any(|(_, s)| *s == Style::Error));
        let h = highlight(line, &fake);
        let stripped: String = {
            let mut out = String::new();
            let mut it = h.chars();
            while let Some(c) = it.next() {
                if c == '\x1b' {
                    for c in it.by_ref() {
                        if c == 'm' {
                            break;
                        }
                    }
                } else {
                    out.push(c);
                }
            }
            out
        };
        assert_eq!(stripped, line);
    }

    #[test]
    fn proposed_styles() {
        let s = styles("ls . | where .size > 5mb | sort $f.name");
        assert!(s.contains(&("|".into(), Style::Pipe)));
        assert!(s.contains(&(".size".into(), Style::Field)));
        assert!(s.contains(&("5mb".into(), Style::Unit)));
        assert!(s.contains(&("$f".into(), Style::Var)));
        assert!(s.contains(&(".name".into(), Style::Field)));
        let s = styles("^git log");
        assert_eq!(s[0], ("^".into(), Style::Caret));
        assert_eq!(s[1], ("git".into(), Style::Command));
        let s = styles("needs { write ./a }");
        assert!(s.contains(&("write".into(), Style::NeedsVerb)));
        let s = styles("let t = (secret --env X)");
        assert!(s.contains(&("secret".into(), Style::Secret)));
    }

    #[test]
    fn functions_and_brackets() {
        let s = styles("def sauver(d: path) { print $d }; sauver ./x");
        assert!(s.contains(&("sauver".into(), Style::Function)));
        assert_eq!(
            s.iter()
                .filter(|(t, st)| t == "sauver" && *st == Style::Function)
                .count(),
            2
        );
        assert!(s.contains(&("(".into(), Style::Bracket(0))));
        let s = styles("print (1 + (2 * [3]))");
        let b: Vec<_> = s
            .iter()
            .filter(|(_, st)| matches!(st, Style::Bracket(_)))
            .collect();
        assert_eq!(b[0].1, Style::Bracket(0));
        assert_eq!(b[1].1, Style::Bracket(1));
        assert_eq!(b[2].1, Style::Bracket(2));
        assert_eq!(b.last().unwrap().1, Style::Bracket(0));
    }

    #[test]
    fn unknown_variables_only_with_session_knowledge() {
        let vars = vec!["deja".to_string()];
        let known = Known {
            vars: Some(&vars),
            functions: &[],
        };
        let line = "let recents = 1; for f in $recents { print $f $recent $deja $it $env }";
        let s: Vec<(String, Style)> = classify_with(line, &fake, &known)
            .into_iter()
            .map(|(sp, st)| (line[sp.start..sp.end].to_string(), st))
            .collect();
        assert!(s.contains(&("$recent".into(), Style::VarUnknown)));
        for ok in ["$recents", "$f", "$deja", "$it", "$env"] {
            assert!(s.contains(&(ok.into(), Style::Var)), "{ok}");
        }
        // sans contexte (éditeur, scripts) : aucune fausse alerte
        assert!(!styles(line).iter().any(|(_, st)| *st == Style::VarUnknown));
    }

    #[test]
    fn incomplete_detection() {
        assert!(is_incomplete("if $x {"));
        assert!(is_incomplete("ls |"));
        assert!(!is_incomplete("if $x { print 1 }"));
    }
}
