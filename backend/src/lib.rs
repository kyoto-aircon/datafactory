mod acp;
mod agent;
mod agents;
mod convert;
mod gate;

pub use acp::{build_prompt, extract_implementation, extract_json_object, AcpAgent, AgentConfig};
pub use agent::{Agent, AgentError, MockAgent};
pub use agents::{
    archive_kind, current_platform, default_store_path, discover_store_path, install_binary,
    install_registry_agent, install_root, load_registry_cached, registry_cache_path, AgentEntry,
    AgentStore, ArchiveKind, BinaryTarget, Distribution, InstallPlan, InstallSource,
    PackageDistribution, Registry, RegistryAgent, REGISTRY_TTL, REGISTRY_URL,
};
pub use convert::{build_convert_prompt, convert_source, parse_graph_reply};
pub use gate::{freeze_node, run_gate, GateError, GateReport};

use datafactory_format::NodeId;

pub fn fulfill_and_gate(
    agent: &dyn Agent,
    graph: &mut datafactory_format::Graph,
    node_id: &NodeId,
    target: &str,
) -> Result<GateReport, BackendError> {
    let node = graph
        .node(node_id)
        .ok_or_else(|| BackendError::UnknownNode(node_id.clone()))?
        .clone();
    let word = node.word.clone();
    let (tests, examples) = match &node.contract {
        Some(c) => (c.tests.clone(), c.examples.clone()),
        None => (vec![], vec![]),
    };
    let implementation = agent.generate(&word, target, &tests, &examples)?;
    let mut contract = node.contract.clone().unwrap_or_else(|| datafactory_format::NodeContract {
        prompt: word.clone(),
        tests,
        examples,
        implementations: vec![],
        frozen: None,
    });
    contract.prompt = word;
    contract
        .implementations
        .retain(|i| i.target != implementation.target);
    contract.implementations.push(implementation);
    let report = run_gate(&contract, target)?;
    if report.passed {
        freeze_node(&mut contract);
        if let Some(n) = graph.nodes.get_mut(node_id) {
            n.contract = Some(contract);
        }
    }
    Ok(report)
}

#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    #[error("unknown node '{0}'")]
    UnknownNode(String),
    #[error(transparent)]
    Agent(#[from] AgentError),
    #[error(transparent)]
    Gate(#[from] gate::GateError),
}
