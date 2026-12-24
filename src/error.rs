//! Erreurs VXS : chaque erreur porte un genre, un message et, si possible,
//! la position (span) dans le source, pour des messages précis.

use std::fmt;

/// Position dans le source : octets [start, end).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Span { start, end }
    }
    pub fn to(self, other: Span) -> Span {
        Span::new(self.start.min(other.start), self.end.max(other.end))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Syntax,
    Type,
    Name,
    Permission,
    Command,
    Io,
    /// Erreur levée par le script avec `error "…"`.
    User,
    /// Contrôle de flux interne (`return`) : jamais attrapé par try/`?`.
    Return,
    /// `break` / `continue` : contrôle de boucle, jamais attrapé par try/`?`.
    Break,
    Continue,
    /// `exit [code]` : jamais attrapé par try/`?`.
    Exit(i32),
    /// Ctrl-C : jamais attrapé par try/`?`.
    Interrupted,
    /// Limite `time` de `needs:` dépassée : jamais attrapée par try/`?`.
    Timeout,
}

impl ErrorKind {
    pub fn label(self) -> &'static str {
        match self {
            ErrorKind::Syntax => "syntaxe",
            ErrorKind::Type => "type",
            ErrorKind::Name => "nom",
            ErrorKind::Permission => "permission",
            ErrorKind::Command => "commande",
            ErrorKind::Io => "e/s",
            ErrorKind::User => "script",
            ErrorKind::Return => "return",
            ErrorKind::Break => "break",
            ErrorKind::Continue => "continue",
            ErrorKind::Exit(_) => "exit",
            ErrorKind::Interrupted => "interruption",
            ErrorKind::Timeout => "délai",
        }
    }

    /// Vrai pour `return` et `exit`, qui traversent try/catch et `?`.
    pub fn is_control(self) -> bool {
        matches!(
            self,
            ErrorKind::Return
                | ErrorKind::Break
                | ErrorKind::Continue
                | ErrorKind::Exit(_)
                | ErrorKind::Interrupted
                | ErrorKind::Timeout
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VxsError {
    pub kind: ErrorKind,
    pub message: String,
    pub span: Option<Span>,
    /// Valeur transportée par `return`.
    pub payload: Option<Box<crate::value::Value>>,
}

pub type Result<T> = std::result::Result<T, VxsError>;

impl VxsError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        VxsError {
            kind,
            message: message.into(),
            span: None,
            payload: None,
        }
    }
    pub fn at(kind: ErrorKind, message: impl Into<String>, span: Span) -> Self {
        VxsError {
            kind,
            message: message.into(),
            span: Some(span),
            payload: None,
        }
    }
    /// Échec d'un programme externe (code de sortie non nul).
    pub fn program_failed(name: &str, status: &std::process::ExitStatus) -> Self {
        let code = status.code();
        let shown = code.map_or("signal".to_string(), |c| c.to_string());
        let mut e = VxsError::new(
            ErrorKind::Command,
            format!("`{name}` a échoué (code {shown})"),
        );
        // `payload` ne sert qu'à `return` : il porte ici le programme et son
        // code, sans agrandir chaque erreur (la pile des imbrications profondes)
        e.payload = Some(Box::new(crate::value::Value::Record(vec![
            (
                "program".into(),
                crate::value::Value::String(name.to_string()),
            ),
            (
                "code".into(),
                code.map_or(crate::value::Value::Nothing, |c| {
                    crate::value::Value::Int(c as i64)
                }),
            ),
        ])));
        e
    }
    /// Programme externe terminé en échec : son nom et son code de sortie
    /// (`None` : arrêté par un signal). Le REPL l'affiche discrètement.
    pub fn program_exit(&self) -> Option<(String, Option<i32>)> {
        if self.kind != ErrorKind::Command {
            return None;
        }
        let crate::value::Value::Record(fields) = self.payload.as_deref()? else {
            return None;
        };
        let name = fields
            .iter()
            .find(|(k, _)| k == "program")
            .and_then(|(_, v)| match v {
                crate::value::Value::String(s) => Some(s.clone()),
                _ => None,
            })?;
        let code = fields
            .iter()
            .find(|(k, _)| k == "code")
            .and_then(|(_, v)| match v {
                crate::value::Value::Int(c) => Some(*c as i32),
                _ => None,
            });
        Some((name, code))
    }
    /// Ajoute une position si l'erreur n'en a pas encore.
    pub fn with_span(mut self, span: Span) -> Self {
        if self.span.is_none() {
            self.span = Some(span);
        }
        self
    }

    /// Première ligne : « erreur de type : … » (ou en anglais).
    fn head(&self) -> String {
        let msg = crate::i18n::tr(&crate::value::mask(&self.message));
        if crate::i18n::english() {
            format!(
                "{} error: {msg}",
                crate::i18n::kind_label(self.kind.label())
            )
        } else {
            format!("erreur de {} : {msg}", self.kind.label())
        }
    }

    /// Message lisible avec la ligne fautive et un soulignement.
    pub fn render(&self, source: &str, file: &str) -> String {
        let head = self.head();
        let Some(span) = self.span else { return head };
        // une position au milieu d'un caractère (é, emoji…) est ramenée à son début
        let floor = |mut i: usize| {
            i = i.min(source.len());
            while !source.is_char_boundary(i) {
                i -= 1;
            }
            i
        };
        let start = floor(span.start);
        let line_start = source[..start].rfind('\n').map_or(0, |i| i + 1);
        let line_end = source[start..]
            .find('\n')
            .map_or(source.len(), |i| start + i);
        let line_no = source[..start].matches('\n').count() + 1;
        let col = source[line_start..start].chars().count();
        let width = source[start..floor(span.end).clamp(start, line_end)]
            .chars()
            .count()
            .max(1);
        format!(
            "{head}\n  --> {file}:{line_no}:{}\n   |\n   | {}\n   | {}{}",
            col + 1,
            &source[line_start..line_end],
            " ".repeat(col),
            "^".repeat(width)
        )
    }
}

impl fmt::Display for VxsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.head())
    }
}

impl std::error::Error for VxsError {}

/// Erreur du système sur un fichier, en clair et avec une piste :
/// nom voisin, dossier parent absent, option de bash, droits.
pub fn io_error(path: &std::path::Path, e: &std::io::Error) -> VxsError {
    use std::io::ErrorKind as K;
    let shown = path.display();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let msg = match e.kind() {
        K::NotFound => {
            let mut m = format!("{shown} n'existe pas");
            let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
            if name.starts_with('-') {
                m += " (les options de VXS s'écrivent avec deux tirets, ex. --all, --recursive : voir `help` de la commande)";
            } else if let Some(p) = parent {
                if !p.exists() {
                    m += &format!(" : le dossier {} n'existe pas non plus", p.display());
                } else if let Ok(rd) = std::fs::read_dir(p) {
                    let names: Vec<String> = rd
                        .flatten()
                        .map(|d| d.file_name().to_string_lossy().into_owned())
                        .collect();
                    let folded = fold(&name);
                    let near = names
                        .iter()
                        .find(|n| fold(n) == folded)
                        .cloned()
                        .or_else(|| crate::suggest::closest(&name, &names));
                    if let Some(n) = near {
                        m += &format!(" — vouliez-vous dire `{}` ?", p.join(n).display());
                    }
                }
            }
            m
        }
        K::PermissionDenied => {
            #[cfg_attr(not(unix), allow(unused_mut))]
            let mut m = format!("{shown} : accès refusé par le système");
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let target = if path.exists() {
                    Some(path)
                } else {
                    path.parent()
                };
                if let Some(meta) = target.and_then(|t| std::fs::metadata(t).ok()) {
                    let owner = if meta.uid() == 0 {
                        "root".to_string()
                    } else {
                        format!("l'utilisateur n° {}", meta.uid())
                    };
                    m += &format!(
                        " ({} appartient à {owner}, droits {:o})",
                        target.map(|t| t.display().to_string()).unwrap_or_default(),
                        meta.mode() & 0o777
                    );
                    if meta.uid() == 0 {
                        m += " ; pour une commande d'administration, passez par `!sudo …`";
                    }
                }
            }
            m
        }
        K::AlreadyExists => format!("{shown} existe déjà"),
        K::NotADirectory => format!("{shown} : un élément du chemin n'est pas un dossier"),
        K::IsADirectory => format!("{shown} est un dossier"),
        K::DirectoryNotEmpty => {
            format!("{shown} : le dossier n'est pas vide (ajoutez --recursive)")
        }
        K::StorageFull => format!("{shown} : disque plein"),
        K::ReadOnlyFilesystem => format!("{shown} : système de fichiers en lecture seule"),
        K::CrossesDevices => format!("{shown} : déplacement impossible entre deux disques"),
        _ => format!("{shown} : {e}"),
    };
    let mut err = VxsError::new(ErrorKind::Io, msg);
    err.payload = Some(Box::new(crate::value::Value::Record(vec![(
        "path".into(),
        crate::value::Value::Path(path.to_path_buf()),
    )])));
    err
}

/// Minuscules sans accents, pour rapprocher `Telechargements` et `Téléchargements`.
fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'À' | 'Â' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'î' | 'ï' | 'Î' | 'Ï' => 'i',
            'ô' | 'ö' | 'Ô' | 'Ö' => 'o',
            'ù' | 'û' | 'ü' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_points_to_column() {
        let src = "let a = 1\nprint $b\n";
        let e = VxsError::at(ErrorKind::Name, "variable inconnue", Span::new(16, 18));
        let r = e.render(src, "t.vxs");
        assert!(r.contains("t.vxs:2:7"), "{r}");
        assert!(r.contains("print $b"));
        assert!(r.contains("      ^^"));
    }

    #[test]
    fn render_without_span() {
        let e = VxsError::new(ErrorKind::Io, "boom");
        assert_eq!(e.render("", "x"), "erreur de e/s : boom");
    }
}
