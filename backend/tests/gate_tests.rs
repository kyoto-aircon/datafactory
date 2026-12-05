use datafactory_backend::*;
use datafactory_format::*;
use serde_json::json;

fn contract(target: &str, function: &str, tests: Vec<TestCase>) -> NodeContract {
    NodeContract {
        prompt: "shout".to_string(),
        tests,
        examples: vec![],
        implementations: vec![Implementation {
            target: target.to_string(),
            function: function.to_string(),
        }],
        frozen: None,
    }
}

#[test]
fn gate_passes_for_correct_javascript_implementation() {
    let c = contract(
        "javascript",
        "(x) => String(x).toUpperCase()",
        vec![TestCase {
            input: json!("abc"),
            expected: json!("ABC"),
        }],
    );
    let report = run_gate(&c, "javascript").unwrap();
    assert!(report.passed);
    assert!(report.failures.is_empty());
}

#[test]
fn gate_fails_for_wrong_implementation_with_visible_failure() {
    let c = contract(
        "javascript",
        "(x) => String(x).toUpperCase()",
        vec![TestCase {
            input: json!("ABC"),
            expected: json!("abc"),
        }],
    );
    let report = run_gate(&c, "javascript").unwrap();
    assert!(!report.passed);
    assert_eq!(report.failures.len(), 1);
    assert!(report.failures[0].contains("expected"));
}

#[test]
fn gate_fails_when_implementation_throws() {
    let c = contract(
        "javascript",
        "(x) => { throw new Error('boom') }",
        vec![TestCase {
            input: json!(1),
            expected: json!(1),
        }],
    );
    let report = run_gate(&c, "javascript").unwrap();
    assert!(!report.passed);
    assert!(report.failures[0].contains("threw"));
}

#[test]
fn gate_passes_for_correct_python_implementation() {
    let c = contract(
        "python",
        "lambda x: str(x).upper()",
        vec![TestCase {
            input: json!("abc"),
            expected: json!("ABC"),
        }],
    );
    let report = run_gate(&c, "python").unwrap();
    assert!(report.passed);
}

#[test]
fn gate_passes_for_correct_rust_implementation() {
    if std::process::Command::new("rustc").arg("--version").output().is_err() {
        return; // no rust toolchain on this host
    }
    let c = contract(
        "rust",
        "|x: Value| Value::String(x.as_string().to_uppercase())",
        vec![TestCase {
            input: json!("abc"),
            expected: json!("ABC"),
        }],
    );
    let report = run_gate(&c, "rust").unwrap();
    assert!(report.passed, "failures: {:?}", report.failures);
    assert!(report.failures.is_empty());
}

#[test]
fn gate_fails_for_wrong_rust_implementation_with_visible_failure() {
    if std::process::Command::new("rustc").arg("--version").output().is_err() {
        return;
    }
    let c = contract(
        "rust",
        "|x: Value| x",
        vec![TestCase {
            input: json!("abc"),
            expected: json!("ABC"),
        }],
    );
    let report = run_gate(&c, "rust").unwrap();
    assert!(!report.passed);
    assert_eq!(report.failures.len(), 1);
    assert!(report.failures[0].contains("expected"));
}

#[test]
fn gate_fails_when_rust_implementation_does_not_compile() {
    if std::process::Command::new("rustc").arg("--version").output().is_err() {
        return;
    }
    let c = contract(
        "rust",
        "|x: Value| this is not rust",
        vec![TestCase {
            input: json!(1),
            expected: json!(1),
        }],
    );
    let err = run_gate(&c, "rust").unwrap_err();
    assert!(matches!(err, GateError::RunnerFailed(_)));
    // The message names what the recipe is compiled against, then rustc's output.
    assert!(err.to_string().contains("json::Value"), "{err}");
}

#[test]
fn gate_passes_for_rust_recipe_reading_object_fields() {
    if std::process::Command::new("rustc").arg("--version").output().is_err() {
        return;
    }
    // A recipe shaped the way an agent writes one: object field access by name,
    // Option-returning accessors, and a Value::from constructor.
    let c = contract(
        "rust",
        "|x: Value| { let name = x.get(\"name\").and_then(|n| n.as_str()).unwrap_or(\"\"); \
         let qty = x[\"qty\"].as_i64().unwrap_or(0); \
         Value::from(format!(\"{}{}\", name.to_uppercase(), qty)) }",
        vec![TestCase {
            input: json!({ "name": "ada", "qty": 3 }),
            expected: json!("ADA3"),
        }],
    );
    let report = run_gate(&c, "rust").unwrap();
    assert!(report.passed, "failures: {:?}", report.failures);
}

#[test]
fn gate_rejects_unsupported_target() {
    let c = contract(
        "cobol",
        "whatever",
        vec![TestCase {
            input: json!(1),
            expected: json!(1),
        }],
    );
    assert!(matches!(
        run_gate(&c, "cobol"),
        Err(GateError::UnsupportedTarget(_))
    ));
}

#[test]
fn freeze_node_sets_hash_and_bumps_version() {
    let mut c = contract(
        "javascript",
        "(x) => x",
        vec![TestCase {
            input: json!(1),
            expected: json!(1),
        }],
    );
    assert!(!c.is_frozen());
    freeze_node(&mut c);
    assert!(c.is_frozen());
    assert_eq!(c.frozen.as_ref().unwrap().node_version, 1);
    freeze_node(&mut c);
    assert_eq!(c.frozen.as_ref().unwrap().node_version, 2);
}

#[test]
fn fulfill_and_gate_freezes_ai_node_on_pass() {
    let mut g = Graph::new();
    g.add_node(Node {
        id: "ai".to_string(),
        kind: NodeKind::Ai,
        word: "append an exclamation mark".to_string(),
        contract: Some(NodeContract {
            prompt: "append an exclamation mark".to_string(),
            tests: vec![TestCase {
                input: json!("hey"),
                expected: json!("hey!"),
            }],
            examples: vec![],
            implementations: vec![],
            frozen: None,
        }),
    })
    .unwrap();
    let report = fulfill_and_gate(&MockAgent, &mut g, &"ai".to_string(), "javascript").unwrap();
    assert!(report.passed);
    let ai = g.node("ai").unwrap();
    assert!(ai.contract.as_ref().unwrap().is_frozen());
    assert!(validate(&g).is_ok());
}

#[test]
fn fulfill_and_gate_leaves_node_unfrozen_on_gate_failure() {
    let mut g = Graph::new();
    g.add_node(Node {
        id: "ai".to_string(),
        kind: NodeKind::Ai,
        word: "append an exclamation mark".to_string(),
        contract: Some(NodeContract {
            prompt: "append an exclamation mark".to_string(),
            tests: vec![TestCase {
                input: json!("hey"),
                expected: json!("WRONG"),
            }],
            examples: vec![],
            implementations: vec![],
            frozen: None,
        }),
    })
    .unwrap();
    let report = fulfill_and_gate(&MockAgent, &mut g, &"ai".to_string(), "javascript").unwrap();
    assert!(!report.passed);
    let ai = g.node("ai").unwrap();
    assert!(!ai.contract.as_ref().unwrap().is_frozen());
    assert!(matches!(
        validate(&g),
        Err(ValidationError::UnverifiedAiNode(_))
    ));
}
