use datafactory_format::*;
use serde_json::json;

fn node(id: &str, kind: NodeKind, word: &str) -> Node {
    Node {
        id: id.to_string(),
        kind,
        word: word.to_string(),
        contract: None,
    }
}

fn frozen_ai_node(id: &str, word: &str) -> Node {
    let mut contract = NodeContract {
        prompt: word.to_string(),
        target: "javascript".to_string(),
        function: "(x) => x".to_string(),
        tests: vec![TestCase {
            input: json!(1),
            expected: json!(1),
        }],
        examples: vec![Example {
            input: json!(1),
            output: json!(1),
        }],
        frozen: None,
    };
    let hash = contract_hash(&contract);
    contract.frozen = Some(FrozenRecord {
        contract_hash: hash,
        node_version: 1,
    });
    Node {
        id: id.to_string(),
        kind: NodeKind::Ai,
        word: word.to_string(),
        contract: Some(contract),
    }
}

fn port(node: &str, port: &str) -> PortRef {
    PortRef {
        node: node.to_string(),
        port: port.to_string(),
    }
}

fn sample_graph() -> Graph {
    let mut g = Graph::new();
    g.add_node(node("src", NodeKind::Source, "read rows")).unwrap();
    g.add_node(node("filter", NodeKind::Filter, "keep adults")).unwrap();
    g.add_node(frozen_ai_node("ai", "uppercase the name")).unwrap();
    g.add_node(node("sink", NodeKind::Sink, "write csv")).unwrap();
    g.connect(port("src", "out"), port("filter", "in")).unwrap();
    g.connect(port("filter", "out"), port("ai", "in")).unwrap();
    g.connect(port("ai", "out"), port("sink", "in")).unwrap();
    g
}

#[test]
fn valid_graph_passes() {
    assert!(validate(&sample_graph()).is_ok());
}

#[test]
fn json_round_trip_preserves_graph() {
    let g = sample_graph();
    let json = g.to_json().unwrap();
    let parsed = Graph::from_json(&json).unwrap();
    assert_eq!(g, parsed);
    assert!(validate(&parsed).is_ok());
}

#[test]
fn serialized_graph_carries_format_version() {
    let json = sample_graph().to_json().unwrap();
    assert!(json.contains("\"format_version\": 1"));
}

#[test]
fn wrong_format_version_is_rejected() {
    let mut g = sample_graph();
    g.format_version = 99;
    assert_eq!(
        validate(&g),
        Err(ValidationError::UnsupportedVersion {
            found: 99,
            expected: FORMAT_VERSION
        })
    );
}

#[test]
fn belt_to_unknown_node_is_rejected() {
    let mut g = sample_graph();
    g.connect(port("src", "out"), port("ghost", "in")).unwrap();
    assert_eq!(
        validate(&g),
        Err(ValidationError::UnknownNode("ghost".to_string()))
    );
}

#[test]
fn belt_from_wrong_port_side_is_rejected() {
    let mut g = Graph::new();
    g.add_node(node("src", NodeKind::Source, "read rows")).unwrap();
    g.add_node(node("sink", NodeKind::Sink, "write csv")).unwrap();
    g.connect(port("sink", "in"), port("src", "out")).unwrap();
    assert!(matches!(
        validate(&g),
        Err(ValidationError::UnknownPort { .. })
    ));
}

#[test]
fn sink_has_no_output_port() {
    let mut g = Graph::new();
    g.add_node(node("src", NodeKind::Source, "read rows")).unwrap();
    g.add_node(node("sink", NodeKind::Sink, "write csv")).unwrap();
    g.connect(port("sink", "out"), port("src", "in")).unwrap();
    assert!(matches!(
        validate(&g),
        Err(ValidationError::UnknownPort { .. })
    ));
}

#[test]
fn self_belt_is_rejected() {
    let mut g = Graph::new();
    g.add_node(node("t", NodeKind::Transform, "double")).unwrap();
    g.connect(port("t", "out"), port("t", "in")).unwrap();
    assert_eq!(
        validate(&g),
        Err(ValidationError::SelfBelt("t".to_string()))
    );
}

#[test]
fn cycle_is_rejected() {
    let mut g = Graph::new();
    g.add_node(node("a", NodeKind::Transform, "f")).unwrap();
    g.add_node(node("b", NodeKind::Transform, "g")).unwrap();
    g.connect(port("a", "out"), port("b", "in")).unwrap();
    g.connect(port("b", "out"), port("a", "in")).unwrap();
    assert!(matches!(validate(&g), Err(ValidationError::Cycle(_))));
}

#[test]
fn unverified_ai_node_is_rejected() {
    let mut g = Graph::new();
    g.add_node(node("src", NodeKind::Source, "read rows")).unwrap();
    g.add_node(node("ai", NodeKind::Ai, "uppercase the name")).unwrap();
    g.add_node(node("sink", NodeKind::Sink, "write csv")).unwrap();
    g.connect(port("src", "out"), port("ai", "in")).unwrap();
    g.connect(port("ai", "out"), port("sink", "in")).unwrap();
    assert_eq!(
        validate(&g),
        Err(ValidationError::UnverifiedAiNode("ai".to_string()))
    );
}

#[test]
fn tampered_frozen_contract_is_rejected() {
    let mut g = Graph::new();
    g.add_node(node("src", NodeKind::Source, "read rows")).unwrap();
    let mut ai = frozen_ai_node("ai", "uppercase the name");
    ai.contract.as_mut().unwrap().function = "(x) => 'tampered'".to_string();
    g.add_node(ai).unwrap();
    g.add_node(node("sink", NodeKind::Sink, "write csv")).unwrap();
    g.connect(port("src", "out"), port("ai", "in")).unwrap();
    g.connect(port("ai", "out"), port("sink", "in")).unwrap();
    assert_eq!(
        validate(&g),
        Err(ValidationError::UnverifiedAiNode("ai".to_string()))
    );
}

#[test]
fn frozen_hash_mismatch_on_non_ai_node_is_rejected() {
    let mut g = Graph::new();
    let mut n = node("t", NodeKind::Transform, "double");
    let contract = NodeContract {
        prompt: "double".to_string(),
        target: "javascript".to_string(),
        function: "(x) => x * 2".to_string(),
        tests: vec![],
        examples: vec![],
        frozen: Some(FrozenRecord {
            contract_hash: "deadbeef".to_string(),
            node_version: 1,
        }),
    };
    n.contract = Some(contract);
    g.add_node(n).unwrap();
    assert_eq!(
        validate(&g),
        Err(ValidationError::FrozenHashMismatch("t".to_string()))
    );
}

#[test]
fn empty_word_is_rejected() {
    let mut g = Graph::new();
    g.add_node(node("src", NodeKind::Source, "   ")).unwrap();
    assert_eq!(
        validate(&g),
        Err(ValidationError::MissingContract("src".to_string()))
    );
}

#[test]
fn duplicate_node_id_is_rejected() {
    let mut g = Graph::new();
    assert!(g.add_node(node("a", NodeKind::Source, "x")).is_ok());
    assert_eq!(
        g.add_node(node("a", NodeKind::Sink, "y")),
        Err("a".to_string())
    );
}

#[test]
fn duplicate_belt_is_rejected() {
    let mut g = Graph::new();
    g.add_node(node("a", NodeKind::Source, "x")).unwrap();
    g.add_node(node("b", NodeKind::Sink, "y")).unwrap();
    assert!(g.connect(port("a", "out"), port("b", "in")).is_ok());
    assert!(g.connect(port("a", "out"), port("b", "in")).is_err());
}

#[test]
fn contract_hash_is_stable_and_content_sensitive() {
    let g = sample_graph();
    let ai = g.node("ai").unwrap();
    let contract = ai.contract.as_ref().unwrap();
    let h1 = contract_hash(contract);
    let h2 = contract_hash(contract);
    assert_eq!(h1, h2);
    let mut changed = contract.clone();
    changed.function = "(x) => 'changed'".to_string();
    assert_ne!(h1, contract_hash(&changed));
}
