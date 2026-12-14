//! Formats de données : JSON, CSV, TOML, YAML.
//!
//! Tous passent par les valeurs VXS : `from csv` donne une liste de records,
//! `to yaml` encode n'importe quelle valeur. Les nombres d'un CSV deviennent
//! des `int`/`float`, le reste reste du texte.

use crate::error::{ErrorKind, Result, VxsError};
use crate::value::Value;

pub const FORMATS: &[&str] = &["json", "csv", "tsv", "toml", "yaml"];

fn bad(fmt: &str, e: impl std::fmt::Display) -> VxsError {
    VxsError::new(ErrorKind::Type, format!("{fmt} invalide : {e}"))
}

/// Format associé à une extension de fichier (`open` décode ces fichiers).
pub fn for_extension(ext: &str) -> Option<&'static str> {
    Some(match ext.to_ascii_lowercase().as_str() {
        "json" => "json",
        "csv" => "csv",
        "tsv" => "tsv",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        _ => return None,
    })
}

pub fn decode(fmt: &str, text: &str) -> Result<Value> {
    match fmt {
        "json" => Value::from_json_str(text),
        "csv" => from_csv(text, b','),
        "tsv" => from_csv(text, b'\t'),
        "toml" => toml::from_str::<serde_json::Value>(text)
            .map(Value::from_json)
            .map_err(|e| bad("TOML", e)),
        "yaml" => serde_yaml::from_str::<serde_json::Value>(text)
            .map(Value::from_json)
            .map_err(|e| bad("YAML", e)),
        _ => Err(unknown(fmt)),
    }
}

pub fn encode(fmt: &str, v: &Value) -> Result<String> {
    match fmt {
        "json" => Ok(v.to_json_string()),
        "csv" => to_csv(v, b','),
        "tsv" => to_csv(v, b'\t'),
        "toml" => match v {
            Value::Record(_) => {
                toml::to_string_pretty(&strip_nulls(v.to_json())).map_err(|e| bad("TOML", e))
            }
            other => Err(VxsError::new(
                ErrorKind::Type,
                format!("TOML attend un record, reçu {}", other.type_name()),
            )),
        },
        "yaml" => serde_yaml::to_string(&v.to_json()).map_err(|e| bad("YAML", e)),
        _ => Err(unknown(fmt)),
    }
}

fn unknown(fmt: &str) -> VxsError {
    VxsError::new(
        ErrorKind::Syntax,
        format!("format inconnu `{fmt}` (formats : {})", FORMATS.join(", ")),
    )
}

/// TOML n'a pas de `null` : les champs vides sont omis.
fn strip_nulls(j: serde_json::Value) -> serde_json::Value {
    use serde_json::Value as J;
    match j {
        J::Object(m) => J::Object(
            m.into_iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k, strip_nulls(v)))
                .collect(),
        ),
        J::Array(a) => J::Array(a.into_iter().map(strip_nulls).collect()),
        other => other,
    }
}

pub(crate) fn cell(s: &str) -> Value {
    if let Ok(i) = s.parse::<i64>() {
        return Value::Int(i);
    }
    if s.contains('.') {
        if let Ok(f) = s.parse::<f64>() {
            if f.is_finite() {
                return Value::Float(f);
            }
        }
    }
    match s {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        "" => Value::Nothing,
        _ => Value::String(s.to_string()),
    }
}

fn from_csv(text: &str, delim: u8) -> Result<Value> {
    let mut r = csv::ReaderBuilder::new()
        .delimiter(delim)
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = r
        .headers()
        .map_err(|e| bad("CSV", e))?
        .iter()
        .map(str::to_string)
        .collect();
    let mut rows = Vec::new();
    for rec in r.records() {
        let rec = rec.map_err(|e| bad("CSV", e))?;
        rows.push(Value::Record(
            headers
                .iter()
                .enumerate()
                .map(|(i, h)| (h.clone(), rec.get(i).map_or(Value::Nothing, cell)))
                .collect(),
        ));
    }
    Ok(Value::List(rows))
}

fn to_csv(v: &Value, delim: u8) -> Result<String> {
    let rows = match v {
        Value::List(items) => items.clone(),
        r @ Value::Record(_) => vec![r.clone()],
        other => {
            return Err(VxsError::new(
                ErrorKind::Type,
                format!(
                    "CSV attend une liste de records, reçu {}",
                    other.type_name()
                ),
            ))
        }
    };
    let mut cols: Vec<String> = Vec::new();
    for r in &rows {
        let Value::Record(f) = r else {
            return Err(VxsError::new(
                ErrorKind::Type,
                format!(
                    "CSV attend une liste de records, trouvé un {}",
                    r.type_name()
                ),
            ));
        };
        for (k, _) in f {
            if !cols.contains(k) {
                cols.push(k.clone());
            }
        }
    }
    let mut w = csv::WriterBuilder::new()
        .delimiter(delim)
        .from_writer(Vec::new());
    w.write_record(&cols).map_err(|e| bad("CSV", e))?;
    for r in &rows {
        let line: Vec<String> = cols
            .iter()
            .map(|c| match r.get(c) {
                Ok(Value::Nothing) | Err(_) => String::new(),
                Ok(v @ (Value::List(_) | Value::Record(_))) => {
                    serde_json::to_string(&v.to_json()).unwrap_or_default()
                }
                Ok(v) => v.to_string(),
            })
            .collect();
        w.write_record(&line).map_err(|e| bad("CSV", e))?;
    }
    String::from_utf8(w.into_inner().map_err(|e| bad("CSV", e))?).map_err(|e| bad("CSV", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_round_trip_with_types() {
        let v = decode("csv", "nom,age,note\nAna,31,12.5\n\"Bob, fils\",40,\n").unwrap();
        assert_eq!(
            v.get("age").unwrap(),
            Value::List(vec![Value::Int(31), Value::Int(40)])
        );
        assert_eq!(
            v.get("nom").unwrap(),
            Value::List(vec![
                Value::String("Ana".into()),
                Value::String("Bob, fils".into())
            ])
        );
        let back = encode("csv", &v).unwrap();
        assert_eq!(back, "nom,age,note\nAna,31,12.5\n\"Bob, fils\",40,\n");
    }

    #[test]
    fn toml_and_yaml() {
        let v = decode("toml", "nom = \"vxs\"\n[serveur]\nport = 8080\n").unwrap();
        assert_eq!(
            v.get("serveur").unwrap().get("port").unwrap(),
            Value::Int(8080)
        );
        let y = encode("yaml", &v).unwrap();
        assert_eq!(decode("yaml", &y).unwrap(), v);
        assert!(encode("toml", &v).unwrap().contains("port = 8080"));
        assert!(encode("toml", &Value::Int(1)).is_err());
        assert!(decode("xml", "").is_err());
    }
}
