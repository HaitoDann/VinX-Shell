//! Pipelines en flux : les valeurs circulent élément par élément.
//!
//! Une [`Source`] produit les éléments à la demande (`next`). Les étapes
//! `where`, `each`, `first`, `length`, `sum` et la boucle `for` les
//! consomment une à une : `open gros.log -> lines -> where … -> first 10`
//! s'arrête dès le dixième résultat, avec une mémoire constante.
//!
//! Une commande qui ne sait pas lire un flux (`sort`, `group-by`…) reçoit
//! la liste complète : le flux est alors « matérialisé ». Le résultat est
//! toujours identique à celui d'une liste.

use super::{Interpreter, Scope, Var, INTERRUPTED};
use crate::ast::{Expr, Pipeline, Stmt};
use crate::error::{ErrorKind, Result, Span, VxsError};
use crate::value::Value;
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Producteur d'éléments à la demande.
pub(crate) trait Source {
    /// Élément suivant ; `None` à la fin. Après une erreur, le flux s'arrête.
    fn next(&mut self, it: &mut Interpreter) -> Option<Result<Value>>;
    /// Valeur du flux matérialisé quand il ne produit rien. Une liste vide,
    /// sauf `each` qui a reçu des éléments sans rien renvoyer (`null`).
    fn empty_value(&self) -> Value {
        Value::List(vec![])
    }
    /// Contrôle avant matérialisation (ex. `range` trop grand en mémoire).
    fn collect_check(&self) -> Result<()> {
        Ok(())
    }
    /// Vrai si produire des éléments d'avance ne change rien d'observable
    /// (ni affichage, ni variable extérieure lue ou modifiée, ni programme).
    fn pure(&self) -> bool {
        false
    }
    /// Ajoute jusqu'à `max` éléments à `out` (par lots : moins d'appels).
    /// Une source qui n'est pas [`pure`](Source::pure) les produit un par un.
    fn fill(&mut self, it: &mut Interpreter, out: &mut Vec<Value>, max: usize) -> Fill {
        default_fill(self, it, out, max)
    }
}

/// Fin d'un lot.
pub(crate) enum Fill {
    More,
    Done,
    Err(VxsError),
}

/// Taille d'un lot.
const BATCH: usize = 4096;

/// Remplissage élément par élément.
fn default_fill(
    s: &mut (impl Source + ?Sized),
    it: &mut Interpreter,
    out: &mut Vec<Value>,
    max: usize,
) -> Fill {
    for _ in 0..max {
        match s.next(it) {
            Some(Ok(v)) => out.push(v),
            Some(Err(e)) => return Fill::Err(e),
            None => return Fill::Done,
        }
    }
    Fill::More
}

pub(crate) type BoxSource<'a> = Box<dyn Source + 'a>;

/// Ce qui circule entre deux étapes d'un pipeline.
pub(crate) enum Flow<'a> {
    Val(Value),
    Stream(BoxSource<'a>),
}

/// Nombre maximal d'éléments d'un `range` gardé en mémoire.
pub(crate) const RANGE_LIMIT: i64 = 50_000_000;

impl Interpreter {
    /// Matérialise un flux : liste complète (ou `empty_value`).
    pub(crate) fn collect(&mut self, mut s: BoxSource<'_>) -> Result<Value> {
        s.collect_check()?;
        let mut out = Vec::new();
        loop {
            match s.fill(self, &mut out, BATCH) {
                Fill::More => {}
                Fill::Done => break,
                Fill::Err(e) => return Err(e),
            }
        }
        Ok(if out.is_empty() {
            s.empty_value()
        } else {
            Value::List(out)
        })
    }

    pub(crate) fn materialize(&mut self, f: Flow<'_>) -> Result<Value> {
        match f {
            Flow::Val(v) => Ok(v),
            Flow::Stream(s) => self.collect(s),
        }
    }

    /// Affiche un résultat de pipeline. Un flux de valeurs simples est
    /// affiché au fur et à mesure ; un tableau (records) est affiché entier,
    /// pour aligner ses colonnes.
    pub(crate) fn display(&mut self, f: Flow<'_>) -> Result<()> {
        let mut s = match f {
            Flow::Val(Value::List(rows)) if self.pager && crate::pager::wanted(&rows) => {
                let table = crate::value::render_table_wide(&rows);
                return crate::pager::show(&table)
                    .map_err(|e| VxsError::new(ErrorKind::Io, e.to_string()));
            }
            Flow::Val(v) => {
                let text = v.render();
                if !text.is_empty() {
                    self.emit(&text)?;
                }
                return Ok(());
            }
            Flow::Stream(s) => s,
        };
        let first = match s.next(self) {
            None => return self.display(Flow::Val(s.empty_value())),
            Some(v) => v?,
        };
        if matches!(first, Value::Record(_)) {
            let mut all = vec![first];
            while let Some(v) = s.next(self) {
                all.push(v?);
            }
            return self.display(Flow::Val(Value::List(all)));
        }
        // une liste d'un seul élément vide n'affiche rien (comme avant)
        let second = match s.next(self) {
            None => return self.display(Flow::Val(Value::List(vec![first]))),
            Some(v) => v?,
        };
        self.emit(&first.to_string())?;
        self.emit(&second.to_string())?;
        while let Some(v) = s.next(self) {
            let v = v?;
            self.emit(&v.to_string())?;
        }
        Ok(())
    }

    /// Exécute `f` avec seulement les portées `..base` visibles (un flux
    /// créé à ce niveau ne voit pas les variables ajoutées depuis, comme la
    /// variable d'une boucle `for`).
    pub(crate) fn at_depth<T>(&mut self, base: usize, f: impl FnOnce(&mut Self) -> T) -> T {
        if self.scopes.len() <= base {
            return f(self);
        }
        let extra = self.scopes.split_off(base);
        let r = f(self);
        self.scopes.extend(extra);
        r
    }

    /// Corps d'un tour de `each` : valeur de la dernière instruction.
    pub(crate) fn each_body(&mut self, body: &[Stmt]) -> Result<Value> {
        let Some((last, rest)) = body.split_last() else {
            return Ok(Value::Nothing);
        };
        let r = (|| {
            for s in rest {
                self.stmt(s)?;
            }
            self.last_value(last)
        })();
        // `each` n'est pas une boucle pour break/continue : erreur claire
        r.map_err(|e| match e.kind {
            ErrorKind::Break | ErrorKind::Continue => VxsError {
                kind: ErrorKind::Syntax,
                message: format!(
                    "`{}` dans `each` : utilisez `for x in …` pour pouvoir sortir de la boucle",
                    e.kind.label()
                ),
                ..e
            },
            _ => e,
        })
    }

    /// Boucle `for` sur un flux : un élément à la fois.
    pub(crate) fn for_stream(
        &mut self,
        var: &str,
        mut src: BoxSource<'_>,
        body: &[Stmt],
        iter_span: Span,
        chunk: Option<&super::vm::Chunk>,
    ) -> Result<()> {
        let base = self.scopes.len();
        if let Some(c) = chunk {
            let mut frame = super::vm::Frame::new(c);
            let mut seen = false;
            loop {
                self.checkpoint()?;
                let Some(item) = src.next(self) else { break };
                seen = true;
                frame.slots[0] = item?;
                self.run_chunk(c, &mut frame)?;
            }
            return self.for_end(seen, &mut src, iter_span);
        }
        self.scopes.push(Scope::from([(
            var.to_string(),
            Var {
                value: Value::Nothing,
                mutable: false,
            },
        )]));
        let mut seen = false;
        let r = (|| -> Result<()> {
            loop {
                self.checkpoint()?;
                let item = match self.at_depth(base, |it| src.next(it)) {
                    None => break,
                    Some(v) => v?,
                };
                seen = true;
                let scope = self.scopes.last_mut().unwrap();
                scope.0.truncate(1);
                scope.0[0].1.value = item;
                match self.block(body) {
                    Err(e) if e.kind == ErrorKind::Break => return Err(e),
                    Err(e) if e.kind == ErrorKind::Continue => {}
                    r => r?,
                }
            }
            Ok(())
        })();
        self.scopes.pop();
        match r {
            // `break` : le flux est abandonné (le programme qui l'alimente est arrêté)
            Err(e) if e.kind == ErrorKind::Break => return Ok(()),
            r => r?,
        }
        self.for_end(seen, &mut src, iter_span)
    }

    fn for_end(&mut self, seen: bool, src: &mut BoxSource<'_>, iter_span: Span) -> Result<()> {
        if !seen {
            let v = src.empty_value();
            if !matches!(v, Value::List(_)) {
                return Err(VxsError::at(
                    ErrorKind::Type,
                    format!(
                        "`for` attend une liste, reçu {} (pour du texte, utilisez `| lines`)",
                        v.type_name()
                    ),
                    iter_span,
                ));
            }
        }
        Ok(())
    }

    /// `first` sur un flux : sans n, le premier élément (le reste n'est
    /// jamais produit) ; avec n, un flux limité à n éléments.
    pub(crate) fn first_stream<'a>(
        &mut self,
        mut src: BoxSource<'a>,
        n: Option<usize>,
        span: Span,
    ) -> Result<Flow<'a>> {
        match n {
            None => match src.next(self) {
                Some(v) => Ok(Flow::Val(v?)),
                None => match src.empty_value() {
                    Value::List(_) => Ok(Flow::Val(Value::Nothing)),
                    v => Err(VxsError::at(
                        ErrorKind::Type,
                        format!("`first` attend une liste en entrée, reçu {}", v.type_name()),
                        span,
                    )),
                },
            },
            Some(n) => Ok(Flow::Stream(Box::new(Take {
                inner: src,
                left: n,
                any: false,
                span,
            }))),
        }
    }

    /// Commande qui consomme un flux sans le garder (`length`, `sum`) :
    /// sur un flux vide, la commande habituelle reçoit la valeur vide.
    pub(crate) fn count_stream(&mut self, mut src: BoxSource<'_>) -> Result<Option<i64>> {
        let mut n = 0i64;
        while let Some(v) = src.next(self) {
            v?;
            n += 1;
        }
        if n == 0 && !matches!(src.empty_value(), Value::List(_)) {
            return Ok(None);
        }
        Ok(Some(n))
    }
}

// ---------------------------------------------------------------- étapes

/// `where` paresseux.
pub(crate) struct Where<'a> {
    pub inner: BoxSource<'a>,
    pub cond: &'a Expr,
    pub span: Span,
    pub scope: Option<Scope>,
    pub any: bool,
    pub chunk: Option<std::sync::Arc<super::vm::Chunk>>,
    pub frame: Option<super::vm::Frame>,
    /// Lot reçu de la source (mode par lots).
    pub buf: Vec<Value>,
}

impl Source for Where<'_> {
    fn next(&mut self, it: &mut Interpreter) -> Option<Result<Value>> {
        loop {
            let item = match self.inner.next(it) {
                Some(Ok(v)) => v,
                Some(Err(e)) => return Some(Err(e)),
                None => {
                    if !self.any {
                        self.any = true;
                        let v = self.inner.empty_value();
                        if !matches!(v, Value::List(_)) {
                            return Some(
                                it.filter(v, self.cond, self.span, None)
                                    .map(|_| Value::Nothing),
                            );
                        }
                    }
                    return None;
                }
            };
            self.any = true;
            if let (Some(c), Some(f)) = (&self.chunk, &mut self.frame) {
                f.slots[0] = item;
                let keep = it
                    .run_chunk(c, f)
                    .and_then(|v| super::cond_value(v, self.cond));
                match keep {
                    Ok(true) => {
                        return Some(Ok(std::mem::replace(&mut f.slots[0], Value::Nothing)))
                    }
                    Ok(false) => continue,
                    Err(e) => return Some(Err(e)),
                }
            }
            let mut scope = self.scope.take().unwrap_or_else(|| {
                Scope::from([(
                    "it".to_string(),
                    Var {
                        value: Value::Nothing,
                        mutable: false,
                    },
                )])
            });
            scope.0.truncate(1);
            scope.0[0].1.value = item;
            it.scopes.push(scope);
            let keep = it.condition(self.cond, None);
            let mut scope = it.scopes.pop().unwrap();
            let item = std::mem::replace(&mut scope.0[0].1.value, Value::Nothing);
            self.scope = Some(scope);
            match keep {
                Ok(true) => return Some(Ok(item)),
                Ok(false) => {}
                Err(e) => return Some(Err(e)),
            }
        }
    }
    fn pure(&self) -> bool {
        self.chunk.as_ref().is_some_and(|c| c.local) && self.inner.pure()
    }
    fn fill(&mut self, it: &mut Interpreter, out: &mut Vec<Value>, max: usize) -> Fill {
        if !self.pure() {
            return default_fill(self, it, out, max);
        }
        let (Some(c), Some(f)) = (&self.chunk, &mut self.frame) else {
            unreachable!()
        };
        let end = self.inner.fill(it, &mut self.buf, max);
        let start = out.len();
        for item in self.buf.drain(..) {
            self.any = true;
            f.slots[0] = item;
            let keep = it
                .run_chunk(c, f)
                .and_then(|v| super::cond_value(v, self.cond));
            match keep {
                Ok(true) => out.push(std::mem::replace(&mut f.slots[0], Value::Nothing)),
                Ok(false) => {}
                Err(e) => return Fill::Err(e),
            }
        }
        match end {
            // rien reçu du tout : le contrôle de fin habituel (`next`)
            Fill::Done if !self.any => default_fill(self, it, out, max),
            Fill::More if out.len() == start => self.fill(it, out, max),
            end => end,
        }
    }
}

/// `each` paresseux (sans `--parallel`).
pub(crate) struct Each<'a> {
    pub inner: BoxSource<'a>,
    pub var: &'a str,
    pub body: &'a [Stmt],
    pub scope: Option<Scope>,
    /// Au moins un élément reçu.
    pub saw: bool,
    pub chunk: Option<std::sync::Arc<super::vm::Chunk>>,
    pub frame: Option<super::vm::Frame>,
    /// Lot reçu de la source (mode par lots).
    pub buf: Vec<Value>,
}

impl Source for Each<'_> {
    fn next(&mut self, it: &mut Interpreter) -> Option<Result<Value>> {
        loop {
            let item = match self.inner.next(it)? {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            self.saw = true;
            if let Err(e) = it.checkpoint() {
                return Some(Err(e));
            }
            if let (Some(c), Some(f)) = (&self.chunk, &mut self.frame) {
                f.slots[0] = item;
                match it.run_chunk(c, f) {
                    Ok(Value::Nothing) => continue,
                    r => return Some(r),
                }
            }
            let mut scope = self.scope.take().unwrap_or_else(|| {
                Scope::from([(
                    self.var.to_string(),
                    Var {
                        value: Value::Nothing,
                        mutable: false,
                    },
                )])
            });
            scope.0.truncate(1);
            scope.0[0].1.value = item;
            it.scopes.push(scope);
            let r = it.each_body(self.body);
            self.scope = it.scopes.pop();
            match r {
                Ok(Value::Nothing) => {}
                Ok(v) => return Some(Ok(v)),
                Err(e) => return Some(Err(e)),
            }
        }
    }
    fn empty_value(&self) -> Value {
        if self.saw {
            Value::Nothing
        } else {
            Value::List(vec![])
        }
    }
    fn pure(&self) -> bool {
        self.chunk.as_ref().is_some_and(|c| c.local) && self.inner.pure()
    }
    fn fill(&mut self, it: &mut Interpreter, out: &mut Vec<Value>, max: usize) -> Fill {
        if !self.pure() {
            return default_fill(self, it, out, max);
        }
        let (Some(c), Some(f)) = (&self.chunk, &mut self.frame) else {
            unreachable!()
        };
        let end = self.inner.fill(it, &mut self.buf, max);
        let start = out.len();
        for item in self.buf.drain(..) {
            self.saw = true;
            if let Err(e) = it.checkpoint() {
                return Fill::Err(e);
            }
            f.slots[0] = item;
            match it.run_chunk(c, f) {
                Ok(Value::Nothing) => {}
                Ok(v) => out.push(v),
                Err(e) => return Fill::Err(e),
            }
        }
        match end {
            // tout filtré : le lot suivant
            Fill::More if out.len() == start => self.fill(it, out, max),
            end => end,
        }
    }
    fn collect_check(&self) -> Result<()> {
        self.inner.collect_check()
    }
}

/// `first n` paresseux : s'arrête après n éléments.
pub(crate) struct Take<'a> {
    pub inner: BoxSource<'a>,
    pub left: usize,
    pub any: bool,
    /// Position de `first`, pour l'erreur « attend une liste ».
    pub span: Span,
}

impl Source for Take<'_> {
    fn next(&mut self, it: &mut Interpreter) -> Option<Result<Value>> {
        if self.left == 0 {
            return None;
        }
        match self.inner.next(it) {
            Some(v) => {
                self.any = true;
                self.left -= 1;
                Some(v)
            }
            None => {
                if !self.any {
                    self.any = true;
                    let v = self.inner.empty_value();
                    if !matches!(v, Value::List(_)) {
                        return Some(Err(VxsError::at(
                            ErrorKind::Type,
                            format!("`first` attend une liste en entrée, reçu {}", v.type_name()),
                            self.span,
                        )));
                    }
                }
                None
            }
        }
    }
}

// ----------------------------------------------------------- producteurs

/// `range a b [pas]`.
pub(crate) struct Range {
    pub cur: i64,
    pub end: i64,
    pub step: i64,
    pub done: bool,
    pub span: Span,
    pub count: u32,
}

impl Source for Range {
    fn next(&mut self, it: &mut Interpreter) -> Option<Result<Value>> {
        if self.done || self.cur > self.end {
            return None;
        }
        // un range peut être immense : Ctrl-C et `time` restent vérifiés
        self.count = self.count.wrapping_add(1);
        if self.count.is_multiple_of(4096) {
            if let Err(e) = it.checkpoint() {
                self.done = true;
                return Some(Err(e));
            }
        }
        let v = self.cur;
        match self.cur.checked_add(self.step) {
            Some(n) => self.cur = n,
            None => self.done = true,
        }
        Some(Ok(Value::Int(v)))
    }
    fn pure(&self) -> bool {
        true
    }
    fn fill(&mut self, it: &mut Interpreter, out: &mut Vec<Value>, max: usize) -> Fill {
        for _ in 0..max {
            if self.done || self.cur > self.end {
                return Fill::Done;
            }
            self.count = self.count.wrapping_add(1);
            if self.count.is_multiple_of(4096) {
                if let Err(e) = it.checkpoint() {
                    self.done = true;
                    return Fill::Err(e);
                }
            }
            out.push(Value::Int(self.cur));
            match self.cur.checked_add(self.step) {
                Some(n) => self.cur = n,
                None => self.done = true,
            }
        }
        Fill::More
    }
    fn collect_check(&self) -> Result<()> {
        if !self.done
            && self.end >= self.cur
            && (self.end as i128 - self.cur as i128) / self.step as i128 > RANGE_LIMIT as i128
        {
            return Err(VxsError::at(
                ErrorKind::User,
                "`range` : plus de 50 millions d'éléments",
                self.span,
            ));
        }
        Ok(())
    }
}

/// Lignes d'un fichier (`open f -> lines`), lues au fur et à mesure.
pub(crate) struct FileLines {
    pub reader: std::io::BufReader<std::fs::File>,
    pub path: PathBuf,
    pub buf: Vec<u8>,
}

/// Longueur maximale d'une ligne lue par `lines`.
const MAX_LINE: usize = 64 << 20;

/// Lit une ligne (sans `\n` ni `\r\n`) ; le texte invalide est remplacé.
fn read_line(r: &mut impl BufRead, buf: &mut Vec<u8>) -> std::io::Result<Option<String>> {
    buf.clear();
    // une ligne géante est refusée au lieu d'épuiser la mémoire
    // (audit, entrees-10)
    if std::io::Read::take(&mut *r, MAX_LINE as u64 + 1).read_until(b'\n', buf)? == 0 {
        return Ok(None);
    }
    if buf.len() > MAX_LINE && buf.last() != Some(&b'\n') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "ligne de plus de 64 Mo",
        ));
    }
    if buf.last() == Some(&b'\n') {
        buf.pop();
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
    }
    Ok(Some(String::from_utf8_lossy(buf).into_owned()))
}

impl Source for FileLines {
    fn next(&mut self, _it: &mut Interpreter) -> Option<Result<Value>> {
        match read_line(&mut self.reader, &mut self.buf) {
            Ok(Some(l)) => Some(Ok(Value::String(l))),
            Ok(None) => None,
            Err(e) => Some(Err(VxsError::new(
                ErrorKind::Io,
                format!("{} : {e}", self.path.display()),
            ))),
        }
    }
}

/// `open x.csv` : une ligne du fichier = un record, lu à la demande.
pub(crate) struct CsvRows {
    pub reader: csv::Reader<std::io::BufReader<std::fs::File>>,
    pub headers: Vec<String>,
    pub path: PathBuf,
    pub record: csv::ByteRecord,
}

impl Source for CsvRows {
    fn next(&mut self, _it: &mut Interpreter) -> Option<Result<Value>> {
        match self.reader.read_byte_record(&mut self.record) {
            Ok(false) => None,
            Ok(true) => Some(Ok(Value::Record(
                self.headers
                    .iter()
                    .enumerate()
                    .map(|(i, h)| {
                        (
                            h.clone(),
                            self.record.get(i).map_or(Value::Nothing, |b| {
                                crate::formats::cell(&String::from_utf8_lossy(b))
                            }),
                        )
                    })
                    .collect(),
            ))),
            Err(e) => Some(Err(VxsError::new(
                ErrorKind::Type,
                format!("{} : CSV invalide : {e}", self.path.display()),
            ))),
        }
    }
}

/// `ls --recursive` : même ordre qu'une liste triée par chemin relatif,
/// mais chaque dossier n'est lu qu'au moment où on l'atteint.
pub(crate) struct LsTree {
    /// Piles de travail, chaque niveau trié à l'envers (on dépile la fin).
    pub frames: Vec<Vec<(String, LsItem)>>,
    pub all: bool,
}

pub(crate) enum LsItem {
    Row(Value),
    Descend(PathBuf),
}

impl LsTree {
    /// Lit un dossier et prépare ses éléments. Un dossier enfant est
    /// parcouru à la position de `nom/`, comme dans un tri par chemin.
    pub fn read(
        dir: &std::path::Path,
        prefix: &str,
        all: bool,
    ) -> std::io::Result<Vec<(String, LsItem)>> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let Ok(entry) = entry else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            if !all && name.starts_with('.') {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let path = entry.path();
            let shown = format!("{prefix}{name}");
            let is_dir = meta.is_dir();
            if is_dir {
                out.push((format!("{shown}/"), LsItem::Descend(path.clone())));
            }
            out.push((
                shown.clone(),
                LsItem::Row(crate::builtins::ls_row(shown, &meta, path)),
            ));
        }
        out.sort_by(|a, b| b.0.cmp(&a.0));
        Ok(out)
    }
}

impl Source for LsTree {
    fn next(&mut self, it: &mut Interpreter) -> Option<Result<Value>> {
        loop {
            if let Err(e) = it.check_interrupt() {
                return Some(Err(e));
            }
            let frame = self.frames.last_mut()?;
            let Some((key, item)) = frame.pop() else {
                self.frames.pop();
                continue;
            };
            match item {
                LsItem::Row(v) => return Some(Ok(v)),
                LsItem::Descend(p) => {
                    // un sous-dossier illisible est ignoré
                    if let Ok(f) = LsTree::read(&p, &key, self.all) {
                        self.frames.push(f);
                    }
                }
            }
        }
    }
}

// ------------------------------------------------ programmes externes

/// Sortie d'un ou plusieurs programmes externes, lue ligne à ligne
/// (`^prog -> lines`). Le programme est arrêté si on cesse de lire.
pub(crate) struct ChildLines {
    pub children: Vec<(String, std::process::Child, Span)>,
    pub rx: std::sync::mpsc::Receiver<String>,
    pub writer: Option<std::thread::JoinHandle<()>>,
    pub audit: Option<(crate::audit::Audit, String)>,
    pub finished: bool,
    pub deadline: Option<Instant>,
}

impl ChildLines {
    fn stop(&mut self) {
        for (_, c, _) in self.children.iter_mut() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn end_audit(&mut self, outcome: std::result::Result<(), &VxsError>) {
        if let Some((a, id)) = self.audit.take() {
            let _ = a.end(&id, outcome);
        }
    }

    /// Fin de la sortie : attend les programmes et vérifie leurs codes.
    fn finish(&mut self, it: &mut Interpreter) -> Result<()> {
        let n = self.children.len();
        let mut statuses = vec![None; n];
        let mut pause = Duration::from_micros(20);
        while statuses
            .iter()
            .any(|s: &Option<std::process::ExitStatus>| s.is_none())
        {
            for (i, (_, c, _)) in self.children.iter_mut().enumerate() {
                if statuses[i].is_none() {
                    statuses[i] = c
                        .try_wait()
                        .map_err(|e| VxsError::new(ErrorKind::Io, e.to_string()))?;
                }
            }
            if statuses.iter().all(|s| s.is_some()) {
                break;
            }
            it.checkpoint().inspect_err(|_| self.stop())?;
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(5));
        }
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
        for (i, ((name, _, span), st)) in self.children.iter().zip(statuses).enumerate() {
            let st = st.expect("terminé");
            if st.success() || (i + 1 < n && super::killed_by_sigpipe(&st)) {
                continue;
            }
            return Err(VxsError::program_failed(name, &st).with_span(*span));
        }
        Ok(())
    }
}

impl Source for ChildLines {
    fn next(&mut self, it: &mut Interpreter) -> Option<Result<Value>> {
        if self.finished {
            return None;
        }
        loop {
            match self.rx.recv_timeout(Duration::from_millis(20)) {
                // la limite de temps est vérifiée aussi quand le programme
                // écrit sans arrêt (audit, entrees-05)
                Ok(l) if !self.deadline.is_some_and(|d| Instant::now() >= d) => {
                    return Some(Ok(Value::String(l)))
                }
                Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    let r = if self.deadline.is_some_and(|d| Instant::now() >= d) {
                        Err(VxsError::new(
                            ErrorKind::Timeout,
                            "programmes arrêtés : limite de temps de `time` (needs) dépassée",
                        ))
                    } else if INTERRUPTED.swap(false, Ordering::SeqCst) {
                        Err(VxsError::new(ErrorKind::Interrupted, "interrompu (Ctrl-C)"))
                    } else {
                        it.checkpoint()
                    };
                    if let Err(e) = r {
                        self.finished = true;
                        self.stop();
                        self.end_audit(Err(&e));
                        return Some(Err(e));
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    self.finished = true;
                    let r = self.finish(it);
                    self.end_audit(r.as_ref().map(|_| ()));
                    return r.err().map(Err);
                }
            }
        }
    }
}

impl Drop for ChildLines {
    fn drop(&mut self) {
        if !self.finished {
            // lecture abandonnée (`first 10`…) : le programme est arrêté
            self.stop();
            self.end_audit(Ok(()));
        }
    }
}

/// Lance un fil qui lit la sortie ligne à ligne (file bornée : mémoire
/// constante, le programme attend si on ne lit pas).
pub(crate) fn line_reader(out: std::process::ChildStdout) -> std::sync::mpsc::Receiver<String> {
    let (tx, rx) = std::sync::mpsc::sync_channel(256);
    std::thread::spawn(move || {
        let mut r = std::io::BufReader::new(out);
        let mut buf = Vec::new();
        while let Ok(Some(l)) = read_line(&mut r, &mut buf) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
    rx
}

/// Vrai si l'élément est la commande intégrée `lines` sans argument.
pub(crate) fn is_plain_lines(it: &Interpreter, el: &crate::ast::Element) -> bool {
    matches!(el, crate::ast::Element::Command(c)
        if c.name == "lines" && !c.external && c.args.is_empty() && !it.functions.contains_key("lines"))
}

/// Pipeline réduit à `( … )` sans `?` : utilisable comme flux par `for`.
pub(crate) fn sub_pipeline(e: &Expr) -> Option<&Pipeline> {
    match &e.kind {
        crate::ast::ExprKind::Sub(p) if !p.optional => Some(p),
        _ => None,
    }
}

// ------------------------------------------- commandes intégrées en flux

impl Interpreter {
    /// Arguments d'une commande, évalués une seule fois.
    pub(crate) fn eval_args(
        &mut self,
        c: &crate::ast::Command,
    ) -> Result<Vec<crate::builtins::BArg>> {
        use crate::ast::Arg;
        use crate::builtins::BArg;
        let mut args = Vec::with_capacity(c.args.len());
        for a in &c.args {
            args.push(match a {
                Arg::Positional(e) => BArg::Val(self.expr(e, None)?, e.span),
                Arg::Flag { name, span } => BArg::Flag(name.clone(), *span),
            });
        }
        Ok(args)
    }

    /// La commande produit ou consomme-t-elle un flux ici ?
    pub(crate) fn is_stream_command(&self, c: &crate::ast::Command, input: &Flow<'_>) -> bool {
        if c.external || self.functions.contains_key(&c.name) {
            return false;
        }
        match c.name.as_str() {
            "range" | "ls" | "open" => true,
            "first" | "length" | "sum" => matches!(input, Flow::Stream(_)),
            _ => false,
        }
    }

    /// Exécute une commande intégrée qui sait produire ou lire un flux.
    /// Renvoie aussi vrai si l'élément suivant (`lines`) a été absorbé.
    pub(crate) fn stream_command<'a>(
        &mut self,
        c: &'a crate::ast::Command,
        input: Flow<'a>,
        next_is_lines: bool,
    ) -> Result<(Flow<'a>, bool)> {
        let r = self.stream_command_inner(c, input, next_is_lines);
        r.map_err(|e| e.with_span(c.span))
    }

    fn stream_command_inner<'a>(
        &mut self,
        c: &'a crate::ast::Command,
        input: Flow<'a>,
        next_is_lines: bool,
    ) -> Result<(Flow<'a>, bool)> {
        use crate::builtins::{lookup, max_args, split, to_path, BArg};
        let args = self.eval_args(c)?;
        let old = lookup(&c.name).expect("commande intégrée");
        let src = match input {
            Flow::Stream(s) if matches!(c.name.as_str(), "first" | "length" | "sum") => s,
            other => {
                // ces commandes ignorent leur entrée, mais elle est quand même
                // calculée (effets de bord identiques à avant)
                let input = self.materialize(other)?;
                match c.name.as_str() {
                    "range" => {
                        let (a, b, step) = crate::stdlib::range_spec(args)?;
                        return Ok((
                            Flow::Stream(Box::new(Range {
                                cur: a,
                                end: b,
                                step,
                                done: false,
                                span: c.span,
                                count: 0,
                            })),
                            false,
                        ));
                    }
                    "ls" if args
                        .iter()
                        .any(|a| matches!(a, BArg::Flag(f, _) if f == "recursive")) =>
                    {
                        let (vals, flags) = split("ls", args, &["all", "recursive"])?;
                        max_args("ls", &vals, 1)?;
                        let dir = match vals.first() {
                            Some((v, s)) => to_path(self, v, *s)?,
                            None => self.cwd.clone(),
                        };
                        self.check_read(&dir)?;
                        let all = flags.iter().any(|f| f == "all");
                        let root = LsTree::read(&dir, "", all).map_err(|e| {
                            VxsError::new(ErrorKind::Io, format!("{} : {e}", dir.display()))
                        })?;
                        return Ok((
                            Flow::Stream(Box::new(LsTree {
                                frames: vec![root],
                                all,
                            })),
                            false,
                        ));
                    }
                    "open" => return self.open_stream(args, input, next_is_lines),
                    _ => return old(self, input, args).map(|v| (Flow::Val(v), false)),
                }
            }
        };
        match c.name.as_str() {
            "first" => {
                let (vals, _) = split("first", args, &[])?;
                max_args("first", &vals, 1)?;
                let n = match vals.first() {
                    None => None,
                    Some((Value::Int(n), _)) if *n >= 0 => Some(*n as usize),
                    Some((v, s)) => {
                        return Err(VxsError::at(
                            ErrorKind::Type,
                            format!("`first` attend un entier positif, reçu {}", v.type_name()),
                            *s,
                        ))
                    }
                };
                Ok((self.first_stream(src, n, c.span)?, false))
            }
            "length" => {
                split("length", args, &[])?;
                match self.count_stream(src)? {
                    Some(n) => Ok((Flow::Val(Value::Int(n)), false)),
                    None => old(self, Value::Nothing, vec![]).map(|v| (Flow::Val(v), false)),
                }
            }
            _ => self.sum_stream(src, args).map(|v| (Flow::Val(v), false)),
        }
    }

    /// `sum [.champ]` sur un flux : addition au fil de l'eau, par paquets
    /// (même ordre d'addition qu'avec une liste).
    fn sum_stream(
        &mut self,
        mut src: BoxSource<'_>,
        args: Vec<crate::builtins::BArg>,
    ) -> Result<Value> {
        use crate::builtins::{max_args, split};
        let kept = args.clone();
        let (vals, _) = split("sum", args, &[])?;
        max_args("sum", &vals, 1)?;
        let field = match vals.first() {
            None => None,
            Some((Value::String(f), s)) => Some((f.strip_prefix('.').unwrap_or(f).to_string(), *s)),
            // message d'erreur habituel
            Some(_) => {
                return crate::stdlib::lookup("sum").unwrap()(self, Value::List(vec![]), kept)
            }
        };
        let mut acc: Option<Value> = None;
        let mut chunk: Vec<Value> = Vec::with_capacity(4096);
        let mut done = false;
        while !done {
            if let Some(a) = acc.take() {
                chunk.push(a);
            }
            let start = chunk.len();
            if src.pure() {
                // par lots : aucun effet observable produit d'avance
                let end = src.fill(self, &mut chunk, 4096);
                if let Some((f, sp)) = &field {
                    for v in &mut chunk[start..] {
                        *v = v.get(f).map_err(|e| e.with_span(*sp))?;
                    }
                }
                match end {
                    Fill::More => {}
                    Fill::Done => done = true,
                    Fill::Err(e) => return Err(e),
                }
            }
            while !src.pure() && chunk.len() - start < 4096 {
                match src.next(self) {
                    Some(v) => {
                        let v = v?;
                        chunk.push(match &field {
                            Some((f, s)) => v.get(f).map_err(|e| e.with_span(*s))?,
                            None => v,
                        });
                    }
                    None => {
                        done = true;
                        break;
                    }
                }
            }
            if chunk.is_empty() {
                // flux vide : comportement habituel
                let v = src.empty_value();
                return crate::stdlib::lookup("sum").unwrap()(self, v, kept);
            }
            acc = Some(crate::stdlib::total("sum", &chunk)?);
            chunk.clear();
        }
        Ok(acc.unwrap_or(Value::Int(0)))
    }

    /// `open` : un CSV est lu ligne à ligne ; `open f -> lines` aussi.
    fn open_stream<'a>(
        &mut self,
        args: Vec<crate::builtins::BArg>,
        input: Value,
        next_is_lines: bool,
    ) -> Result<(Flow<'a>, bool)> {
        use crate::builtins::{max_args, split, to_path};
        let kept = args.clone();
        let (vals, flags) = split("open", args, &["raw"])?;
        max_args("open", &vals, 1)?;
        let Some((v, sp)) = vals.first() else {
            return Err(VxsError::new(ErrorKind::Syntax, "usage : open fichier"));
        };
        let p = to_path(self, v, *sp)?;
        let fmt = p
            .extension()
            .and_then(|e| crate::formats::for_extension(&e.to_string_lossy()));
        let raw = flags.iter().any(|f| f == "raw");
        let io = |e: std::io::Error| VxsError::new(ErrorKind::Io, format!("{} : {e}", p.display()));
        match (fmt, raw) {
            (Some(f @ ("csv" | "tsv")), false) => {
                self.check_read(&p)?;
                let file = std::fs::File::open(&p).map_err(io)?;
                let mut reader = csv::ReaderBuilder::new()
                    .delimiter(if f == "csv" { b',' } else { b'\t' })
                    .flexible(true)
                    .from_reader(std::io::BufReader::new(file));
                let headers = reader
                    .byte_headers()
                    .map_err(|e| {
                        VxsError::new(
                            ErrorKind::Type,
                            format!("{} : CSV invalide : {e}", p.display()),
                        )
                    })?
                    .iter()
                    .map(|h| String::from_utf8_lossy(h).into_owned())
                    .collect();
                Ok((
                    Flow::Stream(Box::new(CsvRows {
                        reader,
                        headers,
                        path: p,
                        record: csv::ByteRecord::new(),
                    })),
                    false,
                ))
            }
            (None, _) | (_, true) if next_is_lines => {
                self.check_read(&p)?;
                let file = std::fs::File::open(&p).map_err(io)?;
                Ok((
                    Flow::Stream(Box::new(FileLines {
                        reader: std::io::BufReader::new(file),
                        path: p,
                        buf: Vec::new(),
                    })),
                    true,
                ))
            }
            _ => crate::fsops::open(self, input, kept).map(|v| (Flow::Val(v), false)),
        }
    }

    /// `^a -> ^b -> lines` : programmes lancés, sortie lue ligne à ligne.
    pub(crate) fn external_lines<'a>(
        &mut self,
        cmds: &[&crate::ast::Command],
        input: Value,
    ) -> Result<Flow<'a>> {
        use crate::ast::Arg;
        use std::process::Stdio;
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
        let span = cmds[0].span.to(cmds[cmds.len() - 1].span);
        let stdin_text = input.to_stdin().map_err(|e| e.with_span(span))?;
        let has_input = input != Value::Nothing;
        let mut logged: Vec<String> = Vec::new();
        for (i, (name, argv, _)) in stages.iter().enumerate() {
            if i > 0 {
                logged.push("|".into());
            }
            logged.push(name.clone());
            logged.extend(argv.iter().cloned());
        }
        let cwd = self.cwd.clone();
        let id = match &mut self.audit {
            Some(a) => Some(
                a.start("exec", &logged, &cwd)
                    .map_err(|e| e.with_span(span))?,
            ),
            None => None,
        };
        let audit = match (&self.audit, id) {
            (Some(a), Some(id)) => Some((a.clone(), id)),
            _ => None,
        };
        let n = stages.len();
        let mut children: Vec<(String, std::process::Child, Span)> = Vec::new();
        let mut prev_out: Option<std::process::ChildStdout> = None;
        let fail = |children: &mut Vec<(String, std::process::Child, Span)>, e: VxsError| {
            for (_, c, _) in children.iter_mut() {
                let _ = c.kill();
                let _ = c.wait();
            }
            if let Some((a, id)) = &audit {
                let _ = a.end(id, Err(&e));
            }
            e
        };
        for (i, (name, argv, sp)) in stages.iter().enumerate() {
            let mut cmd = match self.prepare_command(&self.program_path(name), argv) {
                Ok(c) => c,
                Err(e) => return Err(fail(&mut children, e.with_span(*sp))),
            };
            match prev_out.take() {
                Some(out) => {
                    cmd.stdin(Stdio::from(out));
                }
                None if has_input => {
                    cmd.stdin(Stdio::piped());
                }
                None => {
                    cmd.stdin(Stdio::inherit());
                }
            }
            cmd.stdout(Stdio::piped());
            let mut child = match self.spawn_child(&mut cmd) {
                Ok(c) => c,
                Err(e) => {
                    let msg = if e.kind() == std::io::ErrorKind::NotFound {
                        self.not_found(name)
                    } else {
                        format!("impossible de lancer `{name}` : {e}")
                    };
                    return Err(fail(
                        &mut children,
                        VxsError::at(ErrorKind::Command, msg, *sp),
                    ));
                }
            };
            if i + 1 < n {
                prev_out = child.stdout.take();
            }
            children.push((name.clone(), child, *sp));
        }
        let writer = has_input.then(|| {
            let mut pipe = children[0].1.stdin.take().expect("stdin piped");
            std::thread::spawn(move || {
                use std::io::Write;
                let _ = pipe.write_all(stdin_text.as_bytes());
            })
        });
        let out = children[n - 1].1.stdout.take().expect("stdout piped");
        Ok(Flow::Stream(Box::new(ChildLines {
            children,
            rx: line_reader(out),
            writer,
            audit,
            finished: false,
            deadline: self.deadline,
        })))
    }
}
