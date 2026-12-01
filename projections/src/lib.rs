use datafactory_compilers::topo_order;
use datafactory_format::{Graph, NodeKind};

pub fn to_markdown(graph: &Graph) -> String {
    let mut out = String::from("# Factory\n\n");
    out.push_str("| Machine | Kind | Behavior |\n|---|---|---|\n");
    for id in topo_order(graph) {
        let node = graph.node(&id).unwrap();
        let status = match &node.contract {
            Some(c) if c.is_frozen() => "verified (frozen)",
            Some(_) => "pinned, unverified",
            None => "unpinned",
        };
        out.push_str(&format!(
            "| `{id}` | {} | {} — _{status}_ |\n",
            kind_label(&node.kind),
            escape_md(&node.word)
        ));
    }
    out.push_str("\n## Belts\n\n");
    if graph.belts.is_empty() {
        out.push_str("(none)\n");
    }
    for belt in &graph.belts {
        out.push_str(&format!(
            "- `{}`.`{}` → `{}`.`{}`\n",
            belt.from.node, belt.from.port, belt.to.node, belt.to.port
        ));
    }
    out
}

pub fn to_mermaid(graph: &Graph) -> String {
    let mut out = String::from("flowchart LR\n");
    for id in topo_order(graph) {
        let node = graph.node(&id).unwrap();
        let label = format!("{}: {}", id, node.word.replace('"', "'"));
        out.push_str(&format!("    {}[{}]\n", sanitize(&id), label));
    }
    for belt in &graph.belts {
        out.push_str(&format!(
            "    {} --> {}\n",
            sanitize(&belt.from.node),
            sanitize(&belt.to.node)
        ));
    }
    out
}

fn kind_label(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Source => "source",
        NodeKind::Filter => "filter",
        NodeKind::Transform => "transform",
        NodeKind::Ai => "ai",
        NodeKind::Sink => "sink",
    }
}

fn sanitize(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

fn escape_md(s: &str) -> String {
    s.replace('|', "\\|")
}
