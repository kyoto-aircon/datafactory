//! Text → factory-graph conversion: an agent reads a source file (any language)
//! and replies with a complete canonical graph document describing the file's
//! data processing as machines and belts. Used by the GUI's "Convert to Factory"
//! action; the result is shown unsaved — nothing is written back to the source.

use crate::acp::extract_json_object;
use crate::agent::{Agent, AgentError};
use datafactory_format::Graph;
#[cfg(test)]
use datafactory_format::NodeKind;
use std::collections::{HashMap, HashSet, VecDeque};

/// Max source chars sent to the agent (huge files get truncated with a note).
pub const MAX_SOURCE_CHARS: usize = 200_000;

/// Build the conversion request. The reply contract: exactly one JSON object
/// (optionally inside a ```json fence) — the canonical graph document.
pub fn build_convert_prompt(name: &str, source: &str, format_spec: &str) -> String {
    let (src, note) = if source.chars().count() > MAX_SOURCE_CHARS {
        (
            source.chars().take(MAX_SOURCE_CHARS).collect::<String>(),
            format!("\n(Source truncated at {MAX_SOURCE_CHARS} chars.)"),
        )
    } else {
        (source.to_string(), String::new())
    };
    format!(
        "You are converting a source file into a DataFactory factory graph.\n\
         Reply with exactly one JSON object, optionally inside a ```json fence, and nothing else. \
         The object is a complete canonical graph document — see the format spec below.\n\n\
         Rules:\n\
         - Model the file's data processing as a directed flow of machines (nodes) wired by belts.\n\
         - One `source` node for the entry/input, one `sink` node for the output; intermediate \
         steps are `filter`, `transform`, or `ai` (use `ai` for anything requiring judgment/LLM).\n\
         - Every node needs a unique id (e.g. \"src-1\", \"trn-2\") and a non-blank `word` — a short, \
         plain-English description of that step.\n\
         - Belts go from an output port to an input port: sources have `out`, sinks have `in`, \
         everything else has `in` and `out`. No self-belts, no duplicate belts, no cycles.\n\
         - `kind` values are kebab-case: source, filter, transform, ai, sink.\n\
         - `contract` is optional; omit it for non-ai nodes. For `ai` nodes include a contract with \
         `prompt`, `tests`, `examples` (it will be gated/frozen later — do NOT set `frozen`).\n\
         - `format_version` must be 2.\n\n\
         File: {name}{note}\n\n\
         Source:\n\
         ```\n{src}\n```\n\n\
         Format spec (canonical graph format v2):\n\
         {format_spec}\n"
    )
}

/// Parse an agent reply into a graph and check its structure. Unlike
/// `validate()`, unverified AI nodes are ACCEPTED here (the point of a
/// conversion is to produce nodes that get gated later); everything else —
/// version, ports, belts, duplicates, cycles, blank words — must hold.
pub fn parse_graph_reply(reply: &str) -> Result<Graph, AgentError> {
    let candidate = extract_json_object(reply).ok_or_else(|| {
        AgentError::Protocol("agent reply contains no JSON object".to_string())
    })?;
    let graph = Graph::from_json(&candidate)
        .map_err(|e| AgentError::Protocol(format!("agent reply is not a valid graph: {e}")))?;
    check_structure(&graph).map_err(AgentError::Protocol)?;
    Ok(graph)
}

/// One agent round trip: prompt + parse.
pub fn convert_source(
    agent: &dyn Agent,
    name: &str,
    source: &str,
    format_spec: &str,
) -> Result<Graph, AgentError> {
    let request = build_convert_prompt(name, source, format_spec);
    let reply = agent.convert(&request)?;
    parse_graph_reply(&reply)
}

/// Structural rules only (validate() minus the AI-gate/frozen rules).
fn check_structure(graph: &Graph) -> Result<(), String> {
    if graph.format_version != datafactory_format::FORMAT_VERSION {
        return Err(format!(
            "format_version {} != {}",
            graph.format_version,
            datafactory_format::FORMAT_VERSION
        ));
    }
    for node in graph.nodes.values() {
        if node.word.trim().is_empty() {
            return Err(format!("node '{}' has a blank word", node.id));
        }
    }
    let mut seen = HashSet::new();
    for belt in &graph.belts {
        if !seen.insert(belt) {
            return Err(format!(
                "duplicate belt {}.{} -> {}.{}",
                belt.from.node, belt.from.port, belt.to.node, belt.to.port
            ));
        }
        if belt.from.node == belt.to.node {
            return Err(format!("belt connects node '{}' to itself", belt.from.node));
        }
        for (pr, is_out) in [(&belt.from, true), (&belt.to, false)] {
            let node = graph
                .nodes
                .get(&pr.node)
                .ok_or_else(|| format!("belt references unknown node '{}'", pr.node))?;
            let ports: &[&str] = if is_out {
                node.kind.output_ports()
            } else {
                node.kind.input_ports()
            };
            if !ports.contains(&pr.port.as_str()) {
                return Err(format!(
                    "node '{}' ({:?}) has no {} port '{}'",
                    node.id,
                    node.kind,
                    if is_out { "output" } else { "input" },
                    pr.port
                ));
            }
        }
    }
    // acyclic (Kahn)
    let mut indegree: HashMap<&str, usize> = graph.nodes.keys().map(|k| (k.as_str(), 0)).collect();
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    for belt in &graph.belts {
        *indegree.entry(belt.to.node.as_str()).or_insert(0) += 1;
        adjacency.entry(belt.from.node.as_str()).or_default().push(belt.to.node.as_str());
    }
    let mut queue: VecDeque<&str> = indegree
        .iter()
        .filter(|(_, &d)| d == 0)
        .map(|(&id, _)| id)
        .collect();
    let mut visited = 0;
    while let Some(id) = queue.pop_front() {
        visited += 1;
        if let Some(nexts) = adjacency.get(id) {
            for &n in nexts {
                let d = indegree.get_mut(n).unwrap();
                *d -= 1;
                if *d == 0 {
                    queue.push_back(n);
                }
            }
        }
    }
    if visited != graph.nodes.len() {
        return Err("graph contains a cycle".to_string());
    }
    Ok(())
}

/// True if the graph contains an unverified AI node (conversion output is
/// allowed to; the gate's job later). Test-only helper.
#[cfg(test)]
fn allows_unverified_ai(graph: &Graph) -> bool {
    graph
        .nodes
        .values()
        .any(|n| n.kind == NodeKind::Ai && !n.contract.as_ref().map(|c| c.is_frozen()).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::MockAgent;

    #[test]
    fn prompt_contains_source_spec_and_reply_contract() {
        let p = build_convert_prompt("main.rs", "fn main() {}", "FORMAT SPEC HERE");
        assert!(p.contains("fn main() {}"));
        assert!(p.contains("FORMAT SPEC HERE"));
        assert!(p.contains("format_version"));
        assert!(p.contains("exactly one JSON object"));
        assert!(p.contains("main.rs"));
    }

    #[test]
    fn prompt_truncates_huge_sources() {
        let big = "x".repeat(MAX_SOURCE_CHARS + 100);
        let p = build_convert_prompt("big.txt", &big, "spec");
        assert!(p.contains("truncated"));
        assert!(!p.contains(&"x".repeat(MAX_SOURCE_CHARS + 1)));
    }

    #[test]
    fn parse_accepts_fenced_and_bare_graph_json() {
        let graph = r#"{"format_version":2,"nodes":{"a":{"id":"a","kind":"source","word":"read"}},"belts":[]}"#;
        assert!(parse_graph_reply(graph).is_ok());
        let fenced = format!("Here you go:\n```json\n{graph}\n```\n");
        assert!(parse_graph_reply(&fenced).is_ok());
    }

    #[test]
    fn parse_rejects_non_json_and_bad_structure() {
        assert!(parse_graph_reply("no json here").is_err());
        // dangling belt
        let bad = r#"{"format_version":2,"nodes":{"a":{"id":"a","kind":"source","word":"read"}},"belts":[{"from":{"node":"a","port":"out"},"to":{"node":"zz","port":"in"}}]}"#;
        assert!(parse_graph_reply(bad).is_err());
        // cycle a->b->a (both transform)
        let cyc = r#"{"format_version":2,"nodes":{"a":{"id":"a","kind":"transform","word":"x"},"b":{"id":"b","kind":"transform","word":"y"}},"belts":[{"from":{"node":"a","port":"out"},"to":{"node":"b","port":"in"}},{"from":{"node":"b","port":"out"},"to":{"node":"a","port":"in"}}]}"#;
        assert!(parse_graph_reply(cyc).is_err());
        // blank word
        let blank = r#"{"format_version":2,"nodes":{"a":{"id":"a","kind":"source","word":"  "}},"belts":[]}"#;
        assert!(parse_graph_reply(blank).is_err());
        // wrong port for kind (source has no input)
        let port = r#"{"format_version":2,"nodes":{"a":{"id":"a","kind":"source","word":"x"},"b":{"id":"b","kind":"sink","word":"y"}},"belts":[{"from":{"node":"a","port":"in"},"to":{"node":"b","port":"in"}}]}"#;
        assert!(parse_graph_reply(port).is_err());
    }

    #[test]
    fn convert_source_with_mock_agent_yields_a_valid_graph() {
        let g = convert_source(&MockAgent, "x.rs", "fn main() {}", "spec").unwrap();
        assert_eq!(g.nodes.len(), 2);
        assert_eq!(g.belts.len(), 1);
        assert!(check_structure(&g).is_ok());
        // and it round-trips through the canonical serializer
        let json = g.to_json().unwrap();
        assert!(Graph::from_json(&json).is_ok());
    }

    #[test]
    fn parse_accepts_unverified_ai_nodes() {
        let g = r#"{"format_version":2,"nodes":{"a":{"id":"a","kind":"source","word":"read"},"ai-1":{"id":"ai-1","kind":"ai","word":"judge it","contract":{"prompt":"judge it","tests":[],"examples":[],"implementations":[]}},"s":{"id":"s","kind":"sink","word":"write"}},"belts":[{"from":{"node":"a","port":"out"},"to":{"node":"ai-1","port":"in"}},{"from":{"node":"ai-1","port":"out"},"to":{"node":"s","port":"in"}}]}"#;
        let parsed = parse_graph_reply(g).unwrap();
        assert!(allows_unverified_ai(&parsed));
        // full validate() would reject it — that is the gate's job, not conversion's
        assert!(datafactory_format::validate(&parsed).is_err());
    }
}
