//! Scripts de confiance.
//!
//! `vxs trust script.vxs` enregistre l'empreinte SHA-256 du script après
//! que vous l'avez relu. Ensuite :
//! - si le script est modifié, VXS refuse de l'exécuter tant qu'il n'a pas
//!   été validé à nouveau ;
//! - avec `--require-trust` (ou `VXS_REQUIRE_TRUST=1`), un script jamais
//!   validé est lui aussi refusé.
//!
//! Registre : `$VXS_TRUST_STORE`, sinon `trusted.json` dans le dossier
//! d'état de VXS. Limite : le registre est un fichier de l'utilisateur ;
//! sur VinX OS, il sera protégé par le système.

use crate::error::{ErrorKind, Result, VxsError};
use serde_json::{json, Map, Value as J};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub fn store_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VXS_TRUST_STORE") {
        return Some(PathBuf::from(p));
    }
    Some(crate::platform::state_dir()?.join("trusted.json"))
}

fn io(e: impl std::fmt::Display) -> VxsError {
    VxsError::new(ErrorKind::Io, format!("registre de confiance : {e}"))
}

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn key(script: &Path) -> Result<String> {
    let real = script
        .canonicalize()
        .map_err(|e| VxsError::new(ErrorKind::Io, format!("{} : {e}", script.display())))?;
    Ok(crate::platform::strip_verbatim(real)
        .to_string_lossy()
        .into_owned())
}

pub struct Store {
    path: PathBuf,
    entries: Map<String, J>,
}

impl Store {
    pub fn open(path: PathBuf) -> Result<Store> {
        let entries = match std::fs::read_to_string(&path) {
            Ok(s) => match serde_json::from_str::<J>(&s).map_err(io)? {
                J::Object(m) => m,
                _ => return Err(io("format invalide")),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
            Err(e) => return Err(io(e)),
        };
        Ok(Store { path, entries })
    }

    pub fn open_default() -> Result<Store> {
        Store::open(
            store_path()
                .ok_or_else(|| io("emplacement introuvable (définissez VXS_TRUST_STORE)"))?,
        )
    }

    fn save(&self) -> Result<()> {
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d).map_err(io)?;
        }
        let text = serde_json::to_string_pretty(&J::Object(self.entries.clone())).map_err(io)?;
        std::fs::write(&self.path, text).map_err(io)
    }

    /// Enregistre l'empreinte actuelle du script.
    pub fn trust(&mut self, script: &Path) -> Result<String> {
        let bytes = std::fs::read(script)
            .map_err(|e| VxsError::new(ErrorKind::Io, format!("{} : {e}", script.display())))?;
        let hash = sha256(&bytes);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        self.entries
            .insert(key(script)?, json!({"sha256": hash, "trusted_at": now}));
        self.save()?;
        Ok(hash)
    }

    pub fn untrust(&mut self, script: &Path) -> Result<bool> {
        let removed = self.entries.remove(&key(script)?).is_some();
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    /// (chemin, empreinte) de chaque script validé.
    pub fn list(&self) -> Vec<(String, String)> {
        self.entries
            .iter()
            .map(|(k, v)| (k.clone(), v["sha256"].as_str().unwrap_or("?").to_string()))
            .collect()
    }

    /// Vérifie qu'un script peut être exécuté.
    pub fn verify(&self, script: &Path, content: &[u8], require: bool) -> Result<()> {
        let k = key(script)?;
        match self.entries.get(&k).and_then(|e| e["sha256"].as_str()) {
            Some(h) if h == sha256(content) => Ok(()),
            Some(_) => Err(VxsError::new(
                ErrorKind::Permission,
                format!("refusé : {k} a été modifié depuis sa validation ; relisez-le puis lancez `vxs trust {}`", script.display()),
            )),
            None if require => Err(VxsError::new(
                ErrorKind::Permission,
                format!("refusé : {k} n'a jamais été validé ; relisez-le puis lancez `vxs trust {}`", script.display()),
            )),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_verify_modify_untrust() {
        let d = tempfile::tempdir().unwrap();
        let script = d.path().join("s.vxs");
        std::fs::write(&script, "print 1").unwrap();
        let store_file = d.path().join("store/trusted.json");
        let mut st = Store::open(store_file.clone()).unwrap();
        assert!(st.verify(&script, b"print 1", false).is_ok());
        assert_eq!(
            st.verify(&script, b"print 1", true).unwrap_err().kind,
            ErrorKind::Permission
        );

        st.trust(&script).unwrap();
        let st = Store::open(store_file.clone()).unwrap();
        assert!(st.verify(&script, b"print 1", true).is_ok());
        let e = st.verify(&script, b"print 2", false).unwrap_err();
        assert!(e.message.contains("modifié"), "{}", e.message);
        assert_eq!(st.list().len(), 1);

        let mut st = Store::open(store_file).unwrap();
        assert!(st.untrust(&script).unwrap());
        assert!(!st.untrust(&script).unwrap());
        assert!(st.verify(&script, b"print 2", false).is_ok());
    }

    #[test]
    fn sha256_known_value() {
        assert_eq!(
            sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
