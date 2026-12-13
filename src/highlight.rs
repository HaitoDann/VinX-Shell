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
        }
    }
}

const KEYWORDS: &[&str] = &[
    "let", "mut", "if", "else", "for", "in", "and", "or", "not", "true", "false", "null", "where",
    "exit", "try", "catch", "def", "return", "each", "needs", "use",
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

/// Attribue un style à chaque morceau coloré de la ligne.
pub fn classify(line: &str, resolve: &dyn Fn(&str) -> CommandKind) -> Vec<(Span, Style)> {
    let mut spans = classify_raw(line, resolve);
    // une zone qui couperait un caractère (é, emoji…) n'est pas colorée
    spans.retain(|(s, _)| {
        s.start <= s.end
            && s.end <= line.len()
            && line.is_char_boundary(s.start)
            && line.is_char_boundary(s.end)
    });
    spans
}

fn classify_raw(line: &str, resolve: &dyn Fn(&str) -> CommandKind) -> Vec<(Span, Style)> {
    let mut out = Vec::new();
    let mut at_command = true;
    let mut after_let = false;
    for tok in lex_tolerant(line) {
        let style = match &tok.kind {
            TokenKind::Word(w) => {
                let was_command_pos = at_command;
                at_command = false;
                if w == "=" && after_let {
                    after_let = false;
                    at_command = true;
                    Some(Style::Operator)
                } else if w == "let" {
                    after_let = true;
                    Some(Style::Keyword)
                } else if w == "else" {
                    at_command = false;
                    Some(Style::Keyword)
                } else if KEYWORDS.contains(&w.as_str())
                    || (was_command_pos && NEEDS_VERBS.contains(&w.as_str()))
                {
                    Some(Style::Keyword)
                } else if w.len() > 1
                    && w.starts_with('.')
                    && w[1..].chars().all(|c| c.is_alphanumeric() || c == '_')
                {
                    Some(Style::Var)
                } else if was_command_pos
                    && w.chars()
                        .next()
                        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '^')
                    && matches!(classify_word(w), Literal::String(_))
                {
                    let name = w.trim_start_matches('^');
                    Some(match resolve(name) {
                        CommandKind::Builtin if !w.starts_with('^') => Style::Builtin,
                        CommandKind::Unknown => Style::UnknownCommand,
                        _ => Style::Command,
                    })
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
                        Literal::Int(_)
                        | Literal::Float(_)
                        | Literal::Size(_)
                        | Literal::Duration(_)
                        | Literal::Bool(_) => Some(Style::Number),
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
            TokenKind::Var { .. } => {
                at_command = false;
                Some(Style::Var)
            }
            TokenKind::Pipe => {
                at_command = true;
                Some(Style::Operator)
            }
            TokenKind::Newline
            | TokenKind::Semi
            | TokenKind::LBrace
            | TokenKind::RBrace
            | TokenKind::LParen => {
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
    let mut out = String::with_capacity(line.len() + 32);
    let mut pos = 0;
    for (span, style) in classify(line, resolve) {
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
    depth > 0 || src.trim_end().ends_with('|')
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
    fn incomplete_detection() {
        assert!(is_incomplete("if $x {"));
        assert!(is_incomplete("ls |"));
        assert!(!is_incomplete("if $x { print 1 }"));
    }
}
