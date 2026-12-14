//! Vue navigable des grands tableaux, dans le REPL.
//!
//! Quand un tableau dépasse la hauteur du terminal, il s'affiche dans une
//! vue plein écran : ↑ ↓ (ou j k) ligne par ligne, Page↑ Page↓ (ou espace),
//! Début Fin (g G), ← → pour les colonnes trop larges, `/` pour chercher
//! (n : suivant), q ou Échap pour quitter. Les deux lignes d'en-tête restent
//! visibles. `VXS_PAGER=0` désactive la vue.

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::{cursor, execute, queue, style, terminal};
use std::io::Write;

/// Faut-il la vue navigable pour ces lignes ? Un tableau de records plus
/// haut que le terminal (et `VXS_PAGER` différent de 0).
pub fn wanted(rows: &[crate::value::Value]) -> bool {
    use std::io::IsTerminal;
    if std::env::var("VXS_PAGER").is_ok_and(|v| v == "0") || !std::io::stdout().is_terminal() {
        return false;
    }
    let Ok((_, h)) = terminal::size() else {
        return false;
    };
    rows.len() + 2 > h as usize
        && rows
            .iter()
            .all(|r| matches!(r, crate::value::Value::Record(_)))
}

/// État de la vue (séparé de l'affichage, pour les tests).
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub top: usize,
    pub left: usize,
    pub rows: usize,
    pub height: usize,
    pub width: usize,
    pub max_width: usize,
    pub search: Option<String>,
}

pub enum Action {
    Continue,
    Quit,
    /// Saisie d'une recherche (après `/`).
    Search,
}

impl View {
    pub fn new(rows: usize, max_width: usize, (width, height): (usize, usize)) -> View {
        View {
            top: 0,
            left: 0,
            rows,
            height,
            width,
            max_width,
            search: None,
        }
    }

    /// Lignes de données visibles (hors en-tête et barre d'état).
    pub fn page(&self) -> usize {
        self.height.saturating_sub(3).max(1)
    }

    fn last_top(&self) -> usize {
        self.rows.saturating_sub(self.page())
    }

    pub fn key(&mut self, k: KeyEvent, body: &[String]) -> Action {
        let page = self.page();
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => return Action::Quit,
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                return Action::Quit
            }
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Enter => self.top += 1,
            KeyCode::Up | KeyCode::Char('k') => self.top = self.top.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => self.top += page,
            KeyCode::PageUp | KeyCode::Char('b') => self.top = self.top.saturating_sub(page),
            KeyCode::Home | KeyCode::Char('g') => self.top = 0,
            KeyCode::End | KeyCode::Char('G') => self.top = self.last_top(),
            KeyCode::Right | KeyCode::Char('l') => self.left += 8,
            KeyCode::Left | KeyCode::Char('h') => self.left = self.left.saturating_sub(8),
            KeyCode::Char('/') => return Action::Search,
            KeyCode::Char('n') => self.find_next(body, self.top + 1),
            _ => {}
        }
        self.clamp();
        Action::Continue
    }

    fn clamp(&mut self) {
        self.top = self.top.min(self.last_top());
        self.left = self.left.min(
            self.max_width
                .saturating_sub(self.width.min(self.max_width)),
        );
    }

    /// Va à la prochaine ligne qui contient le texte cherché (à partir de `from`).
    pub fn find_next(&mut self, body: &[String], from: usize) {
        let Some(q) = self.search.as_ref().map(|s| s.to_lowercase()) else {
            return;
        };
        if q.is_empty() {
            return;
        }
        let n = body.len();
        for i in 0..n {
            let idx = (from + i) % n;
            if body[idx].to_lowercase().contains(&q) {
                self.top = idx;
                break;
            }
        }
        self.clamp();
    }
}

/// Tranche d'une ligne, en caractères (colonnes `left..left+width`).
fn slice(line: &str, left: usize, width: usize) -> String {
    line.chars().skip(left).take(width).collect()
}

/// Affiche `table` (en-tête sur deux lignes, puis les données) dans la vue
/// plein écran. Rend la main quand l'utilisateur quitte.
pub fn show(table: &str) -> std::io::Result<()> {
    let lines: Vec<String> = table.lines().map(str::to_string).collect();
    if lines.len() < 3 {
        println!("{table}");
        return Ok(());
    }
    let (head, body) = lines.split_at(2);
    let max_width = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    let (w, h) = terminal::size()?;
    let mut view = View::new(body.len(), max_width, (w as usize, h as usize));
    let mut out = std::io::stdout();
    terminal::enable_raw_mode()?;
    execute!(out, terminal::EnterAlternateScreen, cursor::Hide)?;
    let r = (|| -> std::io::Result<()> {
        let mut typing: Option<String> = None;
        loop {
            draw(&mut out, head, body, &view, typing.as_deref())?;
            let Event::Key(k) = event::read()? else {
                if let Ok((w, h)) = terminal::size() {
                    view.width = w as usize;
                    view.height = h as usize;
                    view.clamp();
                }
                continue;
            };
            if k.kind != KeyEventKind::Press {
                continue;
            }
            if let Some(t) = typing.as_mut() {
                match k.code {
                    KeyCode::Enter => {
                        view.search = typing.take();
                        let from = view.top;
                        view.find_next(body, from);
                    }
                    KeyCode::Esc => typing = None,
                    KeyCode::Backspace => {
                        t.pop();
                    }
                    KeyCode::Char(c) => t.push(c),
                    _ => {}
                }
                continue;
            }
            match view.key(k, body) {
                Action::Quit => return Ok(()),
                Action::Search => typing = Some(String::new()),
                Action::Continue => {}
            }
        }
    })();
    execute!(out, cursor::Show, terminal::LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;
    r
}

fn draw(
    out: &mut impl Write,
    head: &[String],
    body: &[String],
    v: &View,
    typing: Option<&str>,
) -> std::io::Result<()> {
    queue!(
        out,
        terminal::Clear(terminal::ClearType::All),
        cursor::MoveTo(0, 0)
    )?;
    for l in head {
        queue!(
            out,
            style::SetAttribute(style::Attribute::Bold),
            style::Print(slice(l, v.left, v.width)),
            style::SetAttribute(style::Attribute::Reset),
            style::Print("\r\n")
        )?;
    }
    let q = v.search.as_ref().map(|s| s.to_lowercase());
    for l in body.iter().skip(v.top).take(v.page()) {
        let hit = q
            .as_ref()
            .is_some_and(|q| !q.is_empty() && l.to_lowercase().contains(q));
        if hit {
            queue!(out, style::SetAttribute(style::Attribute::Reverse))?;
        }
        queue!(out, style::Print(slice(l, v.left, v.width)))?;
        if hit {
            queue!(out, style::SetAttribute(style::Attribute::Reset))?;
        }
        queue!(out, style::Print("\r\n"))?;
    }
    let status = match typing {
        Some(t) => format!("/{t}"),
        None => format!(
            " lignes {}–{} sur {} · ↑↓ PgPréc PgSuiv · ←→ colonnes · / chercher · q quitter ",
            v.top + 1,
            (v.top + v.page()).min(v.rows),
            v.rows
        ),
    };
    queue!(
        out,
        cursor::MoveTo(0, v.height.saturating_sub(1) as u16),
        style::SetAttribute(style::Attribute::Reverse),
        style::Print(slice(&status, 0, v.width)),
        style::SetAttribute(style::Attribute::Reset)
    )?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    #[test]
    fn navigation_stays_in_bounds() {
        let body: Vec<String> = (0..100).map(|i| format!("ligne {i}")).collect();
        let mut v = View::new(100, 300, (80, 23));
        assert_eq!(v.page(), 20);
        v.key(key(KeyCode::Up), &body);
        assert_eq!(v.top, 0);
        v.key(key(KeyCode::PageDown), &body);
        assert_eq!(v.top, 20);
        v.key(key(KeyCode::End), &body);
        assert_eq!(v.top, 80);
        v.key(key(KeyCode::Down), &body);
        assert_eq!(v.top, 80);
        v.key(key(KeyCode::Right), &body);
        assert_eq!(v.left, 8);
        for _ in 0..100 {
            v.key(key(KeyCode::Right), &body);
        }
        assert_eq!(v.left, 220);
        v.search = Some("LIGNE 42".into());
        v.find_next(&body, 0);
        assert_eq!(v.top, 42);
        assert!(matches!(
            v.key(key(KeyCode::Char('q')), &body),
            Action::Quit
        ));
    }
}
