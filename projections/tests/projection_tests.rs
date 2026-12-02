use datafactory_format::*;
use datafactory_projections::{to_markdown, to_mermaid};

fn port(node: &str, port: &str) -> PortRef {
    PortRef {
        node: node.to_string(),
        port: port.to_string(),
    }
}

fn sample_graph() -> Graph {
    let mut g = Graph::new();
    g.add_node(Node {
        id: "src".to_string(),
        kind: NodeKind::Source,
        word: "read rows".to_string(),
        contract: None,
    })
    .unwrap();
    let mut contract = NodeContract {
        prompt: "shout".to_string(),
        tests: vec![TestCase {
            input: serde_json::json!("a"),
            expected: serde_json::json!("A"),
        }],
        examples: vec![],
        implementations: vec![Implementation {
            target: "javascript".to_string(),
            function: "(x) => x.toUpperCase()".to_string(),
        }],
        frozen: None,
    };
    contract.frozen = Some(FrozenRecord {
        contract_hash: contract_hash(&contract),
        node_version: 1,
    });
    g.add_node(Node {
        id: "ai".to_string(),
        kind: NodeKind::Ai,
        word: "shout the value".to_string(),
        contract: Some(contract),
    })
    .unwrap();
    g.add_node(Node {
        id: "sink".to_string(),
        kind: NodeKind::Sink,
        word: "write csv".to_string(),
        contract: None,
    })
    .unwrap();
    g.connect(port("src", "out"), port("ai", "in")).unwrap();
    g.connect(port("ai", "out"), port("sink", "in")).unwrap();
    g
}

#[test]
fn markdown_lists_machines_in_flow_order_with_status() {
    let md = to_markdown(&sample_graph());
    assert!(md.contains("| `src` | source | read rows"));
    assert!(md.contains("| `ai` | ai | shout the value — _verified (frozen)_"));
    assert!(md.contains("- `src`.`out` → `ai`.`in`"));
    let src_pos = md.find("`src`").unwrap();
    let ai_pos = md.find("`ai` |").unwrap();
    assert!(src_pos < ai_pos);
}

#[test]
fn mermaid_renders_nodes_and_edges() {
    let mmd = to_mermaid(&sample_graph());
    assert!(mmd.starts_with("flowchart LR\n"));
    assert!(mmd.contains("src[src: read rows]"));
    assert!(mmd.contains("ai[ai: shout the value]"));
    assert!(mmd.contains("src --> ai"));
    assert!(mmd.contains("ai --> sink"));
}
