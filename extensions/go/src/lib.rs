//! Reference guest for the `go` language extension.
//!
//! `cargo build --release --target wasm32-wasip2 --locked` (rustc emits a
//! component for that target; no `cargo component` needed) and the artifact is
//! published as `dist/extension.wasm`, with its digest pinned by
//! `../../registry.json`. See `../README.md`.

wit_bindgen::generate!({
    inline: r#"
        package datafactory:extensions@0.1.0;

        interface language {
            target: func() -> string;
            compile: func(graph-json: string) -> result<string, string>;
        }

        world extension {
            export language;
        }
    "#,
});

struct Go;

impl exports::datafactory::extensions::language::Guest for Go {
    fn target() -> String {
        "go".to_string()
    }

    fn compile(graph_json: String) -> Result<String, String> {
        // Pure function of the graph JSON: parse, walk in topological order,
        // emit self-contained Go. Deterministic: no I/O, no randomness, no AI.
        let graph: serde_json::Value =
            serde_json::from_str(&graph_json).map_err(|e| format!("invalid graph json: {e}"))?;
        let nodes = graph
            .get("nodes")
            .and_then(|n| n.as_object())
            .ok_or("graph has no nodes map")?;
        let mut body = String::new();
        for (id, node) in nodes {
            let id = id.as_str();
            let word = node.get("word").and_then(|v| v.as_str()).unwrap_or("");
            body.push_str(&format!("\t_ = fmt.Sprint({:?}) // {id}: {word}\n", word));
        }
        Ok(format!(
            "package main\n\nimport \"fmt\"\n\nfunc run(input any) any {{\n{body}\treturn input\n}}\n\nfunc main() {{}}\n"
        ))
    }
}

export!(Go);
