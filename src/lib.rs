//! VXS (VinX Shell) : un shell sécurisé à valeurs typées.
//!
//! Chaîne de traitement : `lexer` → `parser` → `ast` → `interpreter`,
//! avec `builtins` (commandes intégrées), `permissions` (`needs:`) et
//! `highlight` (coloration syntaxique du REPL).

pub mod ast;
pub mod audit;
pub mod builtins;
pub mod check;
pub mod complete;
pub mod convert;
pub mod error;
pub mod extras;
pub mod formats;
pub mod fsops;
pub mod help;
mod help_en;
pub mod highlight;
pub mod history;
pub mod i18n;
mod i18n_en;
pub mod ide;
pub mod interpreter;
pub mod jobs;
pub mod lexer;
pub mod login;
pub mod modules;
pub mod pager;
pub mod parser;
pub mod permissions;
pub mod pkg;
pub mod platform;
pub mod profile;
pub mod prompt;
pub mod sandbox;
pub mod stdlib;
pub mod suggest;
pub mod trash;
pub mod trust;
pub mod value;
mod wasm;

pub use error::{ErrorKind, Result, VxsError};
pub use interpreter::{Interpreter, Mode};
pub use value::Value;
