//! Interpréteur « tree-walking » : parcourt l'AST et agit.
//!
//! - Toute erreur remonte avec `?` et arrête le script.
//! - Les programmes externes sont lancés avec un argv direct
//!   (`std::process::Command`), jamais via `sh -c`.
//! - C'est le seul endroit qui touche au système : permissions et dry-run
//!   y sont appliqués.

use crate::ast::*;
use crate::builtins::{self, BArg};
use crate::error::{ErrorKind, Result, Span, VxsError};
use crate::lexer::StrPart;
use crate::parser;
use crate::permissions::{self, Policy};
use crate::value::Value;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

struct Var {
    value: Value,
    mutable: bool,
}

pub struct Interpreter {
    scopes: Vec<HashMap<String, Var>>,
    pub policy: Policy,
    pub dry_run: bool,
    pub cwd: PathBuf,
    pub home: PathBuf,
    /// Sortie de `print` et des valeurs affichées (remplaçable en test).
    pub out: Box<dyn Write>,
    /// Si vrai, la sortie des programmes externes est toujours capturée
    /// puis écrite dans `out` (utile pour les tests).
    pub capture_external: bool,
}

/// Mode d'exécution d'un source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Fichier script : `needs:` obligatoire pour avoir des droits.
    Script,
    /// REPL : tous les droits.
    Interactive,
}

impl Interpreter {
    pub fn new(policy: Policy) -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"));
        Interpreter {
            scopes: vec![HashMap::new()],
            policy,
            dry_run: false,
            cwd,
            home,
            out: Box::new(std::io::stdout()),
            capture_external: false,
        }
    }

    /// Analyse `needs:`, parse et exécute un source complet.
    pub fn run_source(&mut self, src: &str, mode: Mode) -> Result<()> {
        let (needs, body) = permissions::extract_needs(src);
        match (needs, mode) {
            (Some((n, span)), _) => {
                let caps = permissions::parse_needs(&n, &self.cwd, &self.home).map_err(|e| e.with_span(span))?;
                self.policy = Policy::from_caps(caps);
            }
            (None, Mode::Script) => self.policy = Policy::deny_all(),
            (None, Mode::Interactive) => {}
        }
        let program = parser::parse(&body)?;
        self.run(&program)
    }

    pub fn run(&mut self, program: &Program) -> Result<()> {
        self.block(&program.stmts)
    }

    fn block(&mut self, stmts: &[Stmt]) -> Result<()> {
        for s in stmts {
            self.stmt(s)?;
        }
        Ok(())
    }

    fn scoped(&mut self, stmts: &[Stmt]) -> Result<()> {
        self.scopes.push(HashMap::new());
        let r = self.block(stmts);
        self.scopes.pop();
        r
    }

    pub fn emit(&mut self, text: &str) -> Result<()> {
        writeln!(self.out, "{text}").map_err(|e| VxsError::new(ErrorKind::Io, e.to_string()))
    }

    fn stmt(&mut self, s: &Stmt) -> Result<()> {
        match s {
            Stmt::Let { name, mutable, value, .. } => {
                let v = self.pipeline(value, true)?;
                self.scopes.last_mut().unwrap().insert(name.clone(), Var { value: v, mutable: *mutable });
            }
            Stmt::Assign { name, value, span } => {
                let v = self.pipeline(value, true)?;
                let var = self
                    .scopes
                    .iter_mut()
                    .rev()
                    .find_map(|s| s.get_mut(name))
                    .ok_or_else(|| VxsError::at(ErrorKind::Name, format!("variable `{name}` inconnue (utilisez `let`)"), *span))?;
                if !var.mutable {
                    return Err(VxsError::at(
                        ErrorKind::Name,
                        format!("`{name}` n'est pas modifiable (déclarez-la avec `let mut`)"),
                        *span,
                    ));
                }
                var.value = v;
            }
            Stmt::If { cond, then, otherwise, .. } => {
                if self.condition(cond, None)? {
                    self.scoped(then)?;
                } else if let Some(o) = otherwise {
                    self.scoped(o)?;
                }
            }
            Stmt::For { var, iter, body, .. } => {
                let items = match self.expr(iter, None)? {
                    Value::List(items) => items,
                    other => {
                        return Err(VxsError::at(
                            ErrorKind::Type,
                            format!("`for` attend une liste, reçu {} (pour du texte, utilisez `| lines`)", other.type_name()),
                            iter.span,
                        ))
                    }
                };
                for item in items {
                    self.scopes.push(HashMap::from([(var.clone(), Var { value: item, mutable: false })]));
                    let r = self.block(body);
                    self.scopes.pop();
                    r?;
                }
            }
            Stmt::Pipeline(p) => {
                let v = self.pipeline(p, false)?;
                let text = v.render();
                if !text.is_empty() {
                    self.emit(&text)?;
                }
            }
        }
        Ok(())
    }

    fn condition(&mut self, e: &Expr, row: Option<&Value>) -> Result<bool> {
        match self.expr(e, row)? {
            Value::Bool(b) => Ok(b),
            other => Err(VxsError::at(
                ErrorKind::Type,
                format!("une condition doit être un bool, reçu {}", other.type_name()),
                e.span,
            )),
        }
    }

    /// `capture` : la sortie du dernier élément est-elle récupérée comme
    /// valeur (vrai dans `let` ou `( … )`) ou affichée directement ?
    pub fn pipeline(&mut self, p: &Pipeline, capture: bool) -> Result<Value> {
        let mut input = Value::Nothing;
        let n = p.elements.len();
        for (i, el) in p.elements.iter().enumerate() {
            let last = i == n - 1;
            input = match el {
                Element::Expr(e) => {
                    if i > 0 {
                        return Err(VxsError::at(ErrorKind::Syntax, "une valeur ne peut pas recevoir l'entrée d'un pipeline", e.span));
                    }
                    self.expr(e, None)?
                }
                Element::Where { cond, span } => self.filter(input, cond, *span)?,
                Element::Command(c) => self.command(c, input, capture || !last)?,
            };
        }
        Ok(input)
    }

    fn filter(&mut self, input: Value, cond: &Expr, span: Span) -> Result<Value> {
        let Value::List(items) = input else {
            return Err(VxsError::at(ErrorKind::Type, format!("`where` attend une liste, reçu {}", input.type_name()), span));
        };
        let mut kept = Vec::new();
        for item in items {
            if self.condition(cond, Some(&item))? {
                kept.push(item);
            }
        }
        Ok(Value::List(kept))
    }

    fn command(&mut self, c: &Command, input: Value, capture: bool) -> Result<Value> {
        let mut args = Vec::with_capacity(c.args.len());
        for a in &c.args {
            args.push(match a {
                Arg::Positional(e) => BArg::Val(self.expr(e, None)?, e.span),
                Arg::Flag { name, span } => BArg::Flag(name.clone(), *span),
            });
        }
        if !c.external {
            if let Some(f) = builtins::lookup(&c.name) {
                return f(self, input, args).map_err(|e| e.with_span(c.span));
            }
        }
        self.external(c, input, args, capture).map_err(|e| e.with_span(c.span))
    }

    fn external(&mut self, c: &Command, input: Value, args: Vec<BArg>, capture: bool) -> Result<Value> {
        self.policy.check_exec(&c.name)?;
        let mut argv = Vec::with_capacity(args.len());
        for a in args {
            argv.push(match a {
                BArg::Val(v, span) => v.to_arg().map_err(|e| e.with_span(span))?,
                BArg::Flag(f, _) => format!("--{f}"),
            });
        }
        if self.dry_run {
            let shown: Vec<String> = std::iter::once(c.name.clone()).chain(argv).map(|a| quote(&a)).collect();
            self.emit(&format!("[DRY] {}", shown.join(" ")))?;
            return Ok(Value::Nothing);
        }
        let program: PathBuf = if c.name.contains('/') { self.cwd.join(&c.name) } else { PathBuf::from(&c.name) };
        let mut cmd = std::process::Command::new(&program);
        cmd.args(&argv).current_dir(&self.cwd);
        let stdin_text = input.to_stdin()?;
        let has_input = input != Value::Nothing;
        cmd.stdin(if has_input { Stdio::piped() } else { Stdio::inherit() });
        let capture = capture || self.capture_external;
        if capture {
            cmd.stdout(Stdio::piped());
        }
        let mut child = cmd.spawn().map_err(|e| {
            let msg = if e.kind() == std::io::ErrorKind::NotFound {
                format!("commande introuvable : `{}`", c.name)
            } else {
                format!("impossible de lancer `{}` : {e}", c.name)
            };
            VxsError::new(ErrorKind::Command, msg)
        })?;
        if has_input {
            let mut stdin = child.stdin.take().expect("stdin piped");
            let writer = std::thread::spawn(move || {
                let _ = stdin.write_all(stdin_text.as_bytes());
            });
            let output = child.wait_with_output();
            let _ = writer.join();
            return self.finish(c, output, capture);
        }
        let output = child.wait_with_output();
        self.finish(c, output, capture)
    }

    fn finish(&mut self, c: &Command, output: std::io::Result<std::process::Output>, capture: bool) -> Result<Value> {
        let output = output.map_err(|e| VxsError::new(ErrorKind::Io, e.to_string()))?;
        if !output.status.success() {
            let code = output.status.code().map_or("signal".to_string(), |c| c.to_string());
            return Err(VxsError::new(ErrorKind::Command, format!("`{}` a échoué (code {code})", c.name)));
        }
        if !capture {
            return Ok(Value::Nothing);
        }
        let mut s = String::from_utf8_lossy(&output.stdout).into_owned();
        if s.ends_with('\n') {
            s.pop();
        }
        Ok(Value::String(s))
    }

    pub fn lookup_var(&self, name: &str) -> Option<&Value> {
        self.scopes.iter().rev().find_map(|s| s.get(name)).map(|v| &v.value)
    }

    /// Définit une variable (pour l'hôte, ex. arguments du script).
    pub fn set_var(&mut self, name: &str, value: Value) {
        self.scopes[0].insert(name.to_string(), Var { value, mutable: false });
    }

    pub fn path_from(&self, s: &str) -> PathBuf {
        permissions::expand(s, &self.cwd, &self.home)
    }

    pub fn expr(&mut self, e: &Expr, row: Option<&Value>) -> Result<Value> {
        let at = |err: VxsError| err.with_span(e.span);
        Ok(match &e.kind {
            ExprKind::Literal(l) => match l {
                Literal::Nothing => Value::Nothing,
                Literal::Bool(b) => Value::Bool(*b),
                Literal::Int(i) => Value::Int(*i),
                Literal::Float(f) => Value::Float(*f),
                Literal::Size(s) => Value::Size(*s),
                Literal::String(s) => Value::String(s.clone()),
                Literal::Path(p) => Value::Path(self.path_from(p)),
            },
            ExprKind::Interp(parts) => {
                let mut s = String::new();
                for p in parts {
                    match p {
                        StrPart::Lit(l) => s.push_str(l),
                        StrPart::Var { name, path, span } => {
                            let mut v = self.var(name, *span)?;
                            for f in path {
                                v = v.get(f).map_err(|err| err.with_span(*span))?;
                            }
                            s.push_str(&v.to_string());
                        }
                    }
                }
                Value::String(s)
            }
            ExprKind::Var(name) => self.var(name, e.span)?,
            ExprKind::Field(name) => match row {
                Some(r) => r.get(name).map_err(at)?,
                None => return Err(at(VxsError::new(ErrorKind::Name, format!("`{name}` n'est utilisable que dans `where`")))),
            },
            ExprKind::Access(inner, field) => self.expr(inner, row)?.get(field).map_err(at)?,
            ExprKind::List(items) => Value::List(items.iter().map(|i| self.expr(i, row)).collect::<Result<_>>()?),
            ExprKind::Record(fields) => {
                let mut out: Vec<(String, Value)> = Vec::new();
                for (k, v) in fields {
                    let v = self.expr(v, row)?;
                    out.retain(|(x, _)| x != k);
                    out.push((k.clone(), v));
                }
                Value::Record(out)
            }
            ExprKind::Unary(op, inner) => {
                let v = self.expr(inner, row)?;
                match (op, v) {
                    (UnOp::Not, Value::Bool(b)) => Value::Bool(!b),
                    (UnOp::Neg, Value::Int(i)) => Value::Int(i.checked_neg().ok_or_else(|| at(overflow()))?),
                    (UnOp::Neg, Value::Float(f)) => Value::Float(-f),
                    (op, v) => {
                        return Err(at(VxsError::new(ErrorKind::Type, format!("opérateur {op:?} impossible sur {}", v.type_name()))))
                    }
                }
            }
            ExprKind::Binary(op, l, r) => {
                let lv = self.expr(l, row)?;
                match op {
                    BinOp::And | BinOp::Or => {
                        let Value::Bool(lb) = lv else {
                            return Err(VxsError::at(ErrorKind::Type, format!("`and`/`or` attendent des bool, reçu {}", lv.type_name()), l.span));
                        };
                        if (*op == BinOp::And && !lb) || (*op == BinOp::Or && lb) {
                            return Ok(Value::Bool(lb));
                        }
                        match self.expr(r, row)? {
                            Value::Bool(b) => Value::Bool(b),
                            other => {
                                return Err(VxsError::at(ErrorKind::Type, format!("`and`/`or` attendent des bool, reçu {}", other.type_name()), r.span))
                            }
                        }
                    }
                    _ => {
                        let rv = self.expr(r, row)?;
                        binary(*op, lv, rv).map_err(at)?
                    }
                }
            }
            ExprKind::Sub(p) => {
                self.scopes.push(HashMap::new());
                let r = self.pipeline(p, true);
                self.scopes.pop();
                r?
            }
        })
    }

    fn var(&self, name: &str, span: Span) -> Result<Value> {
        self.lookup_var(name)
            .cloned()
            .ok_or_else(|| VxsError::at(ErrorKind::Name, format!("variable `${name}` inconnue"), span))
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }
}

fn overflow() -> VxsError {
    VxsError::new(ErrorKind::Type, "dépassement de capacité entière")
}

fn binary(op: BinOp, l: Value, r: Value) -> Result<Value> {
    use Value::*;
    let type_err = |l: &Value, r: &Value| {
        VxsError::new(ErrorKind::Type, format!("opération {op:?} impossible entre {} et {}", l.type_name(), r.type_name()))
    };
    Ok(match op {
        BinOp::Eq => Bool(l.equals(&r)),
        BinOp::Ne => Bool(!l.equals(&r)),
        BinOp::Lt => Bool(l.compare(&r)?.is_lt()),
        BinOp::Le => Bool(l.compare(&r)?.is_le()),
        BinOp::Gt => Bool(l.compare(&r)?.is_gt()),
        BinOp::Ge => Bool(l.compare(&r)?.is_ge()),
        BinOp::Add => match (&l, &r) {
            (Int(a), Int(b)) => Int(a.checked_add(*b).ok_or_else(overflow)?),
            (Size(a), Size(b)) => Size(a.checked_add(*b).ok_or_else(overflow)?),
            (Float(a), Float(b)) => Float(a + b),
            (Int(a), Float(b)) | (Float(b), Int(a)) => Float(*a as f64 + b),
            (String(a), String(b)) => String(format!("{a}{b}")),
            (List(a), List(b)) => List(a.iter().chain(b).cloned().collect()),
            _ => return Err(type_err(&l, &r)),
        },
        BinOp::Sub => match (&l, &r) {
            (Int(a), Int(b)) => Int(a.checked_sub(*b).ok_or_else(overflow)?),
            (Size(a), Size(b)) => Size(a.checked_sub(*b).ok_or_else(overflow)?),
            (Float(a), Float(b)) => Float(a - b),
            (Int(a), Float(b)) => Float(*a as f64 - b),
            (Float(a), Int(b)) => Float(a - *b as f64),
            _ => return Err(type_err(&l, &r)),
        },
        BinOp::Mul => match (&l, &r) {
            (Int(a), Int(b)) => Int(a.checked_mul(*b).ok_or_else(overflow)?),
            (Size(a), Int(b)) | (Int(b), Size(a)) if *b >= 0 => Size(a.checked_mul(*b as u64).ok_or_else(overflow)?),
            (Float(a), Float(b)) => Float(a * b),
            (Int(a), Float(b)) | (Float(b), Int(a)) => Float(*a as f64 * b),
            _ => return Err(type_err(&l, &r)),
        },
        BinOp::Div => match (&l, &r) {
            (_, Int(0)) => return Err(VxsError::new(ErrorKind::Type, "division par zéro")),
            (Int(a), Int(b)) => Int(a.checked_div(*b).ok_or_else(overflow)?),
            (Size(a), Int(b)) if *b > 0 => Size(a / *b as u64),
            (Float(a), Float(b)) => Float(a / b),
            (Int(a), Float(b)) => Float(*a as f64 / b),
            (Float(a), Int(b)) => Float(a / *b as f64),
            _ => return Err(type_err(&l, &r)),
        },
        BinOp::And | BinOp::Or => unreachable!("géré avec court-circuit"),
    })
}

/// Affichage d'un argument pour le dry-run, sans ambiguïté.
fn quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "-_./~=:@+%,".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}
