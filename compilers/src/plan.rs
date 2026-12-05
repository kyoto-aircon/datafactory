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

/// Machines that nothing flows out of. A factory with no sink ends here, and
/// those outputs are what `run` must hand back: the work was done, so returning
/// the untouched input instead would silently throw it away.
pub fn terminals<'a>(graph: &Graph, steps: &'a [Step]) -> Vec<&'a Step> {
    let has_outgoing: std::collections::HashSet<&str> = graph
        .belts
        .iter()
        .map(|b| b.from.node.as_str())
        .collect();
    steps
        .iter()
        .filter(|s| !has_outgoing.contains(s.id.as_str()))
        .collect()
}
