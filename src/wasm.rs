//! `wasm ./calcul.wasm fonction 1 2` : appelle une fonction d'un module
//! WebAssembly, dans un bac à sable.
//!
//! Le module ne reçoit **aucune** fonction de l'hôte : ni fichiers, ni réseau,
//! ni programmes. Un module qui en demande (imports) est refusé. Il ne peut
//! donc que calculer, sur des nombres. Il est exécuté par tranches pour
//! respecter Ctrl-C et la limite `time`, et sa mémoire est limitée (par
//! `memory` dans `needs`, et au plus 256 Mo). Il faut le droit `read` sur le
//! fichier.

use crate::builtins::{split, to_path, BArg};
use crate::error::{ErrorKind, Result, Span, VxsError};
use crate::interpreter::Interpreter;
use crate::value::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder, Val, ValType};

/// Taille maximale d'un fichier `.wasm`.
const MAX_FILE: u64 = 64 * 1024 * 1024;
/// Mémoire maximale d'un module.
const MAX_MEMORY: u64 = 256 * 1024 * 1024;
/// Instructions exécutées entre deux vérifications (Ctrl-C, `time`).
const SLICE: u64 = 20_000_000;

fn engine() -> &'static Engine {
    static E: OnceLock<Engine> = OnceLock::new();
    E.get_or_init(|| {
        let mut c = Config::default();
        c.consume_fuel(true);
        Engine::new(&c)
    })
}

/// Modules déjà compilés : (chemin) → (date de modification, taille, module).
type Cache = HashMap<PathBuf, (std::time::SystemTime, u64, Module)>;

fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(Default::default)
}

fn err(msg: impl Into<String>, span: Span) -> VxsError {
    VxsError::at(ErrorKind::Command, msg, span)
}

fn load(path: &PathBuf, span: Span) -> Result<Module> {
    let meta =
        std::fs::metadata(path).map_err(|e| crate::error::io_error(path, &e).with_span(span))?;
    if meta.len() > MAX_FILE {
        return Err(err("module WASM de plus de 64 Mo", span));
    }
    let stamp = meta.modified().ok();
    if let (Some(t), Ok(c)) = (stamp, cache().lock()) {
        if let Some((mt, len, m)) = c.get(path) {
            if *mt == t && *len == meta.len() {
                return Ok(m.clone());
            }
        }
    }
    let bytes =
        std::fs::read(path).map_err(|e| crate::error::io_error(path, &e).with_span(span))?;
    let module = Module::new(engine(), &bytes[..])
        .map_err(|e| err(format!("module WASM invalide : {e}"), span))?;
    if let Some(i) = module.imports().next() {
        return Err(VxsError::at(
            ErrorKind::Permission,
            format!(
                "le module WASM demande `{}::{}` : refusé (un module ne reçoit ni fichiers, ni réseau, ni programmes ; il ne fait que calculer)",
                i.module(),
                i.name()
            ),
            span,
        ));
    }
    if let (Some(t), Ok(mut c)) = (stamp, cache().lock()) {
        c.insert(path.clone(), (t, meta.len(), module.clone()));
    }
    Ok(module)
}

fn to_val(v: &Value, ty: &ValType, span: Span) -> Result<Val> {
    let bad = || {
        VxsError::at(
            ErrorKind::Type,
            format!("argument WASM : {ty:?} attendu, reçu {}", v.type_name()),
            span,
        )
    };
    Ok(match (ty, v) {
        (ValType::I32, Value::Int(i)) => Val::I32(i32::try_from(*i).map_err(|_| bad())?),
        (ValType::I64, Value::Int(i)) => Val::I64(*i),
        (ValType::F32, Value::Int(i)) => Val::F32((*i as f32).into()),
        (ValType::F32, Value::Float(f)) => Val::F32((*f as f32).into()),
        (ValType::F64, Value::Int(i)) => Val::F64((*i as f64).into()),
        (ValType::F64, Value::Float(f)) => Val::F64((*f).into()),
        _ => return Err(bad()),
    })
}

fn from_val(v: &Val) -> Value {
    match v {
        Val::I32(i) => Value::Int(*i as i64),
        Val::I64(i) => Value::Int(*i),
        Val::F32(f) => Value::Float(f32::from(*f) as f64),
        Val::F64(f) => Value::Float(f64::from(*f)),
        _ => Value::Nothing,
    }
}

/// `wasm fichier.wasm fonction [arguments…]`
pub(crate) fn wasm(it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("wasm", args, &[])?;
    let usage = || {
        VxsError::new(
            ErrorKind::Syntax,
            "usage : wasm fichier.wasm fonction [arguments…]",
        )
    };
    let mut vals = vals.into_iter();
    let (file, fspan) = vals.next().ok_or_else(usage)?;
    let (func, nspan) = vals.next().ok_or_else(usage)?;
    let Value::String(func) = func else {
        return Err(VxsError::at(
            ErrorKind::Type,
            "nom de fonction WASM attendu (texte)",
            nspan,
        ));
    };
    let path = to_path(it, &file, fspan)?;
    it.check_read(&path).map_err(|e| e.with_span(fspan))?;
    let module = load(&path, fspan)?;

    let mem = it
        .policy
        .memory_limit()
        .unwrap_or(MAX_MEMORY)
        .min(MAX_MEMORY) as usize;
    let limits = StoreLimitsBuilder::new()
        .memory_size(mem)
        .instances(1)
        .tables(4)
        .memories(1)
        .build();
    let mut store: Store<StoreLimits> = Store::new(engine(), limits);
    store.limiter(|l| l);
    store
        .set_fuel(SLICE)
        .map_err(|e| err(e.to_string(), fspan))?;
    let instance = Linker::<StoreLimits>::new(engine())
        .instantiate_and_start(&mut store, &module)
        .map_err(|e| err(format!("démarrage du module WASM : {e}"), fspan))?;
    let Some(f) = instance.get_func(&store, &func) else {
        let names: Vec<String> = module
            .exports()
            .filter(|e| e.ty().func().is_some())
            .map(|e| e.name().to_string())
            .collect();
        return Err(err(
            format!(
                "le module n'exporte pas `{func}` (fonctions : {})",
                names.join(", ")
            ),
            nspan,
        ));
    };
    let ty = f.ty(&store);
    let given: Vec<(Value, Span)> = vals.collect();
    if given.len() != ty.params().len() {
        return Err(VxsError::at(
            ErrorKind::Syntax,
            format!(
                "`{func}` attend {} argument(s), reçu {}",
                ty.params().len(),
                given.len()
            ),
            nspan,
        ));
    }
    let inputs: Vec<Val> = given
        .iter()
        .zip(ty.params())
        .map(|((v, s), t)| to_val(v, t, *s))
        .collect::<Result<_>>()?;
    let mut outputs: Vec<Val> = ty
        .results()
        .iter()
        .map(|t| Val::default_for_ty(*t))
        .collect();
    let mut call = f
        .call_resumable(&mut store, &inputs, &mut outputs)
        .map_err(|e| err(format!("`{func}` : {e}"), nspan))?;
    loop {
        match call {
            wasmi::ResumableCall::Finished => break,
            wasmi::ResumableCall::OutOfFuel(next) => {
                // Ctrl-C et limite `time` entre deux tranches
                it.checkpoint()?;
                store
                    .set_fuel(SLICE)
                    .map_err(|e| err(e.to_string(), nspan))?;
                call = next
                    .resume(&mut store, &mut outputs)
                    .map_err(|e| err(format!("`{func}` : {e}"), nspan))?;
            }
            wasmi::ResumableCall::HostTrap(_) => {
                return Err(err("module WASM : appel de l'hôte inattendu", nspan))
            }
        }
    }
    Ok(match outputs.as_slice() {
        [] => Value::Nothing,
        [one] => from_val(one),
        many => Value::List(many.iter().map(from_val).collect()),
    })
}
