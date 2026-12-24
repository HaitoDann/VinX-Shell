//! Parser : descente récursive pour les instructions, Pratt pour les
//! expressions. Une erreur de syntaxe arrête tout *avant* l'exécution.
//!
//! Règle de décision « commande ou valeur ? » en tête de pipeline :
//! un mot qui commence par une lettre (`ls`, `git`) est une commande ;
//! tout le reste (`42`, `~/docs`, `"txt"`, `$x`, `[1]`) est une valeur.
//! `^nom` force un programme externe (ex. `^./build.sh`).

use crate::ast::*;
use crate::error::{ErrorKind, Result, Span, VxsError};
use crate::lexer::{lex, StrPart, Token, TokenKind};

/// Builtins dont les arguments sont des noms de champs.
const FIELD_COMMANDS: &[&str] = &[
    "sort", "select", "sum", "avg", "median", "min", "max", "uniq", "group-by",
];

const KEYWORDS: &[&str] = &[
    "let", "mut", "if", "else", "for", "in", "and", "or", "not", "true", "false", "null", "try",
    "catch", "def", "return", "use", "while", "break", "continue", "match",
];

pub fn parse(src: &str) -> Result<Program> {
    parse_tokens(src, lex(src)?)
}

/// Analyse du code d'un `$( … )` placé à la position `off` du source :
/// les positions sont décalées au lieu de recopier `off` espaces devant
/// (analyse linéaire, audit entrees-02).
fn parse_at(src: &str, off: usize) -> Result<Program> {
    let shift = |sp: &mut Span| {
        sp.start += off;
        sp.end += off;
    };
    let mut tokens = lex(src).map_err(|mut e| {
        if let Some(sp) = e.span.as_mut() {
            shift(sp);
        }
        e
    })?;
    for t in &mut tokens {
        shift(&mut t.span);
        if let TokenKind::Str(parts) = &mut t.kind {
            for part in parts {
                match part {
                    StrPart::Var { span, .. } => shift(span),
                    StrPart::Code { start, .. } => *start += off,
                    StrPart::Lit(_) => {}
                }
            }
        }
    }
    parse_tokens("", tokens)
}

thread_local! {
    /// Profondeur des `$( … )` imbriqués : comptée avec les autres niveaux
    /// d'imbrication (audit, entrees-01).
    static INTERP_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn parse_tokens(src: &str, tokens: Vec<Token>) -> Result<Program> {
    let mut p = Parser {
        tokens,
        pos: 0,
        in_where: false,
        depth: 0,
        src: src.to_string(),
    };
    p.program()
}

/// `"… $(expr) …"` : chaque morceau devient une expression ; le code entre
/// parenthèses est analysé à sa place dans le source (positions exactes).
fn concat_parts(parts: Vec<StrPart>) -> Result<Vec<Expr>> {
    let mut out = Vec::new();
    for p in parts {
        match p {
            StrPart::Lit(s) => out.push(Expr::new(
                ExprKind::Literal(Literal::String(s)),
                Span::new(0, 0),
            )),
            StrPart::Var { .. } => out.push(Expr::new(
                ExprKind::Interp(vec![p.clone()]),
                match &p {
                    StrPart::Var { span, .. } => *span,
                    _ => Span::new(0, 0),
                },
            )),
            StrPart::Code { src, start } => {
                let depth = INTERP_DEPTH.with(|d| d.get());
                if depth >= MAX_NESTING {
                    return Err(VxsError::at(
                        ErrorKind::Syntax,
                        format!("imbrication trop profonde (plus de {MAX_NESTING} niveaux)"),
                        Span::new(start, start + src.len()),
                    ));
                }
                INTERP_DEPTH.with(|d| d.set(depth + 1));
                let prog = parse_at(&format!("({src})"), start.saturating_sub(1));
                INTERP_DEPTH.with(|d| d.set(depth));
                let prog = prog?;
                let expr = match prog.stmts.as_slice() {
                    [Stmt::Pipeline(p)] if p.elements.len() == 1 => match &p.elements[0] {
                        Element::Expr(e) => e.clone(),
                        _ => Expr::new(ExprKind::Sub(Box::new(p.clone())), p.span),
                    },
                    _ => {
                        return Err(VxsError::at(
                            ErrorKind::Syntax,
                            "`$( … )` dans un texte attend une seule expression",
                            Span::new(start, start + src.len()),
                        ))
                    }
                };
                out.push(expr);
            }
        }
    }
    Ok(out)
}

/// Opérateur de bash écrit comme argument, avec l'équivalent VXS.
fn bash_operator(w: &str) -> Option<&'static str> {
    Some(match w {
        "&&" => "une erreur arrête déjà le script ; enchaînez avec `;` ou un retour à la ligne",
        "||" => "utilisez `try { … } catch { … }` pour réagir à une erreur",
        "&" => "pour un programme long, Ctrl-Z puis `bg` le passe en arrière-plan",
        "|" => "le pipeline s'écrit `->`",
        "<" | "<<" | "<<<" => "lisez un fichier avec `open fichier`",
        _ if w.starts_with(">>") => "ajoutez à un fichier avec `-> save fichier --append`",
        _ if w.starts_with('>') || w.starts_with("&>") => {
            "écrivez dans un fichier avec `-> save fichier`"
        }
        _ if w.starts_with("2>") => "les erreurs se gèrent avec `try { … } catch { … }`",
        _ => return None,
    })
}

/// Interprète un mot nu comme littéral typé.
pub fn classify_word(w: &str) -> Literal {
    match w {
        "true" => return Literal::Bool(true),
        "false" => return Literal::Bool(false),
        _ => {}
    }
    if let Ok(i) = w.parse::<i64>() {
        return Literal::Int(i);
    }
    if w.bytes()
        .next()
        .is_some_and(|b| b.is_ascii_digit() || b == b'-')
        && w.contains('.')
    {
        if let Ok(f) = w.parse::<f64>() {
            return Literal::Float(f);
        }
    }
    if let Some(sz) = parse_size(w) {
        return Literal::Size(sz);
    }
    if let Some(ms) = crate::value::parse_duration_ms(w) {
        return Literal::Duration(ms);
    }
    if w == "~"
        || w == "."
        || w == ".."
        || w.starts_with("~/")
        || w.starts_with('/')
        || w.starts_with("./")
        || w.starts_with("../")
    {
        return Literal::Path(w.to_string());
    }
    if cfg!(windows) && is_windows_path(w) {
        return Literal::Path(w.to_string());
    }
    Literal::String(w.to_string())
}

/// Chemins propres à Windows : `C:\…`, `C:/…`, `.\…`, `..\…`, `~\…`.
pub fn is_windows_path(w: &str) -> bool {
    let b = w.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || w.starts_with(".\\")
        || w.starts_with("..\\")
        || w.starts_with("~\\")
}

/// `10kb`, `1.5mb`, `3gib`… (kb = 1000, kib = 1024).
pub fn parse_size(w: &str) -> Option<u64> {
    let lower = w.to_ascii_lowercase();
    let split = lower.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let (num, unit) = lower.split_at(split);
    let mult: u64 = match unit {
        "b" => 1,
        "kb" => 1_000,
        "mb" => 1_000_000,
        "gb" => 1_000_000_000,
        "tb" => 1_000_000_000_000,
        "kib" => 1 << 10,
        "mib" => 1 << 20,
        "gib" => 1 << 30,
        "tib" => 1 << 40,
        _ => return None,
    };
    let n: f64 = num.parse().ok()?;
    Some((n * mult as f64).round() as u64)
}

fn is_command_word(w: &str) -> bool {
    w.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && !KEYWORDS.contains(&w)
        && matches!(classify_word(w), Literal::String(_))
}

fn binop(w: &str) -> Option<(BinOp, u8)> {
    Some(match w {
        "??" => (BinOp::Coalesce, 1),
        "or" => (BinOp::Or, 2),
        "and" => (BinOp::And, 3),
        "==" => (BinOp::Eq, 4),
        "!=" => (BinOp::Ne, 4),
        "<" => (BinOp::Lt, 4),
        "<=" => (BinOp::Le, 4),
        ">" => (BinOp::Gt, 4),
        ">=" => (BinOp::Ge, 4),
        "in" => (BinOp::In, 4),
        "+" => (BinOp::Add, 5),
        "-" => (BinOp::Sub, 5),
        "*" => (BinOp::Mul, 6),
        "/" => (BinOp::Div, 6),
        "//" => (BinOp::IntDiv, 6),
        "%" => (BinOp::Rem, 6),
        _ => return None,
    })
}

/// Profondeur maximale d'imbrication : protège la pile d'appels.
const MAX_NESTING: usize = 128;

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    in_where: bool,
    /// Imbrication en cours (blocs, parenthèses…), bornée.
    depth: usize,
    /// Source, pour retrouver les commentaires de documentation.
    src: String,
}

/// Lignes `#` placées juste au-dessus de la position `at`.
fn doc_above(src: &str, at: usize) -> Option<String> {
    let head = src.get(..at)?;
    let before = &src[..head.rfind('\n').map_or(0, |i| i + 1)];
    let mut lines: Vec<&str> = Vec::new();
    for l in before.lines().rev() {
        match l.trim().strip_prefix('#') {
            Some(c) => lines.push(c.strip_prefix(' ').unwrap_or(c)),
            None => break,
        }
    }
    lines.reverse();
    let doc = lines.join("\n").trim().to_string();
    (!doc.is_empty()).then_some(doc)
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }
    fn kind(&self) -> &TokenKind {
        &self.peek().kind
    }
    fn next(&mut self) -> Token {
        let t = self.tokens[self.pos].clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn prev_end(&self) -> usize {
        if self.pos == 0 {
            0
        } else {
            self.tokens[self.pos - 1].span.end
        }
    }
    fn is_word(&self, w: &str) -> bool {
        matches!(self.kind(), TokenKind::Word(x) if x == w)
    }
    fn err<T>(&self, msg: impl Into<String>) -> Result<T> {
        Err(VxsError::at(ErrorKind::Syntax, msg, self.peek().span))
    }
    fn describe(&self) -> String {
        match self.kind() {
            TokenKind::Word(w) => format!("`{w}`"),
            TokenKind::Str(_) => "une chaîne".into(),
            TokenKind::Var { name, .. } => format!("`${name}`"),
            TokenKind::Newline => "une fin de ligne".into(),
            TokenKind::Eof => "la fin du fichier".into(),
            TokenKind::Pipe => "`|`".into(),
            TokenKind::Semi => "`;`".into(),
            TokenKind::Comma => "`,`".into(),
            TokenKind::LBrace => "`{`".into(),
            TokenKind::RBrace => "`}`".into(),
            TokenKind::LParen => "`(`".into(),
            TokenKind::RParen => "`)`".into(),
            TokenKind::LBracket => "`[`".into(),
            TokenKind::RBracket => "`]`".into(),
            TokenKind::Comment | TokenKind::Error(_) => "un jeton invalide".into(),
        }
    }
    fn expect(&mut self, k: TokenKind, what: &str) -> Result<Span> {
        if *self.kind() == k {
            Ok(self.next().span)
        } else {
            self.expect_failed(what)
        }
    }
    // à part (et froid) : les blocs imbriqués appellent `expect` à chaque
    // niveau, la pile ne doit pas payer pour le message d'erreur
    #[cold]
    #[inline(never)]
    fn expect_failed<T>(&self, what: &str) -> Result<T> {
        let mut m = format!("{what} attendu, trouvé {}", self.describe());
        if let TokenKind::Word(w) = self.kind() {
            if let Some(h) = glued_operator(w) {
                m += &h;
            }
        }
        self.err(m)
    }
    #[cold]
    #[inline(never)]
    fn bare_word<T>(&self, w: &str) -> Result<T> {
        if crate::builtins::lookup(w).is_some() {
            return self.err(format!(
                "`{w}` est une commande : pour utiliser son résultat dans un calcul, mettez-la entre parenthèses, ex. ({w} … -> length)"
            ));
        }
        self.err(format!(
            "mot nu `{w}` inattendu dans une expression : écrivez \"{w}\" pour du texte ou ${w} pour une variable"
        ))
    }
    #[cold]
    #[inline(never)]
    fn unclosed_block(&self, open: Span) -> VxsError {
        // montrer où le bloc s'ouvre, pas la fin du fichier
        let line = self
            .src
            .get(..open.start)
            .map_or(0, |s| s.matches('\n').count())
            + 1;
        VxsError::at(
            ErrorKind::Syntax,
            format!("`}}` manquant : le bloc ouvert ligne {line} n'est jamais fermé"),
            open,
        )
    }
    fn skip_newlines(&mut self) {
        while *self.kind() == TokenKind::Newline {
            self.next();
        }
    }
    fn skip_separators(&mut self) {
        while matches!(self.kind(), TokenKind::Newline | TokenKind::Semi) {
            self.next();
        }
    }
    /// Index du prochain jeton qui n'est pas une fin de ligne.
    fn peek_past_newlines(&self) -> &TokenKind {
        let mut i = self.pos;
        while self.tokens[i].kind == TokenKind::Newline && i < self.tokens.len() - 1 {
            i += 1;
        }
        &self.tokens[i].kind
    }
    /// Nom de fonction : comme un identifiant, avec des tirets possibles
    /// à l'intérieur, comme les commandes intégrées (`format-date`).
    fn fn_name(&mut self) -> Result<(String, Span)> {
        match self.kind().clone() {
            TokenKind::Word(w)
                if w.chars()
                    .next()
                    .is_some_and(|c| c.is_alphabetic() || c == '_')
                    && !w.ends_with('-')
                    && !w.contains("--")
                    && w.chars()
                        .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
                    && !KEYWORDS.contains(&w.as_str()) =>
            {
                Ok((w, self.next().span))
            }
            _ => self.err(format!(
                "nom de fonction attendu, trouvé {}",
                self.describe()
            )),
        }
    }

    fn ident(&mut self, what: &str) -> Result<(String, Span)> {
        match self.kind().clone() {
            TokenKind::Word(w)
                if w.chars()
                    .next()
                    .is_some_and(|c| c.is_alphabetic() || c == '_')
                    && w.chars().all(|c| c.is_alphanumeric() || c == '_')
                    && !KEYWORDS.contains(&w.as_str()) =>
            {
                Ok((w, self.next().span))
            }
            _ => self.err(format!("{what} attendu, trouvé {}", self.describe())),
        }
    }

    fn program(&mut self) -> Result<Program> {
        let mut stmts = Vec::new();
        self.skip_separators();
        while *self.kind() != TokenKind::Eof {
            stmts.push(self.stmt()?);
            self.end_of_stmt()?;
            self.skip_separators();
        }
        Ok(Program { stmts })
    }

    fn end_of_stmt(&mut self) -> Result<()> {
        match self.kind() {
            TokenKind::Newline | TokenKind::Semi | TokenKind::Eof | TokenKind::RBrace => Ok(()),
            _ => self.err(format!(
                "fin d'instruction attendue, trouvé {}",
                self.describe()
            )),
        }
    }

    fn block(&mut self) -> Result<Block> {
        self.depth += 1;
        let r = if self.depth > MAX_NESTING {
            self.err(format!(
                "imbrication trop profonde (plus de {MAX_NESTING} niveaux)"
            ))
        } else {
            self.block_inner()
        };
        self.depth -= 1;
        r
    }

    fn block_inner(&mut self) -> Result<Block> {
        let open = self.expect(TokenKind::LBrace, "`{`")?;
        let mut stmts = Vec::new();
        self.skip_separators();
        while *self.kind() != TokenKind::RBrace {
            if *self.kind() == TokenKind::Eof {
                return Err(self.unclosed_block(open));
            }
            stmts.push(self.stmt()?);
            self.end_of_stmt()?;
            self.skip_separators();
        }
        self.next();
        Ok(stmts)
    }

    fn stmt(&mut self) -> Result<Stmt> {
        let start = self.peek().span;
        if self.is_word("let") {
            self.next();
            let mutable = self.is_word("mut");
            if mutable {
                self.next();
            }
            let (name, _) = self.ident("nom de variable")?;
            if !self.is_word("=") {
                return self.err("`=` attendu après le nom de variable");
            }
            self.next();
            let value = self.pipeline()?;
            return Ok(Stmt::Let {
                name,
                mutable,
                span: start.to(value.span),
                value,
            });
        }
        if self.is_word("if") {
            return self.if_stmt();
        }
        if self.is_word("match") {
            return self.match_stmt();
        }
        if self.is_word("try") {
            return self.try_stmt();
        }
        if self.is_word("def") {
            self.next();
            let (name, _) = self.fn_name()?;
            if crate::builtins::lookup(&name).is_some() {
                return Err(VxsError::at(
                    ErrorKind::Syntax,
                    format!("`{name}` est une commande intégrée, choisissez un autre nom"),
                    start,
                ));
            }
            if *self.kind() == TokenKind::LBracket {
                return self
                    .err("les paramètres s'écrivent entre parenthèses : def nom(a, b: int) { … }");
            }
            self.expect(TokenKind::LParen, "`(` (liste des paramètres)")?;
            let mut params: Vec<Param> = Vec::new();
            loop {
                self.skip_newlines();
                if *self.kind() == TokenKind::RParen {
                    break;
                }
                let tok = self.peek().clone();
                let TokenKind::Word(w) = &tok.kind else {
                    return self.err(format!("paramètre attendu, trouvé {}", self.describe()));
                };
                self.next();
                let (flag, w) = match w.strip_prefix("--") {
                    Some(rest) => (true, rest.to_string()),
                    None => (false, w.clone()),
                };
                let (pname, ty) = match w.split_once(':') {
                    Some((n, "")) => (n.to_string(), Some(self.ident("type du paramètre")?.0)),
                    Some((n, t)) => (n.to_string(), Some(t.to_string())),
                    None => (w.clone(), None),
                };
                if pname.is_empty() || !pname.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    return Err(VxsError::at(
                        ErrorKind::Syntax,
                        format!("nom de paramètre invalide `{pname}`"),
                        tok.span,
                    ));
                }
                if let Some(t) = &ty {
                    const TYPES: &[&str] = &[
                        "any", "nothing", "bool", "int", "float", "size", "duration", "date",
                        "string", "path", "list", "record", "secret", "closure",
                    ];
                    if !TYPES.contains(&t.as_str()) {
                        return Err(VxsError::at(
                            ErrorKind::Syntax,
                            format!("type inconnu `{t}` (types : {})", TYPES.join(", ")),
                            tok.span,
                        ));
                    }
                }
                if params.iter().any(|p| p.name == pname) {
                    return Err(VxsError::at(
                        ErrorKind::Syntax,
                        format!("paramètre `{pname}` en double"),
                        tok.span,
                    ));
                }
                let default = if self.is_word("=") {
                    self.next();
                    Some(self.postfix_atom()?)
                } else {
                    None
                };
                if !flag
                    && default.is_none()
                    && params
                        .iter()
                        .any(|p: &Param| !p.flag && p.default.is_some())
                {
                    return Err(VxsError::at(
                        ErrorKind::Syntax,
                        format!(
                            "`{pname}` est obligatoire mais vient après un paramètre facultatif"
                        ),
                        tok.span,
                    ));
                }
                params.push(Param {
                    name: pname,
                    ty,
                    flag,
                    default,
                });
                self.skip_newlines();
                match self.kind() {
                    TokenKind::Comma => {
                        self.next();
                    }
                    TokenKind::RParen => {}
                    _ => {
                        return self.err(format!("`,` ou `)` attendu, trouvé {}", self.describe()))
                    }
                }
            }
            self.next();
            let body = self.block()?;
            let end = self.prev_end();
            let doc = doc_above(&self.src, start.start);
            return Ok(Stmt::Def(std::sync::Arc::new(FnDef {
                name,
                params,
                doc,
                body,
                span: start.to(Span::new(end, end)),
                code: Default::default(),
            })));
        }
        if self.is_word("use") {
            self.next();
            let tok = self.next();
            let path = match &tok.kind {
                TokenKind::Word(w) => w.clone(),
                TokenKind::Str(parts) => match parts.as_slice() {
                    [StrPart::Lit(s)] => s.clone(),
                    _ => {
                        return Err(VxsError::at(
                            ErrorKind::Syntax,
                            "le chemin d'un `use` ne peut pas contenir de variable",
                            tok.span,
                        ))
                    }
                },
                _ => {
                    return Err(VxsError::at(
                        ErrorKind::Syntax,
                        "chemin attendu après `use`, ex. use ./outils.vxs",
                        tok.span,
                    ))
                }
            };
            return Ok(Stmt::Use {
                path,
                span: start.to(tok.span),
            });
        }
        if self.is_word("return") {
            self.next();
            let value = match self.kind() {
                TokenKind::Newline | TokenKind::Semi | TokenKind::RBrace | TokenKind::Eof => None,
                _ => Some(self.pipeline()?),
            };
            let end = self.prev_end();
            return Ok(Stmt::Return {
                value,
                span: start.to(Span::new(end, end)),
            });
        }
        if self.is_word("while") || self.is_word("break") || self.is_word("continue") {
            return self.loop_stmt(start);
        }
        if self.is_word("for") {
            self.next();
            let (var, _) = self.ident("nom de variable de boucle")?;
            if !self.is_word("in") {
                return self.err("`in` attendu dans `for x in …`");
            }
            self.next();
            let iter = self.expr()?;
            let body = self.block()?;
            return Ok(Stmt::For {
                var,
                iter,
                body,
                span: start.to(Span::new(self.prev_end(), self.prev_end())),
                code: Default::default(),
            });
        }
        // réassignation : `nom = valeur`
        if let TokenKind::Word(w) = self.kind().clone() {
            if matches!(&self.tokens[self.pos + 1].kind, TokenKind::Word(eq) if eq == "=")
                && is_command_word(&w)
            {
                self.next();
                self.next();
                let value = self.pipeline()?;
                return Ok(Stmt::Assign {
                    name: w,
                    span: start.to(value.span),
                    value,
                });
            }
        }
        Ok(Stmt::Pipeline(self.pipeline()?))
    }

    /// `{ |a, b| … }` : les paramètres sont lus puis retirés, et le reste se
    /// lit comme un bloc ordinaire.
    #[inline(never)]
    fn closure(&mut self) -> Result<Expr> {
        let start = self.peek().span;
        let open = self.pos;
        self.pos += 2; // `{` `|`
        let mut params = Vec::new();
        loop {
            let (name, _) = self.ident("nom de paramètre de la closure")?;
            if params.contains(&name) {
                return self.err(format!("paramètre `{name}` en double"));
            }
            params.push(name);
            match self.kind() {
                TokenKind::Comma => {
                    self.next();
                }
                TokenKind::Pipe => {
                    self.next();
                    break;
                }
                _ => return self.err("`,` ou `|` attendu dans `{ |x| … }`"),
            }
        }
        // `{ |a| corps }` → `{ corps }`
        self.tokens.drain(open + 1..self.pos);
        self.pos = open;
        let body = self.block()?;
        let span = start.to(Span::new(self.prev_end(), self.prev_end()));
        Ok(Expr::new(
            ExprKind::Closure(std::sync::Arc::new(ClosureDef { params, body })),
            span,
        ))
    }

    /// `match valeur { "a", "b" { … }  1 { … }  else { … } }` : traduit en
    /// `if` enchaînés sur une variable cachée (la valeur est calculée une fois).
    #[inline(never)]
    fn match_stmt(&mut self) -> Result<Stmt> {
        let start = self.next().span; // `match`
        let subject = self.expr()?;
        if *self.kind() != TokenKind::LBrace {
            return self.err("`{` attendu après la valeur de `match`");
        }
        self.next();
        const HIDDEN: &str = "match·valeur";
        let mut arms: Vec<(Vec<Expr>, Block)> = Vec::new();
        let mut otherwise = None;
        loop {
            self.skip_newlines();
            if *self.kind() == TokenKind::RBrace {
                self.next();
                break;
            }
            if *self.kind() == TokenKind::Eof {
                return self.err("`}` attendu pour fermer `match`");
            }
            if self.is_word("else") {
                if otherwise.is_some() {
                    return self.err("un seul `else` dans `match`");
                }
                self.next();
                otherwise = Some(self.block()?);
                continue;
            }
            if otherwise.is_some() {
                return self.err("`else` doit être le dernier cas de `match`");
            }
            let mut pats = vec![self.expr()?];
            while *self.kind() == TokenKind::Comma {
                self.next();
                self.skip_newlines();
                pats.push(self.expr()?);
            }
            arms.push((pats, self.block()?));
        }
        let span = start.to(Span::new(self.prev_end(), self.prev_end()));
        let var = || Expr::new(ExprKind::Var(HIDDEN.into()), subject.span);
        let mut chain: Option<Block> = otherwise;
        for (pats, body) in arms.into_iter().rev() {
            let cond = pats
                .into_iter()
                .map(|p| {
                    let sp = p.span;
                    Expr::new(
                        ExprKind::Binary(BinOp::Eq, Box::new(var()), Box::new(p)),
                        sp,
                    )
                })
                .reduce(|a, b| {
                    let sp = a.span.to(b.span);
                    Expr::new(ExprKind::Binary(BinOp::Or, Box::new(a), Box::new(b)), sp)
                })
                .expect("au moins un motif");
            chain = Some(vec![Stmt::If {
                cond,
                then: body,
                otherwise: chain,
                span,
            }]);
        }
        let mut block = vec![Stmt::Let {
            name: HIDDEN.into(),
            mutable: false,
            value: Pipeline {
                elements: vec![Element::Expr(subject.clone())],
                optional: false,
                span: subject.span,
            },
            span: subject.span,
        }];
        block.extend(chain.unwrap_or_default());
        Ok(Stmt::If {
            cond: Expr::new(ExprKind::Literal(Literal::Bool(true)), start),
            then: block,
            otherwise: None,
            span,
        })
    }

    #[inline(never)]
    fn try_stmt(&mut self) -> Result<Stmt> {
        let start = self.next().span; // `try`
        let body = self.block()?;
        let (mut catch_var, mut handler) = (None, None);
        if matches!(self.peek_past_newlines(), TokenKind::Word(w) if w == "catch") {
            self.skip_newlines();
            self.next();
            if *self.kind() != TokenKind::LBrace {
                catch_var = Some(self.ident("nom de la variable d'erreur")?.0);
            }
            handler = Some(self.block()?);
        }
        let end = self.prev_end();
        Ok(Stmt::Try {
            body,
            catch_var,
            handler,
            span: start.to(Span::new(end, end)),
        })
    }

    #[inline(never)]
    fn if_stmt(&mut self) -> Result<Stmt> {
        let start = self.next().span; // `if`
        let cond = self.expr()?;
        let then = self.block()?;
        let otherwise = if matches!(self.peek_past_newlines(), TokenKind::Word(w) if w == "else") {
            self.skip_newlines();
            self.next();
            if self.is_word("if") {
                Some(vec![self.if_stmt()?])
            } else {
                Some(self.block()?)
            }
        } else {
            None
        };
        Ok(Stmt::If {
            cond,
            then,
            otherwise,
            span: start.to(Span::new(self.prev_end(), self.prev_end())),
        })
    }

    fn pipeline(&mut self) -> Result<Pipeline> {
        let start = self.peek().span;
        let mut elements = vec![self.element()?];
        while *self.peek_past_newlines() == TokenKind::Pipe {
            self.skip_newlines();
            self.next();
            self.skip_newlines();
            elements.push(self.element()?);
        }
        let optional = self.is_word("?");
        if optional {
            self.next();
        }
        Ok(Pipeline {
            elements,
            optional,
            span: start.to(Span::new(self.prev_end(), self.prev_end())),
        })
    }

    fn element(&mut self) -> Result<Element> {
        let tok = self.peek().clone();
        match &tok.kind {
            TokenKind::Word(w) if w == "where" => {
                self.next();
                let saved = self.in_where;
                self.in_where = true;
                let cond = self.expr();
                self.in_where = saved;
                let cond = cond?;
                Ok(Element::Where {
                    span: tok.span.to(cond.span),
                    cond,
                    code: Default::default(),
                })
            }
            // `now - 7d` en tête : une expression, pas la commande seule
            TokenKind::Word(w)
                if w == "now"
                    && matches!(&self.tokens[self.pos + 1].kind, TokenKind::Word(op) if binop(op).is_some()) =>
            {
                Ok(Element::Expr(self.expr()?))
            }
            TokenKind::Word(w) if w == "each" => {
                self.next();
                let mut parallel = None;
                if matches!(self.kind(), TokenKind::Word(f) if f == "--parallel") {
                    self.next();
                    parallel = Some(0);
                    if let TokenKind::Word(n) = self.kind() {
                        if let Ok(n) = n.parse::<usize>() {
                            if n == 0 {
                                return self
                                    .err("--parallel attend un nombre de tâches ≥ 1".to_string());
                            }
                            parallel = Some(n);
                            self.next();
                        }
                    }
                }
                let var = match self.kind() {
                    TokenKind::LBrace => None,
                    _ => Some(self.ident("nom de variable ou `{` après each")?.0),
                };
                let body = self.block()?;
                let end = self.prev_end();
                Ok(Element::Each {
                    var,
                    parallel,
                    body,
                    span: tok.span.to(Span::new(end, end)),
                    code: Default::default(),
                })
            }
            // `!nom` (ou `^nom`, ancienne forme) : programme externe
            TokenKind::Word(w)
                if (w.starts_with('^') || (w.starts_with('!') && !w.starts_with("!=")))
                    && w.len() > 1 =>
            {
                self.next();
                self.command(w[1..].to_string(), true, tok.span)
            }
            TokenKind::Word(w) if is_command_word(w) => {
                self.next();
                self.command(w.clone(), false, tok.span)
            }
            // REPL : chaque ligne tapée est analysée seule (retour débutant)
            TokenKind::Pipe if self.pos == 0 || matches!(self.tokens[self.pos - 1].kind, TokenKind::Newline | TokenKind::Semi) => self.err(
                "`->` sans rien avant : dans le REPL, une ligne qui commence par `->` ne continue pas la précédente ; terminez la ligne précédente par `->`, ou tapez le pipeline sur une seule ligne",
            ),
            TokenKind::Newline | TokenKind::Eof | TokenKind::Pipe => self.err(format!(
                "commande ou valeur attendue, trouvé {}",
                self.describe()
            )),
            _ => Ok(Element::Expr(self.expr()?)),
        }
    }

    /// `while`, `break`, `continue` : à part, pour garder petite la pile de
    /// l'analyse des instructions (blocs très imbriqués).
    #[inline(never)]
    fn loop_stmt(&mut self, start: Span) -> Result<Stmt> {
        if self.is_word("while") {
            self.next();
            let cond = self.expr()?;
            let body = self.block()?;
            return Ok(Stmt::While {
                cond,
                body,
                span: start.to(Span::new(self.prev_end(), self.prev_end())),
            });
        }
        let brk = self.is_word("break");
        self.next();
        let span = start.to(Span::new(self.prev_end(), self.prev_end()));
        Ok(if brk {
            Stmt::Break { span }
        } else {
            Stmt::Continue { span }
        })
    }

    fn command(&mut self, name: String, external: bool, start: Span) -> Result<Element> {
        let mut args = Vec::new();
        loop {
            let tok = self.peek().clone();
            match &tok.kind {
                TokenKind::Pipe
                | TokenKind::Newline
                | TokenKind::Semi
                | TokenKind::RBrace
                | TokenKind::RParen
                | TokenKind::RBracket
                | TokenKind::Eof => break,
                TokenKind::Comma => {
                    return self.err(
                        "`,` inattendue dans les arguments : mettez le texte entre guillemets",
                    )
                }
                // `?` final : marque le pipeline comme facultatif
                TokenKind::Word(w)
                    if w == "?"
                        && matches!(
                            self.tokens[self.pos + 1].kind,
                            TokenKind::Pipe
                                | TokenKind::Newline
                                | TokenKind::Semi
                                | TokenKind::RBrace
                                | TokenKind::RParen
                                | TokenKind::Eof
                        ) =>
                {
                    break
                }
                TokenKind::Word(w) if w.starts_with("--") && w.len() > 2 => {
                    self.next();
                    args.push(Arg::Flag {
                        name: w[2..].to_string(),
                        span: tok.span,
                    });
                }
                // `.champ` : champ de l'élément courant, sauf pour les
                // commandes qui attendent un nom de champ (`sort .date`)
                TokenKind::Word(w)
                    if w.len() > 1
                        && w.starts_with('.')
                        && w[1..].chars().all(|c| c.is_alphanumeric() || c == '_')
                        && !FIELD_COMMANDS.contains(&name.as_str()) =>
                {
                    self.next();
                    args.push(Arg::Positional(Expr::new(
                        ExprKind::Field(w[1..].to_string()),
                        tok.span,
                    )));
                }
                // `&&`, `>`, `2>/dev/null`… de bash ne deviennent jamais des
                // arguments en silence (`mkdir a && cd a` créait `&&` et `cd`)
                TokenKind::Word(w) if bash_operator(w).is_some() => {
                    return Err(VxsError::at(
                        ErrorKind::Syntax,
                        format!(
                            "`{w}` n'existe pas en VXS : {}",
                            bash_operator(w).unwrap_or("")
                        ),
                        tok.span,
                    ));
                }
                TokenKind::Word(w) => {
                    self.next();
                    args.push(Arg::Positional(Expr::new(
                        ExprKind::Literal(classify_word(w)),
                        tok.span,
                    )));
                }
                _ => args.push(Arg::Positional(self.postfix_atom()?)),
            }
        }
        let end = self.prev_end();
        Ok(Element::Command(Command {
            name,
            external,
            args,
            span: start.to(Span::new(end, end)),
        }))
    }

    // ---- expressions (Pratt) ----

    pub fn expr(&mut self) -> Result<Expr> {
        self.expr_bp(0)
    }

    fn expr_bp(&mut self, min: u8) -> Result<Expr> {
        self.depth += 1;
        let r = if self.depth > MAX_NESTING {
            self.err(format!(
                "imbrication trop profonde (plus de {MAX_NESTING} niveaux)"
            ))
        } else {
            self.expr_bp_inner(min)
        };
        self.depth -= 1;
        r
    }

    fn expr_bp_inner(&mut self, min: u8) -> Result<Expr> {
        let mut lhs = self.unary()?;
        while let TokenKind::Word(w) = self.kind() {
            let Some((op, prec)) = binop(w) else { break };
            if prec <= min {
                break;
            }
            self.next();
            self.skip_newlines();
            let rhs = self.expr_bp(prec)?;
            let span = lhs.span.to(rhs.span);
            lhs = Expr::new(ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span);
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Expr> {
        self.depth += 1;
        let r = if self.depth > MAX_NESTING {
            self.err(format!(
                "imbrication trop profonde (plus de {MAX_NESTING} niveaux)"
            ))
        } else {
            self.unary_inner()
        };
        self.depth -= 1;
        r
    }

    fn unary_inner(&mut self) -> Result<Expr> {
        let tok = self.peek().clone();
        let op = match &tok.kind {
            TokenKind::Word(w) if w == "not" => UnOp::Not,
            TokenKind::Word(w) if w == "-" => UnOp::Neg,
            _ => return self.postfix_atom(),
        };
        self.next();
        let inner = self.expr_bp(6)?;
        let span = tok.span.to(inner.span);
        Ok(Expr::new(ExprKind::Unary(op, Box::new(inner)), span))
    }

    fn postfix_atom(&mut self) -> Result<Expr> {
        let mut e = self.atom()?;
        if self.is_word("?") {
            let span = self.next().span;
            e = Expr::new(ExprKind::Try(Box::new(e.clone())), e.span.to(span));
        }
        // `(expr).champ` : un mot `.champ` collé à l'expression
        while let TokenKind::Word(w) = self.kind().clone() {
            if !(w.starts_with('.') && self.peek().span.start == e.span.end && w.len() > 1) {
                break;
            }
            let span = self.next().span;
            for field in w[1..].split('.') {
                if field.is_empty() {
                    return Err(VxsError::at(ErrorKind::Syntax, "nom de champ vide", span));
                }
                let full = e.span.to(span);
                e = Expr::new(ExprKind::Access(Box::new(e), field.to_string()), full);
            }
        }
        Ok(e)
    }

    fn atom(&mut self) -> Result<Expr> {
        let tok = self.peek().clone();
        let span = tok.span;
        match tok.kind {
            TokenKind::Word(w) => {
                if w == "null" {
                    self.next();
                    return Ok(Expr::new(ExprKind::Literal(Literal::Nothing), span));
                }
                if w == "now" {
                    self.next();
                    let cmd = Element::Command(Command {
                        name: "now".into(),
                        external: false,
                        args: vec![],
                        span,
                    });
                    return Ok(Expr::new(
                        ExprKind::Sub(Box::new(Pipeline {
                            elements: vec![cmd],
                            optional: false,
                            span,
                        })),
                        span,
                    ));
                }
                // `if … { a } else { b }` comme valeur
                if w == "if" || w == "match" || w == "try" {
                    let stmt = match w.as_str() {
                        "if" => self.if_stmt()?,
                        "match" => self.match_stmt()?,
                        _ => self.try_stmt()?,
                    };
                    let span = span.to(Span::new(self.prev_end(), self.prev_end()));
                    return Ok(Expr::new(ExprKind::If(Box::new(stmt)), span));
                }
                // `.champ` : champ de l'élément courant
                if let Some(f) = w.strip_prefix('.') {
                    if !f.is_empty() && f.chars().all(|c| c.is_alphanumeric() || c == '_') {
                        self.next();
                        return Ok(Expr::new(ExprKind::Field(f.to_string()), span));
                    }
                }
                let lit = classify_word(&w);
                if let Literal::String(s) = &lit {
                    if self.in_where
                        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
                        && !KEYWORDS.contains(&s.as_str())
                    {
                        self.next();
                        return Ok(Expr::new(ExprKind::Field(s.clone()), span));
                    }
                    return self.bare_word(&w);
                }
                self.next();
                Ok(Expr::new(ExprKind::Literal(lit), span))
            }
            TokenKind::Str(parts) => {
                self.next();
                match parts.as_slice() {
                    [StrPart::Lit(s)] => Ok(Expr::new(
                        ExprKind::Literal(Literal::String(s.clone())),
                        span,
                    )),
                    _ if parts.iter().any(|p| matches!(p, StrPart::Code { .. })) => {
                        Ok(Expr::new(ExprKind::Concat(concat_parts(parts)?), span))
                    }
                    _ => Ok(Expr::new(ExprKind::Interp(parts), span)),
                }
            }
            TokenKind::Var { name, path } => {
                self.next();
                let mut e = Expr::new(ExprKind::Var(name), span);
                for f in path {
                    e = Expr::new(ExprKind::Access(Box::new(e), f), span);
                }
                Ok(e)
            }
            TokenKind::LParen => {
                self.next();
                self.skip_newlines();
                let saved = self.in_where;
                self.in_where = false;
                let p = self.pipeline();
                self.in_where = saved;
                let p = p?;
                self.skip_newlines();
                let end = self.expect(TokenKind::RParen, "`)`")?;
                Ok(Expr::new(ExprKind::Sub(Box::new(p)), span.to(end)))
            }
            TokenKind::LBracket => {
                self.next();
                let mut items = Vec::new();
                loop {
                    self.skip_newlines();
                    if *self.kind() == TokenKind::RBracket {
                        break;
                    }
                    items.push(self.expr()?);
                    self.skip_newlines();
                    if *self.kind() == TokenKind::Comma {
                        self.next();
                    } else if *self.kind() != TokenKind::RBracket {
                        return self.err(format!("`,` ou `]` attendu, trouvé {}", self.describe()));
                    }
                }
                let end = self.next().span;
                Ok(Expr::new(ExprKind::List(items), span.to(end)))
            }
            TokenKind::LBrace
                if matches!(
                    self.tokens.get(self.pos + 1).map(|t| &t.kind),
                    Some(TokenKind::Pipe)
                ) =>
            {
                self.closure()
            }
            TokenKind::LBrace => {
                self.next();
                let mut fields = Vec::new();
                loop {
                    self.skip_newlines();
                    if *self.kind() == TokenKind::RBrace {
                        break;
                    }
                    let key = match self.kind().clone() {
                        TokenKind::Word(w) => {
                            self.next();
                            if let Some(k) = w.strip_suffix(':') {
                                k.to_string()
                            } else {
                                if !self.is_word(":") {
                                    return self.err("`:` attendu après la clé");
                                }
                                self.next();
                                w
                            }
                        }
                        TokenKind::Str(p) => {
                            let [StrPart::Lit(s)] = p.as_slice() else {
                                return self.err("une clé ne peut pas être interpolée");
                            };
                            let s = s.clone();
                            self.next();
                            if !self.is_word(":") {
                                return self.err("`:` attendu après la clé");
                            }
                            self.next();
                            s
                        }
                        _ => return self.err(format!("clé attendue, trouvé {}", self.describe())),
                    };
                    let value = self.expr()?;
                    fields.push((key, value));
                    self.skip_newlines();
                    if *self.kind() == TokenKind::Comma {
                        self.next();
                    } else if *self.kind() != TokenKind::RBrace {
                        return self
                            .err(format!("`,` ou `}}` attendu, trouvé {}", self.describe()));
                    }
                }
                let end = self.next().span;
                Ok(Expr::new(ExprKind::Record(fields), span.to(end)))
            }
            _ => self.err(format!("valeur attendue, trouvé {}", self.describe())),
        }
    }
}

/// `>3`, `==x`, `<=10` : opérateur collé à sa valeur.
fn glued_operator(w: &str) -> Option<String> {
    for op in ["==", "!=", ">=", "<=", ">", "<", "+", "*", "/"] {
        if let Some(rest) = w.strip_prefix(op) {
            if !rest.is_empty() && !rest.starts_with(['=', '>']) {
                return Some(format!(
                    " — entourez les opérateurs d'espaces : `… {op} {rest}`"
                ));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(src: &str) -> Stmt {
        let mut p = parse(src).unwrap();
        assert_eq!(p.stmts.len(), 1, "{src}");
        p.stmts.remove(0)
    }
    fn lit(e: &Expr) -> &Literal {
        match &e.kind {
            ExprKind::Literal(l) => l,
            k => panic!("pas un littéral : {k:?}"),
        }
    }

    #[test]
    fn classify() {
        assert_eq!(classify_word("42"), Literal::Int(42));
        assert_eq!(classify_word("-3"), Literal::Int(-3));
        assert_eq!(classify_word("1.5"), Literal::Float(1.5));
        assert_eq!(classify_word("10kb"), Literal::Size(10_000));
        assert_eq!(classify_word("1kib"), Literal::Size(1024));
        assert_eq!(classify_word("~/docs"), Literal::Path("~/docs".into()));
        assert_eq!(classify_word("-la"), Literal::String("-la".into()));
        assert_eq!(classify_word("v1.2"), Literal::String("v1.2".into()));
    }

    #[test]
    fn windows_path_shapes() {
        assert!(is_windows_path(r"C:\Users\ana"));
        assert!(is_windows_path("d:/data"));
        assert!(is_windows_path(r".\script.vxs"));
        assert!(!is_windows_path("C:"));
        assert!(!is_windows_path("http://x"));
    }

    #[test]
    fn command_with_typed_args() {
        let Stmt::Pipeline(p) = one("ls -la ~/docs --all") else {
            panic!()
        };
        let Element::Command(c) = &p.elements[0] else {
            panic!()
        };
        assert_eq!(c.name, "ls");
        assert_eq!(c.args.len(), 3);
        let Arg::Positional(a) = &c.args[1] else {
            panic!()
        };
        assert_eq!(lit(a), &Literal::Path("~/docs".into()));
        assert!(matches!(&c.args[2], Arg::Flag { name, .. } if name == "all"));
    }

    #[test]
    fn let_with_value_and_command() {
        let Stmt::Let {
            name,
            mutable,
            value,
            ..
        } = one("let mut x = 42")
        else {
            panic!()
        };
        assert_eq!((name.as_str(), mutable), ("x", true));
        assert!(matches!(value.elements[0], Element::Expr(_)));
        let Stmt::Let { value, .. } = one("let b = git branch") else {
            panic!()
        };
        assert!(matches!(&value.elements[0], Element::Command(c) if c.name == "git"));
    }

    #[test]
    fn assignment() {
        assert!(matches!(one("x = $x + 1"), Stmt::Assign { name, .. } if name == "x"));
    }

    #[test]
    fn multiline_pipeline_with_where() {
        let Stmt::Pipeline(p) =
            one("ls ~/d\n  | where size > 1mb and name != \"a\"\n  | sort size")
        else {
            panic!()
        };
        assert_eq!(p.elements.len(), 3);
        let Element::Where { cond, .. } = &p.elements[1] else {
            panic!()
        };
        let ExprKind::Binary(BinOp::And, l, _) = &cond.kind else {
            panic!("{cond:?}")
        };
        let ExprKind::Binary(BinOp::Gt, f, s) = &l.kind else {
            panic!()
        };
        assert_eq!(f.kind, ExprKind::Field("size".into()));
        assert_eq!(lit(s), &Literal::Size(1_000_000));
    }

    #[test]
    fn precedence() {
        let Stmt::Pipeline(p) = one("1 + 2 * 3") else {
            panic!()
        };
        let Element::Expr(e) = &p.elements[0] else {
            panic!()
        };
        let ExprKind::Binary(BinOp::Add, _, r) = &e.kind else {
            panic!()
        };
        assert!(matches!(r.kind, ExprKind::Binary(BinOp::Mul, _, _)));
    }

    #[test]
    fn if_else_if_and_for() {
        let Stmt::If { otherwise, .. } =
            one("if $a > 1 { print a } else if $a == 1 {\n print b\n} else { print c }")
        else {
            panic!()
        };
        assert!(matches!(
            otherwise.as_deref(),
            Some([Stmt::If {
                otherwise: Some(_),
                ..
            }])
        ));
        let Stmt::For {
            var, body, iter, ..
        } = one("for f in (ls ~/x) {\n print $f.name\n}")
        else {
            panic!()
        };
        assert_eq!(var, "f");
        assert_eq!(body.len(), 1);
        assert!(matches!(iter.kind, ExprKind::Sub(_)));
    }

    #[test]
    fn list_record_and_access() {
        let Stmt::Pipeline(p) = one("{nom: \"a\", tags: [1, 2,\n 3]}") else {
            panic!()
        };
        let Element::Expr(e) = &p.elements[0] else {
            panic!()
        };
        let ExprKind::Record(f) = &e.kind else {
            panic!()
        };
        assert_eq!(f[0].0, "nom");
        assert!(matches!(&f[1].1.kind, ExprKind::List(l) if l.len() == 3));
        let Stmt::Pipeline(p) = one("(ls).name") else {
            panic!()
        };
        let Element::Expr(e) = &p.elements[0] else {
            panic!()
        };
        assert!(matches!(&e.kind, ExprKind::Access(_, f) if f == "name"));
    }

    #[test]
    fn external_forced() {
        let Stmt::Pipeline(p) = one("^./build.sh fast") else {
            panic!()
        };
        assert!(
            matches!(&p.elements[0], Element::Command(c) if c.external && c.name == "./build.sh")
        );
    }

    #[test]
    fn semicolons_separate() {
        assert_eq!(parse("let a = 1; print $a\n\n").unwrap().stmts.len(), 2);
    }

    #[test]
    fn syntax_errors() {
        for bad in [
            "let = 3",
            "if $x { print",
            "let x 3",
            "print a, b",
            "1 +",
            "[1 2]",
            "| ls",
            "for in x {}",
            "let y = 1 + bare",
            "let x = 1 bar",
        ] {
            let e = parse(bad).expect_err(bad);
            assert_eq!(e.kind, ErrorKind::Syntax, "{bad}");
            assert!(e.span.is_some(), "{bad}");
        }
    }

    #[test]
    fn bare_word_only_allowed_in_where() {
        assert!(parse("if size > 3 { }").is_err());
        assert!(parse("ls | where size > 3").is_ok());
    }
}
