use datafactory_mcp::handle_message;
use serde_json::{json, Value};

fn rpc(id: i64, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
}

#[test]
fn initialize_returns_server_info_and_tools_capability() {
    let resp = handle_message(&rpc(1, "initialize", json!({}))).unwrap();
    assert_eq!(resp["id"], json!(1));
    assert_eq!(resp["result"]["serverInfo"]["name"], json!("datafactory-mcp"));
    assert!(resp["result"]["capabilities"]["tools"].is_object());
    assert!(resp["result"]["protocolVersion"].is_string());
}

#[test]
fn notifications_get_no_response() {
    let line = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    })
    .to_string();
    assert!(handle_message(&line).is_none());
}

#[test]
fn tools_list_exposes_factory_tool() {
    let resp = handle_message(&rpc(2, "tools/list", json!({}))).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], json!("factory"));
    assert!(tools[0]["inputSchema"]["properties"]["args"].is_object());
}

#[test]
fn unknown_method_returns_method_not_found() {
    let resp = handle_message(&rpc(3, "resources/list", json!({}))).unwrap();
    assert_eq!(resp["error"]["code"], json!(-32601));
}

#[test]
fn tools_call_runs_df_cli_against_factory_file() {
    let f = std::env::temp_dir()
        .join(format!("df-mcp-test-{}.json", std::process::id()))
        .to_string_lossy()
        .to_string();
    let _ = std::fs::remove_file(&f);
    let call = |args: &[&str]| {
        handle_message(&rpc(
            4,
            "tools/call",
            json!({ "name": "factory", "arguments": { "args": args } }),
        ))
        .unwrap()
    };
    let resp = call(&["new", &f]);
    assert_eq!(resp["result"]["content"][0]["text"], json!("created ".to_string() + &f));
    let resp = call(&["add", &f, "src", "source", "read rows"]);
    assert_eq!(resp["result"]["isError"], json!(false));
    let resp = call(&["add", &f, "sink", "sink", "write csv"]);
    assert_eq!(resp["result"]["isError"], json!(false));
    let resp = call(&["connect", &f, "src", "sink"]);
    assert_eq!(resp["result"]["isError"], json!(false));
    let resp = call(&["validate", &f]);
    assert_eq!(resp["result"]["content"][0]["text"], json!("valid"));
    let resp = call(&["diagram", &f]);
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("src --> sink"));
    let _ = std::fs::remove_file(&f);
}

#[test]
fn tools_call_surfaces_cli_errors_as_mcp_error() {
    let resp = handle_message(&rpc(
        5,
        "tools/call",
        json!({ "name": "factory", "arguments": { "args": ["validate", "/nonexistent/x.json"] } }),
    ))
    .unwrap();
    assert!(resp["error"].is_object());
    assert_eq!(resp["error"]["code"], json!(-32000));
}

#[test]
fn malformed_line_returns_none() {
    assert!(handle_message("not json").is_none());
}

#[test]
fn end_to_end_over_stdio() {
    let f = std::env::temp_dir()
        .join(format!("df-mcp-e2e-{}.json", std::process::id()))
        .to_string_lossy()
        .to_string();
    let _ = std::fs::remove_file(&f);
    let exe = env!("CARGO_BIN_EXE_df-mcp");
    let mut child = std::process::Command::new(exe)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    use std::io::Write;
    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }).to_string();
    let call = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "factory", "arguments": { "args": ["new", f] } }
    })
    .to_string();
    writeln!(stdin, "{init}").unwrap();
    writeln!(stdin, "{call}").unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<Value> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], json!("datafactory-mcp"));
    assert!(lines[1]["result"]["content"][0]["text"].as_str().unwrap().contains("created"));
    let _ = std::fs::remove_file(&f);
}
