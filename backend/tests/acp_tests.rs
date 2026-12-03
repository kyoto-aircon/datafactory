use datafactory_backend::{
    extract_implementation, read_message, write_message, AcpAgent, Agent, AgentConfig,
};
use datafactory_format::{Example, TestCase};
use serde_json::json;
use std::io::Cursor;

/// A mock ACP agent as a python3 script: newline-delimited JSON-RPC over stdio,
/// answering initialize / session/new / session/prompt. "error" as the first
/// script arg makes it refuse initialize.
const MOCK_ACP_PY: &str = r#"
import sys, json

error_mode = len(sys.argv) > 1 and sys.argv[1] == "error"

def read_msg():
    line = sys.stdin.buffer.readline()
    if not line:
        return None
    return json.loads(line)

def write_msg(msg):
    sys.stdout.buffer.write(json.dumps(msg).encode() + b"\n")
    sys.stdout.buffer.flush()

while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get("method", "")
    mid = msg.get("id")
    if method == "initialize":
        if error_mode:
            write_msg({"jsonrpc": "2.0", "id": mid, "error": {"code": -32600, "message": "mock refusal"}})
        else:
            write_msg({"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": 1, "agentCapabilities": {}}})
    elif method == "session/new":
        write_msg({"jsonrpc": "2.0", "id": mid, "result": {"sessionId": "mock-1"}})
    elif method == "session/prompt":
        if not isinstance(msg.get("params", {}).get("prompt"), list):
            write_msg({"jsonrpc": "2.0", "id": mid, "error": {"code": -32602, "message": "prompt must be a ContentBlock array"}})
            continue
        text = "Here you go:\n```json\n{\"target\": \"javascript\", \"function\": \"(x) => String(x).toUpperCase()\"}\n```\n"
        write_msg({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "mock-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
        write_msg({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
    else:
        write_msg({"jsonrpc": "2.0", "id": mid, "error": {"code": -32601, "message": "method not found"}})
"#;

fn python3_available() -> bool {
    std::process::Command::new("python3").arg("--version").output().is_ok()
}

fn mock_config(extra_args: &[&str]) -> AgentConfig {
    let mut args = vec!["-c".to_string(), MOCK_ACP_PY.to_string()];
    args.extend(extra_args.iter().map(|s| s.to_string()));
    AgentConfig {
        command: "python3".to_string(),
        args,
        cwd: None,
    }
}

#[test]
fn framing_round_trips_multiple_messages() {
    let mut buf: Vec<u8> = Vec::new();
    let m1 = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"a": [1, 2, {"b": "x"}]}});
    let m2 = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"text": "héllo"}});
    write_message(&mut buf, &m1).unwrap();
    write_message(&mut buf, &m2).unwrap();
    // ACP stdio is newline-delimited: exactly one JSON object per line, no LSP headers.
    let encoded = String::from_utf8(buf.clone()).unwrap();
    assert!(!encoded.contains("Content-Length"));
    assert_eq!(encoded.lines().count(), 2);
    let mut cursor = Cursor::new(buf);
    assert_eq!(read_message(&mut cursor).unwrap(), Some(m1));
    assert_eq!(read_message(&mut cursor).unwrap(), Some(m2));
    assert_eq!(read_message(&mut cursor).unwrap(), None);
}

#[test]
fn extract_implementation_accepts_fenced_and_bare_json() {
    let impl_fenced = extract_implementation(
        "sure!\n```json\n{\"target\": \"javascript\", \"function\": \"(x) => x\"}\n```",
        "javascript",
    )
    .unwrap();
    assert_eq!(impl_fenced.target, "javascript");
    assert_eq!(impl_fenced.function, "(x) => x");

    let impl_bare =
        extract_implementation("reply: {\"target\": \"python\", \"function\": \"lambda x: x\"}", "python")
            .unwrap();
    assert_eq!(impl_bare.function, "lambda x: x");
}

#[test]
fn extract_implementation_rejects_garbage_and_wrong_target() {
    assert!(extract_implementation("no json here", "javascript").is_err());
    // missing "target" defaults to the requested target
    assert!(extract_implementation("{\"function\": \"x\"}", "javascript").is_ok());
    assert!(
        extract_implementation(
            "{\"target\": \"python\", \"function\": \"lambda x: x\"}",
            "javascript"
        )
        .is_err()
    );
}

#[test]
fn agent_config_parses_from_json() {
    let cfg = AgentConfig::from_json(r#"{"command": "opencode", "args": ["acp"], "cwd": "/tmp"}"#).unwrap();
    assert_eq!(cfg.command, "opencode");
    assert_eq!(cfg.args, vec!["acp".to_string()]);
    assert_eq!(cfg.cwd.as_deref(), Some("/tmp"));
    assert!(AgentConfig::from_json("{not json").is_err());
}

#[test]
fn acp_agent_fulfills_node_over_stdio() {
    if !python3_available() {
        return;
    }
    let agent = AcpAgent::new(mock_config(&[]));
    let tests = vec![TestCase {
        input: json!("abc"),
        expected: json!("ABC"),
    }];
    let examples = vec![Example {
        input: json!("abc"),
        output: json!("ABC"),
    }];
    let implementation = agent
        .generate("uppercase the value", "javascript", &tests, &examples)
        .unwrap();
    assert_eq!(implementation.target, "javascript");
    assert_eq!(implementation.function, "(x) => String(x).toUpperCase()");
}

#[test]
fn acp_agent_surfaces_agent_errors() {
    if !python3_available() {
        return;
    }
    let agent = AcpAgent::new(mock_config(&["error"]));
    let err = agent.generate("x", "javascript", &[], &[]).unwrap_err();
    assert!(err.to_string().contains("mock refusal"), "got: {err}");
}

#[test]
fn acp_agent_reports_missing_binary() {
    let agent = AcpAgent::new(AgentConfig {
        command: "definitely-not-a-real-agent-binary-xyz".to_string(),
        args: vec![],
        cwd: None,
    });
    let err = agent.generate("x", "javascript", &[], &[]).unwrap_err();
    assert!(err.to_string().contains("cannot spawn agent"), "got: {err}");
}
