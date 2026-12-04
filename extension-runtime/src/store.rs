use crate::manifest::{self, ExtensionKind, ExtensionManifest};
use crate::registry::{version_key, ExtensionRegistry, RegistryEntry};
use crate::ExtensionError;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const STORE_DIR_ENV: &str = "DATAFACTORY_EXTENSION_DIR";
pub const REGISTRY_ENV: &str = "DATAFACTORY_REGISTRY";
pub const MANIFEST_FILE: &str = "extension.toml";
pub const WASM_FILE: &str = "extension.wasm";

pub fn store_dir() -> PathBuf {
    if let Ok(d) = std::env::var(STORE_DIR_ENV) {
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    let base = std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join(".local").join("share"));
    base.join("datafactory").join("extensions")
}

pub fn registry_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var(REGISTRY_ENV) {
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    let local = PathBuf::from("extensions").join("registry.json");
    if local.exists() {
        Some(local)
    } else {
        None
    }
}

fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

#[derive(Debug, Clone)]
pub struct InstalledExtension {
    pub manifest: ExtensionManifest,
    pub dir: PathBuf,
    pub wasm_path: PathBuf,
}

pub fn dir_name(id: &str, version: &str) -> String {
    format!("{id}-{version}")
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex_lower(&h.finalize())
}

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn install(
    entry: &RegistryEntry,
    registry_root: &Path,
    store: &Path,
) -> Result<InstalledExtension, ExtensionError> {
    let src = registry_root.join(&entry.artifact);
    let bytes = std::fs::read(&src)
        .map_err(|e| ExtensionError::Io(format!("{}: {e}", src.display())))?;
    if let Some(expected) = &entry.sha256 {
        let actual = sha256_hex(&bytes);
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(ExtensionError::ChecksumMismatch(entry.id.clone()));
        }
    }
    let manifest = ExtensionManifest {
        id: entry.id.clone(),
        name: entry.name.clone().unwrap_or_else(|| entry.id.clone()),
        version: entry.version.clone(),
        kind: entry.kind.clone(),
        target: entry.target.clone(),
        hosts: entry.hosts.clone(),
        summary: entry.summary.clone(),
        capabilities: Default::default(),
    };
    let dir = store.join(dir_name(&entry.id, &entry.version));
    std::fs::create_dir_all(&dir).map_err(|e| ExtensionError::Io(e.to_string()))?;
    let wasm_path = dir.join(WASM_FILE);
    std::fs::write(&wasm_path, &bytes).map_err(|e| ExtensionError::Io(e.to_string()))?;
    let text = manifest::write_manifest(&manifest)
        .map_err(|e| ExtensionError::Manifest(e.to_string()))?;
    std::fs::write(dir.join(MANIFEST_FILE), text)
        .map_err(|e| ExtensionError::Io(e.to_string()))?;
    Ok(InstalledExtension {
        manifest,
        dir,
        wasm_path,
    })
}

pub fn list_installed(store: &Path) -> Result<Vec<InstalledExtension>, ExtensionError> {
    let mut out = Vec::new();
    let entries = match std::fs::read_dir(store) {
        Ok(e) => e,
        Err(_) => return Ok(out),
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let manifest_path = dir.join(MANIFEST_FILE);
        let text = match std::fs::read_to_string(&manifest_path) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let manifest = manifest::parse_manifest(&text)
            .map_err(|e| ExtensionError::Manifest(format!("{}: {e}", manifest_path.display())))?;
        out.push(InstalledExtension {
            manifest,
            wasm_path: dir.join(WASM_FILE),
            dir,
        });
    }
    out.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    Ok(out)
}

pub fn remove(store: &Path, id: &str) -> Result<usize, ExtensionError> {
    let mut removed = 0;
    for ext in list_installed(store)? {
        if ext.manifest.id == id {
            std::fs::remove_dir_all(&ext.dir).map_err(|e| ExtensionError::Io(e.to_string()))?;
            removed += 1;
        }
    }
    Ok(removed)
}

pub fn find_language(
    store: &Path,
    target: &str,
) -> Result<Option<InstalledExtension>, ExtensionError> {
    let matches: Vec<_> = list_installed(store)?
        .into_iter()
        .filter(|e| {
            e.manifest.kind == ExtensionKind::Language
                && e.manifest.target.as_deref() == Some(target)
        })
        .collect();
    Ok(matches
        .into_iter()
        .max_by_key(|e| version_key(&e.manifest.version)))
}

pub fn load_registry() -> Result<Option<(ExtensionRegistry, PathBuf)>, ExtensionError> {
    match registry_path() {
        Some(path) => {
            let root = path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."));
            Ok(Some((ExtensionRegistry::load(&path)?, root)))
        }
        None => Ok(None),
    }
}
