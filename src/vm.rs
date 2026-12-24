//! Machine virtuelle à pile pour les blocs exécutés en boucle : corps de
//! `each`, conditions de `where`, corps de `for`.
//!
//! Un bloc est traduit une fois en une suite d'instructions ([`Chunk`]) :
//! ses variables locales (`$it`, `let`…) deviennent des emplacements
//! numérotés, lus sans recherche par nom ; les constantes sont prêtes ; plus
//! de parcours d'arbre. Le bytecode est gardé dans l'arbre syntaxique
//! ([`crate::ast::Code`]) : un script n'est compilé qu'une fois, même si le
//! bloc tourne des millions de fois ou dans une fonction appelée souvent.
//!
//! Seuls les blocs faits d'expressions, de `let`, d'affectations et de `if`
//! sont compilés ; dès qu'un bloc contient autre chose (commande, pipeline,
//! `for`, `try`…), il est interprété comme avant. Les deux chemins
//! partagent les mêmes fonctions de calcul ([`super::binary`], `Value::get`…)
//! : mêmes résultats, mêmes messages d'erreur, mêmes positions.
//!
//! `VXS_VM=0` désactive la compilation (comparaison, diagnostic).

use super::{binary, overflow, Interpreter};
use crate::ast::{BinOp, Element, Expr, ExprKind, Literal, Pipeline, Stmt, UnOp};
use crate::error::{ErrorKind, Result, Span, VxsError};
use crate::lexer::StrPart;
use crate::value::Value;
use std::sync::{Arc, OnceLock};

/// Une instruction. Les `u32` sont des indices dans les tables du [`Chunk`].
#[derive(Debug, Clone, Copy)]
enum Op {
    /// Empile une constante.
    Const(u32),
    /// Chemin littéral (dépend du dossier courant au moment de l'exécution).
    PathLit(u32),
    /// Empile une copie d'un emplacement.
    Load(u16),
    /// Dépile dans un emplacement.
    Store(u16),
    /// Variable extérieure au bloc, cherchée par nom (nom, position, noms visibles).
    Outer(u32, u32, u32),
    /// `$x.champ` / `.champ` sur un emplacement, sans copier la variable.
    SlotField(u16, u32, u32),
    /// `.champ` alors que `$it` est extérieur au bloc.
    OuterField(u32, u32),
    /// `$x.champ`, `$x` extérieur (variable, champ, position de `$x`,
    /// position, noms visibles).
    OuterAccess(u32, u32, u32, u32, u32),
    /// Dépile une valeur, empile son champ.
    Field(u32, u32),
    /// Texte interpolé de n morceaux.
    Interp(u16),
    List(u32),
    /// Record (indice de la liste des clés).
    Record(u32),
    Neg(u32),
    Not(u32),
    Bin(BinOp, u32),
    /// Entier ⊕ constante entière (cas le plus fréquent des boucles).
    BinSlotConst(BinOp, u16, u32, u32),
    BinSlotSlot(BinOp, u16, u16, u32),
    /// `and`/`or` : (est-ce `and`, position de gauche, fin si court-circuit).
    AndOr(bool, u32, u32),
    /// Le haut de pile doit être un bool (`and`/`or`, position de droite).
    CheckBool(u32),
    /// Condition de `if` : saute si faux (cible, position).
    JumpIfFalse(u32, u32),
    Jump(u32),
    /// Début d'une zone où une erreur saute à la cible (`?`, `??`).
    TryStart(u32),
    TryEnd,
    /// `??` : saute si la valeur n'est pas `nothing`, sinon la retire.
    JumpIfSome(u32),
    /// Calcul entier direct (indice de l'arbre, suite si réussi) ; sinon le
    /// code général qui suit refait le calcul (mêmes erreurs).
    Fast(u32, u32),
    /// Affiche la valeur (instruction seule dans un bloc).
    Display,
    /// Ctrl-C et limite de temps (une par instruction, comme l'interpréteur).
    Checkpoint,
    /// `$x = …` pour une variable extérieure (nom, position).
    AssignOuter(u32, u32),
    /// `$x = …` sur une variable locale non `mut` (nom, position).
    Immutable(u32, u32),
    /// Appel d'une fonction `def` (nom, nombre d'arguments, position).
    CallFn(u32, u16, u32),
}

/// Calcul entier direct, assemblé en fermetures à la compilation.
type IntFn = Box<dyn Fn(&[Value]) -> Option<i64> + Send + Sync>;

/// Opérande d'un calcul entier : les feuilles sont lues sans appel.
enum Leaf {
    Slot(usize),
    Int(i64),
    Fn(IntFn),
}

impl Leaf {
    #[inline(always)]
    fn get(&self, slots: &[Value]) -> Option<i64> {
        match self {
            Leaf::Int(k) => Some(*k),
            Leaf::Slot(s) => match slots.get(*s) {
                Some(Value::Int(k)) => Some(*k),
                _ => None,
            },
            Leaf::Fn(f) => f(slots),
        }
    }
}

/// Expression entière pure (racine), calculée directement.
pub struct Fast(RootFn);

type RootFn = Box<dyn Fn(&[Value]) -> Option<Value> + Send + Sync>;

impl std::fmt::Debug for Fast {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fast")
    }
}

/// Un bloc compilé.
#[derive(Debug, Default)]
pub struct Chunk {
    fast: Vec<Fast>,
    /// Le bloc entier est une expression entière pure.
    direct: Option<u32>,
    code: Vec<Op>,
    consts: Vec<Value>,
    names: Vec<String>,
    spans: Vec<Span>,
    /// Noms locaux visibles à un endroit (pour les suggestions d'erreur).
    visible: Vec<Vec<String>>,
    keys: Vec<Vec<String>>,
    /// Nombre d'emplacements (l'emplacement 0 est la variable de boucle).
    pub slots: usize,
    /// Le bloc ne touche que ses variables locales : ni variable
    /// extérieure, ni affichage, ni chemin (dépend du dossier courant).
    pub local: bool,
}

thread_local! {
    static FORCE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Force (ou non) la compilation dans ce fil d'exécution : les tests
/// comparent ainsi la VM et l'interpréteur sur les mêmes scripts.
pub fn force(on: Option<bool>) {
    FORCE.with(|f| f.set(on));
}

/// Faux si `VXS_VM=0`.
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    FORCE
        .with(|f| f.get())
        .unwrap_or_else(|| *ON.get_or_init(|| std::env::var("VXS_VM").map_or(true, |v| v != "0")))
}

/// Que doit produire le bloc ?
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Valeur de la dernière instruction (`each`).
    Value,
    /// Rien (`for`).
    Stmts,
}

/// Bytecode d'un bloc `{ … }` dont la variable de boucle est `var`.
pub fn compile_body(var: &str, body: &[Stmt], kind: Kind) -> Option<Chunk> {
    if !enabled() {
        return None;
    }
    let mut c = Compiler::new(var);
    match kind {
        Kind::Value => c.value_block(body)?,
        Kind::Stmts => c.stmts(body)?,
    }
    // corps réduit à une expression entière : calcul direct
    // (le premier calcul direct doit couvrir tout le bloc, pas une partie)
    if kind == Kind::Value {
        if let Some(Op::Fast(i, to)) = c.chunk.code.first() {
            if *to as usize == c.chunk.code.len() {
                c.chunk.direct = Some(*i);
            }
        }
    }
    Some(c.finish())
}

/// Corps d'une fonction `def` : un emplacement par paramètre puis `in`.
/// `fns` : fonctions déjà définies (seuls leurs appels sont compilés ; une
/// commande intégrée ou un programme laisse le corps à l'interpréteur).
pub fn compile_fn(params: &[&str], body: &[Stmt], fns: Vec<String>) -> Option<Chunk> {
    if !enabled() {
        return None;
    }
    let mut c = Compiler::new(params.first().copied().unwrap_or("in"));
    c.fns = fns;
    for p in params.iter().skip(1) {
        c.declare(p, false)?;
    }
    if !params.is_empty() {
        c.declare("in", false)?;
    }
    c.value_block(body)?;
    Some(c.finish())
}

/// Bytecode d'une condition de `where` (`$it` = l'élément).
pub fn compile_cond(cond: &Expr) -> Option<Chunk> {
    if !enabled() {
        return None;
    }
    let mut c = Compiler::new("it");
    c.expr(cond)?;
    Some(c.finish())
}

/// Bytecode en cache dans l'arbre (compilé au premier passage).
pub fn cached(cell: &crate::ast::Code, f: impl FnOnce() -> Option<Chunk>) -> Option<Arc<Chunk>> {
    cell.0.get_or_init(|| f().map(Arc::new)).clone()
}

struct Local {
    name: String,
    slot: u16,
    mutable: bool,
}

struct Compiler {
    chunk: Chunk,
    /// Portées lexicales (chaque `if` en ouvre une).
    scopes: Vec<Vec<Local>>,
    /// Fonctions `def` connues à la compilation (appels compilés).
    fns: Vec<String>,
}

impl Compiler {
    fn new(var: &str) -> Self {
        Compiler {
            chunk: Chunk {
                slots: 1,
                ..Chunk::default()
            },
            scopes: vec![vec![Local {
                name: var.to_string(),
                slot: 0,
                mutable: false,
            }]],
            fns: Vec::new(),
        }
    }

    fn finish(mut self) -> Chunk {
        self.chunk.local = !self.chunk.code.iter().any(|op| {
            matches!(
                op,
                Op::Outer(..)
                    | Op::OuterField(..)
                    | Op::OuterAccess(..)
                    | Op::AssignOuter(..)
                    | Op::CallFn(..)
                    | Op::Display
                    | Op::PathLit(..)
            )
        });
        self.chunk
    }

    fn emit(&mut self, op: Op) -> usize {
        self.chunk.code.push(op);
        self.chunk.code.len() - 1
    }

    fn here(&self) -> u32 {
        self.chunk.code.len() as u32
    }

    fn patch(&mut self, at: usize) {
        let to = self.here();
        match &mut self.chunk.code[at] {
            Op::Jump(t) | Op::JumpIfFalse(t, _) | Op::TryStart(t) | Op::JumpIfSome(t) => *t = to,
            Op::AndOr(_, _, t) => *t = to,
            _ => unreachable!(),
        }
    }

    fn konst(&mut self, v: Value) -> u32 {
        self.chunk.consts.push(v);
        (self.chunk.consts.len() - 1) as u32
    }

    fn name(&mut self, n: &str) -> u32 {
        match self.chunk.names.iter().position(|x| x == n) {
            Some(i) => i as u32,
            None => {
                self.chunk.names.push(n.to_string());
                (self.chunk.names.len() - 1) as u32
            }
        }
    }

    fn span(&mut self, s: Span) -> u32 {
        self.chunk.spans.push(s);
        (self.chunk.spans.len() - 1) as u32
    }

    fn local(&self, name: &str) -> Option<&Local> {
        self.scopes
            .iter()
            .rev()
            .find_map(|s| s.iter().rev().find(|l| l.name == name))
    }

    fn declare(&mut self, name: &str, mutable: bool) -> Option<u16> {
        // même portée : `let` remplace la variable (comme l'interpréteur)
        let scope = self.scopes.last_mut().unwrap();
        if let Some(l) = scope.iter_mut().find(|l| l.name == name) {
            l.mutable = mutable;
            return Some(l.slot);
        }
        let slot = u16::try_from(self.chunk.slots).ok()?;
        self.chunk.slots += 1;
        scope.push(Local {
            name: name.to_string(),
            slot,
            mutable,
        });
        Some(slot)
    }

    fn visible(&mut self) -> u32 {
        let names = self
            .scopes
            .iter()
            .flat_map(|s| s.iter().map(|l| l.name.clone()))
            .collect();
        self.chunk.visible.push(names);
        (self.chunk.visible.len() - 1) as u32
    }

    /// Une expression seule (`each { … }`, `let x = …`) ; `None` pour un
    /// vrai pipeline, laissé à l'interpréteur.
    fn simple(p: &Pipeline) -> Option<&Expr> {
        match p.elements.as_slice() {
            [Element::Expr(e)] if !p.optional => Some(e),
            _ => None,
        }
    }

    /// Bloc dont la dernière instruction donne la valeur.
    fn value_block(&mut self, body: &[Stmt]) -> Option<()> {
        let Some((last, rest)) = body.split_last() else {
            let k = self.konst(Value::Nothing);
            self.emit(Op::Const(k));
            return Some(());
        };
        for s in rest {
            self.stmt(s)?;
        }
        match last {
            Stmt::Pipeline(p) => self.expr(Self::simple(p)?),
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                self.expr(cond)?;
                let sp = self.span(cond.span);
                let j = self.emit(Op::JumpIfFalse(0, sp));
                self.scopes.push(Vec::new());
                self.value_block(then)?;
                self.scopes.pop();
                let end = self.emit(Op::Jump(0));
                self.patch(j);
                match otherwise {
                    Some(o) => {
                        self.scopes.push(Vec::new());
                        self.value_block(o)?;
                        self.scopes.pop();
                    }
                    None => {
                        let k = self.konst(Value::Nothing);
                        self.emit(Op::Const(k));
                    }
                }
                self.patch(end);
                Some(())
            }
            s => {
                self.stmt(s)?;
                let k = self.konst(Value::Nothing);
                self.emit(Op::Const(k));
                Some(())
            }
        }
    }

    fn stmts(&mut self, body: &[Stmt]) -> Option<()> {
        for s in body {
            self.stmt(s)?;
        }
        Some(())
    }

    /// Une instruction (sa valeur éventuelle est affichée, pas gardée).
    fn stmt(&mut self, s: &Stmt) -> Option<()> {
        self.emit(Op::Checkpoint);
        match s {
            Stmt::Let {
                name,
                mutable,
                value,
                ..
            } => {
                self.expr(Self::simple(value)?)?;
                let slot = self.declare(name, *mutable)?;
                self.emit(Op::Store(slot));
            }
            Stmt::Assign { name, value, span } => {
                self.expr(Self::simple(value)?)?;
                let (n, sp) = (self.name(name), self.span(*span));
                match self.local(name) {
                    Some(l) if l.mutable => {
                        let slot = l.slot;
                        self.emit(Op::Store(slot));
                    }
                    Some(_) => {
                        self.emit(Op::Immutable(n, sp));
                    }
                    None => {
                        self.emit(Op::AssignOuter(n, sp));
                    }
                }
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                self.expr(cond)?;
                let sp = self.span(cond.span);
                let j = self.emit(Op::JumpIfFalse(0, sp));
                self.scopes.push(Vec::new());
                self.stmts(then)?;
                self.scopes.pop();
                match otherwise {
                    Some(o) => {
                        let end = self.emit(Op::Jump(0));
                        self.patch(j);
                        self.scopes.push(Vec::new());
                        self.stmts(o)?;
                        self.scopes.pop();
                        self.patch(end);
                    }
                    None => self.patch(j),
                }
            }
            Stmt::Pipeline(p) => {
                self.expr(Self::simple(p)?)?;
                self.emit(Op::Display);
            }
            _ => return None,
        }
        Some(())
    }

    fn expr(&mut self, e: &Expr) -> Option<()> {
        match &e.kind {
            ExprKind::Literal(Literal::Path(p)) => {
                let n = self.name(p);
                self.emit(Op::PathLit(n));
            }
            ExprKind::Literal(l) => {
                let v = match l {
                    Literal::Nothing => Value::Nothing,
                    Literal::Bool(b) => Value::Bool(*b),
                    Literal::Int(i) => Value::Int(*i),
                    Literal::Float(f) => Value::Float(*f),
                    Literal::Size(s) => Value::Size(*s),
                    Literal::Duration(ms) => Value::Duration(*ms),
                    Literal::String(s) => Value::String(s.clone()),
                    Literal::Path(_) => unreachable!(),
                };
                let k = self.konst(v);
                self.emit(Op::Const(k));
            }
            ExprKind::Interp(parts) => {
                for p in parts {
                    match p {
                        // jamais présent : le parseur en fait un `Concat`
                        StrPart::Code { .. } => return None,
                        StrPart::Lit(l) => {
                            let k = self.konst(Value::String(l.clone()));
                            self.emit(Op::Const(k));
                        }
                        StrPart::Var { name, path, span } => {
                            self.var(name, *span);
                            for f in path {
                                let (n, sp) = (self.name(f), self.span(*span));
                                self.emit(Op::Field(n, sp));
                            }
                        }
                    }
                }
                self.emit(Op::Interp(u16::try_from(parts.len()).ok()?));
            }
            ExprKind::Var(name) => self.var(name, e.span),
            ExprKind::Field(name) => {
                let (n, sp) = (self.name(name), self.span(e.span));
                match self.local("it") {
                    Some(l) => {
                        let slot = l.slot;
                        self.emit(Op::SlotField(slot, n, sp));
                    }
                    None => {
                        self.emit(Op::OuterField(n, sp));
                    }
                }
            }
            ExprKind::Access(inner, field) => {
                let (f, sp) = (self.name(field), self.span(e.span));
                match &inner.kind {
                    ExprKind::Var(name) => match self.local(name) {
                        Some(l) => {
                            let slot = l.slot;
                            self.emit(Op::SlotField(slot, f, sp));
                        }
                        None => {
                            let (n, vsp) = (self.name(name), self.span(inner.span));
                            let vis = self.visible();
                            self.emit(Op::OuterAccess(n, f, vsp, sp, vis));
                        }
                    },
                    _ => {
                        self.expr(inner)?;
                        self.emit(Op::Field(f, sp));
                    }
                }
            }
            ExprKind::List(items) => {
                for i in items {
                    self.expr(i)?;
                }
                self.emit(Op::List(u32::try_from(items.len()).ok()?));
            }
            ExprKind::Record(fields) => {
                for (_, v) in fields {
                    self.expr(v)?;
                }
                self.chunk
                    .keys
                    .push(fields.iter().map(|(k, _)| k.clone()).collect());
                let k = (self.chunk.keys.len() - 1) as u32;
                self.emit(Op::Record(k));
            }
            ExprKind::Unary(op, inner) => {
                self.expr(inner)?;
                let sp = self.span(e.span);
                self.emit(match op {
                    UnOp::Neg => Op::Neg(sp),
                    UnOp::Not => Op::Not(sp),
                });
            }
            // `if` comme valeur : interprété
            ExprKind::If(_) | ExprKind::Concat(_) | ExprKind::Closure(_) => return None,
            ExprKind::Try(inner) => {
                let t = self.emit(Op::TryStart(0));
                self.expr(inner)?;
                self.emit(Op::TryEnd);
                let end = self.emit(Op::Jump(0));
                self.patch(t);
                let k = self.konst(Value::Nothing);
                self.emit(Op::Const(k));
                self.patch(end);
            }
            ExprKind::Binary(BinOp::Coalesce, l, r) => {
                let t = self.emit(Op::TryStart(0));
                self.expr(l)?;
                self.emit(Op::TryEnd);
                let some = self.emit(Op::JumpIfSome(0));
                self.patch(t);
                self.expr(r)?;
                self.patch(some);
            }
            ExprKind::Binary(op @ (BinOp::And | BinOp::Or), l, r) => {
                self.expr(l)?;
                let lsp = self.span(l.span);
                let j = self.emit(Op::AndOr(*op == BinOp::And, lsp, 0));
                self.expr(r)?;
                let rsp = self.span(r.span);
                self.emit(Op::CheckBool(rsp));
                self.patch(j);
            }
            ExprKind::Binary(op, l, r) => {
                let fast = self.fast(e).map(|i| self.emit(Op::Fast(i, 0)));
                self.binary(*op, l, r, e.span)?;
                if let Some(at) = fast {
                    let to = self.here();
                    if let Op::Fast(_, t) = &mut self.chunk.code[at] {
                        *t = to;
                    }
                }
            }
            // `(expr)` seul
            ExprKind::Sub(p) => match (p.elements.as_slice(), p.optional) {
                ([Element::Command(cmd)], false)
                    if !cmd.external
                        && self.fns.contains(&cmd.name)
                        && cmd.args.len() < u16::MAX as usize
                        && cmd
                            .args
                            .iter()
                            .all(|a| matches!(a, crate::ast::Arg::Positional(_))) =>
                {
                    for a in &cmd.args {
                        let crate::ast::Arg::Positional(e) = a else {
                            unreachable!()
                        };
                        self.expr(e)?;
                    }
                    // position de l'appel, puis celle de chaque argument
                    let (n, sp) = (self.name(&cmd.name), self.span(cmd.span));
                    for a in &cmd.args {
                        if let crate::ast::Arg::Positional(e) = a {
                            self.span(e.span);
                        }
                    }
                    self.emit(Op::CallFn(n, cmd.args.len() as u16, sp));
                }
                _ => self.expr(Self::simple(p)?)?,
            },
        }
        Some(())
    }

    /// Calcul direct d'une expression faite d'emplacements, d'entiers et
    /// d'opérateurs arithmétiques, ou de comparaison à la racine.
    fn fast(&mut self, e: &Expr) -> Option<u32> {
        fn arith(op: BinOp) -> bool {
            matches!(
                op,
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::IntDiv | BinOp::Rem
            )
        }
        fn cmp(op: BinOp) -> bool {
            matches!(
                op,
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne
            )
        }
        fn leaf(c: &Compiler, e: &Expr, depth: usize) -> Option<Leaf> {
            if depth > 16 {
                return None;
            }
            Some(match &e.kind {
                ExprKind::Literal(Literal::Int(i)) => Leaf::Int(*i),
                ExprKind::Var(v) => Leaf::Slot(c.local(v)?.slot as usize),
                ExprKind::Sub(p) => return leaf(c, Compiler::simple(p)?, depth + 1),
                ExprKind::Binary(op, l, r) if arith(*op) => {
                    let (op, l, r) = (*op, leaf(c, l, depth + 1)?, leaf(c, r, depth + 1)?);
                    Leaf::Fn(Box::new(move |s| int_op(op, l.get(s)?, r.get(s)?)))
                }
                _ => return None,
            })
        }
        let e = match &e.kind {
            ExprKind::Sub(p) => Self::simple(p)?,
            _ => e,
        };
        let f: RootFn = match &e.kind {
            ExprKind::Binary(op, l, r) if cmp(*op) || arith(*op) => {
                let (op, l, r) = (*op, leaf(self, l, 1)?, leaf(self, r, 1)?);
                if cmp(op) {
                    Box::new(move |s| {
                        let (a, b) = (l.get(s)?, r.get(s)?);
                        Some(Value::Bool(match op {
                            BinOp::Lt => a < b,
                            BinOp::Le => a <= b,
                            BinOp::Gt => a > b,
                            BinOp::Ge => a >= b,
                            BinOp::Eq => a == b,
                            _ => a != b,
                        }))
                    })
                } else {
                    Box::new(move |s| int_op(op, l.get(s)?, r.get(s)?).map(Value::Int))
                }
            }
            _ => return None,
        };
        self.chunk.fast.push(Fast(f));
        Some((self.chunk.fast.len() - 1) as u32)
    }

    fn binary(&mut self, op: BinOp, l: &Expr, r: &Expr, span: Span) -> Option<()> {
        let op = &op;
        {
            {
                let sp = self.span(span);
                let slot = |c: &Self, x: &Expr| match &x.kind {
                    ExprKind::Var(n) => c.local(n).map(|l| l.slot),
                    _ => None,
                };
                match (slot(self, l), &r.kind) {
                    (Some(a), ExprKind::Literal(Literal::Int(k))) => {
                        let k = self.konst(Value::Int(*k));
                        self.emit(Op::BinSlotConst(*op, a, k, sp));
                    }
                    (Some(a), _) if slot(self, r).is_some() => {
                        let b = slot(self, r).unwrap();
                        self.emit(Op::BinSlotSlot(*op, a, b, sp));
                    }
                    _ => {
                        self.expr(l)?;
                        self.expr(r)?;
                        self.emit(Op::Bin(*op, sp));
                    }
                }
            }
        }
        Some(())
    }

    fn var(&mut self, name: &str, span: Span) {
        match self.local(name) {
            Some(l) => {
                let slot = l.slot;
                self.emit(Op::Load(slot));
            }
            None => {
                let (n, sp, vis) = (self.name(name), self.span(span), self.visible());
                self.emit(Op::Outer(n, sp, vis));
            }
        }
    }
}

/// Opération rapide sur deux entiers (même code que l'interpréteur).
#[inline(always)]
fn int_fast(op: BinOp, a: i64, b: i64) -> Option<Value> {
    match op {
        BinOp::Add => a.checked_add(b).map(Value::Int),
        BinOp::Sub => a.checked_sub(b).map(Value::Int),
        BinOp::Mul => a.checked_mul(b).map(Value::Int),
        BinOp::Lt => Some(Value::Bool(a < b)),
        BinOp::Le => Some(Value::Bool(a <= b)),
        BinOp::Gt => Some(Value::Bool(a > b)),
        BinOp::Ge => Some(Value::Bool(a >= b)),
        BinOp::Eq => Some(Value::Bool(a == b)),
        BinOp::Ne => Some(Value::Bool(a != b)),
        // `%` et `/` : les cas particuliers (zéro, signe) restent dans `binary`
        BinOp::Rem if b > 0 && a >= 0 => Some(Value::Int(a % b)),
        BinOp::IntDiv if b > 0 && a >= 0 => Some(Value::Int(a / b)),
        _ => None,
    }
}

/// Opération entière du calcul direct : exactement les cas de
/// [`int_fast`] ; `None` pour tout le reste (le code général s'en charge).
#[inline(always)]
fn int_op(op: BinOp, a: i64, b: i64) -> Option<i64> {
    match op {
        BinOp::Add => a.checked_add(b),
        BinOp::Sub => a.checked_sub(b),
        BinOp::Mul => a.checked_mul(b),
        BinOp::Rem if b > 0 && a >= 0 => Some(a % b),
        BinOp::IntDiv if b > 0 && a >= 0 => Some(a / b),
        _ => None,
    }
}

#[inline(always)]
fn bin(op: BinOp, l: Value, r: Value, span: Span) -> Result<Value> {
    if let (Value::Int(a), Value::Int(b)) = (&l, &r) {
        if let Some(v) = int_fast(op, *a, *b) {
            return Ok(v);
        }
    }
    binary(op, l, r).map_err(|e| e.with_span(span))
}

/// Pile et emplacements d'un bloc, réutilisés d'un tour à l'autre.
pub struct Frame {
    pub slots: Vec<Value>,
    stack: Vec<Value>,
    trys: Vec<(usize, usize)>,
}

impl Frame {
    pub fn new(c: &Chunk) -> Self {
        Frame {
            slots: vec![Value::Nothing; c.slots],
            stack: Vec::with_capacity(16),
            trys: Vec::new(),
        }
    }
}

impl Interpreter {
    /// Exécute un bloc compilé ; `f.slots[0]` contient la variable de boucle.
    pub(crate) fn run_chunk(&mut self, c: &Chunk, f: &mut Frame) -> Result<Value> {
        if let Some(i) = c.direct {
            if let Some(v) = (c.fast[i as usize].0)(&f.slots) {
                return Ok(v);
            }
        }
        f.stack.clear();
        f.trys.clear();
        let mut pc = 0usize;
        loop {
            let err = match self.exec(c, f, &mut pc) {
                Ok(v) => return Ok(v),
                Err(e) => e,
            };
            // `?` / `??` : reprise au gestionnaire le plus proche
            match f.trys.pop() {
                Some((to, depth)) if !err.kind.is_control() => {
                    f.stack.truncate(depth);
                    pc = to;
                }
                _ => return Err(err),
            }
        }
    }

    fn exec(&mut self, c: &Chunk, f: &mut Frame, pc: &mut usize) -> Result<Value> {
        let code = &c.code[..];
        let stack = &mut f.stack;
        let slots = &mut f.slots[..];
        let sp = |i: u32| c.spans[i as usize];
        while let Some(op) = code.get(*pc) {
            *pc += 1;
            match *op {
                Op::Const(k) => stack.push(c.consts[k as usize].clone()),
                Op::PathLit(n) => stack.push(self.path_literal(&c.names[n as usize])),
                Op::Load(s) => stack.push(slots[s as usize].clone()),
                Op::Store(s) => slots[s as usize] = stack.pop().unwrap(),
                Op::Outer(n, s, vis) => {
                    let name = &c.names[n as usize];
                    match self.lookup_var(name) {
                        Some(v) => stack.push(v.clone()),
                        None => {
                            return Err(self.unknown_var(name, sp(s), &c.visible[vis as usize]))
                        }
                    }
                }
                Op::SlotField(s, n, at) => {
                    let v = slots[s as usize]
                        .get(&c.names[n as usize])
                        .map_err(|e| e.with_span(sp(at)))?;
                    stack.push(v);
                }
                Op::OuterField(n, at) => {
                    let name = &c.names[n as usize];
                    let v = match self.lookup_var("it") {
                        Some(it) => it.get(name).map_err(|e| e.with_span(sp(at)))?,
                        None => {
                            return Err(VxsError::at(
                                ErrorKind::Name,
                                format!(
                                    "`.{name}` n'est utilisable que dans `where` ou un bloc `each`"
                                ),
                                sp(at),
                            ))
                        }
                    };
                    stack.push(v);
                }
                Op::OuterAccess(n, fld, vs, at, vis) => {
                    let name = &c.names[n as usize];
                    let v = match self.lookup_var(name) {
                        Some(v) => v
                            .get(&c.names[fld as usize])
                            .map_err(|e| e.with_span(sp(at)))?,
                        None => {
                            return Err(self.unknown_var(name, sp(vs), &c.visible[vis as usize]))
                        }
                    };
                    stack.push(v);
                }
                Op::Field(n, at) => {
                    let v = stack.pop().unwrap();
                    stack.push(
                        v.get(&c.names[n as usize])
                            .map_err(|e| e.with_span(sp(at)))?,
                    );
                }
                Op::Interp(n) => {
                    let parts = stack.split_off(stack.len() - n as usize);
                    let mut s = String::new();
                    let mut secret = false;
                    for v in &parts {
                        match v {
                            Value::String(x) => s.push_str(x),
                            Value::Secret(x) => {
                                secret = true;
                                s.push_str(x.expose());
                            }
                            v => s.push_str(&v.to_string()),
                        }
                    }
                    stack.push(if secret {
                        Value::Secret(crate::value::Secret::derived(s))
                    } else {
                        Value::String(s)
                    });
                }
                Op::List(n) => {
                    let items = stack.split_off(stack.len() - n as usize);
                    stack.push(Value::List(items));
                }
                Op::Record(k) => {
                    let keys = &c.keys[k as usize];
                    let vals = stack.split_off(stack.len() - keys.len());
                    let mut out: Vec<(String, Value)> = Vec::new();
                    for (k, v) in keys.iter().zip(vals) {
                        out.retain(|(x, _)| x != k);
                        out.push((k.clone(), v));
                    }
                    stack.push(Value::Record(out));
                }
                Op::Neg(at) | Op::Not(at) => {
                    let v = stack.pop().unwrap();
                    let neg = matches!(op, Op::Neg(_));
                    stack.push(match (neg, v) {
                        (false, Value::Bool(b)) => Value::Bool(!b),
                        (true, Value::Int(i)) => Value::Int(
                            i.checked_neg()
                                .ok_or_else(|| overflow().with_span(sp(at)))?,
                        ),
                        (true, Value::Float(x)) => Value::Float(-x),
                        (_, v) => {
                            let op = if neg { UnOp::Neg } else { UnOp::Not };
                            return Err(VxsError::at(
                                ErrorKind::Type,
                                format!("opérateur {op:?} impossible sur {}", v.type_name()),
                                sp(at),
                            ));
                        }
                    });
                }
                Op::Bin(o, at) => {
                    let r = stack.pop().unwrap();
                    let l = stack.pop().unwrap();
                    let (l, r) = self.path_text(o, l, r);
                    stack.push(bin(o, l, r, sp(at))?);
                }
                Op::BinSlotConst(o, a, k, at) => {
                    let v = match (&slots[a as usize], &c.consts[k as usize]) {
                        (Value::Int(x), Value::Int(y)) => match int_fast(o, *x, *y) {
                            Some(v) => v,
                            None => bin(o, Value::Int(*x), Value::Int(*y), sp(at))?,
                        },
                        (l, r) => {
                            let (l, r) = self.path_text(o, l.clone(), r.clone());
                            bin(o, l, r, sp(at))?
                        }
                    };
                    stack.push(v);
                }
                Op::BinSlotSlot(o, a, b, at) => {
                    let v = match (&slots[a as usize], &slots[b as usize]) {
                        (Value::Int(x), Value::Int(y)) => match int_fast(o, *x, *y) {
                            Some(v) => v,
                            None => bin(o, Value::Int(*x), Value::Int(*y), sp(at))?,
                        },
                        (l, r) => {
                            let (l, r) = self.path_text(o, l.clone(), r.clone());
                            bin(o, l, r, sp(at))?
                        }
                    };
                    stack.push(v);
                }
                Op::AndOr(and, at, end) => {
                    let b = match stack.pop().unwrap() {
                        Value::Bool(b) => b,
                        v => {
                            return Err(VxsError::at(
                                ErrorKind::Type,
                                format!("`and`/`or` attendent des bool, reçu {}", v.type_name()),
                                sp(at),
                            ))
                        }
                    };
                    if b != and {
                        stack.push(Value::Bool(b));
                        *pc = end as usize;
                    }
                }
                Op::CheckBool(at) => {
                    if !matches!(stack.last(), Some(Value::Bool(_))) {
                        let v = stack.pop().unwrap();
                        return Err(VxsError::at(
                            ErrorKind::Type,
                            format!("`and`/`or` attendent des bool, reçu {}", v.type_name()),
                            sp(at),
                        ));
                    }
                }
                Op::JumpIfFalse(to, at) => match stack.pop().unwrap() {
                    Value::Bool(true) => {}
                    Value::Bool(false) => *pc = to as usize,
                    other => {
                        return Err(VxsError::at(
                            ErrorKind::Type,
                            format!(
                                "une condition doit être un bool, reçu {}",
                                other.type_name()
                            ),
                            sp(at),
                        ))
                    }
                },
                Op::Jump(to) => *pc = to as usize,
                Op::TryStart(to) => f.trys.push((to as usize, stack.len())),
                Op::TryEnd => {
                    f.trys.pop();
                }
                Op::JumpIfSome(to) => {
                    if matches!(stack.last(), Some(Value::Nothing)) {
                        stack.pop();
                    } else {
                        *pc = to as usize;
                    }
                }
                Op::Fast(i, to) => {
                    if let Some(v) = (c.fast[i as usize].0)(slots) {
                        stack.push(v);
                        *pc = to as usize;
                    }
                }
                Op::Display => {
                    let v = stack.pop().unwrap();
                    self.display(super::Flow::Val(v))?;
                }
                Op::Checkpoint => self.checkpoint()?,
                Op::CallFn(n, argc, at) => {
                    let spans = &c.spans[at as usize + 1..at as usize + 1 + argc as usize];
                    let args: Vec<crate::builtins::BArg> = stack
                        .drain(stack.len() - argc as usize..)
                        .zip(spans)
                        .map(|(v, s)| crate::builtins::BArg::Val(v, *s))
                        .collect();
                    let v = self.call_named(&c.names[n as usize], args, sp(at))?;
                    stack.push(v);
                }
                Op::AssignOuter(n, at) => {
                    let v = stack.pop().unwrap();
                    self.assign(&c.names[n as usize], v, sp(at))?;
                }
                Op::Immutable(n, at) => {
                    let name = &c.names[n as usize];
                    return Err(VxsError::at(
                        ErrorKind::Name,
                        format!("`{name}` n'est pas modifiable (déclarez-la avec `let mut`)"),
                        sp(at),
                    ));
                }
            }
        }
        Ok(stack.pop().unwrap_or(Value::Nothing))
    }

    /// Erreur « variable inconnue », les variables locales du bloc comprises
    /// dans les suggestions.
    fn unknown_var(&self, name: &str, span: Span, locals: &[String]) -> VxsError {
        let mut names = self.var_names();
        names.extend(locals.iter().cloned());
        names.sort();
        names.dedup();
        let hint = crate::suggest::hint(name, &names, "$");
        VxsError::at(
            ErrorKind::Name,
            format!("variable `${name}` inconnue{hint}"),
            span,
        )
    }
}
