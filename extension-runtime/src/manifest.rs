use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtensionKind {
    Language,
}

impl std::fmt::Display for ExtensionKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExtensionKind::Language => write!(f, "language"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    #[serde(default)]
    pub subprocess: bool,
    #[serde(default)]
    pub network: bool,
    #[serde(default)]
    pub fs: bool,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self {
            subprocess: false,
            network: false,
            fs: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: ExtensionKind,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub hosts: Vec<String>,
    pub summary: String,
    #[serde(default)]
    pub capabilities: Capabilities,
}

pub fn parse_manifest(text: &str) -> Result<ExtensionManifest, toml::de::Error> {
    toml::from_str(text)
}

pub fn write_manifest(manifest: &ExtensionManifest) -> Result<String, toml::ser::Error> {
    toml::to_string(manifest)
}
