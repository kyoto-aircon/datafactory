use crate::node::{Node, NodeId};
use crate::FORMAT_VERSION;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub format_version: u32,
    pub nodes: BTreeMap<NodeId, Node>,
    #[serde(default)]
    pub belts: Vec<Belt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PortRef {
    pub node: NodeId,
    pub port: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Belt {
    pub from: PortRef,
    pub to: PortRef,
}

impl Graph {
    pub fn new() -> Self {
        Graph {
            format_version: FORMAT_VERSION,
            nodes: BTreeMap::new(),
            belts: Vec::new(),
        }
    }

    pub fn add_node(&mut self, node: Node) -> Result<(), NodeId> {
        if self.nodes.contains_key(&node.id) {
            return Err(node.id);
        }
        self.nodes.insert(node.id.clone(), node);
        Ok(())
    }

    pub fn connect(&mut self, from: PortRef, to: PortRef) -> Result<(), Belt> {
        let belt = Belt { from, to };
        if self.belts.contains(&belt) {
            return Err(belt);
        }
        self.belts.push(belt);
        Ok(())
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.get(id)
    }

    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(json: &str) -> serde_json::Result<Graph> {
        serde_json::from_str(json)
    }
}

impl Default for Graph {
    fn default() -> Self {
        Self::new()
    }
}
