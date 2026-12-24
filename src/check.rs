//! `vxs check` : analyse un script **sans l'exécuter**.
//!
//! Détecte les erreurs de syntaxe, les variables inconnues ou non
//! modifiables, les fonctions mal appelées, les commandes introuvables et
//! les actions qui seront refusées par `needs:`. Propose aussi une ligne
//! `needs:` qui couvre ce que le script utilise (chemins écrits en dur et
//! programmes externes).
//!
//! L'analyse est volontairement prudente : un chemin calculé à l'exécution
//! (`$dossier`) ne peut pas être vérifié ici.

use crate::ast::*;
use crate::builtins;
use crate::error::Span;
use crate::highlight::CommandKind;
use crate::lexer::StrPart;
use crate::parser;
use crate::permissions::{self, Policy};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Error => "erreur",
            Severity::Warning => "attention",
            Severity::Info => "info",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub span: Option<Span>,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub diagnostics: Vec<Diagnostic>,
    /// Ligne `needs:` proposée, si le script en a besoin.
    pub suggested_needs: Option<String>,
}

impl Report {
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }

    /// Format machine (pour les éditeurs) : lignes et colonnes à partir de 1,
    /// colonnes comptées en unités UTF-16 comme dans VS Code.
    pub fn to_json(&self, src: &str) -> String {
        let pos = |off: usize| {
            let off = off.min(src.len());
            let before = &src[..src.floor_char_boundary(off)];
            let line = before.matches('\n').count() + 1;
            let col = before
                .rsplit('\n')
                .next()
                .unwrap_or("")
                .encode_utf16()
                .count()
                + 1;
            (line, col)
        };
        let diags: Vec<serde_json::Value> = self
            .diagnostics
            .iter()
            .map(|d| {
                let sp = d.span.unwrap_or(Span { start: 0, end: 0 });
                let (line, col) = pos(sp.start);
                let (end_line, end_col) = pos(sp.end.max(sp.start));
                let severity = match d.severity {
                    Severity::Error => "error",
                    Severity::Warning => "warning",
                    Severity::Info => "info",
                };
                serde_json::json!({"severity": severity, "message": d.message, "line": line, "col": col, "end_line": end_line, "end_col": end_col})
            })
            .collect();
        serde_json::json!({"diagnostics": diags, "suggested_needs": self.suggested_needs})
            .to_string()
    }

    /// Texte lisible, avec la ligne fautive soulignée.
    pub fn render(&self, src: &str, file: &str) -> String {
        let mut out = Vec::new();
        for d in &self.diagnostics {
            let e = crate::error::VxsError {
                kind: crate::ErrorKind::Syntax,
                message: d.message.clone(),
                span: d.span,
                payload: None,
            };
            let r = e.render(src, file);
            if crate::i18n::english() {
                let label = match d.severity {
                    Severity::Error => "error:",
                    Severity::Warning => "warning:",
                    Severity::Info => "info:",
                };
                out.push(r.replacen("syntax error:", label, 1));
            } else {
                out.push(r.replacen("erreur de syntaxe", d.severity.label(), 1));
            }
        }
        if let Some(n) = &self.suggested_needs {
            out.push(format!("suggestion : placez en tête du script\n{n}"));
        }
        if out.is_empty() {
            out.push(format!("{file} : aucun problème détecté"));
        }
        out.join("\n\n")
    }
}

/// Builtins qui lisent ou écrivent leurs arguments chemins.
fn path_effects(cmd: &str, index: usize) -> Option<bool /* écriture ? */> {
    match (cmd, index) {
        ("ls" | "open" | "cd" | "wasm", 0) => Some(false),
        ("cp", 0) => Some(false),
        ("cp", 1) | ("mv", _) => Some(true),
        ("mkdir" | "rm", _) => Some(true),
        ("save", 0) => Some(true),
        _ => None,
    }
}

/// Signature d'une fonction : nombre d'arguments et options.
#[derive(Debug, Clone, PartialEq)]
struct Sig {
    min: usize,
    max: usize,
    /// (nom, attend une valeur ?)
    options: Vec<(String, bool)>,
}

impl Sig {
    fn of(f: &FnDef) -> Sig {
        let pos: Vec<&Param> = f.params.iter().filter(|p| !p.flag).collect();
        Sig {
            min: pos.iter().filter(|p| p.required()).count(),
            max: pos.len(),
            options: f
                .params
                .iter()
                .filter(|p| p.flag)
                .map(|p| (p.name.clone(), !p.is_switch()))
                .collect(),
        }
    }
}

struct Checker<'a> {
    report: Report,
    scopes: Vec<HashMap<String, bool /* mutable */>>,
    functions: HashMap<String, Sig>,
    later_functions: HashMap<String, Sig>,
    /// Dossier où chercher les modules, et modules déjà lus.
    base: std::path::PathBuf,
    modules: BTreeSet<std::path::PathBuf>,
    in_def: bool,
    /// Profondeur de `try` : un refus attrapé est voulu (démo, tests de droits).
    in_try: usize,
    /// Profondeur de boucles `for`/`while` (pour `break` et `continue`).
    in_loop: usize,
    policy: Option<Policy>,
    cwd: &'a Path,
    home: &'a Path,
    resolve: &'a dyn Fn(&str) -> CommandKind,
    externals: BTreeSet<String>,
    reads: BTreeSet<String>,
    writes: BTreeSet<String>,
    /// Sites joints par `http` (`*` : adresse calculée).
    web: BTreeSet<String>,
    missing: bool,
}

impl Checker<'_> {
    /// Site joint par `http` : l'hôte si l'adresse est écrite en clair.
    fn web_use(&mut self, c: &Command) {
        let url = c.args.iter().find_map(|a| match a {
            Arg::Positional(e) => Some(e),
            _ => None,
        });
        let text = match url.map(|e| &e.kind) {
            Some(ExprKind::Literal(Literal::String(s) | Literal::Path(s))) => Some(s.clone()),
            Some(ExprKind::Interp(parts)) => match parts.first() {
                Some(crate::lexer::StrPart::Lit(l)) => Some(l.clone()),
                _ => None,
            },
            _ => None,
        };
        let host = text.and_then(|t| {
            let rest = t.split_once("://")?.1;
            let host = rest.split(['/', '?', '#']).next()?;
            let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
            let host = host.split(':').next()?;
            (!host.is_empty() && !host.contains('$')).then(|| host.to_ascii_lowercase())
        });
        self.web.insert(host.unwrap_or_else(|| "*".into()));
    }

    fn diag(&mut self, severity: Severity, message: impl Into<String>, span: Span) {
        self.report.diagnostics.push(Diagnostic {
            severity,
            message: message.into(),
            span: Some(span),
        });
    }

    fn lookup(&self, name: &str) -> Option<bool> {
        if matches!(name, "env" | "args" | "vxs" | "script_dir") {
            return Some(false);
        }
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
    }

    fn declare(&mut self, name: &str, mutable: bool) {
        self.scopes
            .last_mut()
            .unwrap()
            .insert(name.to_string(), mutable);
    }

    fn with_scope(&mut self, vars: &[(&str, bool)], f: impl FnOnce(&mut Self)) {
        self.scopes
            .push(vars.iter().map(|(n, m)| (n.to_string(), *m)).collect());
        f(self);
        self.scopes.pop();
    }

    fn block(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            self.stmt(s, false);
        }
    }

    fn stmt(&mut self, s: &Stmt, top: bool) {
        match s {
            Stmt::Let {
                name,
                mutable,
                value,
                ..
            } => {
                self.pipeline(value);
                self.declare(name, *mutable);
            }
            Stmt::Assign { name, value, span } => {
                self.pipeline(value);
                match self.lookup(name) {
                    None => self.diag(
                        Severity::Error,
                        format!("variable `{name}` inconnue (utilisez `let`)"),
                        *span,
                    ),
                    Some(false) => self.diag(
                        Severity::Error,
                        format!("`{name}` n'est pas modifiable (déclarez-la avec `let mut`)"),
                        *span,
                    ),
                    Some(true) => {}
                }
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                self.expr(cond);
                self.with_scope(&[], |c| c.block(then));
                if let Some(o) = otherwise {
                    self.with_scope(&[], |c| c.block(o));
                }
            }
            Stmt::For {
                var, iter, body, ..
            } => {
                self.expr(iter);
                self.in_loop += 1;
                self.with_scope(&[(var, false)], |c| c.block(body));
                self.in_loop -= 1;
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond);
                self.in_loop += 1;
                self.with_scope(&[], |c| c.block(body));
                self.in_loop -= 1;
            }
            Stmt::Break { span } | Stmt::Continue { span } => {
                if self.in_loop == 0 {
                    let kw = if matches!(s, Stmt::Break { .. }) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.diag(
                        Severity::Error,
                        format!("`{kw}` en dehors d'une boucle for ou while"),
                        *span,
                    );
                }
            }
            Stmt::Try {
                body,
                catch_var,
                handler,
                ..
            } => {
                self.in_try += 1;
                self.with_scope(&[], |c| c.block(body));
                self.in_try -= 1;
                if let Some(h) = handler {
                    let vars: Vec<(&str, bool)> =
                        catch_var.iter().map(|v| (v.as_str(), false)).collect();
                    self.with_scope(&vars, |c| c.block(h));
                }
            }
            Stmt::Def(f) => {
                if !top {
                    self.diag(
                        Severity::Error,
                        "`def` n'est autorisé qu'au niveau principal du script",
                        f.span,
                    );
                }
                self.functions.insert(f.name.clone(), Sig::of(f));
                for p in &f.params {
                    if let Some(d) = &p.default {
                        self.expr(d);
                    }
                }
                let saved = std::mem::replace(&mut self.scopes, vec![HashMap::new()]);
                let was = std::mem::replace(&mut self.in_def, true);
                let loops = std::mem::replace(&mut self.in_loop, 0);
                let mut vars: Vec<(&str, bool)> =
                    f.params.iter().map(|p| (p.name.as_str(), false)).collect();
                vars.push(("in", false));
                self.with_scope(&vars, |c| c.block(&f.body));
                self.in_def = was;
                self.in_loop = loops;
                self.scopes = saved;
            }
            Stmt::Return { value, span } => {
                if !self.in_def {
                    self.diag(Severity::Error, "`return` en dehors d'une fonction", *span);
                }
                if let Some(p) = value {
                    self.pipeline(p);
                }
            }
            Stmt::Use { path, span } => {
                if !top {
                    self.diag(
                        Severity::Error,
                        "`use` n'est autorisé qu'au niveau principal du script",
                        *span,
                    );
                }
                let base = self.base.clone();
                self.load_module(path, &base, *span);
            }
            Stmt::Pipeline(p) => self.pipeline(p),
        }
    }

    /// Lit un module pour connaître ses fonctions (sans l'exécuter).
    fn load_module(&mut self, path: &str, base: &Path, span: Span) {
        let p = crate::modules::resolve_use(path, base, self.home, &|q| q.exists());
        if p.extension().is_none_or(|e| e != "vxs") {
            return self.diag(
                Severity::Error,
                format!("un module doit être un fichier .vxs : {path}"),
                span,
            );
        }
        if !self.modules.insert(permissions::resolve(&p)) {
            return;
        }
        let src = match std::fs::read_to_string(&p) {
            Ok(s) => s,
            Err(e) => {
                return self.diag(
                    Severity::Error,
                    format!(
                        "module introuvable {} : {e}{}",
                        p.display(),
                        crate::modules::missing_hint(path)
                    ),
                    span,
                )
            }
        };
        let (needs, body) = permissions::extract_needs(&src);
        if needs.is_some() {
            self.diag(
                Severity::Error,
                format!("{} : un module ne déclare pas de needs", p.display()),
                span,
            );
        }
        let program = match parser::parse(&body) {
            Ok(pr) => pr,
            Err(e) => {
                return self.diag(
                    Severity::Error,
                    format!(
                        "erreur dans le module {} : {}",
                        p.display(),
                        e.render(&src, path).lines().next().unwrap_or("")
                    ),
                    span,
                )
            }
        };
        let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
        for st in &program.stmts {
            match st {
                Stmt::Def(f) => {
                    self.functions.insert(f.name.clone(), Sig::of(f));
                }
                Stmt::Use { path, .. } => self.load_module(path, &dir, span),
                _ => self.diag(
                    Severity::Error,
                    format!(
                        "{} : un module ne contient que des `def` et des `use`",
                        p.display()
                    ),
                    span,
                ),
            }
        }
    }

    fn pipeline(&mut self, p: &Pipeline) {
        for el in &p.elements {
            match el {
                Element::Expr(e) => self.expr(e),
                Element::Where { cond, .. } => self.with_scope(&[("it", false)], |c| c.expr(cond)),
                Element::Command(c) => self.command(c),
                Element::Each { var, body, .. } => {
                    let name = var.as_deref().unwrap_or("it");
                    // un bloc `each { … }` n'est pas une boucle pour break
                    let loops = std::mem::replace(&mut self.in_loop, 0);
                    self.with_scope(&[(name, false)], |c| c.block(body));
                    self.in_loop = loops;
                }
            }
        }
    }

    fn command(&mut self, c: &Command) {
        if !c.external && c.name == "http" && !self.functions.contains_key("http") {
            self.web_use(c);
        }
        let mut positional = 0;
        for a in &c.args {
            if let Arg::Positional(e) = a {
                self.expr(e);
                if !c.external && builtins::lookup(&c.name).is_some() {
                    if let (Some(write), ExprKind::Literal(Literal::Path(p) | Literal::String(p))) =
                        (path_effects(&c.name, positional), &e.kind)
                    {
                        self.path_use(p, write, e.span);
                    }
                }
                positional += 1;
            }
        }
        if !c.external
            && !self.functions.contains_key(&c.name)
            && builtins::lookup(&c.name).is_some()
        {
            if let Some(known) = crate::help::flags(&c.name) {
                for a in &c.args {
                    if let Arg::Flag { name, span } = a {
                        if !known.iter().any(|k| k == name) {
                            let list = if known.is_empty() {
                                "aucune option".to_string()
                            } else {
                                known
                                    .iter()
                                    .map(|k| format!("--{k}"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            };
                            self.diag(
                                Severity::Warning,
                                format!("`{}` ne connaît pas l'option --{name} ({list})", c.name),
                                *span,
                            );
                        }
                    }
                }
            }
        }
        if !c.external {
            if let Some(sig) = self.functions.get(&c.name).cloned() {
                let mut count = 0;
                let mut skip = false;
                for a in &c.args {
                    match a {
                        Arg::Flag { name, span } => match sig
                            .options
                            .iter()
                            .find(|(o, _)| *o == name.replace('-', "_"))
                        {
                            Some((_, takes)) => skip = *takes,
                            None => self.diag(
                                Severity::Error,
                                format!("`{}` ne connaît pas l'option --{name}", c.name),
                                *span,
                            ),
                        },
                        Arg::Positional(_) if skip => skip = false,
                        Arg::Positional(_) => count += 1,
                    }
                }
                if count < sig.min || count > sig.max {
                    let expected = if sig.min == sig.max {
                        format!("{}", sig.min)
                    } else {
                        format!("de {} à {}", sig.min, sig.max)
                    };
                    self.diag(
                        Severity::Error,
                        format!("`{}` attend {expected} argument(s), reçu {count}", c.name),
                        c.span,
                    );
                }
                return;
            }
            if self.later_functions.contains_key(&c.name) {
                self.diag(
                    Severity::Error,
                    format!(
                        "`{}` est utilisée avant sa définition : placez le `def` plus haut",
                        c.name
                    ),
                    c.span,
                );
                return;
            }
            if builtins::lookup(&c.name).is_some() {
                return;
            }
            // programme sans `!` : une future commande de VXS du même nom
            // prendrait sa place sans prévenir
            if (self.resolve)(&c.name) == CommandKind::External {
                self.diag(
                    Severity::Info,
                    format!(
                        "programme `{0}` appelé sans `!` : écrivez `!{0}` pour qu'il reste toujours ce programme",
                        c.name
                    ),
                    c.span,
                );
            }
        }
        if (self.resolve)(&c.name) == CommandKind::Unknown {
            let known: Vec<String> = crate::builtins::all_names()
                .map(String::from)
                .chain(self.functions.keys().cloned())
                .chain(self.later_functions.keys().cloned())
                .collect();
            self.diag(
                Severity::Warning,
                format!(
                    "commande introuvable sur ce système : `{}`{}",
                    c.name,
                    crate::suggest::hint(&c.name, &known, "")
                ),
                c.span,
            );
        }
        self.externals.insert(c.name.clone());
        if let Some(p) = &self.policy {
            if p.check_exec(&c.name).is_err() {
                self.missing = true;
                self.diag(
                    Severity::Error,
                    format!("sera refusé : ajoutez `run {}` dans needs", c.name),
                    c.span,
                );
            }
        }
    }

    fn path_use(&mut self, raw: &str, write: bool, span: Span) {
        if raw.starts_with('-') {
            return;
        }
        let path = permissions::expand(raw, self.cwd, self.home);
        let refused = self.policy.as_ref().is_some_and(|p| {
            if write {
                p.check_write(&path).is_err()
            } else {
                p.check_read(&path).is_err()
            }
        });
        // un refus dans un `try` est attrapé : signalé, mais ni erreur ni
        // droit proposé par F8 (retour du testeur IDE)
        if refused && self.in_try > 0 {
            let kind = if write { "write" } else { "read" };
            self.diag(
                Severity::Warning,
                format!(
                    "sera refusé (puis attrapé par try) : `{raw}` n'est pas couvert par `{kind}`"
                ),
                span,
            );
            return;
        }
        if write {
            self.writes.insert(raw.to_string());
        } else {
            self.reads.insert(raw.to_string());
        }
        if let Some(p) = &self.policy {
            let r = if write {
                p.check_write(&path)
            } else {
                p.check_read(&path)
            };
            if r.is_err() {
                self.missing = true;
                let kind = if write { "write" } else { "read" };
                self.diag(
                    Severity::Error,
                    format!("sera refusé : `{raw}` n'est pas couvert par `{kind}` dans needs"),
                    span,
                );
            }
        }
    }

    fn var_ref(&mut self, name: &str, span: Span) {
        if self.lookup(name).is_none() {
            let known: Vec<String> = self
                .scopes
                .iter()
                .flat_map(|s| s.keys().cloned())
                .chain(["env", "args", "vxs", "script_dir"].map(String::from))
                .collect();
            let hint = crate::suggest::hint(name, &known, "$");
            self.diag(
                Severity::Error,
                format!("variable `${name}` inconnue{hint}"),
                span,
            );
        }
    }

    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Literal(_) | ExprKind::Field(_) => {}
            ExprKind::Var(n) => self.var_ref(n, e.span),
            ExprKind::Closure(c) => {
                let vars: Vec<(&str, bool)> =
                    c.params.iter().map(|p| (p.as_str(), false)).collect();
                let loops = std::mem::replace(&mut self.in_loop, 0);
                self.with_scope(&vars, |ck| ck.block(&c.body));
                self.in_loop = loops;
            }
            ExprKind::Interp(parts) => {
                for p in parts {
                    if let StrPart::Var { name, span, .. } = p {
                        self.var_ref(name, *span);
                    }
                }
            }
            ExprKind::Access(inner, _) | ExprKind::Unary(_, inner) | ExprKind::Try(inner) => {
                self.expr(inner)
            }
            ExprKind::List(items) => items.iter().for_each(|i| self.expr(i)),
            ExprKind::Record(fields) => fields.iter().for_each(|(_, v)| self.expr(v)),
            ExprKind::Binary(_, l, r) => {
                self.expr(l);
                self.expr(r);
            }
            ExprKind::Sub(p) => self.pipeline(p),
            ExprKind::If(s) => self.stmt(s, false),
            ExprKind::Concat(pieces) => pieces.iter().for_each(|p| self.expr(p)),
        }
    }
}

/// Analyse un source. `resolve` indique si une commande existe.
pub fn check(src: &str, cwd: &Path, home: &Path, resolve: &dyn Fn(&str) -> CommandKind) -> Report {
    check_in(src, cwd, home, resolve, cwd)
}

/// Comme [`check`], les `use ./x.vxs` étant cherchés dans `base`
/// (le dossier du script).
pub fn check_in(
    src: &str,
    cwd: &Path,
    home: &Path,
    resolve: &dyn Fn(&str) -> CommandKind,
    base: &Path,
) -> Report {
    let mut report = Report::default();
    let (needs, body) = permissions::extract_needs(src);
    let mut policy = None;
    if let Some((n, span)) = &needs {
        match permissions::parse_needs(n, cwd, home) {
            Ok(caps) => policy = Some(Policy::from_caps(caps)),
            Err(e) => report.diagnostics.push(Diagnostic {
                severity: Severity::Error,
                message: e.message,
                span: Some(*span),
            }),
        }
    }
    let program = match parser::parse(&body) {
        Ok(p) => p,
        Err(e) => {
            report.diagnostics.push(Diagnostic {
                severity: Severity::Error,
                message: e.message,
                span: e.span,
            });
            return report;
        }
    };
    let later_functions = program
        .stmts
        .iter()
        .filter_map(|s| {
            if let Stmt::Def(f) = s {
                Some((f.name.clone(), Sig::of(f)))
            } else {
                None
            }
        })
        .collect();
    let mut c = Checker {
        report,
        scopes: vec![HashMap::new()],
        functions: HashMap::new(),
        later_functions,
        base: base.to_path_buf(),
        modules: BTreeSet::new(),
        in_def: false,
        in_try: 0,
        in_loop: 0,
        policy,
        cwd,
        home,
        resolve,
        externals: BTreeSet::new(),
        reads: BTreeSet::new(),
        writes: BTreeSet::new(),
        web: BTreeSet::new(),
        missing: false,
    };
    for s in &program.stmts {
        if let Stmt::Def(f) = s {
            c.later_functions.remove(&f.name);
        }
        c.stmt(s, true);
    }

    let uses_something =
        !(c.externals.is_empty() && c.reads.is_empty() && c.writes.is_empty() && c.web.is_empty());
    if needs.is_none() && uses_something {
        c.report.diagnostics.push(Diagnostic {
            severity: Severity::Info,
            message: "pas de bloc `needs` : le script a tous les droits, comme en bash (refusé en mode strict)".into(),
            span: None,
        });
    }
    if uses_something && (needs.is_none() || c.missing) {
        let mut lines = Vec::new();
        let join = |it: &mut dyn Iterator<Item = &String>| {
            it.map(String::as_str).collect::<Vec<_>>().join(", ")
        };
        let reads: Vec<&String> = c.reads.iter().filter(|r| !c.writes.contains(*r)).collect();
        if !reads.is_empty() {
            lines.push(format!("    read   {}", join(&mut reads.into_iter())));
        }
        if !c.writes.is_empty() {
            lines.push(format!("    write  {}", join(&mut c.writes.iter())));
        }
        if !c.externals.is_empty() {
            lines.push(format!("    run    {}", join(&mut c.externals.iter())));
        }
        if c.web.contains("*") {
            // adresse calculée : impossible de savoir quel site
            lines.push("    net".into());
        } else if !c.web.is_empty() {
            lines.push(format!("    web    {}", join(&mut c.web.iter())));
        }
        c.report.suggested_needs = Some(format!("needs {{\n{}\n}}", lines.join("\n")));
    }
    c.report
        .diagnostics
        .sort_by_key(|d| (d.span.map_or(usize::MAX, |s| s.start), d.severity));
    c.report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(name: &str) -> CommandKind {
        if name == "git" {
            CommandKind::External
        } else {
            CommandKind::Unknown
        }
    }
    fn run(src: &str) -> Report {
        check(src, Path::new("/projet"), Path::new("/home/u"), &fake)
    }
    fn messages(r: &Report) -> Vec<String> {
        r.diagnostics
            .iter()
            .map(|d| format!("{}: {}", d.severity.label(), d.message))
            .collect()
    }

    #[test]
    fn json_positions() {
        let src = "let é = 1\nprint $nope";
        let r = check(src, Path::new("."), Path::new("/h"), &|_: &str| {
            CommandKind::Builtin
        });
        let v: serde_json::Value = serde_json::from_str(&r.to_json(src)).unwrap();
        let d = &v["diagnostics"][0];
        assert_eq!(
            (
                d["line"].as_u64(),
                d["col"].as_u64(),
                d["severity"].as_str()
            ),
            (Some(2), Some(7), Some("error"))
        );
    }

    #[test]
    fn clean_script() {
        let r = run("let a = 1\nprint $a");
        assert!(r.diagnostics.is_empty(), "{:?}", messages(&r));
        assert!(r.suggested_needs.is_none());
    }

    #[test]
    fn syntax_error_reported() {
        let r = run("if {");
        assert!(r.has_errors());
        assert!(r.diagnostics[0].span.is_some());
    }

    #[test]
    fn variables() {
        let r =
            run("print $x\nlet a = 1\na = 2\nfor i in [1] { print $i }\nprint $i\nprint \"$y\"");
        let m = messages(&r);
        assert!(m.iter().any(|x| x.contains("`$x` inconnue")), "{m:?}");
        assert!(m.iter().any(|x| x.contains("pas modifiable")), "{m:?}");
        assert!(m.iter().any(|x| x.contains("`$i` inconnue")), "{m:?}");
        assert!(m.iter().any(|x| x.contains("`$y` inconnue")), "{m:?}");
        assert!(!m.iter().any(|x| x.contains("env")));
    }

    #[test]
    fn functions() {
        let r = run("f 1\ndef f(a) { $a }\nf 1 2\ndef g() { $secret }\nreturn 1");
        let m = messages(&r);
        assert!(m.iter().any(|x| x.contains("avant sa définition")), "{m:?}");
        assert!(m.iter().any(|x| x.contains("attend 1 argument")), "{m:?}");
        assert!(m.iter().any(|x| x.contains("`$secret` inconnue")), "{m:?}");
        assert!(m.iter().any(|x| x.contains("`return` en dehors")), "{m:?}");
    }

    #[test]
    fn suggests_needs_without_needs_line() {
        let r = run("ls ~/docs\ncp ~/docs/a ./sauvegarde\ngit status\nnope");
        assert_eq!(
            r.suggested_needs.as_deref(),
            Some("needs {\n    read   ~/docs, ~/docs/a\n    write  ./sauvegarde\n    run    git, nope\n}")
        );
        let m = messages(&r);
        assert!(
            m.iter()
                .any(|x| x.contains("introuvable") && x.contains("nope")),
            "{m:?}"
        );
        assert!(m.iter().any(|x| x.contains("tous les droits")), "{m:?}");
    }

    #[test]
    fn flags_what_needs_does_not_cover() {
        let r = run("needs: fs.read /projet/docs\nls ./docs\nls ./secret\nmkdir ./docs/x\ngit log");
        let m = messages(&r);
        assert!(!m.iter().any(|x| x.contains("`./docs` n'est pas")), "{m:?}");
        assert!(m.iter().any(|x| x.contains("`./secret`")), "{m:?}");
        assert!(
            m.iter()
                .any(|x| x.contains("`./docs/x`") && x.contains("write")),
            "{m:?}"
        );
        assert!(m.iter().any(|x| x.contains("`run git`")), "{m:?}");
        assert!(r.suggested_needs.is_some());
    }

    #[test]
    fn needs_block_is_checked() {
        let r = run("needs {\n    read ./docs\n    run git\n}\nls ./docs\nmkdir ./x\n!git log");
        let m = messages(&r);
        assert!(
            m.iter().any(|x| x.contains("`./x`") && x.contains("write")),
            "{m:?}"
        );
        assert!(!m.iter().any(|x| x.contains("git")), "{m:?}");
        assert!(run("needs all\nmkdir ./x").diagnostics.is_empty());
        // sans `!`, un programme est signalé (une future commande pourrait le cacher)
        let m = messages(&run("needs {\n    run git\n}\ngit log"));
        assert!(m.iter().any(|x| x.contains("écrivez `!git`")), "{m:?}");
    }

    #[test]
    fn bad_needs_line() {
        assert!(run("needs: disque.formater\nprint 1").has_errors());
    }

    #[test]
    fn render_mentions_file() {
        let src = "print $x";
        assert!(run(src).render(src, "a.vxs").contains("a.vxs:1:7"));
        assert!(run("print 1")
            .render("print 1", "a.vxs")
            .contains("aucun problème"));
    }
}
