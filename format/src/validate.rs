use crate::graph::{Belt, Graph, PortRef};
use crate::node::{NodeContract, NodeKind};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum ValidationError {
    #[error("unsupported format_version {found} (expected {expected})")]
    UnsupportedVersion { found: u32, expected: u32 },
    #[error("belt references unknown node '{0}'")]
    UnknownNode(String),
    #[error("node '{node}' ({kind:?}) has no port '{port}'")]
    UnknownPort {
        node: String,
        port: String,
        kind: NodeKind,
    },
    #[error("belt connects node '{0}' to itself")]
    SelfBelt(String),
    #[error("duplicate belt from '{from_node}.{from_port}' to '{to_node}.{to_port}'")]
    DuplicateBelt {
        from_node: String,
        from_port: String,
        to_node: String,
        to_port: String,
    },
    #[error("graph contains a cycle through node '{0}'")]
    Cycle(String),
    #[error("AI node '{0}' is not verified: missing contract or frozen record")]
    UnverifiedAiNode(String),
    #[error("node '{0}' has a frozen record that does not match its contract")]
    FrozenHashMismatch(String),
    #[error("node '{0}' is missing a contract")]
    MissingContract(String),
    #[error("frozen node '{0}' has no implementations")]
    FrozenWithoutImplementations(String),
    #[error("node '{0}' has duplicate implementation target '{1}'")]
    DuplicateImplementationTarget(String, String),
}

pub fn contract_hash(contract: &NodeContract) -> String {
    let mut hasher = Sha256::new();
    hasher.update(contract.prompt.as_bytes());
    hasher.update([0]);
    hasher.update(serde_json::to_string(&contract.tests).unwrap_or_default());
    hasher.update([0]);
    hasher.update(serde_json::to_string(&contract.examples).unwrap_or_default());
    format!("{:x}", hasher.finalize())
}

pub fn validate(graph: &Graph) -> Result<(), ValidationError> {
    if graph.format_version != crate::FORMAT_VERSION {
        return Err(ValidationError::UnsupportedVersion {
            found: graph.format_version,
            expected: crate::FORMAT_VERSION,
        });
    }
    for node in graph.nodes.values() {
        if node.word.trim().is_empty() {
            return Err(ValidationError::MissingContract(node.id.clone()));
        }
    }
    check_duplicate_belts(graph)?;
    for belt in &graph.belts {
        check_belt(graph, belt)?;
    }
    check_acyclic(graph)?;
    for node in graph.nodes.values() {
        if let Some(contract) = &node.contract {
            check_contract(node, contract)?;
        }
        if node.kind == NodeKind::Ai {
            match &node.contract {
                Some(contract) if contract.is_frozen() => {}
                _ => return Err(ValidationError::UnverifiedAiNode(node.id.clone())),
            }
        }
    }
    Ok(())
}

fn check_duplicate_belts(graph: &Graph) -> Result<(), ValidationError> {
    let mut seen: HashSet<&Belt> = HashSet::new();
    for belt in &graph.belts {
        if !seen.insert(belt) {
            return Err(ValidationError::DuplicateBelt {
                from_node: belt.from.node.clone(),
                from_port: belt.from.port.clone(),
                to_node: belt.to.node.clone(),
                to_port: belt.to.port.clone(),
            });
        }
    }
    Ok(())
}

fn check_contract(node: &crate::node::Node, contract: &NodeContract) -> Result<(), ValidationError> {
    if let Some(frozen) = &contract.frozen {
        if frozen.contract_hash != contract_hash(contract) {
            return Err(ValidationError::FrozenHashMismatch(node.id.clone()));
        }
        if contract.implementations.is_empty() {
            return Err(ValidationError::FrozenWithoutImplementations(node.id.clone()));
        }
    }
    let mut targets = HashSet::new();
    for impl_ in &contract.implementations {
        if !targets.insert(impl_.target.clone()) {
            return Err(ValidationError::DuplicateImplementationTarget(
                node.id.clone(),
                impl_.target.clone(),
            ));
        }
    }
    Ok(())
}

fn check_belt(graph: &Graph, belt: &Belt) -> Result<(), ValidationError> {
    if belt.from.node == belt.to.node {
        return Err(ValidationError::SelfBelt(belt.from.node.clone()));
    }
    check_port(graph, &belt.from, true)?;
    check_port(graph, &belt.to, false)?;
    Ok(())
}

fn check_port(graph: &Graph, port_ref: &PortRef, is_output: bool) -> Result<(), ValidationError> {
    let node = graph
        .node(&port_ref.node)
        .ok_or_else(|| ValidationError::UnknownNode(port_ref.node.clone()))?;
    let valid = if is_output {
        node.kind.output_ports().contains(&port_ref.port.as_str())
    } else {
        node.kind.input_ports().contains(&port_ref.port.as_str())
    };
    if !valid {
        return Err(ValidationError::UnknownPort {
            node: node.id.clone(),
            port: port_ref.port.clone(),
            kind: node.kind.clone(),
        });
    }
    Ok(())
}

fn check_acyclic(graph: &Graph) -> Result<(), ValidationError> {
    let mut indegree: HashMap<&str, usize> = HashMap::new();
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    for id in graph.nodes.keys() {
        indegree.insert(id, 0);
        adjacency.insert(id, Vec::new());
    }
    for belt in &graph.belts {
        *indegree.entry(belt.to.node.as_str()).or_insert(0) += 1;
        adjacency
            .entry(belt.from.node.as_str())
            .or_default()
            .push(belt.to.node.as_str());
    }
    let mut queue: VecDeque<&str> = indegree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(&id, _)| id)
        .collect();
    let mut visited = 0;
    while let Some(id) = queue.pop_front() {
        visited += 1;
        for &next in &adjacency[id] {
            let deg = indegree.get_mut(next).unwrap();
            *deg -= 1;
            if *deg == 0 {
                queue.push_back(next);
            }
        }
    }
    if visited != graph.nodes.len() {
        let remaining: HashSet<&str> = indegree
            .iter()
            .filter(|(_, &deg)| deg > 0)
            .map(|(&id, _)| id)
            .collect();
        let offender = remaining.iter().next().copied().unwrap_or("");
        return Err(ValidationError::Cycle(offender.to_string()));
    }
    Ok(())
}
