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
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};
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
enum Panel {
    Problems,
    Output,
}

enum Prompt {
    SaveAs(String),
}

struct Running {
    child: Child,
    rx: Receiver<String>,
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
    output: Vec<String>,
    panel: Panel,
    status: String,
    prompt: Option<Prompt>,
    help: bool,
    quit_armed: bool,
    running: Option<Running>,
    pub quit: bool,
}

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
            output: Vec::new(),
            panel: Panel::Problems,
            status: "F1 aide · F5 exécuter · F6 simuler · Ctrl-S enregistrer · Ctrl-Q quitter"
                .into(),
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

    fn run(&mut self, dry: bool) {
        if self.running.is_some() {
            return;
        }
        if !self.save() {
            self.status = "enregistrez d'abord le script (nom de fichier ci-dessous)".into();
            return;
        }
        let path = self.path.clone().unwrap();
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("vxs"));
        let mut cmd = Command::new(exe);
        if dry {
            cmd.arg("--dry-run");
        }
        cmd.arg(&path)
            .current_dir(self.workdir())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        match cmd.spawn() {
            Ok(mut child) => {
                let (tx, rx) = channel();
                for pipe in [
                    child
                        .stdout
                        .take()
                        .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
                    child
                        .stderr
                        .take()
                        .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
                ]
                .into_iter()
                .flatten()
                {
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        use std::io::BufRead;
                        for line in std::io::BufReader::new(pipe).lines().map_while(Result::ok) {
                            if tx.send(line).is_err() {
                                break;
                            }
                        }
                    });
                }
                self.output = vec![format!(
                    "── {} {} ──",
                    if dry {
                        "simulation de"
                    } else {
                        "exécution de"
                    },
                    path.display()
                )];
                self.panel = Panel::Output;
                self.running = Some(Running { child, rx });
                self.status = "en cours… (Échap pour arrêter)".into();
            }
            Err(e) => self.status = format!("impossible de lancer vxs : {e}"),
        }
    }

    /// Récupère la sortie du script en cours ; appelé à chaque tour de boucle.
    pub fn poll(&mut self) {
        let Some(r) = &mut self.running else { return };
        while let Ok(l) = r.rx.try_recv() {
            self.output.push(l);
        }
        if let Ok(Some(st)) = r.child.try_wait() {
            // vide ce qui reste dans les tuyaux
            std::thread::sleep(Duration::from_millis(20));
            while let Ok(l) = r.rx.try_recv() {
                self.output.push(l);
            }
            let msg = match st.code() {
                Some(0) => "── terminé ──".to_string(),
                Some(c) => format!("── terminé avec le code {c} ──"),
                None => "── arrêté ──".to_string(),
            };
            self.output.push(msg.clone());
            self.status = msg.trim_matches(|c| c == '─' || c == ' ').to_string();
            self.running = None;
        }
    }

    fn stop(&mut self) {
        if let Some(r) = &mut self.running {
            let _ = r.child.kill();
            self.status = "arrêt demandé".into();
        }
    }

    pub fn key(&mut self, k: KeyEvent) {
        if self.help {
            self.help = false;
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
        match (k.code, ctrl) {
            (KeyCode::Char('q'), true) => {
                if self.dirty && !self.quit_armed {
                    self.quit_armed = true;
                    self.status = "modifications non enregistrées : Ctrl-Q à nouveau pour quitter sans enregistrer".into();
                } else {
                    self.stop();
                    self.quit = true;
                }
            }
            (KeyCode::Char('s'), true) => {
                self.save();
            }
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
            (KeyCode::Char('c'), true) | (KeyCode::Esc, _) => self.stop(),
            (KeyCode::F(1), _) => self.help = true,
            (KeyCode::F(2), _) => {
                self.panel = if self.panel == Panel::Problems {
                    Panel::Output
                } else {
                    Panel::Problems
                }
            }
            (KeyCode::F(5), _) => self.run(false),
            (KeyCode::F(6), _) => self.run(true),
            (KeyCode::F(7), _) => {
                self.recheck();
                self.panel = Panel::Problems;
                let n = self.report.diagnostics.len();
                self.status = if n == 0 {
                    "aucun problème".into()
                } else {
                    format!("{n} problème(s)")
                };
            }
            (KeyCode::F(8), _) => match self.report.suggested_needs.clone() {
                Some(n) => {
                    self.edit(|b| b.set_needs(&n));
                    self.status = "bloc needs inséré".into();
                }
                None => self.status = "aucun bloc needs à proposer".into(),
            },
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
        let [title, main, panel, status] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(5),
            Constraint::Length(9),
            Constraint::Length(1),
        ])
        .areas(f.area());

        // titre
        let name = self
            .path
            .as_ref()
            .map_or("(nouveau script)".to_string(), |p| p.display().to_string());
        let t = format!(" VXS IDE — {name}{}", if self.dirty { " ●" } else { "" });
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
        let gutter = format!("{}", self.buf.lines.len()).len().max(3) + 3;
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
            let num_style = if i == self.buf.row {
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
        if self.prompt.is_none() && !self.help {
            f.set_cursor_position((
                (main.x as usize + gutter + self.buf.col - self.left) as u16,
                (main.y as usize + self.buf.row - self.top) as u16,
            ));
        }

        // panneau du bas
        let (ptitle, plines): (String, Vec<Line>) = match self.panel {
            Panel::Problems => {
                let mut v: Vec<Line> = self
                    .report
                    .diagnostics
                    .iter()
                    .map(|d| {
                        let (r, c) = d.span.map_or((0, 0), |s| self.buf.locate(s.start));
                        let st = match d.severity {
                            Severity::Error => Style::default().fg(Color::Red),
                            Severity::Warning => Style::default().fg(Color::Yellow),
                            Severity::Info => Style::default().fg(Color::Blue),
                        };
                        Line::from(vec![
                            Span::styled(
                                format!("{:>4}:{:<3} {:<9} ", r + 1, c + 1, d.severity.label()),
                                st,
                            ),
                            Span::raw(d.message.clone()),
                        ])
                    })
                    .collect();
                if let Some(n) = &self.report.suggested_needs {
                    v.push(Line::from(vec![
                        Span::styled(
                            "  F8 ",
                            Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(format!(
                            "insérer : {}",
                            n.split_whitespace().collect::<Vec<_>>().join(" ")
                        )),
                    ]));
                }
                if v.is_empty() {
                    v.push(Line::styled(
                        "  aucun problème détecté",
                        Style::default().fg(Color::Green),
                    ));
                }
                (
                    format!(
                        " Problèmes ({}) — F2 : sortie ",
                        self.report.diagnostics.len()
                    ),
                    v,
                )
            }
            Panel::Output => {
                let inner = panel.height.saturating_sub(2) as usize;
                let start = self.output.len().saturating_sub(inner);
                let v = self.output[start..]
                    .iter()
                    .map(|l| Line::raw(l.clone()))
                    .collect();
                (" Sortie — F2 : problèmes ".to_string(), v)
            }
        };
        f.render_widget(
            Paragraph::new(plines).block(Block::bordered().title(ptitle)),
            panel,
        );

        // barre d'état : message du problème sur la ligne courante, sinon l'état
        let cur = marks.get(self.buf.row).cloned().flatten().map(|(_, m)| m);
        let left = match &self.prompt {
            Some(Prompt::SaveAs(n)) => {
                format!(" Enregistrer sous : {n}▏ (Entrée valider, Échap annuler)")
            }
            None => cur.map_or_else(|| format!(" {}", self.status), |m| format!(" ⚠ {m}")),
        };
        let pos = format!("L{} C{} ", self.buf.row + 1, self.buf.col + 1);
        let pad = (status.width as usize).saturating_sub(char_len(&left) + pos.len());
        f.render_widget(
            Paragraph::new(format!("{left}{}{pos}", " ".repeat(pad)))
                .style(Style::default().bg(Color::DarkGray).fg(Color::White)),
            status,
        );

        if self.help {
            let area = centered(f.area(), 72, 22);
            f.render_widget(Clear, area);
            let text = "\
Raccourcis
  F5            exécuter le script (enregistré d'abord)
  F6            simuler (--dry-run) : rien n'est modifié
  Échap/Ctrl-C  arrêter l'exécution
  F7            vérifier         F8  insérer le bloc needs proposé  
  F2            panneau Problèmes / Sortie
  Ctrl-S        enregistrer      Ctrl-Q  quitter
  Ctrl-Z/Ctrl-Y annuler / rétablir
  Tab           indenter         Début/Fin, PgPréc/PgSuiv, Ctrl-Début/Fin

Marge : ● erreur   ▲ attention. Le message de la ligne courante
s'affiche dans la barre d'état.

Aide du langage : lancez `vxs`, puis `help`, `help needs`, `help ls`…

                 (une touche pour fermer)";
            f.render_widget(
                Paragraph::new(text)
                    .wrap(Wrap { trim: false })
                    .block(Block::bordered().title(" Aide — VXS IDE ")),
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
    let r = (|| -> std::io::Result<()> {
        while !app.quit {
            app.poll();
            terminal.draw(|f| app.draw(f))?;
            if event::poll(Duration::from_millis(80))? {
                if let Event::Key(k) = event::read()? {
                    if k.kind == KeyEventKind::Press {
                        app.key(k);
                    }
                }
            }
        }
        Ok(())
    })();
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
        assert!(screen.contains("VXS IDE"));
        assert!(screen.contains("print \"Bonjour\""));
        assert!(screen.contains("Problèmes"));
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
        assert!(screen.contains("Raccourcis"));
    }
}
