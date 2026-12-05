use datafactory_backend::{build_prompt, extract_implementation, AcpAgent, Agent, AgentConfig};
use datafactory_format::{Example, TestCase};
use serde_json::json;

/// A mock ACP agent as a python3 script speaking the real wire format
/// (newline-delimited JSON-RPC over stdio). The first script arg selects a mode:
///   (none)       answer initialize / session/new / session/prompt and fulfill
///   error        refuse initialize
///   permission   send session/request_permission mid-prompt and require a
///                response before continuing (deadlock check for the client)
///   wrongversion respond to initialize with protocolVersion 99
///   refusal      answer session/prompt with stopReason "refusal" and no text
///   garbage      write a non-JSON line to stdout before anything else
///   hang         never respond to session/prompt
const MOCK_ACP_PY: &str = r#"
import sys, json

mode = sys.argv[1] if len(sys.argv) > 1 else ""

def read_msg():
    line = sys.stdin.buffer.readline()
    if not line:
        return None
    return json.loads(line)

def write_msg(msg):
    sys.stdout.buffer.write(json.dumps(msg).encode() + b"\n")
    sys.stdout.buffer.flush()

if mode == "garbage":
    sys.stdout.buffer.write(b"this is not json\n")
    sys.stdout.buffer.flush()

while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get("method", "")
    mid = msg.get("id")
    if method == "initialize":
        if mode == "error":
            write_msg({"jsonrpc": "2.0", "id": mid, "error": {"code": -32600, "message": "mock refusal"}})
        elif mode == "wrongversion":
            write_msg({"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": 99, "agentCapabilities": {}}})
        else:
            write_msg({"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": 1, "agentCapabilities": {}}})
    elif method == "session/new":
        write_msg({"jsonrpc": "2.0", "id": mid, "result": {"sessionId": "mock-1"}})
    elif method == "session/prompt":
        if mode == "hang":
            continue
        if mode == "refusal":
            write_msg({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "refusal"}})
            continue
        if mode == "permission":
            write_msg({"jsonrpc": "2.0", "id": 999, "method": "session/request_permission",
                       "params": {"sessionId": "mock-1",
                                  "toolCall": {"toolCallId": "t1", "title": "run tests", "kind": "other", "status": "pending"},
                                  "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]}})
            while True:
                resp = read_msg()
                if resp is None:
                    sys.exit(0)
                if resp.get("id") == 999:
                    break
        text = "Here you go:\n```json\n{\"target\": \"javascript\", \"function\": \"(x) => String(x).toUpperCase()\"}\n```\n"
        write_msg({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "mock-1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
        write_msg({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
    else:
        write_msg({"jsonrpc": "2.0", "id": mid, "error": {"code": -32601, "message": "method not found"}})
"#;

fn python3_available() -> bool {
    std::process::Command::new("python3").arg("--version").output().is_ok()
}

fn mock_config(mode: &str) -> AgentConfig {
    mock_config_timeout(mode, None)
}

fn mock_config_timeout(mode: &str, timeout_secs: Option<u64>) -> AgentConfig {
    let mut args = vec!["-c".to_string(), MOCK_ACP_PY.to_string()];
    if !mode.is_empty() {
        args.push(mode.to_string());
    }
    AgentConfig {
        command: "python3".to_string(),
        args,
        timeout_secs,
        ..Default::default()
    }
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
fn build_prompt_names_the_rust_value_api() {
    let tests = vec![TestCase {
        input: json!({ "name": "ada" }),
        expected: json!("ADA"),
    }];
    let rust = build_prompt("uppercase the name", "rust", &tests, &[]);
    // The surface an agent must code against, not serde_json's.
    assert!(rust.contains("json::Value"), "{rust}");
    assert!(rust.contains("as_str"), "{rust}");
    assert!(rust.contains("as_object"), "{rust}");
    assert!(rust.contains("get(\"field\")"), "{rust}");
    assert!(rust.contains("no external crates"), "{rust}");
    // Other targets stay free of rust noise.
    let js = build_prompt("uppercase the name", "javascript", &tests, &[]);
    assert!(!js.contains("json::Value"), "{js}");
    assert!(!js.contains("as_str"), "{js}");
}

#[test]
fn agent_config_parses_from_json() {
    let cfg = AgentConfig::from_json(r#"{"command": "opencode", "args": ["acp"], "cwd": "/tmp"}"#).unwrap();
    assert_eq!(cfg.command, "opencode");
    assert_eq!(cfg.args, vec!["acp".to_string()]);
    assert_eq!(cfg.cwd.as_deref(), Some("/tmp"));
    assert_eq!(cfg.timeout_secs, None);
    let cfg = AgentConfig::from_json(r#"{"command": "opencode", "timeout_secs": 5}"#).unwrap();
    assert_eq!(cfg.timeout_secs, Some(5));
    assert!(AgentConfig::from_json("{not json").is_err());
}

#[test]
fn acp_agent_fulfills_node_over_stdio() {
    if !python3_available() {
        return;
    }
    let agent = AcpAgent::new(mock_config(""));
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
fn acp_agent_answers_permission_request() {
    if !python3_available() {
        return;
    }
    // The mock sends session/request_permission mid-turn and only continues after
    // a response; if the client drops it, this test deadlocks and hits the timeout.
    let agent = AcpAgent::new(mock_config_timeout("permission", Some(30)));
    let implementation = agent
        .generate("uppercase the value", "javascript", &[], &[])
        .unwrap();
    assert_eq!(implementation.function, "(x) => String(x).toUpperCase()");
}

#[test]
fn acp_agent_rejects_wrong_protocol_version() {
    if !python3_available() {
        return;
    }
    let agent = AcpAgent::new(mock_config("wrongversion"));
    let err = agent.generate("x", "javascript", &[], &[]).unwrap_err();
    assert!(
        err.to_string().to_lowercase().contains("version"),
        "got: {err}"
    );
}

#[test]
fn acp_agent_surfaces_refusal_stop_reason() {
    if !python3_available() {
        return;
    }
    let agent = AcpAgent::new(mock_config("refusal"));
    let err = agent.generate("x", "javascript", &[], &[]).unwrap_err();
    assert!(
        err.to_string().to_lowercase().contains("refusal"),
        "got: {err}"
    );
}

#[test]
fn acp_agent_tolerates_garbage_stdout_line() {
    if !python3_available() {
        return;
    }
    // A non-JSON line on agent stdout must not hang or kill the session.
    let agent = AcpAgent::new(mock_config("garbage"));
    let implementation = agent
        .generate("uppercase the value", "javascript", &[], &[])
        .unwrap();
    assert_eq!(implementation.function, "(x) => String(x).toUpperCase()");
}

#[test]
fn acp_agent_surfaces_agent_errors() {
    if !python3_available() {
        return;
    }
    let agent = AcpAgent::new(mock_config("error"));
    let err = agent.generate("x", "javascript", &[], &[]).unwrap_err();
    assert!(err.to_string().contains("mock refusal"), "got: {err}");
}

#[test]
fn acp_agent_times_out() {
    if !python3_available() {
        return;
    }
    let agent = AcpAgent::new(mock_config_timeout("hang", Some(2)));
    let err = agent.generate("x", "javascript", &[], &[]).unwrap_err();
    assert!(err.to_string().contains("timed out"), "got: {err}");
}

#[test]
fn acp_agent_reports_missing_binary() {
    let agent = AcpAgent::new(AgentConfig {
        command: "definitely-not-a-real-agent-binary-xyz".to_string(),
        ..Default::default()
    });
    let err = agent.generate("x", "javascript", &[], &[]).unwrap_err();
    assert!(
        err.to_string().contains("spawn") || err.to_string().contains("No such file"),
        "got: {err}"
    );
}
