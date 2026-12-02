use serde_json::{json, Value};

const PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "datafactory-mcp";

pub fn tool_definitions() -> Vec<Value> {
    let factory = json!({
        "name": "factory",
        "description": "Run a df CLI command against a factory file. args are the CLI arguments after the command, e.g. [\"add\", \"f.json\", \"ai1\", \"ai\", \"shout the value\"].",
        "inputSchema": {
            "type": "object",
            "properties": {
                "args": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "df CLI arguments including the subcommand"
                }
            },
            "required": ["args"]
        }
    });
    vec![factory]
}

pub fn handle_message(line: &str) -> Option<Value> {
    let msg: Value = serde_json::from_str(line).ok()?;
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
    if method.starts_with("notifications/") {
        return None;
    }
    let result: Result<Value, (i64, String)> = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => call_tool(&msg.get("params").cloned().unwrap_or(Value::Null)),
        _ => Err((-32601, format!("method not found: {method}"))),
    };
    match result {
        Ok(value) => id.map(|id| json!({ "jsonrpc": "2.0", "id": id, "result": value })),
        Err((code, message)) => id.map(|id| error_response(Some(id), code, &message)),
    }
}

fn call_tool(params: &Value) -> Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(|n| n.as_str())
        .ok_or((-32602, "missing tool name".to_string()))?;
    if name != "factory" {
        return Err((-32602, format!("unknown tool '{name}'")));
    }
    let args = params
        .get("arguments")
        .and_then(|a| a.get("args"))
        .and_then(|a| a.as_array())
        .ok_or((-32602, "missing arguments.args".to_string()))?;
    let argv: Vec<String> = args
        .iter()
        .filter_map(|v| v.as_str().map(|s| s.to_string()))
        .collect();
    let output = datafactory_cli::run_command(&argv).map_err(|e| (-32000, e.to_string()))?;
    Ok(json!({
        "content": [ { "type": "text", "text": output } ],
        "isError": false
    }))
}

fn error_response(id: Option<Value>, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id.unwrap_or(Value::Null),
        "error": { "code": code, "message": message }
    })
}
