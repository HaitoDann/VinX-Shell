//! Interpréteur « tree-walking » : parcourt l'AST et agit.
//!
//! - Toute erreur remonte avec `?` et arrête le script, sauf `try`/`?`/`??`.
//! - Les programmes externes sont lancés avec un argv direct
//!   (`std::process::Command`), jamais via `sh -c`.
//! - Toute action qui modifie le système passe par [`Interpreter::act`] :
//!   c'est l'unique point où s'appliquent le dry-run et le journal.

use crate::ast::*;
use crate::audit::Audit;
use crate::builtins::{self, BArg};
use crate::error::{ErrorKind, Result, Span, VxsError};
use crate::lexer::StrPart;
use crate::parser;
use crate::permissions::{self, Policy};
use crate::sandbox;
use crate::value::Value;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Vérifie un module (chemin, contenu) avant son chargement.
#[path = "stream.rs"]
pub(crate) mod stream;
#[path = "vm.rs"]
pub mod vm;
use stream::Flow;

pub type ModuleCheck = Box<dyn Fn(&Path, &[u8]) -> Result<()>>;

/// Mis à vrai par le gestionnaire de Ctrl-C (installé par `main`).
pub static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Variables d'une portée. Une portée en contient très peu : une
/// recherche linéaire est plus rapide qu'une table de hachage.
#[derive(Clone, Default)]
pub(crate) struct Scope(Vec<(String, Var)>);

impl Scope {
    fn new() -> Self {
        Scope(Vec::new())
    }
    fn from<const N: usize>(vars: [(String, Var); N]) -> Self {
        Scope(Vec::from(vars))
    }
    fn get(&self, name: &str) -> Option<&Var> {
        self.0.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v)
    }
    fn get_mut(&mut self, name: &str) -> Option<&mut Var> {
        self.0
            .iter_mut()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
    }
    fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
    fn insert(&mut self, name: String, var: Var) {
        match self.get_mut(&name) {
            Some(v) => *v = var,
            None => self.0.push((name, var)),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Var {
    value: Value,
    mutable: bool,
}

/// Profondeur maximale d'appels de fonctions (évite de faire exploser la pile).
const MAX_DEPTH: usize = 200;

pub struct Interpreter {
    /// Verrous pris par `lock`, relâchés à la fin du script.
    pub(crate) locks: Vec<std::fs::File>,
    scopes: Vec<Scope>,
    /// Variables fournies par l'hôte (`$env`, `$args`), en lecture seule et
    /// visibles partout, y compris dans les fonctions.
    globals: HashMap<String, Value>,
    functions: HashMap<String, Arc<FnDef>, foldhash::fast::RandomState>,
    depth: usize,
    pub policy: Policy,
    pub dry_run: bool,
    /// `--profile` : temps par ligne.
    pub profile: Option<Box<crate::profile::Profile>>,
    /// `--step` : pas à pas (texte du script, et `false` après `c`).
    pub step: Option<(std::sync::Arc<str>, bool)>,
    pub cwd: PathBuf,
    pub home: PathBuf,
    /// Sortie de `print` et des valeurs affichées (remplaçable en test).
    pub out: Box<dyn Write>,
    /// Si vrai, la sortie des programmes externes est toujours capturée
    /// puis écrite dans `out` (utile pour les tests).
    pub capture_external: bool,
    /// Journal d'audit ; `None` le désactive (tests uniquement).
    pub audit: Option<Audit>,
    /// REPL dans un terminal : les grands tableaux s'ouvrent dans la vue navigable.
    pub pager: bool,
    /// Tâches suspendues ou en arrière-plan (Ctrl-Z, `bg`).
    pub jobs: crate::jobs::Table,
    /// Corbeille transactionnelle (`vxs undo`) ; `None` : suppressions définitives.
    pub trash: Option<Arc<std::sync::Mutex<crate::trash::Trash>>>,
    /// Confine les programmes externes avec Landlock selon `policy`.
    pub sandbox: bool,
    /// Heure limite fixée par `needs: time …`.
    deadline: Option<Instant>,
    /// Mode strict : un script sans `needs` est refusé (`VXS_STRICT=1`).
    pub strict: bool,
    /// Dossier du script en cours : les `use ./x.vxs` partent de là.
    pub script_dir: Option<PathBuf>,
    /// Nom du script (pour `--help`).
    pub script_name: Option<String>,
    /// Vérification d'un module avant chargement (scripts de confiance).
    pub module_check: Option<ModuleCheck>,
    /// Modules embarqués dans un exécutable `vxs build` (chemin → contenu).
    pub embedded: Option<Arc<std::collections::BTreeMap<PathBuf, Vec<u8>>>>,
    /// Modules déjà chargés, et ceux en cours de chargement (cycles).
    loaded: HashSet<PathBuf>,
    loading: Vec<PathBuf>,
    /// Fichier d'où vient chaque fonction importée.
    fn_origin: HashMap<String, PathBuf>,
    /// Source des modules chargés (pour situer leurs erreurs).
    module_src: HashMap<PathBuf, String>,
    /// Résultat de la dernière commande du REPL (0 = réussie) et sa durée.
    pub last_status: i64,
    pub last_duration_ms: i64,
    /// Arrêt demandé aux autres tâches quand une tâche parallèle échoue.
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Nombre de portées copiées dans une tâche parallèle (non modifiables).
    frozen_scopes: usize,
    /// Entrée des questions (`input`, `confirm`, `choose`), remplaçable en test.
    pub input: Box<dyn std::io::BufRead>,
    /// Vrai si `input` est le vrai clavier (saisie masquée possible).
    pub interactive_input: bool,
}

/// Mode d'exécution d'un source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Fichier script : sans `needs`, tous les droits (sauf mode strict).
    Script,
    /// REPL : tous les droits.
    Interactive,
}

impl Interpreter {
    pub fn new(policy: Policy) -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
        let home = crate::platform::home_dir();
        let env: Vec<(String, Value)> = std::env::vars()
            .map(|(k, v)| (k, Value::String(v)))
            .collect();
        Interpreter {
            locks: Vec::new(),
            scopes: vec![Scope::new()],
            globals: HashMap::from([("env".to_string(), Value::Record(env))]),
            functions: HashMap::default(),
            depth: 0,
            policy,
            dry_run: false,
            profile: None,
            step: None,
            cwd,
            home,
            out: Box::new(std::io::stdout()),
            capture_external: false,
            audit: None,
            trash: None,
            pager: false,
            jobs: Default::default(),
            sandbox: true,
            deadline: None,
            strict: std::env::var("VXS_STRICT").is_ok_and(|v| v == "1"),
            script_dir: None,
            script_name: None,
            module_check: None,
            embedded: None,
            loaded: HashSet::new(),
            loading: Vec::new(),
            fn_origin: HashMap::new(),
            module_src: HashMap::new(),
            cancel: None,
            last_status: 0,
            last_duration_ms: 0,
            frozen_scopes: 0,
            input: Box::new(std::io::BufReader::new(std::io::stdin())),
            interactive_input: true,
        }
    }

    /// Analyse `needs:`, parse et exécute un source complet.
    pub fn run_source(&mut self, src: &str, mode: Mode) -> Result<()> {
        let (needs, body) = permissions::extract_needs(src);
        match (needs, mode) {
            (Some((n, span)), _) => {
                let caps = permissions::parse_needs(&n, &self.cwd, &self.home)
                    .map_err(|e| e.with_span(span))?;
                self.policy = Policy::from_caps(caps);
            }
            (None, Mode::Script) if self.strict => {
                if let Some(a) = &self.audit {
                    let _ = a.denied("mode strict : script sans needs refusé");
                }
                return Err(VxsError::new(
                    ErrorKind::Permission,
                    "mode strict : ce script doit déclarer ses permissions en tête (needs { … } ou needs all)",
                ));
            }
            (None, Mode::Script) => self.policy = Policy::unrestricted(),
            (None, Mode::Interactive) => {}
        }
        self.refresh_env();
        self.deadline = self.policy.time_limit().map(|d| Instant::now() + d);
        let program = parser::parse(&body)?;
        self.run(&program)?;
        // `def main(…)` : appelée automatiquement avec les arguments du script
        if mode == Mode::Script {
            if let Some(f) = self.functions.get("main").cloned() {
                let raw: Vec<String> = match self.globals.get("args") {
                    Some(Value::List(l)) => l.iter().map(|v| v.to_string()).collect(),
                    _ => vec![],
                };
                if raw.iter().any(|a| a == "--help" || a == "-h") {
                    let u = self.usage(&f)?;
                    return self.emit(&u);
                }
                let args = self.cli_args(&f, &raw)?;
                let v = self.call(&f, Value::Nothing, args, f.span)?;
                let text = v.render();
                if !text.is_empty() {
                    self.emit(&text)?;
                }
            }
        }
        Ok(())
    }

    /// Arguments de la ligne de commande → arguments typés de `main`.
    fn cli_args(&self, f: &FnDef, raw: &[String]) -> Result<Vec<BArg>> {
        let hint = |m: String| VxsError::new(ErrorKind::Syntax, format!("{m} (voir --help)"));
        let positional: Vec<&Param> = f.params.iter().filter(|p| !p.flag).collect();
        let mut out = Vec::new();
        let mut i = 0;
        let mut n = 0;
        while i < raw.len() {
            let a = &raw[i];
            i += 1;
            if let Some(opt) = a.strip_prefix("--").filter(|o| !o.is_empty()) {
                let (name, inline) = match opt.split_once('=') {
                    Some((k, v)) => (k.replace('-', "_"), Some(v.to_string())),
                    None => (opt.replace('-', "_"), None),
                };
                let Some(p) = f.params.iter().find(|p| p.flag && p.name == name) else {
                    if matches!(
                        opt,
                        "dry-run" | "profile" | "step" | "require-trust" | "no-config"
                    ) {
                        return Err(VxsError::new(
                            ErrorKind::Syntax,
                            format!("`--{opt}` est une option de vxs, à placer avant le script : vxs --{opt} script.vxs"),
                        ));
                    }
                    return Err(hint(format!("option inconnue --{opt}")));
                };
                out.push(BArg::Flag(name.clone(), Span::default()));
                if !p.is_switch() {
                    let v = match inline {
                        Some(v) => v,
                        None if i < raw.len() => {
                            i += 1;
                            raw[i - 1].clone()
                        }
                        None => return Err(hint(format!("--{opt} attend une valeur"))),
                    };
                    out.push(BArg::Val(self.parse_cli(p, &v)?, Span::default()));
                }
                continue;
            }
            let Some(p) = positional.get(n) else {
                return Err(hint(format!("argument en trop : `{a}`")));
            };
            n += 1;
            out.push(BArg::Val(self.parse_cli(p, a)?, Span::default()));
        }
        Ok(out)
    }

    /// Texte de la ligne de commande → valeur du type du paramètre.
    fn parse_cli(&self, p: &Param, s: &str) -> Result<Value> {
        let ty = p.ty.as_deref().unwrap_or("string");
        let v = match ty {
            "path" => Some(Value::Path(self.path_from(s))),
            "int" => s.parse().ok().map(Value::Int),
            "float" => s.parse().ok().map(Value::Float),
            "size" => parser::parse_size(s).map(Value::Size),
            "duration" => crate::value::parse_duration_ms(s).map(Value::Duration),
            "date" => crate::stdlib::parse_date(s).map(Value::Date),
            "bool" => match s {
                "true" | "oui" | "yes" => Some(Value::Bool(true)),
                "false" | "non" | "no" => Some(Value::Bool(false)),
                _ => None,
            },
            _ => Some(Value::String(s.to_string())),
        };
        v.ok_or_else(|| {
            VxsError::new(
                ErrorKind::Type,
                format!("`{}` attend {ty}, reçu `{s}` (voir --help)", p.name),
            )
        })
    }

    /// Aide générée à partir de `def main(…)` et du commentaire au-dessus.
    fn usage(&mut self, f: &FnDef) -> Result<String> {
        let name = self
            .script_name
            .clone()
            .unwrap_or_else(|| "script.vxs".into());
        let show_default = |it: &mut Self, p: &Param| -> Result<String> {
            Ok(match &p.default {
                // un chemin s'affiche tel qu'il est écrit (`.` plutôt que /home/…)
                Some(Expr {
                    kind: ExprKind::Literal(Literal::Path(raw)),
                    ..
                }) => format!("  (défaut : {raw})"),
                Some(d) => format!("  (défaut : {})", it.expr(d, None)?),
                None => String::new(),
            })
        };
        // exécutable `vxs build` : son propre nom
        let mut line = match (&self.embedded, std::env::current_exe()) {
            (Some(_), Ok(exe)) => format!(
                "Usage : {}",
                exe.file_name().unwrap_or_default().to_string_lossy()
            ),
            _ => format!("Usage : vxs {name}"),
        };
        for p in f.params.iter().filter(|p| !p.flag) {
            line.push_str(&if p.required() {
                format!(" <{}>", p.name)
            } else {
                format!(" [{}]", p.name)
            });
        }
        if f.params.iter().any(|p| p.flag) {
            line.push_str(" [options]");
        }
        let mut out = vec![line];
        if let Some(d) = &f.doc {
            out.push(String::new());
            out.push(d.clone());
        }
        let args: Vec<&Param> = f.params.iter().filter(|p| !p.flag).collect();
        if !args.is_empty() {
            out.push(String::new());
            out.push("Arguments :".into());
            for p in args {
                let d = show_default(self, p)?;
                out.push(format!(
                    "  {:<22}{}{d}",
                    p.name,
                    p.ty.as_deref().unwrap_or("texte")
                ));
            }
        }
        out.push(String::new());
        out.push("Options :".into());
        for p in f.params.iter().filter(|p| p.flag) {
            let left = if p.is_switch() {
                format!("--{}", p.name.replace('_', "-"))
            } else {
                format!(
                    "--{} <{}>",
                    p.name.replace('_', "-"),
                    p.ty.as_deref().unwrap_or("texte")
                )
            };
            let d = show_default(self, p)?;
            out.push(format!("  {left:<22}{}", d.trim_start()));
        }
        out.push(format!("  {:<22}affiche cette aide", "--help"));
        Ok(out
            .iter()
            .map(|l| l.trim_end())
            .collect::<Vec<_>>()
            .join("\n"))
    }

    /// `use ./outils.vxs` : charge les `def` d'un autre fichier (une seule fois).
    fn use_module(&mut self, path: &str, span: Span) -> Result<()> {
        if self.depth > 0 || self.scopes.len() > 1 {
            return Err(VxsError::at(
                ErrorKind::Syntax,
                "`use` n'est autorisé qu'au niveau principal du script",
                span,
            ));
        }
        let base = self.script_dir.clone().unwrap_or_else(|| self.cwd.clone());
        let embedded = self.embedded.clone();
        let exists = |q: &Path| match &embedded {
            Some(files) => files.contains_key(q) || files.contains_key(&permissions::resolve(q)),
            None => q.exists(),
        };
        let p = crate::modules::resolve_use(path, &base, &self.home, &exists);
        if p.extension().is_none_or(|e| e != "vxs") {
            return Err(VxsError::at(
                ErrorKind::Syntax,
                format!("un module doit être un fichier .vxs : {path}"),
                span,
            ));
        }
        let key = permissions::resolve(&p);
        if self.loaded.contains(&key) {
            return Ok(());
        }
        if self.loading.contains(&key) {
            return Err(VxsError::at(
                ErrorKind::Syntax,
                format!("import circulaire : {path} s'importe lui-même (directement ou non)"),
                span,
            ));
        }
        let from_build = embedded
            .as_ref()
            .and_then(|f| f.get(&p).or_else(|| f.get(&key)).cloned());
        let bytes = match from_build {
            Some(b) => b,
            None if embedded.is_some() => {
                return Err(VxsError::at(
                    ErrorKind::Io,
                    format!("module {} absent de l'exécutable", p.display()),
                    span,
                ))
            }
            None => std::fs::read(&p).map_err(|e| {
                VxsError::at(
                    ErrorKind::Io,
                    format!(
                        "module {} : {e}{}",
                        p.display(),
                        crate::modules::missing_hint(path)
                    ),
                    span,
                )
            })?,
        };
        if let Some(check) = &self.module_check {
            check(&p, &bytes).map_err(|e| e.with_span(span))?;
        }
        let src = String::from_utf8_lossy(&bytes).into_owned();
        self.module_src.insert(key.clone(), src.clone());
        let shown = p.display().to_string();
        let in_module = |e: VxsError| VxsError {
            message: format!("dans le module :\n{}", e.render(&src, &shown)),
            span: Some(span),
            ..e
        };
        let (needs, body) = permissions::extract_needs(&src);
        if let Some((_, nspan)) = needs {
            return Err(in_module(VxsError::at(
                ErrorKind::Syntax,
                "un module ne déclare pas de needs : c'est le script principal qui le fait",
                nspan,
            )));
        }
        let program = parser::parse(&body).map_err(in_module)?;
        self.loading.push(key.clone());
        let saved_dir = std::mem::replace(&mut self.script_dir, p.parent().map(Path::to_path_buf));
        let r = (|| -> Result<()> {
            for st in &program.stmts {
                match st {
                    Stmt::Def(f) => {
                        if let Some(other) =
                            self.fn_origin.get(&f.name).filter(|o| **o != key).cloned()
                        {
                            return Err(in_module(VxsError::at(
                                ErrorKind::Name,
                                format!(
                                    "la fonction `{}` est déjà définie dans {}",
                                    f.name,
                                    other.display()
                                ),
                                f.span,
                            )));
                        }
                        if self.functions.contains_key(&f.name)
                            && !self.fn_origin.contains_key(&f.name)
                        {
                            return Err(in_module(VxsError::at(
                                ErrorKind::Name,
                                format!("la fonction `{}` est déjà définie dans le script", f.name),
                                f.span,
                            )));
                        }
                        self.functions.insert(f.name.clone(), f.clone());
                        self.fn_origin.insert(f.name.clone(), key.clone());
                    }
                    Stmt::Use { path, span: s } => self.use_module(path, *s).map_err(|e| {
                        if e.message.starts_with("dans le module") {
                            e
                        } else {
                            in_module(e)
                        }
                    })?,
                    other => {
                        let sp = stmt_span(other);
                        return Err(in_module(VxsError {
                            kind: ErrorKind::Syntax,
                            message: "un module ne contient que des `def` et des `use`".into(),
                            span: sp,
                            payload: None,
                        }));
                    }
                }
            }
            Ok(())
        })();
        self.script_dir = saved_dir;
        self.loading.pop();
        r?;
        self.loaded.insert(key);
        Ok(())
    }

    /// `$env` ne montre que les variables autorisées par la politique.
    pub(crate) fn refresh_env_pub(&mut self) {
        self.refresh_env();
    }

    fn refresh_env(&mut self) {
        let env: Vec<(String, Value)> = std::env::vars()
            .filter(|(k, _)| self.policy.env_allowed(k))
            .map(|(k, v)| (k, Value::String(v)))
            .collect();
        self.globals.insert("env".into(), Value::Record(env));
        // `$script_dir` : dossier du script (cron le lance depuis HOME)
        if let Some(d) = &self.script_dir {
            let d = std::fs::canonicalize(d).unwrap_or_else(|_| d.clone());
            self.globals.insert("script_dir".into(), Value::Path(d));
        }
        // `$vxs` : pour qu'un script s'adapte (système, simulation)
        let os = if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "linux") {
            "linux"
        } else {
            "autre"
        };
        self.globals.insert(
            "vxs".into(),
            Value::Record(vec![
                (
                    "version".into(),
                    Value::String(env!("CARGO_PKG_VERSION").into()),
                ),
                ("os".into(), Value::String(os.into())),
                ("dry_run".into(), Value::Bool(self.dry_run)),
                (
                    "script_dir".into(),
                    self.script_dir.clone().map_or(Value::Nothing, Value::Path),
                ),
            ]),
        );
    }

    /// Vérifie Ctrl-C et la limite de temps (pour les builtins qui attendent).
    pub fn check_interrupt(&self) -> Result<()> {
        self.checkpoint()
    }

    /// L'instant où la limite `time` de `needs` est atteinte.
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Vérifie Ctrl-C et la limite de temps (appelée à chaque tour de
    /// boucle : le cas courant, rien à signaler, est traité sans appel).
    #[inline]
    pub fn checkpoint(&self) -> Result<()> {
        if self.cancel.is_none() && self.deadline.is_none() && !INTERRUPTED.load(Ordering::Relaxed)
        {
            return Ok(());
        }
        self.checkpoint_slow()
    }

    #[cold]
    fn checkpoint_slow(&self) -> Result<()> {
        if let Some(c) = &self.cancel {
            if INTERRUPTED.load(Ordering::SeqCst) {
                c.store(true, Ordering::SeqCst);
                return Err(VxsError::new(ErrorKind::Interrupted, "interrompu (Ctrl-C)"));
            }
            if c.load(Ordering::SeqCst) {
                return Err(VxsError::new(
                    ErrorKind::Interrupted,
                    "arrêtée : une autre tâche a échoué",
                ));
            }
        }
        // lecture simple d'abord : l'échange atomique ne sert qu'après Ctrl-C
        if INTERRUPTED.load(Ordering::Relaxed) && INTERRUPTED.swap(false, Ordering::SeqCst) {
            return Err(VxsError::new(ErrorKind::Interrupted, "interrompu (Ctrl-C)"));
        }
        if self.deadline.is_some_and(|d| Instant::now() >= d) {
            return Err(VxsError::new(
                ErrorKind::Timeout,
                "limite de temps de `time` (needs) dépassée",
            ));
        }
        Ok(())
    }

    /// `while` : à part, pour garder petite la pile de `stmt` (récursion
    /// profonde des blocs imbriqués).
    #[inline(never)]
    fn run_while(&mut self, cond: &Expr, body: &[Stmt]) -> Result<()> {
        loop {
            self.checkpoint()?;
            if !self.condition(cond, None)? {
                return Ok(());
            }
            match self.scoped(body) {
                Err(e) if e.kind == ErrorKind::Break => return Ok(()),
                Err(e) if e.kind == ErrorKind::Continue => {}
                r => r?,
            }
        }
    }

    /// `--step` : montre l'instruction et attend une touche.
    #[inline(never)]
    #[cold]
    fn step_pause(&mut self, s: &Stmt) -> Result<()> {
        use std::io::{BufRead, Write};
        let Some((src, _)) = self.step.clone() else {
            return Ok(());
        };
        let Some(sp) = stmt_span(s) else {
            return Ok(());
        };
        if sp.start > src.len() {
            return Ok(()); // instruction d'un module `use`
        }
        let line = src[..sp.start].matches('\n').count() + 1;
        let code = src.lines().nth(line - 1).unwrap_or("").trim();
        loop {
            let (on, off) = if std::io::IsTerminal::is_terminal(&std::io::stderr()) {
                ("\x1b[36m", "\x1b[0m")
            } else {
                ("", "")
            };
            eprint!("{on}[pas à pas] ligne {line} :{off} {code}\n  Entrée = suivant, v = variables, c = continuer, q = arrêter > ");
            let _ = std::io::stderr().flush();
            let mut answer = String::new();
            if std::io::stdin().lock().read_line(&mut answer).unwrap_or(0) == 0 {
                self.step = None; // plus d'entrée : on continue sans s'arrêter
                return Ok(());
            }
            match answer.trim() {
                "" | "n" => return Ok(()),
                "c" => {
                    if let Some(st) = self.step.as_mut() {
                        st.1 = false;
                    }
                    return Ok(());
                }
                "q" => return Err(VxsError::at(ErrorKind::Exit(130), "arrêt demandé", sp)),
                "v" => {
                    let mut seen: Vec<&str> = Vec::new();
                    for scope in self.scopes.iter().rev() {
                        for (name, var) in scope.0.iter().rev() {
                            if name.contains('·') || seen.contains(&name.as_str()) {
                                continue;
                            }
                            seen.push(name);
                            let mut shown = var.value.to_string().replace('\n', " ");
                            if shown.chars().count() > 60 {
                                shown = shown.chars().take(60).collect::<String>() + "…";
                            }
                            eprintln!("    ${name} ({}) = {shown}", var.value.type_name());
                        }
                    }
                    if seen.is_empty() {
                        eprintln!("    (aucune variable)");
                    }
                }
                _ => {}
            }
        }
    }

    /// Appel d'une fonction `def` depuis la machine virtuelle.
    pub(crate) fn call_named(&mut self, name: &str, args: Vec<BArg>, span: Span) -> Result<Value> {
        let Some(f) = self.functions.get(name).cloned() else {
            return Err(VxsError::at(
                ErrorKind::Name,
                format!("fonction `{name}` inconnue"),
                span,
            ));
        };
        self.call(&f, Value::Nothing, args, span)
    }

    /// `.path == "./a.txt"` : le texte est lu comme un chemin (relatif au
    /// dossier courant), sinon la comparaison serait toujours fausse.
    pub(crate) fn path_text(&self, op: BinOp, l: Value, r: Value) -> (Value, Value) {
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            return (l, r);
        }
        match (l, r) {
            (Value::Path(p), Value::String(s)) => (Value::Path(p), Value::Path(self.path_from(&s))),
            (Value::String(s), Value::Path(p)) => (Value::Path(self.path_from(&s)), Value::Path(p)),
            (l, r) => (l, r),
        }
    }

    /// `{ |x| … }` : copie des variables visibles (la plus proche gagne).
    #[inline(never)]
    fn make_closure(&self, def: &ClosureDef) -> crate::value::Closure {
        let mut vars: Vec<(String, Value)> = Vec::new();
        for scope in self.scopes.iter().rev() {
            for (name, var) in scope.0.iter().rev() {
                if !vars.iter().any(|(n, _)| n == name) {
                    vars.push((name.clone(), var.value.clone()));
                }
            }
        }
        crate::value::Closure(Arc::new((def.clone(), vars)))
    }

    /// Appelle une closure avec ses arguments (dans l'ordre de `|a, b|`).
    pub(crate) fn call_closure(
        &mut self,
        c: &crate::value::Closure,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value> {
        let (def, captured) = &*c.0;
        if args.len() != def.params.len() {
            return Err(VxsError::at(
                ErrorKind::Syntax,
                format!(
                    "la closure attend {} argument(s), reçu {}",
                    def.params.len(),
                    args.len()
                ),
                span,
            ));
        }
        if self.depth >= MAX_DEPTH {
            return Err(VxsError::at(
                ErrorKind::User,
                format!("trop d'appels imbriqués (plus de {MAX_DEPTH})"),
                span,
            ));
        }
        let mut scope = Scope::new();
        for (n, v) in captured.iter().rev() {
            scope.insert(
                n.clone(),
                Var {
                    value: v.clone(),
                    mutable: false,
                },
            );
        }
        for (n, v) in def.params.iter().zip(args) {
            scope.insert(
                n.clone(),
                Var {
                    value: v,
                    mutable: false,
                },
            );
        }
        let saved = std::mem::replace(&mut self.scopes, vec![scope]);
        self.depth += 1;
        let r = stacker::maybe_grow(256 * 1024, 4 * 1024 * 1024, || self.body_value(&def.body));
        self.depth -= 1;
        self.scopes = saved;
        match r {
            Err(e) if e.kind == ErrorKind::Return => {
                Ok(e.payload.map(|b| *b).unwrap_or(Value::Nothing))
            }
            r => r,
        }
    }

    #[inline(never)]
    fn stmt_profiled(&mut self, s: &Stmt) -> Result<()> {
        let at = stmt_span(s).map_or(usize::MAX, |sp| sp.start);
        if let Some(p) = self.profile.as_mut() {
            p.busy = true;
        }
        let t = Instant::now();
        let r = self.stmt(s);
        if let Some(p) = self.profile.as_mut() {
            p.record(at, t.elapsed());
        }
        r
    }

    pub fn run(&mut self, program: &Program) -> Result<()> {
        match self.block(&program.stmts) {
            Err(e) if e.kind == ErrorKind::Return => Err(VxsError {
                kind: ErrorKind::Syntax,
                message: "`return` en dehors d'une fonction".into(),
                payload: None,
                ..e
            }),
            Err(e) if matches!(e.kind, ErrorKind::Break | ErrorKind::Continue) => Err(VxsError {
                kind: ErrorKind::Syntax,
                message: format!("`{}` en dehors d'une boucle for ou while", e.kind.label()),
                payload: None,
                ..e
            }),
            r => r,
        }
    }

    fn block(&mut self, stmts: &[Stmt]) -> Result<()> {
        for s in stmts {
            self.stmt(s)?;
        }
        Ok(())
    }

    fn scoped(&mut self, stmts: &[Stmt]) -> Result<()> {
        self.scopes.push(Scope::new());
        let r = self.block(stmts);
        self.scopes.pop();
        r
    }

    /// Affiche une question sans retour à la ligne.
    pub fn prompt(&mut self, text: &str) -> Result<()> {
        let text = crate::value::mask(text);
        write!(self.out, "{text}")
            .and_then(|_| self.out.flush())
            .map_err(|e| VxsError::new(ErrorKind::Io, e.to_string()))
    }

    /// Écrit une ligne de sortie ; un secret connu y est toujours masqué.
    pub fn emit(&mut self, text: &str) -> Result<()> {
        let text = crate::value::mask(text);
        writeln!(self.out, "{text}").map_err(|e| VxsError::new(ErrorKind::Io, e.to_string()))
    }

    fn stmt(&mut self, s: &Stmt) -> Result<()> {
        if let Some(p) = self.profile.as_mut() {
            if !p.busy {
                return self.stmt_profiled(s);
            }
            p.busy = false;
        }
        if matches!(self.step, Some((_, true))) {
            self.step_pause(s)?;
        }
        self.checkpoint()?;
        match s {
            Stmt::Let {
                name,
                mutable,
                value,
                ..
            } => {
                let v = self.pipeline(value, true)?;
                self.scopes.last_mut().unwrap().insert(
                    name.clone(),
                    Var {
                        value: v,
                        mutable: *mutable,
                    },
                );
            }
            Stmt::Assign { name, value, span } => {
                let v = self.pipeline(value, true)?;
                self.assign(name, v, *span)?;
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                if self.condition(cond, None)? {
                    self.scoped(then)?;
                } else if let Some(o) = otherwise {
                    self.scoped(o)?;
                }
            }
            Stmt::For {
                var,
                iter,
                body,
                code,
                ..
            } => {
                let chunk = vm::cached(code, || vm::compile_body(var, body, vm::Kind::Stmts));
                // `for x in (pipeline)` : un flux est parcouru élément par élément
                let value = match stream::sub_pipeline(iter) {
                    Some(p) => match self.pipeline_flow(p, true)? {
                        Flow::Stream(src) => {
                            return self.for_stream(var, src, body, iter.span, chunk.as_deref())
                        }
                        Flow::Val(v) => v,
                    },
                    None => self.expr(iter, None)?,
                };
                let items = match value {
                    Value::List(items) => items,
                    other => {
                        return Err(VxsError::at(
                            ErrorKind::Type,
                            format!(
                            "`for` attend une liste, reçu {} (pour du texte, utilisez `| lines`)",
                            other.type_name()
                        ),
                            iter.span,
                        ))
                    }
                };
                if let Some(c) = chunk.as_deref() {
                    let mut frame = vm::Frame::new(c);
                    for item in items {
                        self.checkpoint()?;
                        frame.slots[0] = item;
                        self.run_chunk(c, &mut frame)?;
                    }
                    return Ok(());
                }
                // une seule portée pour toute la boucle
                self.scopes.push(Scope::from([(
                    var.clone(),
                    Var {
                        value: Value::Nothing,
                        mutable: false,
                    },
                )]));
                let mut r = Ok(());
                for item in items {
                    if let Err(e) = self.checkpoint() {
                        r = Err(e);
                        break;
                    }
                    let scope = self.scopes.last_mut().unwrap();
                    scope.0.truncate(1);
                    scope.0[0].1.value = item;
                    r = match self.block(body) {
                        Err(e) if e.kind == ErrorKind::Break => break,
                        Err(e) if e.kind == ErrorKind::Continue => Ok(()),
                        r => r,
                    };
                    if r.is_err() {
                        break;
                    }
                }
                self.scopes.pop();
                r?;
            }
            Stmt::Try {
                body,
                catch_var,
                handler,
                ..
            } => match self.scoped(body) {
                Err(e) if !e.kind.is_control() => {
                    if let Some(h) = handler {
                        let mut scope = Scope::new();
                        if let Some(v) = catch_var {
                            scope.insert(
                                v.clone(),
                                Var {
                                    value: error_record(&e),
                                    mutable: false,
                                },
                            );
                        }
                        self.scopes.push(scope);
                        let r = self.block(h);
                        self.scopes.pop();
                        r?;
                    }
                }
                r => r?,
            },
            Stmt::Def(f) => {
                if self.depth > 0 || self.scopes.len() > 1 {
                    return Err(VxsError::at(
                        ErrorKind::Syntax,
                        "`def` n'est autorisé qu'au niveau principal du script",
                        f.span,
                    ));
                }
                if let Some(m) = self.fn_origin.get(&f.name) {
                    return Err(VxsError::at(
                        ErrorKind::Name,
                        format!(
                            "la fonction `{}` est déjà définie dans {}",
                            f.name,
                            m.display()
                        ),
                        f.span,
                    ));
                }
                self.functions.insert(f.name.clone(), f.clone());
            }
            Stmt::Use { path, span } => self.use_module(path, *span)?,
            Stmt::While { cond, body, .. } => self.run_while(cond, body)?,
            Stmt::Break { span } => return Err(loop_control(ErrorKind::Break, *span)),
            Stmt::Continue { span } => return Err(loop_control(ErrorKind::Continue, *span)),
            Stmt::Return { value, span } => {
                let v = match value {
                    Some(p) => self.pipeline(p, true)?,
                    None => Value::Nothing,
                };
                let mut e = VxsError::at(ErrorKind::Return, "return", *span);
                e.payload = Some(Box::new(v));
                return Err(e);
            }
            Stmt::Pipeline(p) => {
                let f = self.pipeline_flow(p, false)?;
                self.display(f)?;
            }
        }
        Ok(())
    }

    fn condition(&mut self, e: &Expr, row: Option<&Value>) -> Result<bool> {
        let v = self.expr(e, row)?;
        cond_value(v, e)
    }

    /// `capture` : la sortie du dernier élément est-elle récupérée comme
    /// valeur (vrai dans `let` ou `( … )`) ou affichée directement ?
    pub fn pipeline(&mut self, p: &Pipeline, capture: bool) -> Result<Value> {
        // une simple expression (corps de `each`, `(a + b)`…) : directement
        if let ([Element::Expr(e)], false) = (p.elements.as_slice(), p.optional) {
            return self.expr(e, None);
        }
        let r = self
            .pipeline_inner(p, capture)
            .and_then(|f| self.materialize(f));
        match r {
            Err(e) if p.optional && !e.kind.is_control() => Ok(Value::Nothing),
            r => r,
        }
    }

    /// Comme [`pipeline`], mais le résultat peut rester un flux.
    pub(crate) fn pipeline_flow<'a>(&mut self, p: &'a Pipeline, capture: bool) -> Result<Flow<'a>> {
        if p.optional {
            return self.pipeline(p, capture).map(Flow::Val);
        }
        if let [Element::Expr(e)] = p.elements.as_slice() {
            return self.expr(e, None).map(Flow::Val);
        }
        self.pipeline_inner(p, capture)
    }

    fn pipeline_inner<'a>(&mut self, p: &'a Pipeline, capture: bool) -> Result<Flow<'a>> {
        let mut input = Flow::Val(Value::Nothing);
        let n = p.elements.len();
        let mut i = 0;
        while i < n {
            let el = &p.elements[i];
            let last = i == n - 1;
            // programme(s) externe(s) suivi(s) de `lines` : lus ligne à ligne
            if self.is_external(el) && !self.dry_run {
                let mut j = i;
                while j < n && self.is_external(&p.elements[j]) {
                    j += 1;
                }
                if j < n && stream::is_plain_lines(self, &p.elements[j]) {
                    let cmds: Vec<&Command> = p.elements[i..j]
                        .iter()
                        .filter_map(|e| match e {
                            Element::Command(c) => Some(c),
                            _ => None,
                        })
                        .collect();
                    let v = self.materialize(input)?;
                    input = self.external_lines(&cmds, v)?;
                    i = j + 1;
                    continue;
                }
            }
            // programmes externes qui se suivent : reliés par des tubes
            if self.is_external(el) && i + 1 < n && self.is_external(&p.elements[i + 1]) {
                let mut j = i;
                let mut cmds = Vec::new();
                while j < n && self.is_external(&p.elements[j]) {
                    if let Element::Command(c) = &p.elements[j] {
                        cmds.push(c);
                    }
                    j += 1;
                }
                let v = self.materialize(input)?;
                input = Flow::Val(self.external_chain(&cmds, v, capture || j < n)?);
                i = j;
                continue;
            }
            let first = i == 0;
            i += 1;
            input = match (el, input) {
                (Element::Expr(e), _) => {
                    if !first {
                        return Err(VxsError::at(
                            ErrorKind::Syntax,
                            "une valeur ne peut pas recevoir l'entrée d'un pipeline",
                            e.span,
                        ));
                    }
                    Flow::Val(self.expr(e, None)?)
                }
                // `where $gros` avec `let gros = { |f| … }`
                (
                    Element::Where {
                        cond:
                            Expr {
                                kind: ExprKind::Var(name),
                                ..
                            },
                        span,
                        ..
                    },
                    input,
                ) if matches!(self.lookup_var(name), Some(Value::Closure(_))) => {
                    let Some(Value::Closure(c)) = self.lookup_var(name).cloned() else {
                        unreachable!()
                    };
                    let items = match self.materialize(input)? {
                        Value::List(l) => l,
                        v => {
                            return Err(VxsError::at(
                                ErrorKind::Type,
                                format!("`where` attend une liste, reçu {}", v.type_name()),
                                *span,
                            ))
                        }
                    };
                    let mut kept = Vec::new();
                    for item in items {
                        self.checkpoint()?;
                        match self.call_closure(&c, vec![item.clone()], *span)? {
                            Value::Bool(true) => kept.push(item),
                            Value::Bool(false) => {}
                            v => {
                                return Err(VxsError::at(
                                    ErrorKind::Type,
                                    format!(
                                        "la closure de `where` doit donner un bool, reçu {}",
                                        v.type_name()
                                    ),
                                    *span,
                                ))
                            }
                        }
                    }
                    Flow::Val(Value::List(kept))
                }
                (Element::Where { cond, span, code }, Flow::Stream(s)) => {
                    let chunk = vm::cached(code, || vm::compile_cond(cond));
                    Flow::Stream(Box::new(stream::Where {
                        inner: s,
                        cond,
                        span: *span,
                        scope: None,
                        any: false,
                        frame: chunk.as_deref().map(vm::Frame::new),
                        chunk,
                        buf: Vec::new(),
                    }))
                }
                (Element::Where { cond, span, code }, Flow::Val(v)) => {
                    let chunk = vm::cached(code, || vm::compile_cond(cond));
                    Flow::Val(self.filter(v, cond, *span, chunk.as_deref())?)
                }
                (
                    Element::Each {
                        var,
                        parallel: None,
                        body,
                        code,
                        ..
                    },
                    Flow::Stream(s),
                ) => {
                    let var = var.as_deref().unwrap_or("it");
                    let chunk = vm::cached(code, || vm::compile_body(var, body, vm::Kind::Value));
                    Flow::Stream(Box::new(stream::Each {
                        inner: s,
                        var,
                        body,
                        scope: None,
                        saw: false,
                        frame: chunk.as_deref().map(vm::Frame::new),
                        chunk,
                        buf: Vec::new(),
                    }))
                }
                (
                    Element::Each {
                        var,
                        parallel: None,
                        body,
                        code,
                        ..
                    },
                    Flow::Val(v),
                ) => {
                    let var = var.as_deref().unwrap_or("it");
                    let chunk = vm::cached(code, || vm::compile_body(var, body, vm::Kind::Value));
                    Flow::Val(self.each(v, var, body, chunk.as_deref())?)
                }
                (
                    Element::Each {
                        var,
                        parallel: Some(n),
                        body,
                        ..
                    },
                    input,
                ) => {
                    let v = self.materialize(input)?;
                    Flow::Val(self.par_each(v, var.as_deref().unwrap_or("it"), body, *n)?)
                }
                (Element::Command(c), input) if self.is_stream_command(c, &input) => {
                    let next_is_lines = !last && stream::is_plain_lines(self, &p.elements[i]);
                    let (f, ate) = self.stream_command(c, input, next_is_lines)?;
                    if ate {
                        i += 1;
                    }
                    f
                }
                (Element::Command(c), input) => {
                    let v = self.materialize(input)?;
                    Flow::Val(self.command(c, v, capture || !last)?)
                }
            };
        }
        Ok(input)
    }

    /// `each --parallel [n] { … }` : comme `each`, mais les éléments sont
    /// traités par `n` tâches en même temps (par défaut : nombre de cœurs).
    /// Chaque tâche a sa propre copie des variables (lecture seule de fait) ;
    /// les affichages et résultats sont rendus dans l'ordre des éléments.
    /// À la première erreur, les autres tâches s'arrêtent et l'erreur
    /// (celle du premier élément en échec) remonte comme pour `each`.
    fn par_each(&mut self, input: Value, var: &str, body: &[Stmt], n: usize) -> Result<Value> {
        use std::sync::atomic::AtomicBool;
        use std::sync::Mutex;
        let items = match input {
            Value::List(items) => items,
            Value::Nothing => vec![],
            one => vec![one],
        };
        if items.is_empty() {
            return Ok(Value::List(vec![]));
        }
        let workers = if n == 0 {
            std::thread::available_parallelism().map_or(4, |n| n.get())
        } else {
            n
        }
        .min(items.len().max(1));
        // état copié dans chaque tâche
        let scopes = self.scopes.clone();
        let globals = self.globals.clone();
        let functions = self.functions.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let next = std::sync::atomic::AtomicUsize::new(0);
        let total = items.len();
        let items: Vec<Mutex<Option<Value>>> =
            items.into_iter().map(|v| Mutex::new(Some(v))).collect();
        type Slot = Option<(Vec<u8>, Result<Value>)>;
        let results: Vec<Mutex<Slot>> = (0..total).map(|_| Mutex::new(None)).collect();
        let body: Vec<Stmt> = body.to_vec();
        let (policy, dry_run, cwd, home, sandbox, deadline, depth) = (
            self.policy.clone(),
            self.dry_run,
            self.cwd.clone(),
            self.home.clone(),
            self.sandbox,
            self.deadline,
            self.depth,
        );
        let audits: Vec<Option<crate::audit::Audit>> = (0..workers)
            .map(|w| self.audit.as_ref().map(|a| a.for_worker(w)))
            .collect();
        let spawn_failed = AtomicBool::new(false);
        std::thread::scope(|sc| {
            for audit in audits {
                let (scopes, globals, functions) =
                    (scopes.clone(), globals.clone(), functions.clone());
                let (policy, cwd, home, cancel, body) = (
                    policy.clone(),
                    cwd.clone(),
                    home.clone(),
                    cancel.clone(),
                    &body,
                );
                let (items, results, next) = (&items, &results, &next);
                let cancel_w = cancel.clone();
                let trash = self.trash.clone();
                // pile large : récursion profonde possible dans une tâche
                let builder = std::thread::Builder::new().stack_size(64 * 1024 * 1024);
                let spawned = builder.spawn_scoped(sc, move || {
                    let mut w = Interpreter::new(policy);
                    w.frozen_scopes = scopes.len();
                    w.scopes = scopes;
                    w.globals = globals;
                    w.functions = functions;
                    w.dry_run = dry_run;
                    w.cwd = cwd;
                    w.home = home;
                    w.sandbox = sandbox;
                    w.deadline = deadline;
                    w.depth = depth;
                    w.audit = audit;
                    w.trash = trash;
                    w.capture_external = true;
                    w.interactive_input = false;
                    w.input = Box::new(std::io::empty());
                    let cancel = cancel_w;
                    w.cancel = Some(cancel.clone());
                    loop {
                        let i = next.fetch_add(1, Ordering::SeqCst);
                        if i >= total || cancel.load(Ordering::SeqCst) {
                            break;
                        }
                        let item = items[i].lock().unwrap().take().unwrap_or(Value::Nothing);
                        let buf = SharedBuf::default();
                        w.out = Box::new(buf.clone());
                        let r = w.each(item, var, body, None);
                        if r.is_err() {
                            cancel.store(true, Ordering::SeqCst);
                        }
                        let text = std::mem::take(&mut *buf.0.lock().unwrap());
                        *results[i].lock().unwrap() = Some((text, r));
                    }
                });
                if spawned.is_err() {
                    cancel.store(true, Ordering::SeqCst);
                    spawn_failed.store(true, Ordering::SeqCst);
                }
            }
        });
        if spawn_failed.load(Ordering::SeqCst) {
            return Err(VxsError::new(
                ErrorKind::Io,
                "impossible de créer les tâches parallèles",
            ));
        }
        let mut out = Vec::new();
        let mut first_err = None;
        for slot in results {
            let Some((text, r)) = slot.into_inner().unwrap() else {
                continue;
            };
            if first_err.is_none() {
                self.out
                    .write_all(&text)
                    .map_err(|e| VxsError::new(ErrorKind::Io, e.to_string()))?;
            }
            match r {
                Ok(Value::Nothing) => {}
                Ok(Value::List(v)) => out.extend(v),
                Ok(v) => out.push(v),
                // une tâche arrêtée par l'échec d'une autre n'est pas l'erreur à signaler
                Err(e) if e.message.starts_with("arrêtée :") => {}
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
            }
        }
        if let Some(e) = first_err {
            return Err(e);
        }
        if INTERRUPTED.swap(false, Ordering::SeqCst) {
            return Err(VxsError::new(ErrorKind::Interrupted, "interrompu (Ctrl-C)"));
        }
        self.checkpoint()?;
        Ok(if out.is_empty() {
            Value::Nothing
        } else {
            Value::List(out)
        })
    }

    /// `each { … }` : le bloc pour chaque élément ; renvoie les résultats
    /// (la valeur de la dernière instruction), sans les `null`.
    fn each(
        &mut self,
        input: Value,
        var: &str,
        body: &[Stmt],
        chunk: Option<&vm::Chunk>,
    ) -> Result<Value> {
        let items = match input {
            Value::List(items) => items,
            Value::Nothing => vec![],
            one => vec![one],
        };
        // une liste vide donne une liste vide (et non `nothing`), pour
        // pouvoir enchaîner `+`, `sum`, `length`… sans cas particulier
        if items.is_empty() {
            return Ok(Value::List(vec![]));
        }
        let mut out = Vec::new();
        if let Some(c) = chunk {
            let mut frame = vm::Frame::new(c);
            for item in items {
                self.checkpoint()?;
                frame.slots[0] = item;
                match self.run_chunk(c, &mut frame)? {
                    Value::Nothing => {}
                    v => out.push(v),
                }
            }
            return Ok(if out.is_empty() {
                Value::Nothing
            } else {
                Value::List(out)
            });
        }
        // une seule portée pour toute la boucle : on remplace la valeur de
        // `$it` et on oublie les `let` du tour précédent
        self.scopes.push(Scope::from([(
            var.to_string(),
            Var {
                value: Value::Nothing,
                mutable: false,
            },
        )]));
        let r = self.each_items(items, body, &mut out);
        self.scopes.pop();
        r?;
        Ok(if out.is_empty() {
            Value::Nothing
        } else {
            Value::List(out)
        })
    }

    fn each_items(&mut self, items: Vec<Value>, body: &[Stmt], out: &mut Vec<Value>) -> Result<()> {
        for item in items {
            self.checkpoint()?;
            let scope = self.scopes.last_mut().unwrap();
            scope.0.truncate(1);
            scope.0[0].1.value = item;
            match self.each_body(body)? {
                Value::Nothing => {}
                v => out.push(v),
            }
        }
        Ok(())
    }

    fn filter(
        &mut self,
        input: Value,
        cond: &Expr,
        span: Span,
        chunk: Option<&vm::Chunk>,
    ) -> Result<Value> {
        let Value::List(items) = input else {
            return Err(VxsError::at(
                ErrorKind::Type,
                format!("`where` attend une liste, reçu {}", input.type_name()),
                span,
            ));
        };
        let mut kept = Vec::new();
        if let Some(c) = chunk {
            let mut frame = vm::Frame::new(c);
            for item in items {
                frame.slots[0] = item;
                let keep = self
                    .run_chunk(c, &mut frame)
                    .and_then(|v| cond_value(v, cond));
                if keep? {
                    kept.push(std::mem::replace(&mut frame.slots[0], Value::Nothing));
                }
            }
            return Ok(Value::List(kept));
        }
        // `$it` (et donc `.champ`) désigne l'élément : une seule portée pour
        // toute la liste, l'élément y est déplacé puis repris (aucune copie)
        self.scopes.push(Scope::from([(
            "it".to_string(),
            Var {
                value: Value::Nothing,
                mutable: false,
            },
        )]));
        let mut r = Ok(());
        for item in items {
            let scope = self.scopes.last_mut().unwrap();
            scope.0.truncate(1);
            scope.0[0].1.value = item;
            let keep = self.condition(cond, None);
            let item = std::mem::replace(
                &mut self.scopes.last_mut().unwrap().0[0].1.value,
                Value::Nothing,
            );
            match keep {
                Ok(true) => kept.push(item),
                Ok(false) => {}
                Err(e) => {
                    r = Err(e);
                    break;
                }
            }
        }
        self.scopes.pop();
        r?;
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
            if let Some(f) = self.functions.get(&c.name).cloned() {
                return self.call(&f, input, args, c.span);
            }
            if let Some(f) = builtins::lookup(&c.name) {
                // un texte qui contient un secret (sortie de `reveal`) rend
                // un secret : `upper`, `split`… ne le dévoilent pas (audit,
                // secrets-04)
                let tainted = matches!(&input, Value::String(t)
                    if matches!(crate::value::mask(t), std::borrow::Cow::Owned(_)));
                let out = f(self, input, args).map_err(|e| e.with_span(c.span))?;
                return Ok(if tainted { taint(out) } else { out });
            }
        }
        self.external(c, input, args, capture)
            .map_err(|e| e.with_span(c.span))
    }

    /// Appel d'une fonction `def`. Elle ne voit que ses paramètres, `$in`
    /// (l'entrée du pipeline) et les globales : pas les variables de l'appelant.
    fn call(&mut self, f: &FnDef, input: Value, args: Vec<BArg>, span: Span) -> Result<Value> {
        // la pile grandit si besoin : la récursion profonde (jusqu'à MAX_DEPTH)
        // reste sûre même sur un thread à petite pile (tests, bibliothèque)
        stacker::maybe_grow(256 * 1024, 4 * 1024 * 1024, || {
            self.call_inner(f, input, args, span)
        })
    }

    fn call_inner(
        &mut self,
        f: &FnDef,
        input: Value,
        args: Vec<BArg>,
        span: Span,
    ) -> Result<Value> {
        if self.depth >= MAX_DEPTH {
            return Err(VxsError::at(
                ErrorKind::Command,
                format!("récursion trop profonde (> {MAX_DEPTH} appels)"),
                span,
            ));
        }
        let mut scope = Scope(Vec::with_capacity(f.params.len() + 1));
        let mut pos: Vec<(Value, Span)> = Vec::with_capacity(args.len());
        let mut named: HashMap<String, (Value, Span)> = HashMap::new();
        let mut it = args.into_iter();
        while let Some(a) = it.next() {
            match a {
                BArg::Val(v, s) => pos.push((v, s)),
                BArg::Flag(name, s) => {
                    let Some(p) = f
                        .params
                        .iter()
                        .find(|p| p.flag && p.name == name.replace('-', "_"))
                    else {
                        let opts: Vec<String> = f
                            .params
                            .iter()
                            .filter(|p| p.flag)
                            .map(|p| format!("--{}", p.name))
                            .collect();
                        let known = if opts.is_empty() {
                            "aucune".to_string()
                        } else {
                            opts.join(", ")
                        };
                        return Err(VxsError::at(
                            ErrorKind::Syntax,
                            format!(
                                "`{}` ne connaît pas l'option --{name} (options : {known})",
                                f.name
                            ),
                            s,
                        ));
                    };
                    if p.is_switch() {
                        named.insert(p.name.clone(), (Value::Bool(true), s));
                    } else {
                        match it.next() {
                            Some(BArg::Val(v, vs)) => {
                                named.insert(p.name.clone(), (v, vs));
                            }
                            _ => {
                                return Err(VxsError::at(
                                    ErrorKind::Syntax,
                                    format!("--{name} attend une valeur"),
                                    s,
                                ))
                            }
                        }
                    }
                }
            }
        }
        let n_positional = f.params.iter().filter(|p| !p.flag).count();
        let required = f.params.iter().filter(|p| !p.flag && p.required()).count();
        if pos.len() < required || pos.len() > n_positional {
            let expected = if required == n_positional {
                format!("{required}")
            } else {
                format!("de {required} à {n_positional}")
            };
            return Err(VxsError::at(
                ErrorKind::Syntax,
                format!(
                    "`{}` attend {expected} argument(s), reçu {}",
                    f.name,
                    pos.len()
                ),
                span,
            ));
        }
        let mut pos = pos.into_iter();
        for p in &f.params {
            let given = if p.flag {
                named.remove(&p.name)
            } else {
                pos.next()
            };
            let v = match (given, &p.default) {
                (Some((v, s)), _) => {
                    coerce(p, self.expand_path_arg(p, v)).map_err(|e| e.with_span(s))?
                }
                (None, Some(d)) => {
                    let v = self.expr(d, None)?;
                    coerce(p, self.expand_path_arg(p, v)).map_err(|e| e.with_span(d.span))?
                }
                (None, None) if p.is_switch() => Value::Bool(false),
                (None, None) => Value::Nothing,
            };
            scope.insert(
                p.name.clone(),
                Var {
                    value: v,
                    mutable: false,
                },
            );
        }
        scope.insert(
            "in".into(),
            Var {
                value: input,
                mutable: false,
            },
        );

        // corps compilé (au premier appel, quand les fonctions qu'il appelle
        // sont connues) : les arguments vont directement dans les emplacements
        let chunk = vm::cached(&f.code, || {
            let names: Vec<&str> = f.params.iter().map(|p| p.name.as_str()).collect();
            vm::compile_fn(&names, &f.body, self.functions.keys().cloned().collect())
        });
        let r = match chunk.as_deref() {
            Some(c) if scope.0.len() == f.params.len() + 1 => {
                let mut frame = vm::Frame::new(c);
                for (slot, (_, var)) in frame.slots.iter_mut().zip(scope.0) {
                    *slot = var.value;
                }
                let saved = std::mem::replace(&mut self.scopes, vec![Scope::new()]);
                self.depth += 1;
                let r = self.run_chunk(c, &mut frame);
                self.depth -= 1;
                self.scopes = saved;
                r
            }
            _ => {
                let saved = std::mem::replace(&mut self.scopes, vec![scope]);
                self.depth += 1;
                let r = self.body_value(&f.body);
                self.depth -= 1;
                self.scopes = saved;
                r
            }
        };
        // erreur dans une fonction d'un module : la position est dans le
        // module ; on la montre, puis l'erreur pointe sur l'appel
        let r = match r {
            Err(e) if !e.kind.is_control() && e.span.is_some() => match self
                .fn_origin
                .get(&f.name)
                .and_then(|m| self.module_src.get(m).map(|src| (m, src)))
            {
                Some((m, src)) => {
                    let shown = e.render(src, &m.display().to_string());
                    let location = shown.split_once('\n').map_or("", |(_, rest)| rest);
                    Err(VxsError {
                        message: format!("{}\n{location}", e.message),
                        span: Some(span),
                        ..e
                    })
                }
                None => Err(e),
            },
            r => r,
        };
        match r {
            Err(e) if e.kind == ErrorKind::Return => {
                Ok(e.payload.map(|b| *b).unwrap_or(Value::Nothing))
            }
            Err(e) if matches!(e.kind, ErrorKind::Break | ErrorKind::Continue) => Err(VxsError {
                kind: ErrorKind::Syntax,
                message: format!("`{}` en dehors d'une boucle for ou while", e.kind.label()),
                payload: None,
                ..e
            }),
            r => r,
        }
    }

    /// Exécute un corps de fonction : la valeur de la dernière instruction
    /// (si c'est un pipeline) est renvoyée au lieu d'être affichée.
    fn body_value(&mut self, stmts: &[Stmt]) -> Result<Value> {
        let Some((last, init)) = stmts.split_last() else {
            return Ok(Value::Nothing);
        };
        self.block(init)?;
        self.last_value(last)
    }

    /// Valeur de la dernière instruction d'un bloc. Un `if` final donne la
    /// valeur de la branche exécutée : `def signe(x: int) { if $x < 0 { "-" } else { "+" } }`.
    fn last_value(&mut self, last: &Stmt) -> Result<Value> {
        match last {
            Stmt::Pipeline(p) => self.pipeline(p, true),
            // `let n = try { … } catch e { 0 }` : valeur du bloc qui a fini
            Stmt::Try {
                body,
                catch_var,
                handler,
                ..
            } => {
                self.scopes.push(Scope::new());
                let r = self.body_value(body);
                self.scopes.pop();
                match r {
                    Err(e) if !e.kind.is_control() => match handler {
                        Some(h) => {
                            let mut scope = Scope::new();
                            if let Some(v) = catch_var {
                                scope.insert(
                                    v.clone(),
                                    Var {
                                        value: error_record(&e),
                                        mutable: false,
                                    },
                                );
                            }
                            self.scopes.push(scope);
                            let r = self.body_value(h);
                            self.scopes.pop();
                            r
                        }
                        None => Ok(Value::Nothing),
                    },
                    r => r,
                }
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                let branch = if self.condition(cond, None)? {
                    Some(then)
                } else {
                    otherwise.as_ref()
                };
                match branch {
                    Some(b) => {
                        self.scopes.push(Scope::new());
                        let r = self.body_value(b);
                        self.scopes.pop();
                        r
                    }
                    None => Ok(Value::Nothing),
                }
            }
            s => self.stmt(s).map(|_| Value::Nothing),
        }
    }

    // ---- vérifications de permission (les refus sont journalisés) ----

    /// Un texte passé à un paramètre `path` devient un chemin comme s'il
    /// était écrit dans le script (`~` développé, relatif au dossier courant).
    fn expand_path_arg(&self, p: &Param, v: Value) -> Value {
        match (p.ty.as_deref(), v) {
            (Some("path"), Value::String(s)) => Value::Path(self.path_from(&s)),
            (_, v) => v,
        }
    }

    pub fn denied(&mut self, r: Result<()>) -> Result<()> {
        if let Err(e) = &r {
            if let Some(a) = &self.audit {
                a.denied(&e.message)?;
            }
        }
        r
    }
    pub fn check_read(&mut self, path: &Path) -> Result<()> {
        let r = self.policy.check_read(path);
        self.denied(r)
    }
    pub fn check_write(&mut self, path: &Path) -> Result<()> {
        let r = self.policy.check_write(path);
        self.denied(r)
    }
    pub fn check_exec(&mut self, program: &str) -> Result<()> {
        let r = self.policy.check_exec(program);
        self.denied(r)
    }

    /// Point unique des actions qui modifient le système.
    /// En dry-run : affiche `[DRY] action args` et ne fait rien.
    /// Sinon : journalise le début (si impossible, l'action est annulée),
    /// exécute, puis journalise le résultat.
    pub fn act(
        &mut self,
        action: &str,
        args: &[String],
        f: impl FnOnce(&mut Self) -> Result<Value>,
    ) -> Result<Value> {
        if self.dry_run {
            let shown: Vec<String> = std::iter::once(action.to_string())
                .chain(args.iter().map(|a| {
                    if a == "|" {
                        a.clone()
                    } else {
                        // masqué avant les apostrophes (audit, secrets-02)
                        quote(&crate::value::mask(a))
                    }
                }))
                .collect();
            self.emit(&format!("[DRY] {}", shown.join(" ")))?;
            return Ok(Value::Nothing);
        }
        let cwd = self.cwd.clone();
        let id = match &mut self.audit {
            Some(a) => Some(a.start(action, args, &cwd)?),
            None => None,
        };
        let r = f(self);
        if let (Some(a), Some(id)) = (&self.audit, id) {
            a.end(&id, r.as_ref().map(|_| ()))?;
        }
        r
    }

    fn external(
        &mut self,
        c: &Command,
        input: Value,
        args: Vec<BArg>,
        capture: bool,
    ) -> Result<Value> {
        self.check_exec(&c.name)?;
        let mut argv = Vec::with_capacity(args.len());
        for a in args {
            argv.push(match a {
                BArg::Val(v, span) => v.to_arg().map_err(|e| e.with_span(span))?,
                BArg::Flag(f, _) => format!("--{f}"),
            });
        }
        let stdin_text = input.to_stdin()?;
        let has_input = input != Value::Nothing;
        let name = c.name.clone();
        let mut logged = vec![name.clone()];
        logged.extend(argv.iter().cloned());
        let action = if self.dry_run { name.as_str() } else { "exec" }.to_string();
        let shown = if self.dry_run {
            &logged[1..]
        } else {
            &logged[..]
        };
        self.act(&action, shown, move |it| {
            it.spawn(&name, &argv, has_input.then_some(stdin_text), capture)
        })
    }

    /// Programme prêt à lancer : environnement filtré, confinement, mémoire.
    fn prepare_command(&self, program: &Path, argv: &[String]) -> Result<std::process::Command> {
        self.prepare_command_in(program, argv, None)
    }

    /// Comme [`prepare_command`] ; avec `group`, le programme est lancé au
    /// premier plan dans ce groupe de processus (contrôle des tâches).
    fn prepare_command_in(
        &self,
        program: &Path,
        argv: &[String],
        group: Option<i32>,
    ) -> Result<std::process::Command> {
        let mut cmd = std::process::Command::new(program);
        cmd.args(argv).current_dir(&self.cwd);
        // avant le confinement : ses `pre_exec` viennent ensuite
        if let Some(pgid) = group {
            crate::jobs::prepare(&mut cmd, pgid);
        }
        if !self.policy.is_unrestricted() {
            // environnement minimal : les secrets ne fuient pas vers les programmes
            cmd.env_clear();
            cmd.envs(std::env::vars().filter(|(k, _)| self.policy.env_allowed(k)));
        }
        if self.sandbox {
            sandbox::confine(&mut cmd, &self.policy, &self.cwd)?;
        }
        if let Some(limit) = self.policy.memory_limit() {
            sandbox::limit_memory(&mut cmd, limit);
        }
        Ok(cmd)
    }

    /// Lance un programme préparé par [`prepare_command`] ; sous Windows,
    /// il est enfermé dans son Job Object avant de démarrer.
    pub(crate) fn spawn_child(
        &self,
        cmd: &mut std::process::Command,
    ) -> std::io::Result<std::process::Child> {
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                // l'enfant a pu prendre le terminal avant d'échouer (commande
                // introuvable) : VXS le reprend, sinon le REPL se fermait
                crate::jobs::take_terminal();
                return Err(e);
            }
        };
        if self.sandbox {
            if let Err(e) = sandbox::after_spawn(&child, &self.policy) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::other(e.message));
            }
        }
        Ok(child)
    }

    fn program_path(&self, name: &str) -> PathBuf {
        if name.contains('/') {
            self.cwd.join(name)
        } else {
            PathBuf::from(name)
        }
    }

    /// Vrai si la commande lance un programme externe.
    fn is_external(&self, el: &Element) -> bool {
        match el {
            Element::Command(c) => {
                c.external
                    || (!self.functions.contains_key(&c.name)
                        && builtins::lookup(&c.name).is_none())
            }
            _ => false,
        }
    }

    /// `^a -> ^b -> ^c` : les programmes sont reliés directement par des
    /// tubes du système, sans tout garder en mémoire (flux continu,
    /// `tail -f` compris). Comme `set -o pipefail` : un échec de l'un
    /// d'eux est une erreur (sauf un programme arrêté parce que le suivant
    /// a fini de lire, ex. `^yes -> ^head`).
    fn external_chain(&mut self, cmds: &[&Command], input: Value, capture: bool) -> Result<Value> {
        let mut stages = Vec::new();
        for c in cmds {
            self.check_exec(&c.name).map_err(|e| e.with_span(c.span))?;
            let mut argv = Vec::new();
            for a in &c.args {
                argv.push(match a {
                    Arg::Positional(e) => {
                        let v = self.expr(e, None)?;
                        v.to_arg().map_err(|err| err.with_span(e.span))?
                    }
                    Arg::Flag { name, .. } => format!("--{name}"),
                });
            }
            stages.push((c.name.clone(), argv, c.span));
        }
        let stdin_text = input.to_stdin()?;
        let has_input = input != Value::Nothing;
        let mut logged: Vec<String> = Vec::new();
        for (i, (name, argv, _)) in stages.iter().enumerate() {
            if i > 0 {
                logged.push("|".into());
            }
            logged.push(name.clone());
            logged.extend(argv.iter().cloned());
        }
        let action = if self.dry_run {
            logged.remove(0)
        } else {
            "exec".to_string()
        };
        let span = cmds[0].span.to(cmds[cmds.len() - 1].span);
        self.act(&action, &logged, move |it| {
            it.spawn_chain(&stages, has_input.then_some(stdin_text), capture)
        })
        .map_err(|e| e.with_span(span))
    }

    fn spawn_chain(
        &mut self,
        stages: &[(String, Vec<String>, Span)],
        stdin: Option<String>,
        capture: bool,
    ) -> Result<Value> {
        let capture = capture || self.capture_external;
        // Ctrl-Z : seulement pour un programme au premier plan du REPL
        let jc = !capture && crate::jobs::enabled();
        let mut pgid = 0i32;
        let mut children: Vec<(String, std::process::Child, Span)> = Vec::new();
        let kill_all = |children: &mut Vec<(String, std::process::Child, Span)>| {
            for (_, c, _) in children.iter_mut() {
                let _ = c.kill();
                let _ = c.wait();
            }
        };
        let mut prev_out: Option<std::process::ChildStdout> = None;
        let n = stages.len();
        for (i, (name, argv, span)) in stages.iter().enumerate() {
            let mut cmd =
                self.prepare_command_in(&self.program_path(name), argv, jc.then_some(pgid))?;
            match prev_out.take() {
                Some(out) => {
                    cmd.stdin(Stdio::from(out));
                }
                None if stdin.is_some() => {
                    cmd.stdin(Stdio::piped());
                }
                None => {
                    cmd.stdin(Stdio::inherit());
                }
            }
            if i + 1 < n || capture {
                cmd.stdout(Stdio::piped());
            }
            let mut child = match self.spawn_child(&mut cmd) {
                Ok(c) => c,
                Err(e) => {
                    kill_all(&mut children);
                    let msg = if e.kind() == std::io::ErrorKind::NotFound {
                        self.not_found(name)
                    } else {
                        format!("impossible de lancer `{name}` : {e}")
                    };
                    return Err(VxsError::at(ErrorKind::Command, msg, *span));
                }
            };
            if jc {
                crate::jobs::set_group(child.id(), pgid);
                if pgid == 0 {
                    pgid = child.id() as i32;
                }
            }
            if i + 1 < n {
                prev_out = child.stdout.take();
            }
            children.push((name.clone(), child, *span));
        }
        let writer = stdin.map(|text| {
            let mut pipe = children[0].1.stdin.take().expect("stdin piped");
            std::thread::spawn(move || {
                let _ = pipe.write_all(text.as_bytes());
            })
        });
        let reader = children[n - 1].1.stdout.take().map(|mut out| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = std::io::Read::read_to_end(&mut out, &mut buf);
                buf
            })
        });
        let mut statuses: Vec<Option<std::process::ExitStatus>> = vec![None; n];
        let mut pause = Duration::from_micros(20);
        let mut interrupted = false;
        while statuses.iter().any(|s| s.is_none()) {
            for (i, (_, c, _)) in children.iter_mut().enumerate() {
                if statuses[i].is_none() {
                    statuses[i] = c
                        .try_wait()
                        .map_err(|e| VxsError::new(ErrorKind::Io, e.to_string()))?;
                }
            }
            if statuses.iter().all(|s| s.is_some()) {
                break;
            }
            if jc {
                let done: Vec<bool> = statuses.iter().map(|s| s.is_some()).collect();
                if crate::jobs::any_stopped(&children, &done) {
                    let label = stages
                        .iter()
                        .map(|(name, argv, _)| {
                            std::iter::once(name.clone())
                                .chain(argv.iter().cloned())
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .collect::<Vec<_>>()
                        .join(" -> ");
                    return Ok(crate::jobs::suspend(self, pgid, label, children));
                }
            }
            let timeout = self.deadline.is_some_and(|d| Instant::now() >= d);
            if INTERRUPTED.swap(false, Ordering::SeqCst) {
                interrupted = true;
            }
            if timeout || (interrupted && capture) {
                if jc {
                    crate::jobs::take_terminal();
                }
                kill_all(&mut children);
                return Err(if timeout {
                    VxsError::new(
                        ErrorKind::Timeout,
                        "programmes arrêtés : limite de temps de `time` (needs) dépassée",
                    )
                } else {
                    VxsError::new(ErrorKind::Interrupted, "interrompu (Ctrl-C)")
                });
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(5));
        }
        if let Some(w) = writer {
            let _ = w.join();
        }
        let stdout = reader
            .map(|r| r.join().unwrap_or_default())
            .unwrap_or_default();
        if jc {
            crate::jobs::take_terminal();
        }
        if interrupted || statuses.iter().flatten().any(crate::jobs::by_ctrl_c) {
            return Err(VxsError::new(ErrorKind::Interrupted, "interrompu (Ctrl-C)"));
        }
        for (i, ((name, _, span), st)) in children
            .iter()
            .map(|(a, _, c)| (a, (), c))
            .zip(statuses.iter())
            .enumerate()
        {
            let st = st.expect("terminé");
            if st.success() || (i + 1 < n && killed_by_sigpipe(&st)) {
                continue;
            }
            return Err(VxsError::program_failed(name, &st).with_span(*span));
        }
        if !capture {
            return Ok(Value::Nothing);
        }
        let mut s = String::from_utf8_lossy(&stdout).into_owned();
        if s.ends_with('\n') {
            s.pop();
        }
        Ok(Value::String(s))
    }

    fn spawn(
        &mut self,
        name: &str,
        argv: &[String],
        stdin: Option<String>,
        capture: bool,
    ) -> Result<Value> {
        let program = self.program_path(name);
        let capture = capture || self.capture_external;
        let jc = !capture && crate::jobs::enabled();
        let mut cmd = self.prepare_command_in(&program, argv, jc.then_some(0))?;
        cmd.stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::inherit()
        });
        if capture {
            cmd.stdout(Stdio::piped());
        }
        let mut child = self.spawn_child(&mut cmd).map_err(|e| {
            let msg = if e.kind() == std::io::ErrorKind::NotFound {
                self.not_found(name)
            } else {
                format!("impossible de lancer `{name}` : {e}")
            };
            VxsError::new(ErrorKind::Command, msg)
        })?;
        if jc {
            crate::jobs::set_group(child.id(), 0);
        }
        let writer = stdin.map(|text| {
            let mut pipe = child.stdin.take().expect("stdin piped");
            std::thread::spawn(move || {
                let _ = pipe.write_all(text.as_bytes());
            })
        });
        let reader = child.stdout.take().map(|mut out| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = std::io::Read::read_to_end(&mut out, &mut buf);
                buf
            })
        });
        // Attente active courte : permet Ctrl-C et la limite de temps.
        // Un programme interactif (sortie non capturée) reçoit lui-même le
        // Ctrl-C du terminal et décide quoi en faire (vim l'ignore, par ex.).
        // l'attente commence très courte (programmes rapides) puis s'allonge
        let mut pause = Duration::from_micros(20);
        let mut interrupted = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => {}
                Err(e) => return Err(VxsError::new(ErrorKind::Io, e.to_string())),
            }
            if jc && crate::jobs::any_stopped_one(&child) {
                let pgid = child.id() as i32;
                let label = std::iter::once(name.to_string())
                    .chain(argv.iter().cloned())
                    .collect::<Vec<_>>()
                    .join(" ");
                let children = vec![(name.to_string(), child, Span::new(0, 0))];
                return Ok(crate::jobs::suspend(self, pgid, label, children));
            }
            let timeout = self.deadline.is_some_and(|d| Instant::now() >= d);
            if INTERRUPTED.swap(false, Ordering::SeqCst) {
                interrupted = true;
            }
            if timeout || (interrupted && capture) {
                if jc {
                    crate::jobs::take_terminal();
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(if timeout {
                    VxsError::new(
                        ErrorKind::Timeout,
                        format!("`{name}` arrêté : limite de temps de `time` (needs) dépassée"),
                    )
                } else {
                    VxsError::new(
                        ErrorKind::Interrupted,
                        format!("`{name}` interrompu (Ctrl-C)"),
                    )
                });
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(5));
        };
        if jc {
            crate::jobs::take_terminal();
        }
        if (interrupted && !status.success()) || crate::jobs::by_ctrl_c(&status) {
            return Err(VxsError::new(
                ErrorKind::Interrupted,
                format!("`{name}` interrompu (Ctrl-C)"),
            ));
        }
        if let Some(w) = writer {
            let _ = w.join();
        }
        let stdout = reader
            .map(|r| r.join().unwrap_or_default())
            .unwrap_or_default();
        if !status.success() {
            return Err(VxsError::program_failed(name, &status));
        }
        if !capture {
            return Ok(Value::Nothing);
        }
        let mut s = String::from_utf8_lossy(&stdout).into_owned();
        if s.ends_with('\n') {
            s.pop();
        }
        Ok(Value::String(s))
    }

    pub fn lookup_var(&self, name: &str) -> Option<&Value> {
        self.scopes
            .iter()
            .rev()
            .find_map(|s| s.get(name))
            .map(|v| &v.value)
            .or_else(|| self.globals.get(name))
    }

    /// Définit une variable globale en lecture seule (ex. `$args`).
    pub fn set_var(&mut self, name: &str, value: Value) {
        self.globals.insert(name.to_string(), value);
    }

    /// Appelle une fonction `def` par son nom (ex. `prompt` du fichier de
    /// configuration). `None` si elle n'existe pas.
    pub fn call_function(&mut self, name: &str, args: Vec<Value>) -> Option<Result<Value>> {
        let f = self.functions.get(name).cloned()?;
        let args = args
            .into_iter()
            .map(|v| BArg::Val(v, Span::default()))
            .collect();
        Some(self.call(&f, Value::Nothing, args, f.span))
    }

    /// Noms des fonctions définies (pour la complétion du REPL).
    /// Noms des variables visibles (pour la complétion).
    pub fn var_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .scopes
            .iter()
            .flat_map(|s| s.0.iter().map(|(k, _)| k.clone()))
            .chain(self.globals.keys().cloned())
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// Champs connus des variables (record ou liste de records), pour
    /// compléter `$var.` dans le REPL.
    pub fn var_fields(&self) -> HashMap<String, Vec<String>> {
        let mut out = HashMap::new();
        for s in &self.scopes {
            for (k, v) in &s.0 {
                if let Some(f) = crate::complete::value_fields(&v.value) {
                    out.insert(k.clone(), f);
                }
            }
        }
        for (k, v) in &self.globals {
            if let Some(f) = crate::complete::value_fields(v) {
                out.entry(k.clone()).or_insert(f);
            }
        }
        out
    }

    pub fn function_names(&self) -> Vec<String> {
        self.functions.keys().cloned().collect()
    }

    pub fn path_from(&self, s: &str) -> PathBuf {
        permissions::expand(s, &self.cwd, &self.home)
    }

    pub fn expr(&mut self, e: &Expr, row: Option<&Value>) -> Result<Value> {
        let at = |err: VxsError| err.with_span(e.span);
        Ok(match &e.kind {
            ExprKind::Closure(def) => Value::Closure(self.make_closure(def)),
            ExprKind::Literal(l) => match l {
                Literal::Nothing => Value::Nothing,
                Literal::Bool(b) => Value::Bool(*b),
                Literal::Int(i) => Value::Int(*i),
                Literal::Float(f) => Value::Float(*f),
                Literal::Size(s) => Value::Size(*s),
                Literal::Duration(ms) => Value::Duration(*ms),
                Literal::String(s) => Value::String(s.clone()),
                Literal::Path(p) => self.path_literal(p),
            },
            ExprKind::Interp(parts) => {
                let mut s = String::new();
                let mut secret = false;
                for p in parts {
                    match p {
                        StrPart::Lit(l) => s.push_str(l),
                        StrPart::Code { .. } => unreachable!("transformé en Concat"),
                        StrPart::Var { name, path, span } => {
                            let mut v = self.var(name, *span)?;
                            for f in path {
                                v = v.get(f).map_err(|err| err.with_span(*span))?;
                            }
                            match &v {
                                // `"Bearer $jeton"` : le texte entier devient secret
                                Value::Secret(x) => {
                                    secret = true;
                                    s.push_str(x.expose());
                                }
                                v => s.push_str(&v.to_string()),
                            }
                        }
                    }
                }
                if secret {
                    Value::Secret(crate::value::Secret::derived(s))
                } else {
                    Value::String(s)
                }
            }
            ExprKind::Var(name) => self.var(name, e.span)?,
            ExprKind::Field(name) => match row {
                Some(r) => r.get(name).map_err(at)?,
                None => match self.lookup_var("it") {
                    Some(it) => it.get(name).map_err(at)?,
                    None => {
                        return Err(at(VxsError::new(
                            ErrorKind::Name,
                            format!(
                                "`.{name}` n'est utilisable que dans `where` ou un bloc `each`"
                            ),
                        )))
                    }
                },
            },
            ExprKind::Access(inner, field) => match &inner.kind {
                // `$x.champ` : lit le champ sans copier toute la variable
                ExprKind::Var(name) if self.lookup_var(name).is_some() => {
                    self.lookup_var(name).unwrap().get(field).map_err(at)?
                }
                _ => self.expr(inner, row)?.get(field).map_err(at)?,
            },
            ExprKind::List(items) => Value::List(
                items
                    .iter()
                    .map(|i| self.expr(i, row))
                    .collect::<Result<_>>()?,
            ),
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
                    (UnOp::Neg, Value::Int(i)) => {
                        Value::Int(i.checked_neg().ok_or_else(|| at(overflow()))?)
                    }
                    (UnOp::Neg, Value::Float(f)) => Value::Float(-f),
                    (op, v) => {
                        return Err(at(VxsError::new(
                            ErrorKind::Type,
                            format!("opérateur {op:?} impossible sur {}", v.type_name()),
                        )))
                    }
                }
            }
            ExprKind::If(stmt) => self.last_value(stmt)?,
            ExprKind::Concat(pieces) => {
                let mut s = String::new();
                let mut secret = false;
                for p in pieces {
                    match self.expr(p, row)? {
                        Value::Secret(x) => {
                            secret = true;
                            s.push_str(x.expose());
                        }
                        Value::String(t) => s.push_str(&t),
                        v => s.push_str(&v.to_string()),
                    }
                }
                if secret {
                    Value::Secret(crate::value::Secret::derived(s))
                } else {
                    Value::String(s)
                }
            }
            ExprKind::Try(inner) => match self.expr(inner, row) {
                Err(err) if !err.kind.is_control() => Value::Nothing,
                r => r?,
            },
            ExprKind::Binary(BinOp::Coalesce, l, r) => match self.expr(l, row) {
                Ok(Value::Nothing) => self.expr(r, row)?,
                Err(err) if !err.kind.is_control() => self.expr(r, row)?,
                v => v?,
            },
            ExprKind::Binary(op, l, r) => {
                let lv = self.expr(l, row)?;
                match op {
                    BinOp::And | BinOp::Or => {
                        let Value::Bool(lb) = lv else {
                            return Err(VxsError::at(
                                ErrorKind::Type,
                                format!("`and`/`or` attendent des bool, reçu {}", lv.type_name()),
                                l.span,
                            ));
                        };
                        if (*op == BinOp::And && !lb) || (*op == BinOp::Or && lb) {
                            return Ok(Value::Bool(lb));
                        }
                        match self.expr(r, row)? {
                            Value::Bool(b) => Value::Bool(b),
                            other => {
                                return Err(VxsError::at(
                                    ErrorKind::Type,
                                    format!(
                                        "`and`/`or` attendent des bool, reçu {}",
                                        other.type_name()
                                    ),
                                    r.span,
                                ))
                            }
                        }
                    }
                    _ => {
                        let rv = self.expr(r, row)?;
                        // cas le plus fréquent (boucles, compteurs) : deux entiers
                        if let (Value::Int(a), Value::Int(b)) = (&lv, &rv) {
                            let (a, b) = (*a, *b);
                            let fast = match op {
                                BinOp::Add => a.checked_add(b).map(Value::Int),
                                BinOp::Sub => a.checked_sub(b).map(Value::Int),
                                BinOp::Mul => a.checked_mul(b).map(Value::Int),
                                BinOp::Lt => Some(Value::Bool(a < b)),
                                BinOp::Le => Some(Value::Bool(a <= b)),
                                BinOp::Gt => Some(Value::Bool(a > b)),
                                BinOp::Ge => Some(Value::Bool(a >= b)),
                                BinOp::Eq => Some(Value::Bool(a == b)),
                                BinOp::Ne => Some(Value::Bool(a != b)),
                                _ => None,
                            };
                            if let Some(v) = fast {
                                return Ok(v);
                            }
                        }
                        let (lv, rv) = self.path_text(*op, lv, rv);
                        binary(*op, lv, rv).map_err(at)?
                    }
                }
            }
            // `(expr)` seul : pas de pipeline à monter
            ExprKind::Sub(p)
                if !p.optional
                    && p.elements.len() == 1
                    && matches!(p.elements[0], Element::Expr(_)) =>
            {
                let Element::Expr(inner) = &p.elements[0] else {
                    unreachable!()
                };
                self.expr(inner, None)?
            }
            ExprKind::Sub(p) => {
                self.scopes.push(Scope::new());
                let r = self.pipeline(p, true);
                self.scopes.pop();
                r?
            }
        })
    }

    /// `$nom = v` sur une variable existante et modifiable.
    fn assign(&mut self, name: &str, v: Value, span: Span) -> Result<()> {
        let frozen = self.frozen_scopes;
        if let Some(i) = self.scopes.iter().rposition(|s| s.contains_key(name)) {
            if i < frozen {
                return Err(VxsError::at(
                    ErrorKind::Name,
                    format!("`{name}` ne peut pas être modifiée dans `each --parallel` : renvoyez plutôt une valeur depuis le bloc"),
                    span,
                ));
            }
        }
        let var = self
            .scopes
            .iter_mut()
            .rev()
            .find_map(|s| s.get_mut(name))
            .ok_or_else(|| {
                VxsError::at(
                    ErrorKind::Name,
                    format!("variable `{name}` inconnue (utilisez `let`)"),
                    span,
                )
            })?;
        if !var.mutable {
            return Err(VxsError::at(
                ErrorKind::Name,
                format!("`{name}` n'est pas modifiable (déclarez-la avec `let mut`)"),
                span,
            ));
        }
        var.value = v;
        Ok(())
    }

    /// Valeur d'un chemin écrit dans le script.
    fn path_literal(&self, p: &str) -> Value {
        let mut path = self.path_from(p);
        // la barre finale compte pour certains programmes
        // (`rsync docs/` copie le contenu, `rsync docs` le dossier)
        if p.len() > 1 && p.ends_with(['/', '\\']) {
            path.push("");
        }
        Value::Path(path)
    }

    fn var(&self, name: &str, span: Span) -> Result<Value> {
        self.lookup_var(name).cloned().ok_or_else(|| {
            let names = self.var_names();
            let hint = crate::suggest::hint(name, &names, "$");
            VxsError::at(
                ErrorKind::Name,
                format!("variable `${name}` inconnue{hint}"),
                span,
            )
        })
    }

    /// Message pour un programme introuvable, avec une suggestion.
    pub(crate) fn not_found(&self, name: &str) -> String {
        // sous-commandes de l'exécutable, pas du langage
        if matches!(
            name,
            "undo"
                | "check"
                | "trust"
                | "untrust"
                | "trusted"
                | "build"
                | "convert"
                | "ide"
                | "chsh"
        ) {
            return format!(
                "commande introuvable : `{name}` — c'est une commande de l'exécutable : !vxs {name} …"
            );
        }
        format!(
            "commande introuvable : `{name}`{}",
            crate::suggest::command_hint(name, &self.function_names())
        )
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }
}

/// L'erreur attrapée par `catch err` : `{kind, message}`.
/// Une condition doit donner un bool.
fn cond_value(v: Value, e: &Expr) -> Result<bool> {
    match v {
        Value::Bool(b) => Ok(b),
        other => Err(VxsError::at(
            ErrorKind::Type,
            format!(
                "une condition doit être un bool, reçu {}",
                other.type_name()
            ),
            e.span,
        )),
    }
}

fn error_record(e: &VxsError) -> Value {
    let mut fields = vec![
        ("kind".into(), Value::String(e.kind.label().into())),
        ("message".into(), Value::String(e.message.clone())),
    ];
    // détails pour décider sans lire le message : `program`/`code` d'un
    // programme, `status`/`url`/`body` d'une requête http, `path` d'un fichier
    if let Some(p) = &e.payload {
        if let Value::Record(extra) = &**p {
            fields.extend(extra.iter().cloned());
        }
    }
    Value::Record(fields)
}

/// Vérifie le type d'un paramètre ; une chaîne est acceptée là où un chemin
/// est attendu.
/// Position d'une instruction (pour les messages d'erreur).
fn stmt_span(s: &Stmt) -> Option<Span> {
    Some(match s {
        Stmt::Let { span, .. }
        | Stmt::Assign { span, .. }
        | Stmt::If { span, .. }
        | Stmt::For { span, .. }
        | Stmt::While { span, .. }
        | Stmt::Break { span }
        | Stmt::Continue { span } => *span,
        Stmt::Try { span, .. } | Stmt::Return { span, .. } | Stmt::Use { span, .. } => *span,
        Stmt::Def(f) => f.span,
        Stmt::Pipeline(p) => p.span,
    })
}

fn coerce(p: &Param, v: Value) -> Result<Value> {
    let Some(ty) = p.ty.as_deref() else {
        return Ok(v);
    };
    if ty == "any" || ty == v.type_name() {
        return Ok(v);
    }
    match (ty, v) {
        ("path", Value::String(s)) => Ok(Value::Path(PathBuf::from(s))),
        ("secret", Value::String(s)) => Ok(Value::Secret(crate::value::Secret::new(s))),
        ("float", Value::Int(i)) => Ok(Value::Float(i as f64)),
        (_, v) => Err(VxsError::new(
            ErrorKind::Type,
            format!(
                "le paramètre `{}` attend {ty}, reçu {}",
                p.name,
                v.type_name()
            ),
        )),
    }
}

fn overflow() -> VxsError {
    VxsError::new(ErrorKind::Type, "dépassement de capacité entière")
}

/// Division entière arrondie vers le bas (`-7 // 2` = -4).
fn floor_div(a: i64, b: i64) -> Option<i64> {
    let q = a.checked_div(b)?;
    Some(if (a % b != 0) && ((a < 0) != (b < 0)) {
        q - 1
    } else {
        q
    })
}

/// `==` et `!=` : deux types différents ne se comparent pas en silence
/// (`"5" == 5` est une erreur) ; `null` se compare à tout, les nombres
/// entre eux, un texte avec un chemin ou un secret.
fn comparable<'a>(l: &'a Value, r: &Value) -> Result<&'a Value> {
    use Value::*;
    let ok = l.type_name() == r.type_name()
        || matches!(
            (l, r),
            (Nothing, _)
                | (_, Nothing)
                | (Int(_), Float(_))
                | (Float(_), Int(_))
                | (String(_), Path(_) | Secret(_))
                | (Path(_) | Secret(_), String(_))
        );
    if ok {
        return Ok(l);
    }
    let hint = match (l, r) {
        (String(_), Int(_)) | (Int(_), String(_)) => " ; convertissez d'abord avec `into int`",
        (String(_), Float(_)) | (Float(_), String(_)) => {
            " ; convertissez d'abord avec `into float`"
        }
        _ => "",
    };
    Err(VxsError::new(
        ErrorKind::Type,
        format!(
            "impossible de comparer {} et {}{hint}",
            l.type_name(),
            r.type_name()
        ),
    ))
}

fn binary(op: BinOp, l: Value, r: Value) -> Result<Value> {
    use Value::*;
    if op == BinOp::In {
        return Ok(Bool(match (&l, &r) {
            (_, List(items)) => items.iter().any(|i| i.equals(&l)),
            (String(a), String(b)) => b.contains(a.as_str()),
            (String(k), Record(f)) => f.iter().any(|(n, _)| n == k),
            _ => {
                return Err(VxsError::new(
                    ErrorKind::Type,
                    format!(
                        "`in` attend une liste, un texte ou un record à droite, reçu {}",
                        r.type_name()
                    ),
                ))
            }
        }));
    }
    let type_err = |l: &Value, r: &Value| {
        VxsError::new(
            ErrorKind::Type,
            format!(
                "opération {op:?} impossible entre {} et {}",
                l.type_name(),
                r.type_name()
            ),
        )
    };
    Ok(match op {
        BinOp::Eq => Bool(comparable(&l, &r)?.equals(&r)),
        BinOp::Ne => Bool(!comparable(&l, &r)?.equals(&r)),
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
            // un texte construit avec un secret est un secret
            (Secret(a), Secret(b)) => Secret(crate::value::Secret::derived(format!(
                "{}{}",
                a.expose(),
                b.expose()
            ))),
            (Secret(a), String(b)) => {
                Secret(crate::value::Secret::derived(format!("{}{b}", a.expose())))
            }
            (String(a), Secret(b)) => {
                Secret(crate::value::Secret::derived(format!("{a}{}", b.expose())))
            }
            (List(a), List(b)) => List(a.iter().chain(b).cloned().collect()),
            (Path(a), String(b)) => Path(permissions::normalize(&a.join(b))),
            (Duration(a), Duration(b)) => Duration(a.checked_add(*b).ok_or_else(overflow)?),
            (Date(d), Duration(ms)) | (Duration(ms), Date(d)) => Date(d + ms.div_euclid(1000)),
            _ => return Err(type_err(&l, &r)),
        },
        BinOp::Sub => match (&l, &r) {
            (Int(a), Int(b)) => Int(a.checked_sub(*b).ok_or_else(overflow)?),
            (Size(a), Size(b)) => Size(a.checked_sub(*b).ok_or_else(overflow)?),
            (Float(a), Float(b)) => Float(a - b),
            (Int(a), Float(b)) => Float(*a as f64 - b),
            (Float(a), Int(b)) => Float(a - *b as f64),
            (Duration(a), Duration(b)) => Duration(a.checked_sub(*b).ok_or_else(overflow)?),
            (Date(d), Duration(ms)) => Date(d - ms.div_euclid(1000)),
            (Date(a), Date(b)) => Duration((a - b) * 1000),
            _ => return Err(type_err(&l, &r)),
        },
        BinOp::Mul => match (&l, &r) {
            (Int(a), Int(b)) => Int(a.checked_mul(*b).ok_or_else(overflow)?),
            (Size(a), Int(b)) | (Int(b), Size(a)) if *b >= 0 => {
                Size(a.checked_mul(*b as u64).ok_or_else(overflow)?)
            }
            (Float(a), Float(b)) => Float(a * b),
            (Int(a), Float(b)) | (Float(b), Int(a)) => Float(*a as f64 * b),
            (Duration(a), Int(b)) | (Int(b), Duration(a)) => {
                Duration(a.checked_mul(*b).ok_or_else(overflow)?)
            }
            _ => return Err(type_err(&l, &r)),
        },
        BinOp::Div => match (&l, &r) {
            (_, Int(0)) => return Err(VxsError::new(ErrorKind::Type, "division par zéro")),
            (_, Float(z)) if *z == 0.0 => {
                return Err(VxsError::new(ErrorKind::Type, "division par zéro"))
            }
            // résultat exact : 7 / 2 = 3.5 (`//` pour la division entière)
            (Int(a), Int(b)) => Float(*a as f64 / *b as f64),
            (Size(a), Int(b)) if *b > 0 => Size(a / *b as u64),
            (Size(a), Size(b)) if *b > 0 => Float(*a as f64 / *b as f64),
            (Duration(a), Int(b)) => Duration(a / b),
            (Float(a), Float(b)) => Float(a / b),
            (Int(a), Float(b)) => Float(*a as f64 / b),
            (Float(a), Int(b)) => Float(a / *b as f64),
            _ => return Err(type_err(&l, &r)),
        },
        BinOp::IntDiv => match (&l, &r) {
            (_, Int(0)) => return Err(VxsError::new(ErrorKind::Type, "division par zéro")),
            (_, Float(z)) if *z == 0.0 => {
                return Err(VxsError::new(ErrorKind::Type, "division par zéro"))
            }
            (Int(a), Int(b)) => Int(floor_div(*a, *b).ok_or_else(overflow)?),
            (Size(a), Int(b)) if *b > 0 => Size(a / *b as u64),
            (Size(a), Size(b)) if *b > 0 => Int((a / b) as i64),
            (Float(a), Float(b)) => Float((a / b).floor()),
            (Int(a), Float(b)) => Float((*a as f64 / b).floor()),
            (Float(a), Int(b)) => Float((a / *b as f64).floor()),
            _ => return Err(type_err(&l, &r)),
        },
        BinOp::Rem => match (&l, &r) {
            (_, Int(0)) => return Err(VxsError::new(ErrorKind::Type, "division par zéro")),
            (Int(a), Int(b)) => Int(a.checked_rem_euclid(*b).ok_or_else(overflow)?),
            (Float(a), Float(b)) => Float(a.rem_euclid(*b)),
            (Int(a), Float(b)) => Float((*a as f64).rem_euclid(*b)),
            (Float(a), Int(b)) => Float(a.rem_euclid(*b as f64)),
            _ => return Err(type_err(&l, &r)),
        },
        BinOp::And | BinOp::Or | BinOp::Coalesce => unreachable!("géré avec court-circuit"),
        BinOp::In => unreachable!("traité plus haut"),
    })
}

/// Affichage d'un argument pour le dry-run, sans ambiguïté.
pub fn quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || "-_./~=:@+%,".contains(c))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// Tampon de sortie d'une tâche parallèle.
#[derive(Clone, Default)]
struct SharedBuf(Arc<std::sync::Mutex<Vec<u8>>>);
impl Write for SharedBuf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Programme arrêté parce que le suivant a cessé de lire (SIGPIPE).
pub(crate) fn killed_by_sigpipe(st: &std::process::ExitStatus) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        st.signal() == Some(13)
    }
    #[cfg(not(unix))]
    {
        let _ = st;
        false
    }
}

/// Transforme en secrets les textes d'un résultat calculé à partir d'un secret.
fn taint(v: Value) -> Value {
    match v {
        Value::String(t) => Value::Secret(crate::value::Secret::new(t)),
        Value::List(items) => Value::List(items.into_iter().map(taint).collect()),
        other => other,
    }
}

/// Erreur interne qui porte `break` ou `continue` jusqu'à la boucle.
#[cold]
#[inline(never)]
fn loop_control(kind: ErrorKind, span: Span) -> VxsError {
    VxsError::at(kind, kind.label(), span)
}
