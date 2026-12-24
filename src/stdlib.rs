//! Bibliothèque standard : texte, nombres, listes, dates et conversions.
//!
//! Aucune de ces commandes ne touche au système : elles transforment
//! seulement des valeurs, donc ne demandent aucune permission.

use crate::builtins::{max_args, split, BArg, BuiltinFn};
use crate::error::{ErrorKind, Result, Span, VxsError};
use crate::interpreter::Interpreter;
use crate::value::Value;
use std::cmp::Ordering;

pub const NAMES: &[&str] = &[
    "range",
    // texte
    "split",
    "join",
    "replace",
    "upper",
    "lower",
    "contains",
    "starts-with",
    "ends-with",
    "matches",
    "find",
    // nombres
    "sum",
    "avg",
    "min",
    "max",
    "round",
    "sqrt",
    "pow",
    "median",
    // listes
    "zip",
    "chunk",
    "flatten",
    "reverse",
    "uniq",
    "last",
    "skip",
    "group-by",
    // dates et conversions
    "date",
    "format-date",
    "into",
];

pub fn lookup(name: &str) -> Option<BuiltinFn> {
    Some(match name {
        "split" => split_cmd,
        "join" => join,
        "replace" => replace,
        "upper" => upper,
        "lower" => lower,
        "contains" => contains,
        "starts-with" => starts_with,
        "ends-with" => ends_with,
        "matches" => matches,
        "find" => find,
        "parse" => parse,
        "sum" => sum,
        "avg" => avg,
        "min" => min,
        "max" => max,
        "round" => round,
        "sqrt" => sqrt,
        "pow" => pow,
        "median" => median,
        "zip" => zip,
        "chunk" => chunk,
        "flatten" => flatten,
        "reverse" => reverse,
        "range" => range,
        "uniq" => uniq,
        "last" => last,
        "skip" => skip,
        "group-by" => group_by,
        "date" => date,
        "format-date" => format_date,
        "into" => into,
        _ => return None,
    })
}

fn type_err(msg: impl Into<String>) -> VxsError {
    VxsError::new(ErrorKind::Type, msg)
}

fn usage(u: &str) -> VxsError {
    VxsError::new(ErrorKind::Syntax, format!("usage : {u}"))
}

fn text_in(cmd: &str, v: &Value) -> Result<String> {
    match v {
        Value::String(s) => Ok(s.clone()),
        Value::Path(p) => Ok(p.to_string_lossy().into_owned()),
        other => Err(type_err(format!(
            "`{cmd}` attend du texte, reçu {}",
            other.type_name()
        ))),
    }
}

fn text_arg(cmd: &str, a: &(Value, Span)) -> Result<String> {
    match &a.0 {
        Value::String(s) => Ok(s.clone()),
        Value::Int(_) | Value::Float(_) | Value::Bool(_) => Ok(a.0.to_string()),
        other => Err(VxsError::at(
            ErrorKind::Type,
            format!("`{cmd}` attend du texte, reçu {}", other.type_name()),
            a.1,
        )),
    }
}

fn list_in(cmd: &str, v: Value) -> Result<Vec<Value>> {
    match v {
        Value::List(l) => Ok(l),
        other => Err(type_err(format!(
            "`{cmd}` attend une liste, reçu {}",
            other.type_name()
        ))),
    }
}

/// Applique `f` au texte, ou à chaque texte d'une liste.
fn map_text(cmd: &str, input: Value, f: &dyn Fn(&str) -> Result<Value>) -> Result<Value> {
    match input {
        Value::List(items) => Ok(Value::List(
            items
                .iter()
                .map(|v| f(&text_in(cmd, v)?))
                .collect::<Result<_>>()?,
        )),
        v => f(&text_in(cmd, &v)?),
    }
}

fn regex(pattern: &str, span: Span) -> Result<regex::Regex> {
    regex::Regex::new(pattern).map_err(|e| {
        VxsError::at(
            ErrorKind::Syntax,
            format!("expression régulière invalide : {e}"),
            span,
        )
    })
}

/// Nom de champ facultatif (`sum .size`) : extrait ce champ de chaque élément.
fn field_values<'a>(
    cmd: &str,
    items: &'a [Value],
    vals: &[(Value, Span)],
) -> Result<std::borrow::Cow<'a, [Value]>> {
    match vals.first() {
        None => Ok(std::borrow::Cow::Borrowed(items)),
        Some((Value::String(f), s)) => {
            let f = f.strip_prefix('.').unwrap_or(f);
            items
                .iter()
                .map(|v| v.get(f).map_err(|e| e.with_span(*s)))
                .collect::<Result<Vec<_>>>()
                .map(std::borrow::Cow::Owned)
        }
        Some((v, s)) => Err(VxsError::at(
            ErrorKind::Type,
            format!(
                "`{cmd}` attend un nom de champ (.champ), reçu {}",
                v.type_name()
            ),
            *s,
        )),
    }
}

// ---------- texte ----------

/// `split [séparateur] [--regex]` : sans séparateur, coupe sur les espaces.
fn split_cmd(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("split", args, &["regex"])?;
    max_args("split", &vals, 1)?;
    let s = text_in("split", &input)?;
    let parts: Vec<Value> = match vals.first() {
        None => s
            .split_whitespace()
            .map(|p| Value::String(p.into()))
            .collect(),
        Some(a) if flags.iter().any(|f| f == "regex") => regex(&text_arg("split", a)?, a.1)?
            .split(&s)
            .map(|p| Value::String(p.into()))
            .collect(),
        Some(a) => {
            let sep = text_arg("split", a)?;
            if sep.is_empty() {
                s.chars().map(|c| Value::String(c.to_string())).collect()
            } else {
                s.split(sep.as_str())
                    .map(|p| Value::String(p.into()))
                    .collect()
            }
        }
    };
    Ok(Value::List(parts))
}

/// `join [séparateur]` : liste → texte.
fn join(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("join", args, &[])?;
    max_args("join", &vals, 1)?;
    let sep = vals
        .first()
        .map(|a| text_arg("join", a))
        .transpose()?
        .unwrap_or_default();
    let items = list_in("join", input)?;
    for i in &items {
        if matches!(i, Value::List(_) | Value::Record(_)) {
            return Err(type_err(format!(
                "`join` attend une liste de valeurs simples, trouvé un {}",
                i.type_name()
            )));
        }
    }
    Ok(Value::String(
        items
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(&sep),
    ))
}

/// `replace ancien nouveau [--regex]` : remplace toutes les occurrences.
fn replace(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("replace", args, &["regex"])?;
    let [old, new] = vals.as_slice() else {
        return Err(usage("replace ancien nouveau [--regex]"));
    };
    let (old_s, new_s) = (text_arg("replace", old)?, text_arg("replace", new)?);
    if flags.iter().any(|f| f == "regex") {
        let re = regex(&old_s, old.1)?;
        map_text("replace", input, &|s| {
            Ok(Value::String(
                re.replace_all(s, new_s.as_str()).into_owned(),
            ))
        })
    } else {
        if old_s.is_empty() {
            return Err(VxsError::at(
                ErrorKind::Type,
                "`replace` : le texte à remplacer est vide",
                old.1,
            ));
        }
        map_text("replace", input, &|s| {
            Ok(Value::String(s.replace(&old_s, &new_s)))
        })
    }
}

fn upper(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("upper", args, &[])?;
    max_args("upper", &vals, 0)?;
    map_text("upper", input, &|s| Ok(Value::String(s.to_uppercase())))
}

fn lower(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("lower", args, &[])?;
    max_args("lower", &vals, 0)?;
    map_text("lower", input, &|s| Ok(Value::String(s.to_lowercase())))
}

/// `contains x` : texte qui contient x, ou liste qui contient la valeur x.
fn contains(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("contains", args, &[])?;
    let [needle] = vals.as_slice() else {
        return Err(usage("… -> contains valeur"));
    };
    Ok(Value::Bool(match &input {
        Value::List(items) => items.iter().any(|v| v.equals(&needle.0)),
        v => text_in("contains", v)?.contains(&text_arg("contains", needle)?),
    }))
}

fn starts_with(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("starts-with", args, &[])?;
    let [p] = vals.as_slice() else {
        return Err(usage("… -> starts-with texte"));
    };
    Ok(Value::Bool(
        text_in("starts-with", &input)?.starts_with(&text_arg("starts-with", p)?),
    ))
}

fn ends_with(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("ends-with", args, &[])?;
    let [p] = vals.as_slice() else {
        return Err(usage("… -> ends-with texte"));
    };
    Ok(Value::Bool(
        text_in("ends-with", &input)?.ends_with(&text_arg("ends-with", p)?),
    ))
}

/// `matches regex` : le texte correspond-il à l'expression régulière ?
fn matches(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("matches", args, &[])?;
    let [p] = vals.as_slice() else {
        return Err(usage("… -> matches regex"));
    };
    let re = regex(&text_arg("matches", p)?, p.1)?;
    Ok(Value::Bool(re.is_match(&text_in("matches", &input)?)))
}

/// `find regex` : toutes les correspondances ; avec un groupe `( )`, le
/// premier groupe de chacune.
fn find(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("find", args, &[])?;
    let [p] = vals.as_slice() else {
        return Err(usage("… -> find regex"));
    };
    let re = regex(&text_arg("find", p)?, p.1)?;
    let s = text_in("find", &input)?;
    let found = re
        .captures_iter(&s)
        .map(|c| {
            let m = if re.captures_len() > 1 {
                c.get(1)
            } else {
                c.get(0)
            };
            Value::String(m.map_or("", |m| m.as_str()).to_string())
        })
        .collect();
    Ok(Value::List(found))
}

/// `parse "(?P<ip>\\S+) …"` : chaque texte devient un record des groupes
/// nommés ; une ligne qui ne correspond pas donne `null`.
fn parse(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("parse", args, &[])?;
    let [p] = vals.as_slice() else {
        return Err(usage("… -> parse \"(?P<nom>…)…\""));
    };
    let re = regex(&text_arg("parse", p)?, p.1)?;
    let names: Vec<&str> = re.capture_names().flatten().collect();
    if names.is_empty() {
        return Err(VxsError::at(
            ErrorKind::Syntax,
            "`parse` attend des groupes nommés, ex. (?P<ip>\\S+)",
            p.1,
        ));
    }
    let one = |v: &Value| -> Result<Value> {
        let s = text_in("parse", v)?;
        Ok(match re.captures(&s) {
            Some(c) => Value::Record(
                names
                    .iter()
                    .map(|n| {
                        let t = c.name(n).map_or("", |m| m.as_str()).to_string();
                        ((*n).to_string(), Value::String(t))
                    })
                    .collect(),
            ),
            None => Value::Nothing,
        })
    };
    match input {
        Value::List(items) => Ok(Value::List(items.iter().map(one).collect::<Result<_>>()?)),
        v => one(&v),
    }
}

// ---------- nombres ----------

fn add(a: &Value, b: &Value) -> Result<Value> {
    use Value::*;
    Ok(match (a, b) {
        (Int(x), Int(y)) => Int(x
            .checked_add(*y)
            .ok_or_else(|| type_err("dépassement de capacité"))?),
        (Int(x), Float(y)) | (Float(y), Int(x)) => Float(*x as f64 + y),
        (Float(x), Float(y)) => Float(x + y),
        (Size(x), Size(y)) => Size(x + y),
        (Duration(x), Duration(y)) => Duration(x + y),
        _ => {
            return Err(type_err(format!(
                "impossible d'additionner {} et {}",
                a.type_name(),
                b.type_name()
            )))
        }
    })
}

pub(crate) fn total(cmd: &str, items: &[Value]) -> Result<Value> {
    let mut acc = match items.first() {
        None => return Ok(Value::Int(0)),
        Some(v @ (Value::Int(_) | Value::Float(_) | Value::Size(_) | Value::Duration(_))) => {
            v.clone()
        }
        Some(v) => {
            return Err(type_err(format!(
                "`{cmd}` attend des nombres, tailles ou durées, reçu {}",
                v.type_name()
            )))
        }
    };
    let mut rest = &items[1..];
    // cas courant : que des entiers, sans passer par `add` à chaque fois
    if let Value::Int(mut t) = acc {
        let n = rest
            .iter()
            .position(|v| !matches!(v, Value::Int(_)))
            .unwrap_or(rest.len());
        for v in &rest[..n] {
            if let Value::Int(x) = v {
                t = t
                    .checked_add(*x)
                    .ok_or_else(|| type_err("dépassement de capacité"))?;
            }
        }
        acc = Value::Int(t);
        rest = &rest[n..];
    }
    for v in rest {
        acc = add(&acc, v)?;
    }
    Ok(acc)
}

/// `sum [.champ]`
fn sum(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("sum", args, &[])?;
    max_args("sum", &vals, 1)?;
    let list = list_in("sum", input)?;
    // dossier vide : `ls … -> sum .size` reste une taille (0 B), sinon un
    // `sort` ou une comparaison avec d'autres tailles échouerait
    if list.is_empty() {
        if let Some((Value::String(f), _)) = vals.first() {
            if f.trim_start_matches('.') == "size" {
                return Ok(Value::Size(0));
            }
        }
    }
    let items = field_values("sum", &list, &vals)?;
    total("sum", &items)
}

/// `avg [.champ]` : moyenne (une taille ou une durée reste du même type).
fn avg(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("avg", args, &[])?;
    max_args("avg", &vals, 1)?;
    let list = list_in("avg", input)?;
    let items = field_values("avg", &list, &vals)?;
    if items.is_empty() {
        return Ok(Value::Nothing);
    }
    let n = items.len();
    Ok(match total("avg", &items)? {
        Value::Int(t) => Value::Float(t as f64 / n as f64),
        Value::Float(t) => Value::Float(t / n as f64),
        Value::Size(t) => Value::Size(t / n as u64),
        Value::Duration(t) => Value::Duration(t / n as i64),
        v => v,
    })
}

fn extreme(cmd: &str, input: Value, args: Vec<BArg>, want: Ordering) -> Result<Value> {
    let (vals, _) = split(cmd, args, &[])?;
    max_args(cmd, &vals, 1)?;
    let list = list_in(cmd, input)?;
    let items = field_values(cmd, &list, &vals)?;
    let mut best: Option<Value> = None;
    for v in items.into_owned() {
        best = Some(match best {
            Some(b) if v.compare(&b)? != want => b,
            _ => v,
        });
    }
    Ok(best.unwrap_or(Value::Nothing))
}

fn min(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    extreme("min", input, args, Ordering::Less)
}

fn max(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    extreme("max", input, args, Ordering::Greater)
}

/// `round [décimales]`
fn round(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("round", args, &[])?;
    max_args("round", &vals, 1)?;
    let digits = match vals.first() {
        None => 0,
        Some((Value::Int(d), _)) if (0..=15).contains(d) => *d as i32,
        Some((v, s)) => {
            return Err(VxsError::at(
                ErrorKind::Type,
                format!("`round` attend un nombre de décimales (0 à 15), reçu {v}"),
                *s,
            ))
        }
    };
    let r = |x: f64| {
        let m = 10f64.powi(digits);
        (x * m).round() / m
    };
    let one = |v: &Value| -> Result<Value> {
        Ok(match v {
            Value::Int(i) => Value::Int(*i),
            Value::Float(f) if digits == 0 => Value::Int(f.round() as i64),
            Value::Float(f) => Value::Float(r(*f)),
            other => {
                return Err(type_err(format!(
                    "`round` attend un nombre, reçu {}",
                    other.type_name()
                )))
            }
        })
    };
    match input {
        Value::List(items) => Ok(Value::List(items.iter().map(one).collect::<Result<_>>()?)),
        v => one(&v),
    }
}

fn num(cmd: &str, v: &Value) -> Result<f64> {
    match v {
        Value::Int(i) => Ok(*i as f64),
        Value::Float(f) => Ok(*f),
        other => Err(type_err(format!(
            "`{cmd}` attend un nombre, reçu {}",
            other.type_name()
        ))),
    }
}

/// Applique `f` au nombre, ou à chaque nombre d'une liste.
fn map_num(cmd: &str, input: Value, f: &dyn Fn(f64) -> Result<Value>) -> Result<Value> {
    match input {
        Value::List(items) => Ok(Value::List(
            items
                .iter()
                .map(|v| f(num(cmd, v)?))
                .collect::<Result<_>>()?,
        )),
        v => f(num(cmd, &v)?),
    }
}

/// `16 -> sqrt` : racine carrée.
fn sqrt(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("sqrt", args, &[])?;
    max_args("sqrt", &vals, 0)?;
    map_num("sqrt", input, &|x| {
        if x < 0.0 {
            return Err(type_err("`sqrt` d'un nombre négatif"));
        }
        Ok(Value::Float(x.sqrt()))
    })
}

/// `2 -> pow 10` : puissance (entière tant que le résultat tient).
fn pow(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("pow", args, &[])?;
    let [(e, _)] = vals.as_slice() else {
        return Err(usage("… -> pow exposant"));
    };
    let e = e.clone();
    let one = |v: &Value| -> Result<Value> {
        if let (Value::Int(b), Value::Int(n)) = (v, &e) {
            if let Ok(n) = u32::try_from(*n) {
                if let Some(r) = b.checked_pow(n) {
                    return Ok(Value::Int(r));
                }
            }
        }
        Ok(Value::Float(num("pow", v)?.powf(num("pow", &e)?)))
    };
    match input {
        Value::List(items) => Ok(Value::List(items.iter().map(one).collect::<Result<_>>()?)),
        v => one(&v),
    }
}

/// `… -> median [.champ]` : valeur du milieu.
fn median(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("median", args, &[])?;
    max_args("median", &vals, 1)?;
    let list = list_in("median", input)?;
    let items = field_values("median", &list, &vals)?;
    let mut xs: Vec<f64> = items
        .iter()
        .map(|v| num("median", v))
        .collect::<Result<_>>()?;
    if xs.is_empty() {
        return Ok(Value::Nothing);
    }
    xs.sort_by(|a, b| a.total_cmp(b));
    let n = xs.len();
    let m = if n % 2 == 1 {
        xs[n / 2]
    } else {
        (xs[n / 2 - 1] + xs[n / 2]) / 2.0
    };
    Ok(
        if m.fract() == 0.0 && items.iter().all(|v| matches!(v, Value::Int(_))) {
            Value::Int(m as i64)
        } else {
            Value::Float(m)
        },
    )
}

// ---------- listes ----------

/// `range 1 10` : entiers de 1 à 10 inclus ; `range 0 100 10` : avec un pas.
/// Bornes de `range a b [pas]` (vérifiées).
pub(crate) fn range_spec(args: Vec<BArg>) -> Result<(i64, i64, i64)> {
    let (vals, _) = split("range", args, &[])?;
    let ints: Vec<i64> = vals
        .iter()
        .map(|(v, s)| match v {
            Value::Int(i) => Ok(*i),
            o => Err(VxsError::at(
                ErrorKind::Type,
                format!("`range` attend des entiers, reçu {}", o.type_name()),
                *s,
            )),
        })
        .collect::<Result<_>>()?;
    match ints.as_slice() {
        [a, b] => Ok((*a, *b, 1)),
        [a, b, s] if *s > 0 => Ok((*a, *b, *s)),
        _ => Err(VxsError::new(
            ErrorKind::Syntax,
            "usage : range début fin [pas>0]",
        )),
    }
}

/// `range a b [pas]` : en pipeline, c'est un flux (voir `stream.rs`) ;
/// ici, la liste complète.
fn range(_it: &mut Interpreter, _input: Value, args: Vec<BArg>) -> Result<Value> {
    let (a, b, step) = range_spec(args)?;
    if b >= a && (b as i128 - a as i128) / step as i128 > 50_000_000 {
        return Err(VxsError::new(
            ErrorKind::User,
            "`range` : plus de 50 millions d'éléments",
        ));
    }
    Ok(Value::List(
        (a..=b).step_by(step as usize).map(Value::Int).collect(),
    ))
}

/// `[1, 2] -> zip ["a", "b"]` : paires `[[1, "a"], [2, "b"]]` (s'arrête à la plus courte).
fn zip(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("zip", args, &[])?;
    let [(Value::List(other), _)] = vals.as_slice() else {
        return Err(usage("… -> zip [liste]"));
    };
    Ok(Value::List(
        list_in("zip", input)?
            .into_iter()
            .zip(other.iter().cloned())
            .map(|(a, b)| Value::List(vec![a, b]))
            .collect(),
    ))
}

/// `… -> chunk 3` : découpe en paquets de 3.
fn chunk(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("chunk", args, &[])?;
    let n = match vals.as_slice() {
        [(Value::Int(n), _)] if *n > 0 => *n as usize,
        _ => return Err(usage("… -> chunk taille (entier > 0)")),
    };
    Ok(Value::List(
        list_in("chunk", input)?
            .chunks(n)
            .map(|c| Value::List(c.to_vec()))
            .collect(),
    ))
}

/// `[[1, 2], [3]] -> flatten` : aplatit d'un niveau.
fn flatten(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("flatten", args, &[])?;
    max_args("flatten", &vals, 0)?;
    let mut out = Vec::new();
    for v in list_in("flatten", input)? {
        match v {
            Value::List(l) => out.extend(l),
            v => out.push(v),
        }
    }
    Ok(Value::List(out))
}

fn reverse(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("reverse", args, &[])?;
    max_args("reverse", &vals, 0)?;
    match input {
        Value::List(mut l) => {
            l.reverse();
            Ok(Value::List(l))
        }
        Value::String(s) => Ok(Value::String(s.chars().rev().collect())),
        other => Err(type_err(format!(
            "`reverse` attend une liste ou du texte, reçu {}",
            other.type_name()
        ))),
    }
}

/// `uniq [.champ]` : retire les doublons (en gardant le premier).
fn uniq(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, flags) = split("uniq", args, &["count"])?;
    max_args("uniq", &vals, 1)?;
    let items = list_in("uniq", input)?;
    let keys = field_values("uniq", &items, &vals)?.into_owned();
    // `uniq --count` : comme `sort | uniq -c`, une ligne {value, count} par valeur
    if flags.iter().any(|f| f == "count") {
        let mut counts: Vec<(Value, i64)> = Vec::new();
        for key in keys {
            match counts.iter_mut().find(|(k, _)| k.equals(&key)) {
                Some((_, n)) => *n += 1,
                None => counts.push((key, 1)),
            }
        }
        return Ok(Value::List(
            counts
                .into_iter()
                .map(|(k, n)| {
                    Value::Record(vec![("value".into(), k), ("count".into(), Value::Int(n))])
                })
                .collect(),
        ));
    }
    let mut seen: Vec<Value> = Vec::new();
    let mut out = Vec::new();
    for (item, key) in items.into_iter().zip(keys) {
        if !seen.iter().any(|s| s.equals(&key)) {
            seen.push(key);
            out.push(item);
        }
    }
    Ok(Value::List(out))
}

fn count_arg(cmd: &str, vals: &[(Value, Span)], default: Option<usize>) -> Result<Option<usize>> {
    match vals.first() {
        None => Ok(default),
        Some((Value::Int(n), _)) if *n >= 0 => Ok(Some(*n as usize)),
        Some((v, s)) => Err(VxsError::at(
            ErrorKind::Type,
            format!("`{cmd}` attend un entier positif, reçu {}", v.type_name()),
            *s,
        )),
    }
}

/// `last [n]` : sans n, le dernier élément ; avec n, une liste.
fn last(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("last", args, &[])?;
    max_args("last", &vals, 1)?;
    let mut items = list_in("last", input)?;
    match count_arg("last", &vals, None)? {
        None => Ok(items.pop().unwrap_or(Value::Nothing)),
        Some(n) => Ok(Value::List(items.split_off(items.len().saturating_sub(n)))),
    }
}

/// `skip n` : saute les n premiers éléments.
fn skip(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("skip", args, &[])?;
    max_args("skip", &vals, 1)?;
    let n = count_arg("skip", &vals, Some(1))?.unwrap_or(1);
    Ok(Value::List(
        list_in("skip", input)?.into_iter().skip(n).collect(),
    ))
}

/// `group-by .champ` : liste de `{group, count, items}`, dans l'ordre d'apparition.
fn group_by(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("group-by", args, &[])?;
    if vals.len() > 1 {
        return Err(usage("… -> group-by [.champ]"));
    }
    let items = list_in("group-by", input)?;
    let keys = field_values("group-by", &items, &vals)?.into_owned();
    let mut groups: Vec<(Value, Vec<Value>)> = Vec::new();
    for (item, key) in items.into_iter().zip(keys) {
        match groups.iter_mut().find(|(k, _)| k.equals(&key)) {
            Some((_, g)) => g.push(item),
            None => groups.push((key, vec![item])),
        }
    }
    Ok(Value::List(
        groups
            .into_iter()
            .map(|(k, g)| {
                Value::Record(vec![
                    ("group".into(), k),
                    ("count".into(), Value::Int(g.len() as i64)),
                    ("items".into(), Value::List(g)),
                ])
            })
            .collect(),
    ))
}

// ---------- dates et conversions ----------

/// Lit une date : `2026-03-01`, `2026-03-01 14:30`, `2026-03-01T14:30:00`,
/// éventuellement suivie d'un fuseau (`Z`, `+01:00`). Sans fuseau : heure locale.
pub fn parse_date(s: &str) -> Option<i64> {
    use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone};
    let s = s.trim();
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.timestamp());
    }
    let naive = [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M",
    ]
    .iter()
    .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
    .or_else(|| {
        NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .ok()
            .and_then(|d| d.and_hms_opt(0, 0, 0))
    })?;
    Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|d| d.timestamp())
}

/// `date "2026-03-01"` ou `"2026-03-01" -> date` : texte → date.
fn date(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("date", args, &[])?;
    max_args("date", &vals, 1)?;
    let (text, span) = match (vals.first(), &input) {
        (Some(a), _) => (text_arg("date", a)?, Some(a.1)),
        (None, Value::Date(d)) => return Ok(Value::Date(*d)),
        (None, v @ Value::String(_)) => (text_in("date", v)?, None),
        (None, _) => {
            return Err(usage(
                "date \"2026-03-01\"   ou   \"2026-03-01 14:30\" -> date",
            ))
        }
    };
    parse_date(&text).map(Value::Date).ok_or_else(|| {
        let e = VxsError::new(
            ErrorKind::Type,
            format!("date illisible `{text}` (formats : 2026-03-01, 2026-03-01 14:30, 2026-03-01T14:30:00Z)"),
        );
        match span {
            Some(s) => e.with_span(s),
            None => e,
        }
    })
}

/// `format-date "%d/%m/%Y"` : date → texte (heure locale).
fn format_date(_it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    use chrono::TimeZone;
    use std::fmt::Write;
    let (vals, _) = split("format-date", args, &[])?;
    let [pat] = vals.as_slice() else {
        return Err(usage("… -> format-date \"%d/%m/%Y %H:%M\""));
    };
    let pattern = text_arg("format-date", pat)?;
    let one = |v: &Value| -> Result<Value> {
        let Value::Date(secs) = v else {
            return Err(type_err(format!(
                "`format-date` attend une date, reçu {}",
                v.type_name()
            )));
        };
        let d = chrono::Local
            .timestamp_opt(*secs, 0)
            .earliest()
            .ok_or_else(|| type_err("date hors limites"))?;
        let mut out = String::new();
        write!(out, "{}", d.format(&pattern)).map_err(|_| {
            VxsError::at(
                ErrorKind::Syntax,
                format!("motif de date invalide `{pattern}` (ex. %d/%m/%Y %H:%M)"),
                pat.1,
            )
        })?;
        Ok(Value::String(out))
    };
    match input {
        Value::List(items) => Ok(Value::List(items.iter().map(one).collect::<Result<_>>()?)),
        v => one(&v),
    }
}

/// `into int|float|string|size|duration|date` : conversion explicite.
fn into(it: &mut Interpreter, input: Value, args: Vec<BArg>) -> Result<Value> {
    let (vals, _) = split("into", args, &[])?;
    let [(Value::String(t), ts)] = vals.as_slice() else {
        return Err(usage("… -> into int|float|string|size|duration|date|path"));
    };
    let t = t.as_str();
    let fail = |v: &Value| {
        type_err(format!(
            "impossible de convertir `{v}` ({}) en {t}",
            v.type_name()
        ))
    };
    let one = |v: &Value| -> Result<Value> {
        Ok(match (t, v) {
            ("string", v) => Value::String(v.to_string()),
            ("int", Value::Int(i)) => Value::Int(*i),
            ("int", Value::Float(f)) => Value::Int(f.trunc() as i64),
            ("int", Value::Bool(b)) => Value::Int(*b as i64),
            ("int", Value::Size(s)) => Value::Int(*s as i64),
            ("int", Value::String(s)) => Value::Int(s.trim().parse().map_err(|_| fail(v))?),
            ("float", Value::Int(i)) => Value::Float(*i as f64),
            ("float", Value::Float(f)) => Value::Float(*f),
            ("float", Value::String(s)) => Value::Float(s.trim().parse().map_err(|_| fail(v))?),
            ("size", Value::Size(s)) => Value::Size(*s),
            ("size", Value::Int(i)) if *i >= 0 => Value::Size(*i as u64),
            ("size", Value::String(s)) => {
                Value::Size(crate::parser::parse_size(s.trim()).ok_or_else(|| fail(v))?)
            }
            ("duration", Value::Duration(d)) => Value::Duration(*d),
            ("duration", Value::String(s)) => {
                Value::Duration(crate::value::parse_duration_ms(s.trim()).ok_or_else(|| fail(v))?)
            }
            ("date", Value::Date(d)) => Value::Date(*d),
            ("date", Value::Int(i)) => Value::Date(*i),
            ("date", Value::String(s)) => Value::Date(parse_date(s).ok_or_else(|| fail(v))?),
            ("path", Value::Path(p)) => Value::Path(p.clone()),
            ("path", Value::String(s)) => Value::Path(it.path_from(s)),
            ("int" | "float" | "size" | "duration" | "date" | "path", _) => return Err(fail(v)),
            _ => {
                return Err(VxsError::at(
                    ErrorKind::Syntax,
                    format!(
                    "type inconnu `{t}` (types : int, float, string, size, duration, date, path)"
                ),
                    *ts,
                ))
            }
        })
    };
    match input {
        Value::List(items) => Ok(Value::List(items.iter().map(one).collect::<Result<_>>()?)),
        v => one(&v),
    }
}
