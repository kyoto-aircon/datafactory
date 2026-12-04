mod js;
mod json_runtime;
mod plan;
mod py;
mod rs;
mod topo;

pub use json_runtime::RUST_JSON_MODULE;
pub use topo::topo_order;

use datafactory_format::Graph;
use thiserror::Error;

pub const SUPPORTED_TARGETS: &[&str] = &["javascript", "python", "rust"];

#[derive(Debug, Error, PartialEq)]
pub enum CompileError {
    #[error("unsupported target '{0}' (supported: {SUPPORTED_TARGETS:?})")]
    UnsupportedTarget(String),
    #[error("node '{0}' has no implementation for target '{1}'")]
    MissingImplementation(String, String),
    #[error("graph failed validation: {0}")]
    InvalidGraph(String),
    #[error("language extension error: {0}")]
    Extension(String),
}

pub fn compile(graph: &Graph, target: &str) -> Result<String, CompileError> {
    datafactory_format::validate(graph).map_err(|e| CompileError::InvalidGraph(e.to_string()))?;
    match target {
        "javascript" => js::compile(graph),
        "python" => py::compile(graph),
        "rust" => rs::compile(graph),
        other => {
            let json = graph
                .to_json()
                .map_err(|e| CompileError::InvalidGraph(e.to_string()))?;
            match datafactory_extensions::compile_language_extension(other, &json) {
                Ok(code) => Ok(code),
                Err(datafactory_extensions::ExtensionError::NoExtensionForTarget(_)) => {
                    Err(CompileError::UnsupportedTarget(other.to_string()))
                }
                Err(e) => Err(CompileError::Extension(e.to_string())),
            }
        }
    }
}

pub fn fn_name(id: &str) -> String {
    let mut name: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if name.is_empty() {
        name.push_str("node");
    }
    if name.chars().next().unwrap().is_ascii_digit() {
        name.insert(0, '_');
    }
    name
}
