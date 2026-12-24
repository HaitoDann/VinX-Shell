//! `vxs --profile script.vxs` : temps passé sur chaque ligne du script.
//!
//! Le temps est « inclusif » : la ligne d'une boucle compte aussi son corps.
//! Pendant le profilage, la machine virtuelle est coupée pour que chaque
//! instruction soit mesurée (le script tourne donc un peu plus lentement).

use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Profile {
    /// position de début d'instruction → (passages, temps cumulé)
    spots: HashMap<usize, (u64, Duration)>,
    /// vrai le temps d'entrer dans l'instruction mesurée (évite de la
    /// mesurer deux fois)
    pub(crate) busy: bool,
    started: Option<Instant>,
}

impl Profile {
    pub fn new() -> Self {
        Profile {
            started: Some(Instant::now()),
            ..Default::default()
        }
    }

    pub(crate) fn record(&mut self, at: usize, d: Duration) {
        let e = self.spots.entry(at).or_default();
        e.0 += 1;
        e.1 += d;
    }

    /// Rapport : les lignes les plus coûteuses d'abord.
    pub fn report(&self, src: &str) -> String {
        let total = self.started.map(|s| s.elapsed()).unwrap_or_default();
        let mut lines: HashMap<usize, (u64, Duration)> = HashMap::new();
        for (&at, &(n, d)) in &self.spots {
            if at > src.len() {
                continue; // instruction d'un module chargé par `use`
            }
            let line = src[..at].matches('\n').count() + 1;
            let e = lines.entry(line).or_default();
            // plusieurs instructions sur une ligne : on garde la plus longue
            if d > e.1 {
                *e = (n, d);
            }
        }
        let mut rows: Vec<_> = lines.into_iter().collect();
        rows.sort_by(|a, b| b.1 .1.cmp(&a.1 .1).then(a.0.cmp(&b.0)));
        let text: Vec<&str> = src.lines().collect();
        let mut out = format!(
            "\nprofil : {} au total (temps inclusif, les 15 lignes les plus longues)\n  ligne    temps   part  passages  code\n",
            ms(total)
        );
        for (line, (n, d)) in rows.into_iter().take(15) {
            let part = if total.is_zero() {
                0.0
            } else {
                d.as_secs_f64() * 100.0 / total.as_secs_f64()
            };
            let code: String = text
                .get(line - 1)
                .map(|l| l.trim())
                .unwrap_or("")
                .chars()
                .take(50)
                .collect();
            out += &format!("  {line:>5} {:>8} {part:>5.1}% {n:>9}  {code}\n", ms(d));
        }
        out
    }
}

fn ms(d: Duration) -> String {
    let m = d.as_secs_f64() * 1000.0;
    if m >= 1000.0 {
        format!("{:.2} s", m / 1000.0)
    } else {
        format!("{m:.2} ms")
    }
}
