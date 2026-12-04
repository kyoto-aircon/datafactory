use crate::ExtensionError;
use crate::manifest::ExtensionKind;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryEntry {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    pub version: String,
    pub kind: ExtensionKind,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub hosts: Vec<String>,
    pub summary: String,
    pub artifact: String,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionRegistry {
    #[serde(default)]
    pub extensions: Vec<RegistryEntry>,
}

pub fn version_key(version: &str) -> (u64, u64, u64) {
    let mut parts = version.split('.');
    let num = |p: Option<&str>| p.and_then(|s| s.parse().ok()).unwrap_or(0);
    (
        num(parts.next()),
        num(parts.next()),
        num(parts.next()),
    )
}

impl ExtensionRegistry {
    pub fn load(path: &Path) -> Result<Self, ExtensionError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| ExtensionError::Io(format!("{}: {e}", path.display())))?;
        Self::from_json(&text)
    }

    pub fn from_json(text: &str) -> Result<Self, ExtensionError> {
        serde_json::from_str(text).map_err(|e| ExtensionError::Registry(e.to_string()))
    }

    pub fn find(&self, id: &str) -> Option<&RegistryEntry> {
        self.extensions
            .iter()
            .filter(|e| e.id == id)
            .max_by_key(|e| version_key(&e.version))
    }

    pub fn search(&self, query: &str) -> Vec<&RegistryEntry> {
        let q = query.to_lowercase();
        self.extensions
            .iter()
            .filter(|e| {
                e.id.to_lowercase().contains(&q)
                    || e.summary.to_lowercase().contains(&q)
                    || e.target.as_deref().unwrap_or("").to_lowercase().contains(&q)
            })
            .collect()
    }
}
