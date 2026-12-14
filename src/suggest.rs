//! Suggestions de correction : « vouliez-vous dire `ls` ? ».
//!
//! On cherche, parmi les noms connus, le plus proche du nom mal tapé
//! (distance d'édition : lettres ajoutées, retirées, remplacées ou
//! inversées). Une suggestion n'est faite que si elle est assez proche.

/// Distance de Damerau-Levenshtein (variante « alignement optimal »).
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, c) in d[0].iter_mut().enumerate() {
        *c = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(!a[i - 1].eq_ignore_ascii_case(&b[j - 1]));
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[n][m]
}

/// Le nom connu le plus proche de `name`, s'il est assez proche
/// (1 erreur pour un nom court, une erreur pour 3 lettres au-delà).
pub fn closest<S: AsRef<str>>(name: &str, known: impl IntoIterator<Item = S>) -> Option<String> {
    let len = name.chars().count();
    if len == 0 {
        return None;
    }
    let max = (len / 3).clamp(1, 3);
    let mut best: Option<(usize, String)> = None;
    for k in known {
        let k = k.as_ref();
        if k == name {
            return None;
        }
        // écart de longueur trop grand : inutile de calculer
        if k.chars().count().abs_diff(len) > max {
            continue;
        }
        let dist = distance(name, k);
        // à égalité, le premier proposé gagne (commandes intégrées d'abord)
        if dist <= max && best.as_ref().is_none_or(|(b, _)| dist < *b) {
            best = Some((dist, k.to_string()));
        }
    }
    best.map(|(_, k)| k)
}

/// Suffixe de message : ` — vouliez-vous dire `x` ?` (vide sans suggestion).
pub fn hint<S: AsRef<str>>(name: &str, known: impl IntoIterator<Item = S>, prefix: &str) -> String {
    match closest(name, known) {
        Some(k) => format!(" — vouliez-vous dire `{prefix}{k}` ?"),
        None => String::new(),
    }
}

/// Programmes trouvés dans le PATH (pour suggérer une commande).
pub fn path_programs() -> Vec<String> {
    let mut out = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            if let Ok(rd) = std::fs::read_dir(dir) {
                out.extend(
                    rd.flatten()
                        .map(|e| crate::platform::command_name(&e.file_name().to_string_lossy())),
                );
            }
        }
    }
    out
}

/// Suggestion pour une commande introuvable : commandes intégrées,
/// fonctions définies et programmes du PATH.
pub fn command_hint(name: &str, functions: &[String]) -> String {
    let progs = path_programs();
    let known = crate::builtins::all_names()
        .map(String::from)
        .chain(functions.iter().cloned())
        .chain(progs);
    hint(name, known, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances() {
        assert_eq!(distance("ls", "ls"), 0);
        assert_eq!(distance("lss", "ls"), 1);
        assert_eq!(distance("sl", "ls"), 1); // inversion
        assert_eq!(distance("kitten", "sitting"), 3);
    }

    #[test]
    fn suggestions() {
        let known = ["ls", "length", "lines", "print", "sort"];
        assert_eq!(closest("lss", known), Some("ls".into()));
        assert_eq!(closest("prnit", known), Some("print".into()));
        assert_eq!(closest("lenght", known), Some("length".into()));
        assert_eq!(closest("xyz", known), None);
        assert_eq!(closest("ls", known), None);
        assert_eq!(hint("srot", known, ""), " — vouliez-vous dire `sort` ?");
    }
}
