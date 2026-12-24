//! `vxs ide` : un petit environnement de développement dans le terminal.
//!
//! - éditeur avec coloration syntaxique (la même que le REPL) ;
//! - vérification en direct (`vxs check`) : marques dans la marge et panneau
//!   « Problèmes » ;
//! - F5 exécute le script, F6 le simule (`--dry-run`), la sortie s'affiche
//!   dans le panneau du bas ; Échap arrête l'exécution ;
//! - F8 insère le bloc `needs` proposé par la vérification.
//!
//! Fonctionne sous Linux et Windows, y compris à travers SSH.

use crate::check::{self, Report, Severity};
use crate::highlight::{classify_with, default_resolver, defined_functions, Known, Style as Hl};
use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use ratatui::Frame;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

const TAB: &str = "    ";

/// Le texte édité et le curseur (colonne en caractères).
#[derive(Debug, Clone, PartialEq)]
pub struct Buffer {
    pub lines: Vec<String>,
    pub row: usize,
    pub col: usize,
}

fn byte_idx(s: &str, col: usize) -> usize {
    s.char_indices().nth(col).map_or(s.len(), |(i, _)| i)
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        let mut lines: Vec<String> = text
            .split('\n')
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        Buffer {
            lines,
            row: 0,
            col: 0,
        }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    fn line(&self) -> &String {
        &self.lines[self.row]
    }

    fn clamp(&mut self) {
        self.row = self.row.min(self.lines.len() - 1);
        self.col = self.col.min(char_len(self.line()));
    }

    pub fn insert_char(&mut self, c: char) {
        // `}` tapé sur une ligne vide : désindente
        if c == '}'
            && self.line()[..byte_idx(self.line(), self.col)]
                .trim()
                .is_empty()
            && self.line().starts_with(TAB)
        {
            let row = self.row;
            self.lines[row].replace_range(..TAB.len(), "");
            self.col = self.col.saturating_sub(TAB.len());
        }
        let row = self.row;
        let i = byte_idx(&self.lines[row], self.col);
        self.lines[row].insert(i, c);
        self.col += 1;
    }

    pub fn insert_str(&mut self, s: &str) {
        for c in s.chars() {
            if c == '\n' {
                self.newline();
            } else {
                let row = self.row;
                let i = byte_idx(&self.lines[row], self.col);
                self.lines[row].insert(i, c);
                self.col += 1;
            }
        }
    }

    /// Entrée : garde l'indentation, et l'augmente après `{`.
    pub fn newline(&mut self) {
        let row = self.row;
        let i = byte_idx(&self.lines[row], self.col);
        let rest = self.lines[row].split_off(i);
        let mut indent: String = self.lines[row].chars().take_while(|c| *c == ' ').collect();
        if self.lines[row].trim_end().ends_with('{') {
            indent.push_str(TAB);
        }
        let new_col = char_len(&indent);
        self.lines
            .insert(row + 1, indent + rest.trim_start_matches(' '));
        self.row += 1;
        self.col = new_col;
    }

    pub fn backspace(&mut self) {
        if self.col > 0 {
            let row = self.row;
            let before = &self.lines[row][..byte_idx(&self.lines[row], self.col)];
            // dans l'indentation : recule d'un cran entier
            let n = if !before.is_empty() && before.chars().all(|c| c == ' ') {
                (self.col - 1) % TAB.len() + 1
            } else {
                1
            };
            let start = byte_idx(&self.lines[row], self.col - n);
            let end = byte_idx(&self.lines[row], self.col);
            self.lines[row].replace_range(start..end, "");
            self.col -= n;
        } else if self.row > 0 {
            let cur = self.lines.remove(self.row);
            self.row -= 1;
            self.col = char_len(self.line());
            let row = self.row;
            self.lines[row].push_str(&cur);
        }
    }

    pub fn delete(&mut self) {
        let row = self.row;
        if self.col < char_len(&self.lines[row]) {
            let s = byte_idx(&self.lines[row], self.col);
            let e = byte_idx(&self.lines[row], self.col + 1);
            self.lines[row].replace_range(s..e, "");
        } else if row + 1 < self.lines.len() {
            let next = self.lines.remove(row + 1);
            self.lines[row].push_str(&next);
        }
    }

    pub fn move_by(&mut self, drow: isize, dcol: isize) {
        if dcol < 0 {
            if self.col > 0 {
                self.col -= 1;
            } else if self.row > 0 {
                self.row -= 1;
                self.col = char_len(self.line());
            }
        } else if dcol > 0 {
            if self.col < char_len(self.line()) {
                self.col += 1;
            } else if self.row + 1 < self.lines.len() {
                self.row += 1;
                self.col = 0;
            }
        }
        if drow != 0 {
            self.row = (self.row as isize + drow).clamp(0, self.lines.len() as isize - 1) as usize;
            self.clamp();
        }
    }

    /// Ligne et colonne (à partir de 0) d'une position en octets du texte.
    pub fn locate(&self, offset: usize) -> (usize, usize) {
        let mut acc = 0;
        for (i, l) in self.lines.iter().enumerate() {
            if offset <= acc + l.len() {
                let col = char_len(&l[..(offset - acc).min(l.len())]);
                return (i, col);
            }
            acc += l.len() + 1;
        }
        (self.lines.len() - 1, char_len(self.lines.last().unwrap()))
    }

    /// Place (ou remplace) la déclaration `needs` en tête du script.
    pub fn set_needs(&mut self, needs: &str) {
        let new: Vec<String> = needs.lines().map(String::from).collect();
        let idx = self.lines.iter().position(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with('#')
        });
        let Some(i) = idx else {
            self.lines.splice(0..0, new);
            return;
        };
        let t = self.lines[i].trim_start();
        let end = if t.starts_with("needs:")
            || t == "needs all"
            || (t.starts_with("needs") && t.contains('}'))
        {
            Some(i)
        } else if t.starts_with("needs") && t.contains('{') {
            self.lines[i..]
                .iter()
                .position(|l| l.contains('}'))
                .map(|k| i + k)
        } else {
            None
        };
        match end {
            Some(e) => {
                self.lines.splice(i..=e, new);
            }
            None => {
                self.lines
                    .splice(i..i, new.into_iter().chain([String::new()]));
            }
        }
        self.row = self.row.min(self.lines.len() - 1);
        self.clamp();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Editor,
    Console,
}

enum Prompt {
    SaveAs(String),
    /// Ctrl-F : texte cherché
    Find(String),
}

/// Genre d'une ligne de la console (pour sa couleur).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Out,
    Err,
    Cmd,
    Info,
}

struct Running {
    child: Child,
    rx: Receiver<(bool, String)>,
}

pub struct App {
    pub buf: Buffer,
    path: Option<PathBuf>,
    dirty: bool,
    top: usize,
    left: usize,
    undo: Vec<Buffer>,
    redo: Vec<Buffer>,
    report: Report,
    console: Vec<(Kind, String)>,
    /// première ligne affichée de la console ; `None` : suit la fin
    con_top: Option<usize>,
    /// ligne de la console où commence l'exécution en cours
    run_start: usize,
    pub input: String,
    in_col: usize,
    history: Vec<String>,
    hist_idx: Option<usize>,
    pub focus: Focus,
    editor_area: Rect,
    console_area: Rect,
    status: String,
    prompt: Option<Prompt>,
    help: bool,
    quit_armed: bool,
    running: Option<Running>,
    pub quit: bool,
}

const HINTS: &str =
    "F5 exécuter · F6 simuler · F2 console/éditeur · F1 aide · Ctrl-S enregistrer · Ctrl-Q quitter";

fn color(s: Hl) -> Style {
    let st = Style::default();
    match s {
        Hl::Keyword => st.fg(Color::Magenta).add_modifier(Modifier::BOLD),
        Hl::Builtin => st.fg(Color::Cyan).add_modifier(Modifier::BOLD),
        Hl::Command => st.fg(Color::Green).add_modifier(Modifier::BOLD),
        Hl::UnknownCommand => st.fg(Color::Red).add_modifier(Modifier::BOLD),
        Hl::String => st.fg(Color::Yellow),
        Hl::Var => st.fg(Color::LightCyan),
        Hl::Number => st.fg(Color::Blue),
        Hl::Path => st.add_modifier(Modifier::UNDERLINED),
        Hl::Operator => st.add_modifier(Modifier::BOLD),
        Hl::Flag => st.fg(Color::LightMagenta),
        Hl::Comment => st.fg(Color::DarkGray).add_modifier(Modifier::ITALIC),
        Hl::Error => st.fg(Color::Red).add_modifier(Modifier::UNDERLINED),
        Hl::Unit => st.fg(Color::Indexed(179)),
        Hl::Field => st.fg(Color::Indexed(117)),
        Hl::Pipe => st.fg(Color::Indexed(205)).add_modifier(Modifier::BOLD),
        Hl::NeedsVerb => st.fg(Color::Indexed(215)).add_modifier(Modifier::BOLD),
        Hl::Function => st.fg(Color::Indexed(187)).add_modifier(Modifier::BOLD),
        Hl::Secret => st
            .fg(Color::Indexed(203))
            .add_modifier(Modifier::BOLD | Modifier::ITALIC),
        Hl::Caret => st.fg(Color::Indexed(65)),
        Hl::Bracket(0) => st.fg(Color::Indexed(180)),
        Hl::Bracket(1) => st.fg(Color::Indexed(170)),
        Hl::Bracket(_) => st.fg(Color::Indexed(75)),
        Hl::VarUnknown => st
            .fg(Color::Red)
            .add_modifier(Modifier::ITALIC | Modifier::UNDERLINED),
    }
}

/// Une ligne colorée, à partir de la colonne `left`.
fn render_line(text: &str, funcs: &[String], left: usize, width: usize) -> Line<'static> {
    let mut styles = vec![Style::default(); text.len()];
    let known = Known {
        vars: None,
        functions: funcs,
    };
    for (span, st) in classify_with(text, &default_resolver, &known) {
        for s in styles
            .iter_mut()
            .take(span.end.min(text.len()))
            .skip(span.start)
        {
            *s = color(st);
        }
    }
    let mut spans: Vec<Span<'static>> = Vec::new();
    for (ci, (bi, ch)) in text.char_indices().enumerate() {
        if ci < left {
            continue;
        }
        if ci >= left + width {
            break;
        }
        let st = styles[bi];
        match spans.last_mut() {
            Some(last) if last.style == st => last.content.to_mut().push(ch),
            _ => spans.push(Span::styled(ch.to_string(), st)),
        }
    }
    Line::from(spans)
}

fn inside(r: Rect, x: u16, y: u16) -> bool {
    x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
}

impl App {
    pub fn new(path: Option<PathBuf>) -> std::io::Result<App> {
        let text = match &path {
            Some(p) if p.exists() => std::fs::read_to_string(p)?,
            Some(_) => String::new(),
            None => "# Nouveau script VXS — F1 pour l'aide\nprint \"Bonjour\"\n".to_string(),
        };
        let mut app = App {
            buf: Buffer::new(&text),
            path,
            dirty: false,
            top: 0,
            left: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            report: Report::default(),
            console: vec![
                (
                    Kind::Info,
                    "Console VXS : tapez une commande puis Entrée (ex. ls . -> first 3).".into(),
                ),
                (
                    Kind::Info,
                    "F5 exécute le script du haut ; sa sortie s'affiche ici.".into(),
                ),
            ],
            con_top: None,
            run_start: 0,
            input: String::new(),
            in_col: 0,
            history: Vec::new(),
            hist_idx: None,
            focus: Focus::Editor,
            editor_area: Rect::default(),
            console_area: Rect::default(),
            status: HINTS.into(),
            prompt: None,
            help: false,
            quit_armed: false,
            running: None,
            quit: false,
        };
        app.recheck();
        Ok(app)
    }

    fn recheck(&mut self) {
        let cwd = self.workdir();
        self.report = check::check(
            &self.buf.text(),
            &cwd,
            &crate::platform::home_dir(),
            &default_resolver,
        );
    }

    fn workdir(&self) -> PathBuf {
        self.path
            .as_ref()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .filter(|d| !d.as_os_str().is_empty())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default()
    }

    fn edit(&mut self, f: impl FnOnce(&mut Buffer)) {
        let before = self.buf.clone();
        f(&mut self.buf);
        if self.buf.lines != before.lines {
            self.undo.push(before);
            if self.undo.len() > 500 {
                self.undo.remove(0);
            }
            self.redo.clear();
            self.dirty = true;
            self.quit_armed = false;
            self.recheck();
        }
    }

    fn save(&mut self) -> bool {
        let Some(p) = self.path.clone() else {
            self.prompt = Some(Prompt::SaveAs(String::new()));
            return false;
        };
        let mut text = self.buf.text();
        if !text.ends_with('\n') {
            text.push('\n');
        }
        match std::fs::write(&p, text) {
            Ok(()) => {
                self.dirty = false;
                self.status = format!("enregistré : {}", p.display());
                true
            }
            Err(e) => {
                self.status = format!("échec de l'enregistrement : {e}");
                false
            }
        }
    }

    fn say(&mut self, kind: Kind, text: impl Into<String>) {
        self.console.push((kind, text.into()));
        if self.console.len() > 5000 {
            let n = self.console.len() - 5000;
            self.console.drain(..n);
            self.run_start = self.run_start.saturating_sub(n);
        }
    }

    /// Lance `vxs` avec ces arguments ; la sortie arrive dans la console.
    fn spawn(&mut self, args: Vec<std::ffi::OsString>, header: String) {
        if self.running.is_some() {
            self.status = "une exécution est déjà en cours (Échap pour l'arrêter)".into();
            return;
        }
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("vxs"));
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .current_dir(self.workdir())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        match cmd.spawn() {
            Ok(mut child) => {
                let (tx, rx) = channel();
                let out = child
                    .stdout
                    .take()
                    .map(|p| (false, Box::new(p) as Box<dyn std::io::Read + Send>));
                let err = child
                    .stderr
                    .take()
                    .map(|p| (true, Box::new(p) as Box<dyn std::io::Read + Send>));
                for (is_err, pipe) in [out, err].into_iter().flatten() {
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        use std::io::BufRead;
                        for line in std::io::BufReader::new(pipe).lines().map_while(Result::ok) {
                            if tx.send((is_err, line)).is_err() {
                                break;
                            }
                        }
                    });
                }
                self.say(Kind::Cmd, header);
                self.run_start = self.console.len() - 1;
                self.con_top = None;
                self.running = Some(Running { child, rx });
                self.status = "en cours… (Échap pour arrêter)".into();
            }
            Err(e) => self.status = format!("impossible de lancer vxs : {e}"),
        }
    }

    fn run(&mut self, dry: bool) {
        if self.running.is_some() {
            return;
        }
        if !self.save() {
            self.status = "enregistrez d'abord le script (nom de fichier ci-dessous)".into();
            return;
        }
        let path = self.path.clone().unwrap();
        let name = path.file_name().map_or(path.display().to_string(), |n| {
            n.to_string_lossy().into_owned()
        });
        let mut args: Vec<std::ffi::OsString> = Vec::new();
        if dry {
            args.push("--dry-run".into());
        }
        args.push(path.into_os_string());
        let verb = if dry {
            "simulation de"
        } else {
            "exécution de"
        };
        self.spawn(args, format!("▶ {verb} {name}"));
    }

    /// Exécute la ligne tapée dans la console.
    fn submit(&mut self) {
        let line = self.input.trim().to_string();
        if self.running.is_some() {
            self.status = "attendez la fin de l'exécution (Échap pour l'arrêter)".into();
            return;
        }
        self.input.clear();
        self.in_col = 0;
        self.hist_idx = None;
        if line.is_empty() {
            return;
        }
        if self.history.last() != Some(&line) {
            self.history.push(line.clone());
        }
        match line.as_str() {
            "clear" | "cls" => {
                self.console.clear();
                self.con_top = None;
            }
            "exit" => self.status = "Ctrl-Q pour quitter l'IDE".into(),
            _ => self.spawn(
                vec!["-c".into(), line.clone().into()],
                format!("VXS ❯ {line}"),
            ),
        }
    }

    /// Récupère la sortie en cours ; appelé à chaque tour de boucle.
    pub fn poll(&mut self) {
        let mut got = Vec::new();
        let mut done = None;
        if let Some(r) = &mut self.running {
            while let Ok(l) = r.rx.try_recv() {
                got.push(l);
            }
            if let Ok(Some(st)) = r.child.try_wait() {
                // vide ce qui reste dans les tuyaux
                std::thread::sleep(Duration::from_millis(20));
                while let Ok(l) = r.rx.try_recv() {
                    got.push(l);
                }
                done = Some(st);
            }
        }
        for (is_err, l) in got {
            self.say(if is_err { Kind::Err } else { Kind::Out }, l);
        }
        if let Some(st) = done {
            let msg = match st.code() {
                Some(0) => "terminé".to_string(),
                Some(c) => format!("terminé avec le code {c}"),
                None => "arrêté".to_string(),
            };
            self.running = None;
            // une sortie plus haute que la console : on montre son début
            let h = self.console_height();
            let start = self.row_of(self.run_start);
            let n = self.row_of(self.console.len()) - start + 1;
            if h > 0 && n > h {
                self.con_top = Some(start);
                self.status = format!(
                    "{msg} · début de la sortie affiché : molette ou PgPréc/PgSuiv pour défiler"
                );
            } else {
                self.status = msg.clone();
            }
            self.say(Kind::Info, format!("── {msg} ──"));
        }
    }

    fn stop(&mut self) {
        if let Some(r) = &mut self.running {
            let _ = r.child.kill();
            self.status = "arrêt demandé".into();
        }
    }

    /// Lignes visibles de l'historique de la console (sans la ligne de saisie).
    fn console_height(&self) -> usize {
        (self.console_area.height as usize).saturating_sub(3)
    }

    /// Largeur du texte dans la console (sans les bordures).
    fn console_width(&self) -> usize {
        (self.console_area.width as usize).saturating_sub(2).max(10)
    }

    /// Lignes de la console coupées à sa largeur : une ligne longue (refus,
    /// `[DRY] mv a b`) revient à la ligne au lieu d'être tronquée.
    fn rows(&self) -> Vec<(Kind, String)> {
        let w = self.console_width();
        let mut out = Vec::with_capacity(self.console.len());
        for (k, l) in &self.console {
            let chars: Vec<char> = l.chars().collect();
            if chars.len() <= w {
                out.push((*k, l.clone()));
            } else {
                for part in chars.chunks(w) {
                    out.push((*k, part.iter().collect()));
                }
            }
        }
        out
    }

    /// Rang (en lignes affichées) de l'entrée `i` de la console.
    fn row_of(&self, i: usize) -> usize {
        let w = self.console_width();
        self.console
            .iter()
            .take(i)
            .map(|(_, l)| char_len(l).div_ceil(w).max(1))
            .sum()
    }

    fn max_top(&self) -> usize {
        self.row_of(self.console.len())
            .saturating_sub(self.console_height())
    }

    fn scroll_console(&mut self, delta: isize) {
        let max = self.max_top();
        let cur = self.con_top.unwrap_or(max) as isize;
        let next = (cur + delta).clamp(0, max as isize) as usize;
        self.con_top = if next >= max { None } else { Some(next) };
    }

    pub fn mouse(&mut self, m: MouseEvent) {
        if self.help || self.prompt.is_some() {
            return;
        }
        let in_console = inside(self.console_area, m.column, m.row);
        let in_editor = inside(self.editor_area, m.column, m.row);
        match m.kind {
            MouseEventKind::ScrollUp if in_console => self.scroll_console(-3),
            MouseEventKind::ScrollDown if in_console => self.scroll_console(3),
            MouseEventKind::ScrollUp if in_editor => self.buf.move_by(-3, 0),
            MouseEventKind::ScrollDown if in_editor => self.buf.move_by(3, 0),
            MouseEventKind::Down(MouseButton::Left) if in_console => self.focus = Focus::Console,
            MouseEventKind::Down(MouseButton::Left) if in_editor => {
                self.focus = Focus::Editor;
                let gutter = self.gutter();
                let row = self.top + (m.row - self.editor_area.y) as usize;
                let x = (m.column - self.editor_area.x) as usize;
                self.buf.row = row.min(self.buf.lines.len() - 1);
                self.buf.col =
                    (self.left + x.saturating_sub(gutter)).min(char_len(self.buf.line()));
            }
            _ => {}
        }
    }

    fn gutter(&self) -> usize {
        format!("{}", self.buf.lines.len()).len().max(3) + 3
    }

    pub fn key(&mut self, k: KeyEvent) {
        if self.help {
            self.help = false;
            return;
        }
        if let Some(Prompt::Find(q)) = &mut self.prompt {
            match k.code {
                KeyCode::Esc => self.prompt = None,
                KeyCode::Backspace => {
                    q.pop();
                }
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => q.push(c),
                KeyCode::Enter | KeyCode::F(3) => {
                    let q = q.clone();
                    self.find_next(&q);
                }
                KeyCode::Char('f') => {
                    let q = q.clone();
                    self.find_next(&q);
                }
                _ => {}
            }
            return;
        }
        if let Some(Prompt::SaveAs(name)) = &mut self.prompt {
            match k.code {
                KeyCode::Esc => self.prompt = None,
                KeyCode::Backspace => {
                    name.pop();
                }
                KeyCode::Char(c) => name.push(c),
                KeyCode::Enter if !name.trim().is_empty() => {
                    let mut p = PathBuf::from(name.trim());
                    if p.extension().is_none() {
                        p.set_extension("vxs");
                    }
                    self.path = Some(p);
                    self.prompt = None;
                    self.save();
                    self.recheck();
                }
                _ => {}
            }
            return;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if !(ctrl && k.code == KeyCode::Char('q')) {
            self.quit_armed = false;
        }
        // touches communes aux deux zones
        match (k.code, ctrl) {
            (KeyCode::Char('q'), true) => {
                if self.dirty && !self.quit_armed {
                    self.quit_armed = true;
                    self.status = "modifications non enregistrées : Ctrl-Q à nouveau pour quitter sans enregistrer".into();
                } else {
                    self.stop();
                    self.quit = true;
                }
                return;
            }
            (KeyCode::Char('s'), true) => {
                self.save();
                return;
            }
            (KeyCode::Char('f'), true) => {
                self.focus = Focus::Editor;
                self.prompt = Some(Prompt::Find(String::new()));
                return;
            }
            // Échap dans la console, sans exécution : vide la ligne tapée
            (KeyCode::Esc, _) if self.running.is_none() && self.focus == Focus::Console => {
                self.input.clear();
                self.in_col = 0;
                self.hist_idx = None;
                return;
            }
            (KeyCode::Char('c'), true) | (KeyCode::Esc, _) => {
                self.stop();
                return;
            }
            (KeyCode::F(1), _) => {
                self.help = true;
                return;
            }
            (KeyCode::F(2), _) => {
                self.focus = match self.focus {
                    Focus::Editor => Focus::Console,
                    Focus::Console => Focus::Editor,
                };
                return;
            }
            (KeyCode::F(5), _) => {
                self.run(false);
                return;
            }
            (KeyCode::F(6), _) => {
                self.run(true);
                return;
            }
            (KeyCode::F(7), _) => {
                self.show_problems();
                return;
            }
            (KeyCode::F(8), _) => {
                match self.report.suggested_needs.clone() {
                    Some(n) => {
                        self.edit(|b| b.set_needs(&n));
                        self.status = "bloc needs inséré".into();
                    }
                    None => self.status = "aucun bloc needs à proposer".into(),
                }
                return;
            }
            (KeyCode::PageUp, _) if self.focus == Focus::Console => {
                let h = self.console_height().max(1) as isize;
                self.scroll_console(-h);
                return;
            }
            (KeyCode::PageDown, _) if self.focus == Focus::Console => {
                let h = self.console_height().max(1) as isize;
                self.scroll_console(h);
                return;
            }
            _ => {}
        }
        match self.focus {
            Focus::Editor => self.key_editor(k.code, ctrl),
            Focus::Console => self.key_console(k.code, ctrl),
        }
    }

    /// Ctrl-F : prochaine occurrence après le curseur (en reprenant au début).
    fn find_next(&mut self, q: &str) {
        if q.is_empty() {
            return;
        }
        let ql = q.to_lowercase();
        let n = self.buf.lines.len();
        for step in 0..=n {
            let row = (self.buf.row + step) % n;
            let line = self.buf.lines[row].to_lowercase();
            let from = if step == 0 {
                byte_idx(&line, self.buf.col + 1).min(line.len())
            } else {
                0
            };
            if let Some(i) = line.get(from..).and_then(|s| s.find(&ql)) {
                self.buf.row = row;
                self.buf.col = line[..from + i].chars().count();
                self.status = format!("trouvé ligne {}", row + 1);
                return;
            }
        }
        self.status = format!("`{q}` introuvable");
    }

    /// Texte collé (collage entre crochets) : inséré tel quel, sans
    /// l'indentation automatique.
    pub fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        match self.focus {
            Focus::Editor => self.edit(|b| {
                for (i, part) in text.split('\n').enumerate() {
                    if i > 0 {
                        let row = b.row;
                        let at = byte_idx(&b.lines[row], b.col);
                        let rest = b.lines[row].split_off(at);
                        b.lines.insert(row + 1, rest);
                        b.row += 1;
                        b.col = 0;
                    }
                    for c in part.chars() {
                        let row = b.row;
                        let i = byte_idx(&b.lines[row], b.col);
                        b.lines[row].insert(i, c);
                        b.col += 1;
                    }
                }
            }),
            Focus::Console => {
                let one = text.trim_end_matches('\n').replace('\n', "; ");
                let i = byte_idx(&self.input, self.in_col);
                self.input.insert_str(i, &one);
                self.in_col += char_len(&one);
            }
        }
    }

    /// Tab dans la console : la complétion du REPL.
    fn complete_console(&mut self) {
        let pos = byte_idx(&self.input, self.in_col);
        let funcs = defined_functions(&self.buf.text());
        let (at, c) = crate::complete::candidates(
            &self.input,
            pos,
            &[],
            &funcs,
            &Default::default(),
            &self.workdir(),
        );
        if c.is_empty() {
            return;
        }
        // partie commune à toutes les propositions
        let mut common = c[0].replacement.clone();
        for x in &c[1..] {
            let n = common
                .chars()
                .zip(x.replacement.chars())
                .take_while(|(a, b)| a == b)
                .count();
            common = common.chars().take(n).collect();
        }
        let typed = self.input[at..pos].to_string();
        if char_len(&common) > char_len(&typed) {
            self.input.replace_range(at..pos, &common);
            self.in_col = char_len(&self.input[..at + common.len()]);
        }
        if c.len() > 1 {
            let list: Vec<&str> = c.iter().take(40).map(|x| x.display.as_str()).collect();
            let more = if c.len() > 40 { " …" } else { "" };
            self.say(Kind::Info, format!("{}{more}", list.join("  ")));
            self.con_top = None;
        }
    }

    fn key_console(&mut self, code: KeyCode, ctrl: bool) {
        match code {
            KeyCode::Enter => self.submit(),
            KeyCode::Tab => self.complete_console(),
            KeyCode::Char(c) if !ctrl => {
                let i = byte_idx(&self.input, self.in_col);
                self.input.insert(i, c);
                self.in_col += 1;
            }
            KeyCode::Backspace if self.in_col > 0 => {
                let s = byte_idx(&self.input, self.in_col - 1);
                let e = byte_idx(&self.input, self.in_col);
                self.input.replace_range(s..e, "");
                self.in_col -= 1;
            }
            KeyCode::Delete if self.in_col < char_len(&self.input) => {
                let s = byte_idx(&self.input, self.in_col);
                let e = byte_idx(&self.input, self.in_col + 1);
                self.input.replace_range(s..e, "");
            }
            KeyCode::Left => self.in_col = self.in_col.saturating_sub(1),
            KeyCode::Right => self.in_col = (self.in_col + 1).min(char_len(&self.input)),
            KeyCode::Home => self.in_col = 0,
            KeyCode::End => self.in_col = char_len(&self.input),
            KeyCode::Up if !self.history.is_empty() => {
                let i = match self.hist_idx {
                    None => self.history.len() - 1,
                    Some(i) => i.saturating_sub(1),
                };
                self.hist_idx = Some(i);
                self.input = self.history[i].clone();
                self.in_col = char_len(&self.input);
            }
            KeyCode::Down => match self.hist_idx {
                Some(i) if i + 1 < self.history.len() => {
                    self.hist_idx = Some(i + 1);
                    self.input = self.history[i + 1].clone();
                    self.in_col = char_len(&self.input);
                }
                Some(_) => {
                    self.hist_idx = None;
                    self.input.clear();
                    self.in_col = 0;
                }
                None => {}
            },
            _ => {}
        }
    }

    fn key_editor(&mut self, code: KeyCode, ctrl: bool) {
        match (code, ctrl) {
            (KeyCode::Char('z'), true) => {
                if let Some(prev) = self.undo.pop() {
                    self.redo.push(std::mem::replace(&mut self.buf, prev));
                    self.dirty = true;
                    self.recheck();
                }
            }
            (KeyCode::Char('y'), true) => {
                if let Some(next) = self.redo.pop() {
                    self.undo.push(std::mem::replace(&mut self.buf, next));
                    self.dirty = true;
                    self.recheck();
                }
            }
            (KeyCode::Char(c), false) => self.edit(|b| b.insert_char(c)),
            (KeyCode::Enter, _) => self.edit(Buffer::newline),
            (KeyCode::Tab, _) => self.edit(|b| b.insert_str(TAB)),
            (KeyCode::Backspace, _) => self.edit(Buffer::backspace),
            (KeyCode::Delete, _) => self.edit(Buffer::delete),
            (KeyCode::Left, _) => self.buf.move_by(0, -1),
            (KeyCode::Right, _) => self.buf.move_by(0, 1),
            (KeyCode::Up, _) => self.buf.move_by(-1, 0),
            (KeyCode::Down, _) => self.buf.move_by(1, 0),
            (KeyCode::PageUp, _) => self.buf.move_by(-20, 0),
            (KeyCode::PageDown, _) => self.buf.move_by(20, 0),
            (KeyCode::Home, true) => {
                self.buf.row = 0;
                self.buf.col = 0;
            }
            (KeyCode::End, true) => {
                self.buf.row = self.buf.lines.len() - 1;
                self.buf.col = char_len(self.buf.line());
            }
            (KeyCode::Home, _) => {
                let indent = self.buf.line().chars().take_while(|c| *c == ' ').count();
                self.buf.col = if self.buf.col == indent { 0 } else { indent };
            }
            (KeyCode::End, _) => self.buf.col = char_len(self.buf.line()),
            _ => {}
        }
    }

    /// F7 : la liste des problèmes du script, dans la console.
    fn show_problems(&mut self) {
        self.recheck();
        let mut lines = Vec::new();
        for d in &self.report.diagnostics {
            let (r, c) = d.span.map_or((0, 0), |s| self.buf.locate(s.start));
            let kind = match d.severity {
                Severity::Error => Kind::Err,
                _ => Kind::Info,
            };
            lines.push((
                kind,
                format!(
                    "ligne {}:{}  {}  {}",
                    r + 1,
                    c + 1,
                    d.severity.label(),
                    d.message
                ),
            ));
        }
        if let Some(n) = &self.report.suggested_needs {
            lines.push((
                Kind::Info,
                format!(
                    "F8 insère : {}",
                    n.split_whitespace().collect::<Vec<_>>().join(" ")
                ),
            ));
        }
        let n = self.report.diagnostics.len();
        self.say(Kind::Cmd, "▶ vérification du script (F7)");
        if lines.is_empty() {
            self.say(Kind::Info, "aucun problème détecté");
        }
        for (k, l) in lines {
            self.say(k, l);
        }
        self.con_top = None;
        self.status = if n == 0 {
            "aucun problème".into()
        } else {
            format!("{n} problème(s) : voir la console")
        };
    }

    /// Diagnostics par ligne (le plus grave d'abord).
    fn line_marks(&self) -> Vec<Option<(Severity, String)>> {
        let mut marks: Vec<Option<(Severity, String)>> = vec![None; self.buf.lines.len()];
        for d in &self.report.diagnostics {
            let row = d.span.map_or(0, |s| self.buf.locate(s.start).0);
            if marks[row].as_ref().is_none_or(|(s, _)| d.severity < *s) {
                marks[row] = Some((d.severity, d.message.clone()));
            }
        }
        marks
    }

    pub fn draw(&mut self, f: &mut Frame) {
        let [title, main, console, status] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(f.area());
        self.editor_area = main;
        self.console_area = console;

        // titre
        let name = self
            .path
            .as_ref()
            .map_or("(nouveau script)".to_string(), |p| p.display().to_string());
        let t = format!(" VXS — {name}{}", if self.dirty { " ●" } else { "" });
        f.render_widget(
            Paragraph::new(t).style(
                Style::default()
                    .bg(Color::Green)
                    .fg(Color::Black)
                    .add_modifier(Modifier::BOLD),
            ),
            title,
        );

        // éditeur
        let marks = self.line_marks();
        let gutter = self.gutter();
        let height = (main.height as usize).max(1);
        let width = (main.width as usize).saturating_sub(gutter).max(1);
        if self.buf.row < self.top {
            self.top = self.buf.row;
        }
        if self.buf.row >= self.top + height {
            self.top = self.buf.row + 1 - height;
        }
        if self.buf.col < self.left {
            self.left = self.buf.col;
        }
        if self.buf.col >= self.left + width {
            self.left = self.buf.col + 1 - width;
        }
        let funcs = defined_functions(&self.buf.lines.join("\n"));
        let mut lines = Vec::new();
        for (i, mark) in marks.iter().enumerate().skip(self.top).take(height) {
            let (sym, st) = match mark {
                Some((Severity::Error, _)) => ("●", Style::default().fg(Color::Red)),
                Some((Severity::Warning, _)) => ("▲", Style::default().fg(Color::Yellow)),
                Some((Severity::Info, _)) => ("i", Style::default().fg(Color::Blue)),
                None => (" ", Style::default()),
            };
            let num_style = if i == self.buf.row && self.focus == Focus::Editor {
                Style::default().fg(Color::White)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            let mut spans = vec![
                Span::styled(format!("{:>w$} ", i + 1, w = gutter - 3), num_style),
                Span::styled(sym, st),
                Span::raw(" "),
            ];
            spans.extend(render_line(&self.buf.lines[i], &funcs, self.left, width).spans);
            lines.push(Line::from(spans));
        }
        f.render_widget(Paragraph::new(lines), main);

        // console : historique puis ligne de saisie
        let focused = self.focus == Focus::Console;
        let border = if focused {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let h = self.console_height();
        let max = self.max_top();
        let top = self.con_top.unwrap_or(max).min(max);
        let more_below = top < max;
        let mut v: Vec<Line> = self
            .rows()
            .into_iter()
            .skip(top)
            .take(h)
            .map(|(k, l)| {
                let st = match k {
                    Kind::Out => Style::default(),
                    Kind::Err => Style::default().fg(Color::LightRed),
                    Kind::Cmd => Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                    Kind::Info => Style::default().fg(Color::DarkGray),
                };
                Line::styled(l, st)
            })
            .collect();
        while v.len() < h {
            v.push(Line::raw(""));
        }
        let ps = "VXS ❯ ";
        let in_width = (console.width as usize).saturating_sub(2 + char_len(ps) + 1);
        let in_left = self.in_col.saturating_sub(in_width);
        let shown: String = self.input.chars().skip(in_left).take(in_width).collect();
        let mut input_spans = vec![Span::styled(
            ps,
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )];
        input_spans.extend(render_line(&shown, &funcs, 0, in_width).spans);
        v.push(Line::from(input_spans));
        let ctitle = if more_below {
            " Console — ↓ suite plus bas (molette, PgSuiv) ".to_string()
        } else {
            " Console ".to_string()
        };
        f.render_widget(
            Paragraph::new(v).block(Block::bordered().border_style(border).title(ctitle)),
            console,
        );

        if !matches!(self.prompt, Some(Prompt::SaveAs(_))) && !self.help {
            match self.focus {
                Focus::Editor => f.set_cursor_position((
                    (main.x as usize + gutter + self.buf.col - self.left) as u16,
                    (main.y as usize + self.buf.row - self.top) as u16,
                )),
                Focus::Console => f.set_cursor_position((
                    (console.x as usize + 1 + char_len(ps) + self.in_col - in_left) as u16,
                    (console.y as usize + 1 + h) as u16,
                )),
            }
        }

        // barre d'état : message du problème sur la ligne courante, sinon l'état
        let cur = if self.focus == Focus::Editor {
            marks.get(self.buf.row).cloned().flatten().map(|(_, m)| m)
        } else {
            None
        };
        let left = match &self.prompt {
            Some(Prompt::SaveAs(n)) => {
                format!(" Enregistrer sous : {n}▏ (Entrée valider, Échap annuler)")
            }
            Some(Prompt::Find(q)) => {
                format!(
                    " Chercher : {q}▏ (Entrée suivant, Échap fermer) · {}",
                    self.status
                )
            }
            // l'avertissement de Ctrl-Q passe avant le problème de la ligne
            None if self.quit_armed => format!(" ⚠ {}", self.status),
            None => cur.map_or_else(|| format!(" {}", self.status), |m| format!(" ⚠ {m}")),
        };
        let pos = match self.focus {
            Focus::Editor => format!("L{} C{} ", self.buf.row + 1, self.buf.col + 1),
            Focus::Console => "console ".to_string(),
        };
        let pad = (status.width as usize).saturating_sub(char_len(&left) + pos.len());
        f.render_widget(
            Paragraph::new(format!("{left}{}{pos}", " ".repeat(pad)))
                .style(Style::default().bg(Color::DarkGray).fg(Color::White)),
            status,
        );

        if self.help {
            let area = centered(f.area(), 92, 25);
            f.render_widget(Clear, area);
            let text = "\
Script (en haut)
  F5            exécuter (enregistre d'abord)    F6  simuler : rien n'est modifié
  F7            vérifier                          F8  insérer le bloc needs proposé
  Ctrl-S        enregistrer                       Ctrl-Z / Ctrl-Y  annuler, rétablir
  Ctrl-F        chercher (Entrée : suivant)       Tab  indenter
  Échap         arrêter l'exécution               collage : le texte est inséré tel quel

Console (en bas)
  Entrée        exécuter la commande tapée        ↑ ↓  commandes précédentes
  Tab           compléter (commande, chemin)      Échap  vider la ligne
  PgPréc/PgSuiv faire défiler                     clear  vider la console
  Chaque commande s'exécute à part : une variable du script n'y existe pas.
  Sélection et copie : pas encore ; utilisez le clic droit du terminal.

Partout
  F2 ou clic    passer de l'éditeur à la console  molette  faire défiler
  F1            cette aide                        Ctrl-Q  quitter

Marge : ● erreur  ▲ attention  i info ; le message s'affiche dans la barre d'état.
Aide du langage : tapez `help` dans la console (`help ls`, `help needs`…).

                       (une touche pour fermer)";
            f.render_widget(
                Paragraph::new(text).block(Block::bordered().title(" Aide — VXS ")),
                area,
            );
        }
    }
}

fn centered(r: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(r.width);
    let h = h.min(r.height);
    Rect::new(r.x + (r.width - w) / 2, r.y + (r.height - h) / 2, w, h)
}

/// Lance l'IDE dans le terminal.
pub fn run(path: Option<PathBuf>) -> std::io::Result<()> {
    let mut app = App::new(path)?;
    let mut terminal = ratatui::init();
    let _ = crossterm::execute!(
        std::io::stdout(),
        crossterm::event::EnableMouseCapture,
        crossterm::event::EnableBracketedPaste
    );
    let r = (|| -> std::io::Result<()> {
        while !app.quit {
            app.poll();
            terminal.draw(|f| app.draw(f))?;
            if event::poll(Duration::from_millis(80))? {
                match event::read()? {
                    Event::Key(k) if k.kind == KeyEventKind::Press => app.key(k),
                    Event::Mouse(m) => app.mouse(m),
                    Event::Paste(s) if app.prompt.is_none() && !app.help => app.paste(&s),
                    _ => {}
                }
            }
        }
        Ok(())
    })();
    let _ = crossterm::execute!(
        std::io::stdout(),
        crossterm::event::DisableMouseCapture,
        crossterm::event::DisableBracketedPaste
    );
    ratatui::restore();
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn typed(b: &mut Buffer, s: &str) {
        for c in s.chars() {
            if c == '\n' {
                b.newline()
            } else {
                b.insert_char(c)
            }
        }
    }

    #[test]
    fn typing_with_auto_indent() {
        let mut b = Buffer::new("");
        typed(&mut b, "if $x {\nprint 1\n}");
        assert_eq!(b.lines, ["if $x {", "    print 1", "}"]);
    }

    #[test]
    fn backspace_removes_indent_level_and_joins() {
        let mut b = Buffer::new("a\n        b");
        b.row = 1;
        b.col = 8;
        b.backspace();
        assert_eq!(b.lines[1], "    b");
        b.col = 0;
        b.backspace();
        assert_eq!(b.lines, ["a    b"]);
        assert_eq!((b.row, b.col), (0, 1));
    }

    #[test]
    fn unicode_and_delete() {
        let mut b = Buffer::new("éà");
        b.col = 1;
        b.insert_char('ç');
        assert_eq!(b.lines[0], "éçà");
        b.delete();
        assert_eq!(b.lines[0], "éç");
        b.move_by(0, 1);
        b.delete();
        assert_eq!(b.lines[0], "éç");
    }

    #[test]
    fn locate_offsets() {
        let b = Buffer::new("ab\ncdé\nf");
        assert_eq!(b.locate(0), (0, 0));
        assert_eq!(b.locate(4), (1, 1));
        assert_eq!(b.locate(8), (2, 0));
    }

    #[test]
    fn set_needs_inserts_or_replaces() {
        let mut b = Buffer::new("# titre\nls .");
        b.set_needs("needs {\n    read .\n}");
        assert_eq!(
            b.lines,
            ["# titre", "needs {", "    read .", "}", "", "ls ."]
        );
        b.set_needs("needs {\n    read .\n    run git\n}");
        assert_eq!(
            b.lines,
            [
                "# titre",
                "needs {",
                "    read .",
                "    run git",
                "}",
                "",
                "ls ."
            ]
        );
        let mut b = Buffer::new("needs: fs.read .\nls .");
        b.set_needs("needs {\n    read .\n}");
        assert_eq!(b.lines, ["needs {", "    read .", "}", "ls ."]);
    }

    fn key(app: &mut App, code: KeyCode, ctrl: bool) {
        let m = if ctrl {
            KeyModifiers::CONTROL
        } else {
            KeyModifiers::NONE
        };
        app.key(KeyEvent::new(code, m));
    }

    #[test]
    fn app_edits_undo_and_checks() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.vxs");
        let mut app = App::new(Some(p.clone())).unwrap();
        for c in "print $x".chars() {
            key(&mut app, KeyCode::Char(c), false);
        }
        assert!(
            app.report.has_errors(),
            "variable inconnue détectée en direct"
        );
        key(&mut app, KeyCode::Char('z'), true);
        assert_eq!(app.buf.lines[0], "print $");
        key(&mut app, KeyCode::Char('y'), true);
        assert_eq!(app.buf.lines[0], "print $x");
        key(&mut app, KeyCode::Char('s'), true);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "print $x\n");
        // quitter : pas de confirmation, rien n'est modifié
        key(&mut app, KeyCode::Char('q'), true);
        assert!(app.quit);
    }

    #[test]
    fn quit_asks_confirmation_when_dirty() {
        let mut app = App::new(None).unwrap();
        key(&mut app, KeyCode::Char('a'), false);
        key(&mut app, KeyCode::Char('q'), true);
        assert!(!app.quit);
        key(&mut app, KeyCode::Char('q'), true);
        assert!(app.quit);
    }

    #[test]
    fn f8_inserts_needs() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("s.vxs"), "ls ./docs\n").unwrap();
        let mut app = App::new(Some(d.path().join("s.vxs"))).unwrap();
        key(&mut app, KeyCode::F(8), false);
        assert_eq!(&app.buf.lines[..3], ["needs {", "    read   ./docs", "}"]);
    }

    #[test]
    fn renders_title_code_and_problems() {
        let mut app = App::new(None).unwrap();
        for c in "\nprint $inconnue".chars() {
            if c == '\n' {
                key(&mut app, KeyCode::Enter, false);
            } else {
                key(&mut app, KeyCode::Char(c), false);
            }
        }
        let mut term = Terminal::new(TestBackend::new(90, 24)).unwrap();
        term.draw(|f| app.draw(f)).unwrap();
        let screen: String = term
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(screen.contains("VXS — (nouveau script)"));
        assert!(screen.contains("print \"Bonjour\""));
        assert!(screen.contains("Console"));
        assert!(screen.contains("VXS ❯"));
        assert!(screen.contains("`$inconnue` inconnue"));
        app.help = true;
        term.draw(|f| app.draw(f)).unwrap();
        let screen: String = term
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(screen.contains("Script (en haut)"));
    }

    fn screen_of(app: &mut App, w: u16, h: u16) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| app.draw(f)).unwrap();
        let buf = term.backend().buffer().clone();
        (0..h)
            .map(|y| {
                (0..w)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn f2_switches_focus_and_console_edits_input() {
        let mut app = App::new(None).unwrap();
        key(&mut app, KeyCode::F(2), false);
        assert_eq!(app.focus, Focus::Console);
        for c in "ls .".chars() {
            key(&mut app, KeyCode::Char(c), false);
        }
        assert_eq!(app.input, "ls .");
        // les touches de la console ne touchent pas au script
        assert_eq!(app.buf.lines[1], "print \"Bonjour\"");
        key(&mut app, KeyCode::Left, false);
        key(&mut app, KeyCode::Backspace, false);
        assert_eq!(app.input, "ls.");
        let s = screen_of(&mut app, 90, 24);
        assert!(s.contains("VXS ❯ ls."), "{s}");
        key(&mut app, KeyCode::F(2), false);
        assert_eq!(app.focus, Focus::Editor);
    }

    #[test]
    fn console_clear_and_history() {
        let mut app = App::new(None).unwrap();
        app.focus = Focus::Console;
        for c in "clear".chars() {
            key(&mut app, KeyCode::Char(c), false);
        }
        key(&mut app, KeyCode::Enter, false);
        assert!(app.console.is_empty());
        assert!(app.input.is_empty());
        key(&mut app, KeyCode::Up, false);
        assert_eq!(app.input, "clear");
        key(&mut app, KeyCode::Down, false);
        assert_eq!(app.input, "");
    }

    #[test]
    fn f7_lists_problems_in_console() {
        let mut app = App::new(None).unwrap();
        key(&mut app, KeyCode::Char('$'), false);
        key(&mut app, KeyCode::Char('z'), false);
        key(&mut app, KeyCode::F(7), false);
        let text: Vec<&str> = app.console.iter().map(|(_, l)| l.as_str()).collect();
        assert!(text.iter().any(|l| l.contains("vérification")), "{text:?}");
        assert!(text.iter().any(|l| l.starts_with("ligne 1:")), "{text:?}");
    }

    #[test]
    fn console_scrolls_and_shows_start_of_long_output() {
        let mut app = App::new(None).unwrap();
        let _ = screen_of(&mut app, 90, 30);
        let h = app.console_height();
        app.run_start = app.console.len();
        app.say(Kind::Cmd, "▶ exécution de x.vxs");
        for i in 0..40 {
            app.say(Kind::Out, format!("ligne {i}"));
        }
        // fin d'exécution simulée : la vue revient au début de la sortie
        app.con_top = Some(app.run_start);
        let s = screen_of(&mut app, 90, 30);
        assert!(s.contains("▶ exécution de x.vxs"), "{s}");
        assert!(s.contains("suite plus bas"), "{s}");
        app.scroll_console(1000);
        assert_eq!(app.con_top, None);
        let s = screen_of(&mut app, 90, 30);
        assert!(s.contains("ligne 39"));
        assert!(h > 3);
        app.focus = Focus::Console;
        key(&mut app, KeyCode::PageUp, false);
        assert!(app.con_top.is_some());
    }

    #[test]
    fn console_long_lines_wrap() {
        let mut app = App::new(None).unwrap();
        app.console.clear();
        let long = format!("[DRY] mv {} ./destination-finale", "x".repeat(70));
        app.say(Kind::Out, long);
        let screen = screen_of(&mut app, 60, 20);
        assert!(screen.contains("destination-finale"), "{screen}");
    }

    #[test]
    fn find_paste_tab_escape_and_quit_message() {
        let mut app = App::new(None).unwrap();
        app.buf = Buffer::new("let a = 1\nprint bonjour\n");
        key(&mut app, KeyCode::Char('f'), true);
        for c in "bonj".chars() {
            key(&mut app, KeyCode::Char(c), false);
        }
        key(&mut app, KeyCode::Enter, false);
        assert_eq!((app.buf.row, app.buf.col), (1, 6));
        key(&mut app, KeyCode::Esc, false);
        assert!(app.prompt.is_none());
        // un collage n'est pas réindenté
        app.buf = Buffer::new("");
        app.paste("for x in [1] {\n    print $x\n}");
        assert_eq!(app.buf.text(), "for x in [1] {\n    print $x\n}");
        // Tab complète dans la console, Échap vide la ligne
        app.focus = Focus::Console;
        app.input = "lengt".into();
        app.in_col = 5;
        key(&mut app, KeyCode::Tab, false);
        assert_eq!(app.input, "length");
        key(&mut app, KeyCode::Esc, false);
        assert!(app.input.is_empty());
        // Ctrl-Q : l'avertissement se voit même sur une ligne en erreur
        app.focus = Focus::Editor;
        app.buf = Buffer::new("print $inconnue\n");
        app.dirty = true;
        app.recheck();
        key(&mut app, KeyCode::Char('q'), true);
        let screen = screen_of(&mut app, 120, 24);
        assert!(screen.contains("Ctrl-Q à nouveau"), "{screen}");
    }
}
