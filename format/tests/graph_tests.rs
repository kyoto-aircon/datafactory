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
        tests: vec![TestCase {
            input: json!(1),
            expected: json!(1),
        }],
        examples: vec![Example {
            input: json!(1),
            output: json!(1),
        }],
        implementations: vec![Implementation {
            target: "javascript".to_string(),
            function: "(x) => x".to_string(),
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
    assert!(json.contains("\"format_version\": 2"));
}

#[test]
fn wrong_format_version_is_rejected() {
    let mut g = sample_graph();
    g.format_version = 1;
    assert_eq!(
        validate(&g),
        Err(ValidationError::UnsupportedVersion {
            found: 1,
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
fn duplicate_belt_from_deserialized_json_is_rejected() {
    let mut g = sample_graph();
    let mut json_value = serde_json::from_str::<serde_json::Value>(&g.to_json().unwrap()).unwrap();
    let belts = json_value["belts"].as_array().unwrap().clone();
    let dup = belts[0].clone();
    json_value["belts"].as_array_mut().unwrap().push(dup);
    let parsed = Graph::from_json(&json_value.to_string()).unwrap();
    assert_eq!(
        validate(&parsed),
        Err(ValidationError::DuplicateBelt {
            from_node: "src".to_string(),
            from_port: "out".to_string(),
            to_node: "filter".to_string(),
            to_port: "in".to_string(),
        })
    );
    g.belts.push(g.belts[0].clone());
    assert!(matches!(
        validate(&g),
        Err(ValidationError::DuplicateBelt { .. })
    ));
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
fn tampered_frozen_prompt_is_rejected() {
    let mut g = Graph::new();
    g.add_node(node("src", NodeKind::Source, "read rows")).unwrap();
    let mut ai = frozen_ai_node("ai", "uppercase the name");
    ai.contract.as_mut().unwrap().prompt = "lowercase the name".to_string();
    g.add_node(ai).unwrap();
    g.add_node(node("sink", NodeKind::Sink, "write csv")).unwrap();
    g.connect(port("src", "out"), port("ai", "in")).unwrap();
    g.connect(port("ai", "out"), port("sink", "in")).unwrap();
    assert_eq!(
        validate(&g),
        Err(ValidationError::FrozenHashMismatch("ai".to_string()))
    );
}

#[test]
fn adding_implementation_for_new_target_keeps_node_frozen() {
    let mut g = Graph::new();
    g.add_node(node("src", NodeKind::Source, "read rows")).unwrap();
    let mut ai = frozen_ai_node("ai", "uppercase the name");
    ai.contract.as_mut().unwrap().implementations.push(Implementation {
        target: "python".to_string(),
        function: "lambda x: str(x).upper()".to_string(),
    });
    g.add_node(ai).unwrap();
    g.add_node(node("sink", NodeKind::Sink, "write csv")).unwrap();
    g.connect(port("src", "out"), port("ai", "in")).unwrap();
    g.connect(port("ai", "out"), port("sink", "in")).unwrap();
    assert!(validate(&g).is_ok());
}

#[test]
fn contract_hash_ignores_implementations() {
    let g = sample_graph();
    let contract = g.node("ai").unwrap().contract.as_ref().unwrap().clone();
    let base = contract_hash(&contract);
    let mut extended = contract.clone();
    extended.implementations.push(Implementation {
        target: "rust".to_string(),
        function: "fn f(x: i64) -> i64 { x }".to_string(),
    });
    assert_eq!(base, contract_hash(&extended));
    extended.tests.push(TestCase {
        input: json!(2),
        expected: json!(2),
    });
    assert_ne!(base, contract_hash(&extended));
}

#[test]
fn frozen_hash_mismatch_on_non_ai_node_is_rejected() {
    let mut g = Graph::new();
    let mut n = node("t", NodeKind::Transform, "double");
    let contract = NodeContract {
        prompt: "double".to_string(),
        tests: vec![],
        examples: vec![],
        implementations: vec![Implementation {
            target: "javascript".to_string(),
            function: "(x) => x * 2".to_string(),
        }],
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
fn frozen_node_without_implementations_is_rejected() {
    let mut g = Graph::new();
    let mut n = node("t", NodeKind::Transform, "double");
    let mut contract = NodeContract {
        prompt: "double".to_string(),
        tests: vec![],
        examples: vec![],
        implementations: vec![],
        frozen: None,
    };
    contract.frozen = Some(FrozenRecord {
        contract_hash: contract_hash(&contract),
        node_version: 1,
    });
    n.contract = Some(contract);
    g.add_node(n).unwrap();
    assert_eq!(
        validate(&g),
        Err(ValidationError::FrozenWithoutImplementations("t".to_string()))
    );
}

#[test]
fn duplicate_implementation_target_is_rejected() {
    let mut g = Graph::new();
    let mut n = node("t", NodeKind::Transform, "double");
    n.contract = Some(NodeContract {
        prompt: "double".to_string(),
        tests: vec![],
        examples: vec![],
        implementations: vec![
            Implementation {
                target: "javascript".to_string(),
                function: "(x) => x * 2".to_string(),
            },
            Implementation {
                target: "javascript".to_string(),
                function: "(x) => x + x".to_string(),
            },
        ],
        frozen: None,
    });
    g.add_node(n).unwrap();
    assert_eq!(
        validate(&g),
        Err(ValidationError::DuplicateImplementationTarget(
            "t".to_string(),
            "javascript".to_string()
        ))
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
fn duplicate_belt_via_builder_is_rejected() {
    let mut g = Graph::new();
    g.add_node(node("a", NodeKind::Source, "x")).unwrap();
    g.add_node(node("b", NodeKind::Sink, "y")).unwrap();
    assert!(g.connect(port("a", "out"), port("b", "in")).is_ok());
    assert!(g.connect(port("a", "out"), port("b", "in")).is_err());
}
