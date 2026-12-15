//! Étape 12 : programmes aléatoires et exemples abîmés.
//!
//! Aucun ne doit faire planter VXS : seules des erreurs propres sont
//! permises. Les programmes tournent sans aucun droit (`needs` vide
//! avec limite de temps), en `--dry-run` et sans entrée clavier.
//!
//! Plus d'essais : `VXS_FUZZ=200000 cargo test --release --test step12_fuzz`.

use std::panic::{catch_unwind, AssertUnwindSafe};
use vxs::permissions::Policy;
use vxs::{Interpreter, Mode};

/// Générateur pseudo-aléatoire reproductible (xorshift).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.below(v.len())]
    }
}

const PIECES: &[&str] = &[
    "let ",
    "let mut ",
    "x",
    "y",
    "$x",
    "$y",
    "$it",
    "$in",
    "$env",
    "$args",
    " = ",
    "=",
    " -> ",
    "->",
    "|",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    ",",
    ":",
    ";",
    "\n",
    " ",
    " ",
    " ",
    "1",
    "0",
    "-1",
    "3.5",
    "99999999999999999999",
    "9223372036854775807",
    "1kb",
    "5mb",
    "2s",
    "1h",
    "30d",
    "true",
    "false",
    "null",
    "\"texte\"",
    "\"a $x b\"",
    "'brut'",
    "\"",
    "'",
    "\\",
    "#",
    "# commentaire\n",
    "+",
    "-",
    "*",
    "/",
    "%",
    "==",
    "!=",
    "<",
    ">=",
    "and",
    "or",
    "not",
    "??",
    "?",
    ".",
    ".name",
    ".size",
    "$x.a",
    "if ",
    "else ",
    "for ",
    " in ",
    "while ",
    "try ",
    "catch e ",
    "def f",
    "def g(a: int, --b: string = \"z\") ",
    "return ",
    "each ",
    "each --parallel ",
    "each --parallel 2 ",
    "where ",
    "needs ",
    "needs all\n",
    "use ./x.vxs\n",
    "print",
    "ls",
    "sort",
    "select",
    "first",
    "length",
    "lines",
    "split",
    "join",
    "replace",
    "upper",
    "sum",
    "avg",
    "min",
    "max",
    "range",
    "range 1 5",
    "group-by",
    "uniq",
    "reverse",
    "into",
    "int",
    "date",
    "now",
    "now - 1d",
    "sleep 1ms",
    "to json",
    "from json",
    "from csv",
    "to yaml",
    "describe",
    "error",
    "error \"boom\"",
    "exit",
    "help",
    "mkdir",
    "rm",
    "save",
    "open",
    "http",
    "sqlite",
    "archive",
    "input",
    "confirm",
    "choose",
    "^ls",
    "^true",
    "^false",
    "--force",
    "--desc",
    "--regex",
    "~",
    "./a",
    "../..",
    "/etc/passwd",
    "*",
    "é",
    "🙂",
    "\t",
    "\r\n",
    "{a: 1, b: [1, 2]}",
    "[1, 2, 3]",
    "[]",
    "{}",
];

fn random_program(r: &mut Rng) -> String {
    let n = 1 + r.below(40);
    (0..n).map(|_| r.pick(PIECES)).collect()
}

/// Abîme un exemple : coupe, duplique ou remplace des morceaux.
fn mutate(r: &mut Rng, src: &str) -> String {
    let mut chars: Vec<char> = src.chars().collect();
    for _ in 0..1 + r.below(6) {
        if chars.is_empty() {
            break;
        }
        let i = r.below(chars.len());
        match r.below(4) {
            0 => {
                let j = (i + r.below(30)).min(chars.len());
                chars.drain(i..j);
            }
            1 => {
                let j = (i + r.below(30)).min(chars.len());
                let piece: Vec<char> = chars[i..j].to_vec();
                chars.splice(i..i, piece);
            }
            2 => {
                let p: Vec<char> = r.pick(PIECES).chars().collect();
                chars.splice(i..i, p);
            }
            _ => chars[i] = r.pick(PIECES).chars().next().unwrap_or(' '),
        }
    }
    chars.into_iter().collect()
}

fn check_one(src: &str, dir: &std::path::Path, real: bool) {
    let r = catch_unwind(AssertUnwindSafe(|| {
        let _ = vxs::lexer::lex(src);
        if let Err(e) = vxs::parser::parse(src) {
            let _ = e.render(src, "fuzz");
        }
        let _ = vxs::check::check_in(
            src,
            dir,
            dir,
            &|_| vxs::highlight::CommandKind::Unknown,
            dir,
        )
        .render(src, "fuzz");
        let _ = vxs::highlight::highlight(src, &|_| vxs::highlight::CommandKind::Unknown);
        let vars = vec!["x".to_string()];
        let known = vxs::highlight::Known {
            vars: Some(&vars),
            functions: &[],
        };
        let _ =
            vxs::highlight::highlight_with(src, &|_| vxs::highlight::CommandKind::Unknown, &known);
        // exécution sans aucun droit : la limite de temps borne les boucles
        // réel : écriture permise dans le dossier temporaire seulement
        let src = if real {
            format!(
                "needs {{\n    write {}\n    time 2s\n}}\n{src}",
                dir.display()
            )
        } else {
            format!("needs {{\n    time 2s\n}}\n{src}")
        };
        let mut it = Interpreter::new(Policy::deny_all());
        it.out = Box::new(std::io::sink());
        it.input = Box::new(std::io::empty());
        it.interactive_input = false;
        it.capture_external = true;
        it.dry_run = !real;
        it.audit = None;
        it.cwd = dir.to_path_buf();
        it.home = dir.to_path_buf();
        it.script_dir = Some(dir.to_path_buf());
        if let Err(e) = it.run_source(&src, Mode::Script) {
            let _ = e.render(&src, "fuzz");
        }
    }));
    if let Err(e) = r {
        let msg = e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default();
        let _ = std::panic::take_hook();
        panic!("VXS a planté ({msg}) sur ce programme :\n-----\n{src}\n-----");
    }
}

#[test]
fn random_programs_never_crash() {
    let n: usize = std::env::var("VXS_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3000);
    let dir = tempfile::tempdir().unwrap();
    let mut examples: Vec<String> =
        std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/examples"))
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "vxs"))
            .map(|e| std::fs::read_to_string(e.path()).unwrap())
            .collect();
    examples.sort();
    let seed = std::env::var("VXS_FUZZ_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0x5eed_1234_abcd_ef01u64);
    let mut r = Rng(seed | 1);
    // n'afficher que le message des plantages, pas la trace complète
    if std::env::var_os("VXS_FUZZ_TRACE").is_none() {
        std::panic::set_hook(Box::new(|_| {}));
    }
    for i in 0..n {
        let src = if i % 2 == 0 {
            random_program(&mut r)
        } else {
            {
                let k = r.below(examples.len());
                mutate(&mut r, &examples[k])
            }
        };
        check_one(&src, dir.path(), i % 3 == 0);
    }
    let _ = std::panic::take_hook();
}
