use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type NodeId = String;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NodeKind {
    Source,
    Filter,
    Transform,
    Ai,
    Sink,
}

impl NodeKind {
    pub fn input_ports(&self) -> &'static [&'static str] {
        match self {
            NodeKind::Source => &[],
            NodeKind::Filter | NodeKind::Transform | NodeKind::Ai | NodeKind::Sink => &["in"],
        }
    }

    pub fn output_ports(&self) -> &'static [&'static str] {
        match self {
            NodeKind::Source | NodeKind::Filter | NodeKind::Transform | NodeKind::Ai => &["out"],
            NodeKind::Sink => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub kind: NodeKind,
    pub word: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<NodeContract>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeContract {
    pub prompt: String,
    pub tests: Vec<TestCase>,
    pub examples: Vec<Example>,
    #[serde(default)]
    pub implementations: Vec<Implementation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen: Option<FrozenRecord>,
}

impl NodeContract {
    pub fn is_frozen(&self) -> bool {
        match &self.frozen {
            Some(record) => record.contract_hash == crate::contract_hash(self),
            None => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Implementation {
    pub target: String,
    pub function: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestCase {
    pub input: Value,
    pub expected: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Example {
    pub input: Value,
    pub output: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenRecord {
    pub contract_hash: String,
    pub node_version: u32,
}
