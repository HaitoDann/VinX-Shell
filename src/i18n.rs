//! Langue des messages : français ou anglais, choisie d'après le système.
//!
//! Le code écrit ses messages en français. Si la langue du système n'est pas
//! le français, `tr` les traduit au moment de l'affichage grâce au catalogue
//! de `i18n_en.rs` (modèle français → modèle anglais). Un message absent du
//! catalogue reste en français : rien ne casse.
//!
//! Ordre de choix : VXS_LANG, puis LC_ALL, LC_MESSAGES, LANG. Une valeur qui
//! commence par « fr » donne le français ; toute autre valeur l'anglais.
//! Sans aucune de ces variables : français sous Unix (comportement d'avant),
//! langue de l'interface sous Windows.

use regex::Regex;
use std::sync::OnceLock;

/// Vrai si les messages doivent être en anglais.
pub fn english() -> bool {
    static EN: OnceLock<bool> = OnceLock::new();
    *EN.get_or_init(|| {
        for var in ["VXS_LANG", "LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(v) = std::env::var(var) {
                let v = v.trim();
                if v.is_empty() {
                    continue;
                }
                // C / POSIX : aucune langue choisie, on continue
                let base = v.split('.').next().unwrap_or(v);
                if base == "C" || base == "POSIX" {
                    continue;
                }
                return !is_french(v);
            }
        }
        system_english()
    })
}

fn is_french(v: &str) -> bool {
    v.to_ascii_lowercase().starts_with("fr")
}

#[cfg(windows)]
fn system_english() -> bool {
    // langue de l'interface : 0x0C = français (identifiant de langue primaire)
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    let id = unsafe { GetUserDefaultUILanguage() };
    id & 0x3ff != 0x0c
}

#[cfg(not(windows))]
fn system_english() -> bool {
    false
}

struct Entry {
    re: Regex,
    en: &'static str,
}

fn catalog() -> &'static [Entry] {
    static C: OnceLock<Vec<Entry>> = OnceLock::new();
    C.get_or_init(|| {
        let mut v: Vec<_> = crate::i18n_en::EN.to_vec();
        v.sort_by_key(|(fr, _)| std::cmp::Reverse(fr.len()));
        v.into_iter()
            .map(|(fr, en)| Entry {
                re: template_regex(fr),
                en,
            })
            .collect()
    })
}

/// `"{} n'est pas un dossier"` → `^(.*?) n'est pas un dossier$`
fn template_regex(fr: &str) -> Regex {
    let mut pat = String::from("^");
    let mut rest = fr;
    while let Some(i) = rest.find('{') {
        pat.push_str(&regex::escape(&rest[..i]));
        let j = rest[i..].find('}').map_or(rest.len(), |j| i + j + 1);
        pat.push_str("(.*?)");
        rest = &rest[j..];
    }
    pat.push_str(&regex::escape(rest));
    pat.push('$');
    Regex::new(&format!("(?s){pat}")).expect("modèle du catalogue")
}

/// Traduit un message si la langue est l'anglais ; sinon le rend tel quel.
pub fn tr(msg: &str) -> String {
    if !english() {
        return msg.to_string();
    }
    translate(msg)
}

/// Traduction sans regarder la langue (utilisé par `tr` et les tests).
pub fn translate(msg: &str) -> String {
    translate_depth(msg, 0)
}

fn translate_depth(msg: &str, depth: u8) -> String {
    if msg.is_empty() || depth > 4 {
        return msg.to_string();
    }
    if let Some(t) = translate_one(msg, depth) {
        return t;
    }
    if msg.contains('\n') {
        return msg
            .split('\n')
            .map(|l| translate_one(l, depth).unwrap_or_else(|| l.to_string()))
            .collect::<Vec<_>>()
            .join("\n");
    }
    // « message ; conseil » : chaque morceau peut être connu séparément
    if let Some((a, b)) = msg.split_once(" ; ") {
        if let (Some(a), b) = (translate_one(a, depth), translate_depth(b, depth + 1)) {
            return format!("{a}; {b}");
        }
    }
    msg.to_string()
}

fn translate_one(msg: &str, depth: u8) -> Option<String> {
    // les messages les plus longs d'abord : un modèle précis l'emporte
    for e in catalog() {
        if let Some(c) = e.re.captures(msg) {
            let args: Vec<String> = c
                .iter()
                .skip(1)
                .map(|m| translate_depth(m.map_or("", |m| m.as_str()), depth + 1))
                .collect();
            return Some(fill(e.en, &args));
        }
    }
    None
}

/// Remplit `{}` (dans l'ordre) ou `{0}`, `{1}`… (par position).
fn fill(template: &str, args: &[String]) -> String {
    let mut out = String::new();
    let mut next = 0;
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('}') else {
            out.push_str(&rest[i..]);
            return out;
        };
        let inner = &rest[i + 1..i + j];
        let idx = if inner.is_empty() {
            next += 1;
            next - 1
        } else {
            inner.parse().unwrap_or(usize::MAX)
        };
        out.push_str(args.get(idx).map_or("", |s| s.as_str()));
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out
}

/// Libellé d'un type d'erreur (« syntaxe », « type »…).
pub fn kind_label(fr: &'static str) -> &'static str {
    if !english() {
        return fr;
    }
    match fr {
        "syntaxe" => "syntax",
        "nom" => "name",
        "commande" => "command",
        "e/s" => "i/o",
        "interruption" => "interruption",
        "délai" => "timeout",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates() {
        assert_eq!(translate("~/a n'est pas un dossier"), "~/a is not a folder");
        assert_eq!(translate("division par zéro"), "division by zero");
        assert_eq!(translate("pas dans le catalogue"), "pas dans le catalogue");
    }

    #[test]
    fn every_template_compiles_and_fills() {
        for (fr, en) in crate::i18n_en::EN {
            let n_fr = fr.matches('{').count();
            let n_en = en.matches('{').count();
            assert!(n_en <= n_fr, "trop de {{}} dans la traduction de {fr}");
            template_regex(fr);
        }
    }
}
