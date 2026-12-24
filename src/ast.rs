//! Arbre de syntaxe abstraite (AST).
//!
//! Point clé de sécurité : les arguments d'une commande sont des `Expr`
//! déjà séparés. Aucune étape ultérieure ne redécoupe du texte.

use crate::error::Span;
use crate::lexer::StrPart;

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub stmts: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Let {
        name: String,
        mutable: bool,
        value: Pipeline,
        span: Span,
    },
    Assign {
        name: String,
        value: Pipeline,
        span: Span,
    },
    If {
        cond: Expr,
        then: Block,
        otherwise: Option<Block>,
        span: Span,
    },
    For {
        var: String,
        iter: Expr,
        body: Block,
        span: Span,
        code: Code,
    },
    /// `while condition { … }`
    While {
        cond: Expr,
        body: Block,
        span: Span,
    },
    Break {
        span: Span,
    },
    Continue {
        span: Span,
    },
    /// `try { … } catch err { … }` (le `catch` est facultatif).
    Try {
        body: Block,
        catch_var: Option<String>,
        handler: Option<Block>,
        span: Span,
    },
    /// `def nom(a, b: int) { … }`
    Def(std::sync::Arc<FnDef>),
    Return {
        value: Option<Pipeline>,
        span: Span,
    },
    /// `use ./outils.vxs` : charge les fonctions d'un autre fichier.
    Use {
        path: String,
        span: Span,
    },
    Pipeline(Pipeline),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    /// Type attendu (`int`, `string`, `path`…) ; `None` = tout type.
    pub ty: Option<String>,
    /// `--nom` : option nommée. Sans type, c'est un interrupteur (bool).
    pub flag: bool,
    /// `= valeur` : valeur par défaut (le paramètre devient facultatif).
    pub default: Option<Expr>,
}

impl Param {
    /// Interrupteur `--force` (sans valeur).
    pub fn is_switch(&self) -> bool {
        self.flag && self.ty.as_deref().is_none_or(|t| t == "bool") && self.default.is_none()
    }
    pub fn required(&self) -> bool {
        !self.flag && self.default.is_none()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnDef {
    pub name: String,
    pub params: Vec<Param>,
    /// Commentaires `#` placés juste au-dessus du `def` (aide de `--help`).
    pub doc: Option<String>,
    pub body: Block,
    pub span: Span,
    /// Corps compilé par la machine virtuelle (au premier appel).
    pub code: Code,
}

pub type Block = Vec<Stmt>;

/// `{ |a, b| … }`
#[derive(Debug, Clone, PartialEq)]
pub struct ClosureDef {
    pub params: Vec<String>,
    pub body: Block,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    pub elements: Vec<Element>,
    /// `… ?` en fin de pipeline : une erreur donne `null` au lieu d'arrêter.
    pub optional: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    /// Une commande : builtin ou programme externe.
    Command(Command),
    /// `where <condition>` : les noms nus désignent les champs de la ligne.
    Where { cond: Expr, span: Span, code: Code },
    /// Une valeur placée en tête de pipeline (`$x`, `[1, 2]`, `42`…).
    Expr(Expr),
    /// `each { … }` ou `each nom { … }` : exécute le bloc pour chaque
    /// élément (`$it` par défaut) et renvoie la liste des résultats.
    Each {
        var: Option<String>,
        /// `each --parallel [n]` : Some(n), 0 = automatique.
        parallel: Option<usize>,
        body: Block,
        span: Span,
        code: Code,
    },
}

/// Bytecode d'un bloc (`each`, `where`, `for`), compilé à la première
/// exécution puis gardé avec l'arbre : le script n'est compilé qu'une fois.
/// `None` dans la cellule : bloc non compilable (interprété comme avant).
#[derive(Default)]
pub struct Code(pub std::sync::OnceLock<Option<std::sync::Arc<crate::interpreter::vm::Chunk>>>);

impl Clone for Code {
    fn clone(&self) -> Self {
        Code(match self.0.get() {
            Some(c) => std::sync::OnceLock::from(c.clone()),
            None => std::sync::OnceLock::new(),
        })
    }
}

impl PartialEq for Code {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Code")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub name: String,
    /// `^nom` : force un programme externe.
    pub external: bool,
    pub args: Vec<Arg>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    /// Valeur positionnelle, toujours un seul argument.
    Positional(Expr),
    /// `--nom` (passé tel quel aux programmes externes).
    Flag { name: String, span: Span },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    /// `//` : division entière (arrondie vers le bas).
    IntDiv,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    /// `a ?? b` : `b` si `a` est `null` ou en erreur.
    Coalesce,
    /// `x in [a, b]` : élément d'une liste, morceau d'un texte, clé d'un record.
    In,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Nothing,
    Bool(bool),
    Int(i64),
    Float(f64),
    Size(u64),
    /// Durée en millisecondes.
    Duration(i64),
    String(String),
    Path(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Literal(Literal),
    /// Chaîne interpolée `"… $x …"`.
    Interp(Vec<StrPart>),
    Var(String),
    /// `{ |x| … }`
    Closure(std::sync::Arc<ClosureDef>),
    /// Nom nu ou `.nom` dans un `where` : champ de la ligne courante.
    /// Hors `where`, `.nom` vaut `$it.nom`.
    Field(String),
    Access(Box<Expr>, String),
    List(Vec<Expr>),
    Record(Vec<(String, Expr)>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// `( pipeline )`
    Sub(Box<Pipeline>),
    /// `expr ?` : `null` en cas d'erreur.
    Try(Box<Expr>),
    /// Texte avec `$( … )` : morceaux mis bout à bout en une seule chaîne.
    Concat(Vec<Expr>),
    /// `if … { a } else { b }` utilisé comme valeur (un `Stmt::If`).
    If(Box<Stmt>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

impl Expr {
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Expr { kind, span }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construct_nested_expression() {
        let one = Expr::new(ExprKind::Literal(Literal::Int(1)), Span::new(0, 1));
        let two = Expr::new(ExprKind::Literal(Literal::Int(2)), Span::new(4, 5));
        let sum = Expr::new(
            ExprKind::Binary(BinOp::Add, Box::new(one.clone()), Box::new(two)),
            Span::new(0, 5),
        );
        let ExprKind::Binary(op, l, _) = &sum.kind else {
            panic!()
        };
        assert_eq!(*op, BinOp::Add);
        assert_eq!(**l, one);
    }

    #[test]
    fn command_args_are_separate_values() {
        let cmd = Command {
            name: "rm".into(),
            external: false,
            args: vec![Arg::Positional(Expr::new(
                ExprKind::Literal(Literal::String("a b; c".into())),
                Span::default(),
            ))],
            span: Span::default(),
        };
        assert_eq!(cmd.args.len(), 1);
    }
}
