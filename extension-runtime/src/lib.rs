mod manifest;
mod registry;
mod runtime;
mod store;

pub use manifest::{parse_manifest, write_manifest, Capabilities, ExtensionKind, ExtensionManifest};
pub use registry::{version_key, ExtensionRegistry, RegistryEntry};
pub use runtime::run_language_component;
pub use store::{
    dir_name, find_language, install, list_installed, load_registry, registry_path, remove,
    store_dir, InstalledExtension, MANIFEST_FILE, REGISTRY_ENV, STORE_DIR_ENV, WASM_FILE,
};

use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ExtensionError {
    #[error("manifest parse error: {0}")]
    Manifest(String),
    #[error("registry error: {0}")]
    Registry(String),
    #[error("io error: {0}")]
    Io(String),
    #[error("no installed language extension provides target '{0}'")]
    NoExtensionForTarget(String),
    #[error("sha256 mismatch for extension '{0}'")]
    ChecksumMismatch(String),
    #[error("extension '{0}' failed: {1}")]
    Run(String, String),
    #[error("wasm runtime error: {0}")]
    Wasm(String),
}

pub fn compile_language_extension(target: &str, graph_json: &str) -> Result<String, ExtensionError> {
    compile_language_extension_in(&store_dir(), target, graph_json)
}

/// [`compile_language_extension`] against an explicit store directory, so a
/// caller can compile with a store it already resolved instead of re-reading
/// `$DATAFACTORY_EXTENSION_DIR` (the tests use it to stay process-global free).
pub fn compile_language_extension_in(
    store: &Path,
    target: &str,
    graph_json: &str,
) -> Result<String, ExtensionError> {
    let ext = find_language(store, target)?
        .ok_or_else(|| ExtensionError::NoExtensionForTarget(target.to_string()))?;
    let wasm = std::fs::read(&ext.wasm_path)
        .map_err(|e| ExtensionError::Io(format!("{}: {e}", ext.wasm_path.display())))?;
    let (ext_target, code) = runtime::run_language_component(&wasm, graph_json)?;
    if ext_target != target {
        let msg = format!("component reports target '{ext_target}', expected '{target}'");
        return Err(ExtensionError::Run(ext_target, msg));
    }
    Ok(code)
}
