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

    /// Remove the belt `from -> to`, the inverse of [`Graph::connect`]. Returns
    /// `Err(belt)` when no such belt exists (mirroring connect's error) so a host
    /// can tell "unwired" from "no-op". Belts are graph state, not view state:
    /// interfaces call this instead of touching `belts` themselves.
    pub fn disconnect(&mut self, from: PortRef, to: PortRef) -> Result<(), Belt> {
        let belt = Belt { from, to };
        match self.belts.iter().position(|b| b == &belt) {
            Some(i) => {
                self.belts.remove(i);
                Ok(())
            }
            None => Err(belt),
        }
    }

    /// Remove a node **and every belt touching it**. Returns the removed node,
    /// or `None` when the id is unknown (already gone = no-op, never a panic).
    pub fn remove_node(&mut self, id: &str) -> Option<Node> {
        let node = self.nodes.remove(id)?;
        self.belts.retain(|b| b.from.node != id && b.to.node != id);
        Some(node)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::NodeKind;

    fn node(id: &str, kind: NodeKind) -> Node {
        Node {
            id: id.to_string(),
            kind,
            word: String::new(),
            contract: None,
        }
    }

    fn out(id: &str) -> PortRef {
        PortRef {
            node: id.to_string(),
            port: "out".to_string(),
        }
    }

    fn inp(id: &str) -> PortRef {
        PortRef {
            node: id.to_string(),
            port: "in".to_string(),
        }
    }

    fn wired() -> Graph {
        let mut g = Graph::new();
        g.add_node(node("a", NodeKind::Source)).unwrap();
        g.add_node(node("b", NodeKind::Sink)).unwrap();
        g.connect(out("a"), inp("b")).unwrap();
        g
    }

    #[test]
    fn disconnect_removes_exactly_that_belt_and_is_idempotent_after() {
        let mut g = wired();
        assert_eq!(g.belts.len(), 1);
        g.disconnect(out("a"), inp("b")).expect("belt exists");
        assert!(g.belts.is_empty());
        // second call: nothing to remove, and that is reported, not silent
        assert!(g.disconnect(out("a"), inp("b")).is_err());
        // the nodes are untouched: disconnecting separates, it does not delete
        assert!(g.nodes.contains_key("a") && g.nodes.contains_key("b"));
        // and the wire can be made again
        g.connect(out("a"), inp("b")).unwrap();
        assert_eq!(g.belts.len(), 1);
    }

    #[test]
    fn disconnect_leaves_other_belts_alone() {
        let mut g = wired();
        g.add_node(node("c", NodeKind::Sink)).unwrap();
        g.connect(out("a"), inp("c")).unwrap();
        g.disconnect(out("a"), inp("b")).unwrap();
        assert_eq!(g.belts, vec![Belt {
            from: out("a"),
            to: inp("c"),
        }]);
    }

    #[test]
    fn remove_node_drops_the_node_and_every_belt_touching_it() {
        let mut g = wired();
        g.add_node(node("c", NodeKind::Sink)).unwrap();
        g.add_node(node("d", NodeKind::Sink)).unwrap();
        // a -> b (from wired()), plus a -> c and an unrelated b -> d
        g.connect(out("a"), inp("c")).unwrap();
        g.connect(out("b"), inp("d")).unwrap();
        let removed = g.remove_node("a").expect("a exists");
        assert_eq!(removed.kind, NodeKind::Source);
        assert_eq!(g.nodes.len(), 3);
        // every belt that touched "a" is gone; the unrelated one survives
        assert_eq!(
            g.belts,
            vec![Belt {
                from: out("b"),
                to: inp("d"),
            }]
        );
        // unknown id: no-op, no panic
        assert!(g.remove_node("nope").is_none());
    }
}
