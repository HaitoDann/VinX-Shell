//! Lexer : transforme le texte en jetons (tokens) avec leur position.
//!
//! Choix de design : le lexer est *indépendant du contexte*. Un mot nu
//! (`-la`, `~/docs`, `10kb`, `>`) devient toujours un `Word` ; c'est le parser
//! qui décide s'il s'agit d'un argument de commande ou d'un élément
//! d'expression. Conséquence : les opérateurs doivent être entourés
//! d'espaces (`$x > 3`), ce qui rend `-la` et `a-b` non ambigus.
//!
//! Le lexer a un mode tolérant (`lex_tolerant`) qui ne s'arrête jamais :
//! il sert à la coloration syntaxique pendant la frappe.
//!
//! Dans une chaîne `"…"`, `$nom` (ou `$nom.champ`) insère une variable ;
//! `${nom}` permet de coller du texte juste après (`"${nom}.txt"`).
//! Un `$` qui n'est suivi ni d'un nom ni de `{` reste un simple caractère ;
//! `\$` l'écrit toujours littéralement.

use crate::error::{ErrorKind, Result, Span, VxsError};

#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Lit(String),
    /// `$nom`, `$nom.champ` ou `${nom}` dans une chaîne entre guillemets doubles.
    Var {
        name: String,
        path: Vec<String>,
        span: Span,
    },
    /// `$( expression )` : le code et la position de son premier caractère.
    Code {
        src: String,
        start: usize,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Word(String),
    Str(Vec<StrPart>),
    Var {
        name: String,
        path: Vec<String>,
    },
    Pipe,
    Newline,
    Semi,
    Comma,
    LBrace,
    RBrace,
    LParen,
    RParen,
    LBracket,
    RBracket,
    /// Uniquement en mode tolérant.
    Comment,
    /// Uniquement en mode tolérant : morceau invalide.
    Error(String),
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// Caractères qui terminent un mot nu.
fn is_delim(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '|' | ';' | ',' | '{' | '}' | '(' | ')' | '[' | ']' | '"' | '\''
        )
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }
    fn peek2(&self) -> Option<char> {
        let mut it = self.src[self.pos..].chars();
        it.next();
        it.next()
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn ident(&mut self) -> String {
        let start = self.pos;
        while self.peek().is_some_and(is_ident_char) {
            self.bump();
        }
        self.src[start..self.pos].to_string()
    }

    /// `.champ.champ` après une variable.
    fn field_path(&mut self) -> Vec<String> {
        let mut path = Vec::new();
        while self.peek() == Some('.') && self.peek2().is_some_and(is_ident_char) {
            self.bump();
            path.push(self.ident());
        }
        path
    }

    fn next_token(&mut self) -> Result<Option<Token>> {
        // espaces (hors retour à la ligne) et continuation `\` + newline
        loop {
            match self.peek() {
                Some('\n') | None => break,
                Some('\\') if self.peek2() == Some('\n') => {
                    self.bump();
                    self.bump();
                }
                Some(c) if c.is_whitespace() => {
                    self.bump();
                }
                _ => break,
            }
        }
        let start = self.pos;
        let Some(c) = self.bump() else {
            return Ok(None);
        };
        let simple = |k| {
            Ok(Some(Token {
                kind: k,
                span: Span::new(start, start + 1),
            }))
        };
        match c {
            '\n' => simple(TokenKind::Newline),
            // `||` de bash : un mot, refusé avec l'équivalent VXS
            '|' if self.peek() == Some('|') => {
                self.bump();
                Ok(Some(Token {
                    kind: TokenKind::Word("||".into()),
                    span: Span::new(start, self.pos),
                }))
            }
            '|' => simple(TokenKind::Pipe),
            // `->` : flèche de pipeline (équivalent de `|`)
            '-' if self.peek() == Some('>')
                && self.src[self.pos + 1..]
                    .chars()
                    .next()
                    .is_none_or(|c| c.is_whitespace()) =>
            {
                self.bump();
                Ok(Some(Token {
                    kind: TokenKind::Pipe,
                    span: Span::new(start, self.pos),
                }))
            }
            ';' => simple(TokenKind::Semi),
            ',' => simple(TokenKind::Comma),
            '{' => simple(TokenKind::LBrace),
            '}' => simple(TokenKind::RBrace),
            '(' => simple(TokenKind::LParen),
            ')' => simple(TokenKind::RParen),
            '[' => simple(TokenKind::LBracket),
            ']' => simple(TokenKind::RBracket),
            '#' => {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.bump();
                }
                Ok(Some(Token {
                    kind: TokenKind::Comment,
                    span: Span::new(start, self.pos),
                }))
            }
            '\'' => {
                let body_start = self.pos;
                loop {
                    match self.bump() {
                        Some('\'') => break,
                        Some(_) => {}
                        None => {
                            return Err(VxsError::at(
                                ErrorKind::Syntax,
                                "chaîne '…' non terminée",
                                Span::new(start, self.pos),
                            ))
                        }
                    }
                }
                let text = self.src[body_start..self.pos - 1].to_string();
                Ok(Some(Token {
                    kind: TokenKind::Str(vec![StrPart::Lit(text)]),
                    span: Span::new(start, self.pos),
                }))
            }
            '"' => self.string(start).map(Some),
            '$' => {
                if !self.peek().is_some_and(is_ident_start) {
                    return Err(VxsError::at(
                        ErrorKind::Syntax,
                        "`$` doit être suivi d'un nom de variable",
                        Span::new(start, self.pos),
                    ));
                }
                let name = self.ident();
                let path = self.field_path();
                // `$base/cache` : un seul argument, jamais deux (le texte
                // n'est jamais redécoupé)
                if self.peek() == Some('/') {
                    let first = StrPart::Var {
                        name,
                        path,
                        span: Span::new(start, self.pos),
                    };
                    return Ok(Some(self.glued(start, vec![first], String::new())));
                }
                Ok(Some(Token {
                    kind: TokenKind::Var { name, path },
                    span: Span::new(start, self.pos),
                }))
            }
            _ => {
                while self.peek().is_some_and(|c| !is_delim(c)) {
                    if self.peek() == Some('$') && self.peek2().is_some_and(is_ident_start) {
                        // `./release/$v` : la variable est remplacée
                        let lit = self.src[start..self.pos].to_string();
                        return Ok(Some(self.glued(start, Vec::new(), lit)));
                    }
                    self.bump();
                }
                let w = self.src[start..self.pos].to_string();
                Ok(Some(Token {
                    kind: TokenKind::Word(w),
                    span: Span::new(start, self.pos),
                }))
            }
        }
    }

    /// Mot nu collé à des variables (`$base/cache`, `./rel/$v`) : un texte
    /// avec ses variables remplacées, comme `"$base/cache"`.
    fn glued(&mut self, start: usize, mut parts: Vec<StrPart>, mut lit: String) -> Token {
        while let Some(c) = self.peek().filter(|c| !is_delim(*c)) {
            if c == '$' && self.peek2().is_some_and(is_ident_start) {
                let vstart = self.pos;
                self.bump();
                let name = self.ident();
                let path = self.field_path();
                if !lit.is_empty() {
                    parts.push(StrPart::Lit(std::mem::take(&mut lit)));
                }
                parts.push(StrPart::Var {
                    name,
                    path,
                    span: Span::new(vstart, self.pos),
                });
            } else {
                lit.push(c);
                self.bump();
            }
        }
        if !lit.is_empty() {
            parts.push(StrPart::Lit(lit));
        }
        Token {
            kind: TokenKind::Str(parts),
            span: Span::new(start, self.pos),
        }
    }

    fn string(&mut self, start: usize) -> Result<Token> {
        let mut parts = Vec::new();
        let mut lit = String::new();
        loop {
            let Some(c) = self.bump() else {
                return Err(VxsError::at(
                    ErrorKind::Syntax,
                    "chaîne \"…\" non terminée",
                    Span::new(start, self.pos),
                ));
            };
            match c {
                '"' => break,
                '\\' => {
                    let esc = self.bump();
                    lit.push(match esc {
                        Some('n') => '\n',
                        Some('t') => '\t',
                        Some('0') => '\0',
                        Some(c @ ('\\' | '"' | '{' | '}' | '$')) => c,
                        _ => return Err(VxsError::at(
                            ErrorKind::Syntax,
                            "échappement inconnu (autorisés : \\n \\t \\0 \\\\ \\\" \\{ \\} \\$)",
                            Span::new(self.pos.saturating_sub(2), self.pos),
                        )),
                    });
                }
                '$' if self.peek() == Some('(') => {
                    let open = self.pos - 1;
                    self.bump();
                    let start = self.pos;
                    let mut depth = 1usize;
                    let mut quote: Option<char> = None;
                    loop {
                        let Some(c) = self.bump() else {
                            return Err(VxsError::at(
                                ErrorKind::Syntax,
                                "`)` attendu pour fermer `$(…)`",
                                Span::new(open, self.pos),
                            ));
                        };
                        match (quote, c) {
                            (Some(_), '\\') => {
                                self.bump();
                            }
                            (Some(q), c) if c == q => quote = None,
                            (Some(_), _) => {}
                            (None, '"' | '\'') => quote = Some(c),
                            (None, '(') => depth += 1,
                            (None, ')') => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    if !lit.is_empty() {
                        parts.push(StrPart::Lit(std::mem::take(&mut lit)));
                    }
                    parts.push(StrPart::Code {
                        src: self.src[start..self.pos - 1].to_string(),
                        start,
                    });
                }
                '$' if self.peek() == Some('{') || self.peek().is_some_and(is_ident_start) => {
                    let vstart = self.pos - 1;
                    let braced = self.peek() == Some('{');
                    if braced {
                        self.bump();
                        if !self.peek().is_some_and(is_ident_start) {
                            return Err(VxsError::at(
                                ErrorKind::Syntax,
                                "nom de variable attendu après `${`",
                                Span::new(vstart, self.pos),
                            ));
                        }
                    }
                    let name = self.ident();
                    let path = self.field_path();
                    if braced && self.bump() != Some('}') {
                        return Err(VxsError::at(
                            ErrorKind::Syntax,
                            "`}` attendu pour fermer `${…}`",
                            Span::new(vstart, self.pos),
                        ));
                    }
                    if !lit.is_empty() {
                        parts.push(StrPart::Lit(std::mem::take(&mut lit)));
                    }
                    parts.push(StrPart::Var {
                        name,
                        path,
                        span: Span::new(vstart, self.pos),
                    });
                }
                c => lit.push(c),
            }
        }
        if !lit.is_empty() || parts.is_empty() {
            parts.push(StrPart::Lit(lit));
        }
        Ok(Token {
            kind: TokenKind::Str(parts),
            span: Span::new(start, self.pos),
        })
    }
}

/// Lexe tout le source ; les commentaires sont retirés. Termine par `Eof`.
pub fn lex(src: &str) -> Result<Vec<Token>> {
    let mut lx = Lexer { src, pos: 0 };
    let mut out = Vec::new();
    while let Some(t) = lx.next_token()? {
        if t.kind != TokenKind::Comment {
            out.push(t);
        }
    }
    out.push(Token {
        kind: TokenKind::Eof,
        span: Span::new(src.len(), src.len()),
    });
    Ok(out)
}

/// Lexe sans jamais échouer (pour la coloration) : une erreur produit un
/// jeton `Error` qui couvre la fin de la ligne, puis le lexing reprend.
pub fn lex_tolerant(src: &str) -> Vec<Token> {
    let mut lx = Lexer { src, pos: 0 };
    let mut out = Vec::new();
    loop {
        let before = lx.pos;
        match lx.next_token() {
            Ok(Some(t)) => out.push(t),
            Ok(None) => break,
            Err(e) => {
                let end = src[before..].find('\n').map_or(src.len(), |i| before + i);
                let start = e.span.map_or(before, |s| s.start).min(end);
                out.push(Token {
                    kind: TokenKind::Error(e.message),
                    span: Span::new(start, end),
                });
                lx.pos = end.max(before + 1).min(src.len());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        lex(src).unwrap().into_iter().map(|t| t.kind).collect()
    }
    fn w(s: &str) -> TokenKind {
        TokenKind::Word(s.into())
    }

    #[test]
    fn words_and_flags() {
        assert_eq!(
            kinds("ls -la ~/docs"),
            vec![w("ls"), w("-la"), w("~/docs"), TokenKind::Eof]
        );
    }

    #[test]
    fn arrow_is_a_pipe() {
        assert_eq!(
            kinds("ls -> first\n-> x"),
            vec![
                w("ls"),
                TokenKind::Pipe,
                w("first"),
                TokenKind::Newline,
                TokenKind::Pipe,
                w("x"),
                TokenKind::Eof
            ]
        );
        assert_eq!(kinds("a->b"), vec![w("a->b"), TokenKind::Eof]);
    }

    #[test]
    fn pipeline_and_operators() {
        assert_eq!(
            kinds("ls | where size > 1mb"),
            vec![
                w("ls"),
                TokenKind::Pipe,
                w("where"),
                w("size"),
                w(">"),
                w("1mb"),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn variable_with_fields() {
        assert_eq!(
            kinds("$f.size"),
            vec![
                TokenKind::Var {
                    name: "f".into(),
                    path: vec!["size".into()]
                },
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn dangerous_string_stays_one_token() {
        let k = kinds(r#"cp "a; rm -rf ~" x"#);
        assert_eq!(k.len(), 4);
        assert_eq!(
            k[1],
            TokenKind::Str(vec![StrPart::Lit("a; rm -rf ~".into())])
        );
    }

    #[test]
    fn interpolation() {
        let k = kinds(r#""salut $nom.court !""#);
        let TokenKind::Str(parts) = &k[0] else {
            panic!()
        };
        assert_eq!(parts.len(), 3);
        assert!(
            matches!(&parts[1], StrPart::Var { name, path, .. } if name == "nom" && path == &["court"])
        );
    }

    #[test]
    fn escapes_and_raw_strings() {
        assert_eq!(
            kinds(r#""a{b}\$x 5$\n""#)[0],
            TokenKind::Str(vec![StrPart::Lit("a{b}$x 5$\n".into())])
        );
        assert_eq!(
            kinds("'pas $interp'")[0],
            TokenKind::Str(vec![StrPart::Lit("pas $interp".into())])
        );
    }

    #[test]
    fn braced_interpolation() {
        let TokenKind::Str(parts) = &kinds(r#""${nom}.txt""#)[0] else {
            panic!()
        };
        assert!(
            matches!(&parts[0], StrPart::Var { name, path, .. } if name == "nom" && path.is_empty())
        );
        assert_eq!(parts[1], StrPart::Lit(".txt".into()));
    }

    #[test]
    fn comments_removed_and_spans() {
        let toks = lex("a # commentaire\nb").unwrap();
        assert_eq!(toks.len(), 4);
        assert_eq!(toks[0].span, Span::new(0, 1));
        assert_eq!(toks[1].kind, TokenKind::Newline);
        assert_eq!(toks[2].span, Span::new(16, 17));
    }

    #[test]
    fn line_continuation() {
        assert_eq!(kinds("a \\\n b"), vec![w("a"), w("b"), TokenKind::Eof]);
    }

    #[test]
    fn errors() {
        assert!(lex("\"abc").is_err());
        assert!(lex("$ x").is_err());
        assert!(lex("\"${ }\"").is_err());
        assert!(lex("\"${a\"").is_err());
        assert!(lex("\"\\q\"").is_err());
    }

    #[test]
    fn tolerant_never_fails() {
        let toks = lex_tolerant("print \"non fini\nls");
        assert!(toks.iter().any(|t| matches!(t.kind, TokenKind::Error(_))));
        assert!(toks.iter().any(|t| t.kind == w("ls")));
        assert!(lex_tolerant("x # c")
            .iter()
            .any(|t| t.kind == TokenKind::Comment));
    }
}
