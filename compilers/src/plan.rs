use crate::topo::topo_order;
use crate::{CompileError, SUPPORTED_TARGETS};
use datafactory_format::{Graph, NodeId, NodeKind};

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub id: NodeId,
    pub kind: NodeKind,
    pub function: Option<String>,
    pub inputs: Vec<NodeId>,
}

pub fn plan(graph: &Graph, target: &str) -> Result<Vec<Step>, CompileError> {
    if !SUPPORTED_TARGETS.contains(&target) {
        return Err(CompileError::UnsupportedTarget(target.to_string()));
    }
    let order = topo_order(graph);
    let mut inputs: std::collections::HashMap<&str, Vec<NodeId>> = std::collections::HashMap::new();
    for belt in &graph.belts {
        inputs.entry(belt.to.node.as_str()).or_default().push(belt.from.node.clone());
    }
    let mut steps = Vec::new();
    for id in order {
        let node = graph.node(&id).unwrap();
        let mut node_inputs = inputs.get(id.as_str()).cloned().unwrap_or_default();
        node_inputs.sort();
        let function = match &node.contract {
            Some(contract) => {
                let found = contract
                    .implementations
                    .iter()
                    .find(|i| i.target == target)
                    .map(|i| i.function.clone());
                match found {
                    Some(f) => Some(f),
                    None => {
                        if matches!(node.kind, NodeKind::Filter | NodeKind::Transform | NodeKind::Ai) {
                            return Err(CompileError::MissingImplementation(id, target.to_string()));
                        }
                        None
                    }
                }
            }
            None => {
                if matches!(node.kind, NodeKind::Filter | NodeKind::Transform | NodeKind::Ai) {
                    return Err(CompileError::MissingImplementation(id, target.to_string()));
                }
                None
            }
        };
        steps.push(Step {
            id,
            kind: node.kind.clone(),
            function,
            inputs: node_inputs,
        });
    }
    Ok(steps)
}
