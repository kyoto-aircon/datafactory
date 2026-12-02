//! ACP (Agent Client Protocol) client: spawns a configured agent subprocess and
//! drives it over stdio with Content-Length-framed JSON-RPC 2.0, per the ACP
//! spec (Zed's integration is the reference implementation).
//!
//! Agent-agnostic by config: `command` + `args` name any ACP agent (opencode,
//! Vibe CLI, a registry agent). The graph never records which agent fulfilled a
//! node; credentials live only inside the agent subprocess, never in the config
//! file or the graph.

use crate::agent::{Agent, AgentError};
use datafactory_format::{Example, Implementation, TestCase};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};

const ACP_PROTOCOL_VERSION: u32 = 1;

/// Runtime config for the agent subprocess. Lives beside the app (e.g. next to
/// the factory file or in a config dir), never inside the graph.
#[derive(Debug, Clone, Deserialize)]
pub struct AgentConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
}

impl AgentConfig {
    pub fn from_json(text: &str) -> Result<Self, AgentError> {
        serde_json::from_str(text)
            .map_err(|e| AgentError::Protocol(format!("invalid agent config: {e}")))
    }

    pub fn load(path: &Path) -> Result<Self, AgentError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            AgentError::Protocol(format!("cannot read agent config {}: {e}", path.display()))
        })?;
        Self::from_json(&text)
    }
}

/// Write one Content-Length-framed JSON-RPC message.
pub fn write_message(w: &mut impl Write, msg: &Value) -> Result<(), AgentError> {
    let body = serde_json::to_string(msg).unwrap();
    write!(w, "Content-Length: {}\r\n\r\n{}", body.len(), body)
        .and_then(|_| w.flush())
        .map_err(|e| AgentError::Protocol(format!("write to agent failed: {e}")))
}

/// Read one Content-Length-framed JSON-RPC message. `Ok(None)` on clean EOF.
pub fn read_message(r: &mut impl BufRead) -> Result<Option<Value>, AgentError> {
    let mut content_length = None;
    loop {
        let mut line = String::new();
        let n = r
            .read_line(&mut line)
            .map_err(|e| AgentError::Protocol(format!("read from agent failed: {e}")))?;
        if n == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            content_length = v.trim().parse::<usize>().ok();
        }
    }
    let len = content_length
        .ok_or_else(|| AgentError::Protocol("agent message missing Content-Length".to_string()))?;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)
        .map_err(|e| AgentError::Protocol(format!("read from agent failed: {e}")))?;
    serde_json::from_slice(&buf)
        .map(Some)
        .map_err(|e| AgentError::Protocol(format!("agent sent invalid JSON: {e}")))
}

/// A live ACP session with one agent subprocess.
pub struct AcpSession {
    child: Child,
    stdin: ChildStdin,
    reader: BufReader<Box<dyn Read + Send>>,
    next_id: u64,
    pub session_id: String,
}

impl AcpSession {
    /// Spawn the agent, run `initialize` + `session/new`, return the session.
    pub fn start(config: &AgentConfig) -> Result<Self, AgentError> {
        let mut child = Command::new(&config.command)
            .args(&config.args)
            .current_dir(config.cwd.as_deref().unwrap_or("."))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| AgentError::Spawn(config.command.clone(), e.to_string()))?;
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let mut session = AcpSession {
            child,
            stdin,
            reader: BufReader::new(Box::new(stdout)),
            next_id: 0,
            session_id: String::new(),
        };
        session.rpc(
            "initialize",
            json!({
                "protocolVersion": ACP_PROTOCOL_VERSION,
                "clientCapabilities": {},
                "clientInfo": { "name": "datafactory", "version": env!("CARGO_PKG_VERSION") }
            }),
        )?;
        let cwd = config.cwd.clone().unwrap_or_else(|| ".".to_string());
        let result = session.rpc("session/new", json!({ "cwd": cwd, "mcpServers": [] }))?;
        session.session_id = result
            .get("sessionId")
            .and_then(|s| s.as_str())
            .ok_or_else(|| AgentError::Protocol("session/new returned no sessionId".to_string()))?
            .to_string();
        Ok(session)
    }

    /// Send a request and wait for its response, skipping notifications.
    fn rpc(&mut self, method: &str, params: Value) -> Result<Value, AgentError> {
        let (result, _notifications) = self.rpc_collect(method, params)?;
        Ok(result)
    }

    /// Like `rpc`, but also collects text from `session/update` notifications.
    fn rpc_collect(&mut self, method: &str, params: Value) -> Result<(Value, Vec<String>), AgentError> {
        self.next_id += 1;
        let id = self.next_id;
        write_message(
            &mut self.stdin,
            &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
        )?;
        let mut texts = Vec::new();
        loop {
            match read_message(&mut self.reader)? {
                None => return Err(AgentError::Protocol("agent closed the stream".to_string())),
                Some(msg) => {
                    if msg.get("id").and_then(|v| v.as_u64()) == Some(id) {
                        if let Some(err) = msg.get("error") {
                            return Err(AgentError::Failed(format!(
                                "agent rejected {method}: {}",
                                err.get("message").and_then(|m| m.as_str()).unwrap_or("unknown")
                            )));
                        }
                        return Ok((msg.get("result").cloned().unwrap_or(Value::Null), texts));
                    }
                    if let Some(text) = notification_text(&msg) {
                        texts.push(text);
                    }
                }
            }
        }
    }

    /// Prompt the session; returns the agent's reply text (from session/update
    /// notifications, or the prompt result when the agent puts it there).
    pub fn prompt(&mut self, text: &str) -> Result<String, AgentError> {
        let (result, texts) = self.rpc_collect(
            "session/prompt",
            json!({
                "sessionId": self.session_id,
                "prompt": { "parts": [ { "type": "text", "text": text } ] }
            }),
        )?;
        if !texts.is_empty() {
            return Ok(texts.join(""));
        }
        Ok(result
            .get("content")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string())
    }
}

impl Drop for AcpSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Extract text from a `session/update` agent message chunk, if that is what
/// this notification is.
fn notification_text(msg: &Value) -> Option<String> {
    if msg.get("method").and_then(|m| m.as_str()) != Some("session/update") {
        return None;
    }
    let update = msg.get("params")?.get("update")?;
    if update.get("sessionUpdate").and_then(|s| s.as_str()) != Some("agent_message_chunk") {
        return None;
    }
    let content = update.get("content")?;
    if content.get("type").and_then(|t| t.as_str()) == Some("text") {
        content.get("text").and_then(|t| t.as_str()).map(|s| s.to_string())
    } else {
        None
    }
}

/// An `Agent` backed by a real ACP agent subprocess, selected by runtime config.
pub struct AcpAgent {
    config: AgentConfig,
}

impl AcpAgent {
    pub fn new(config: AgentConfig) -> Self {
        AcpAgent { config }
    }
}

impl Agent for AcpAgent {
    fn generate(
        &self,
        prompt: &str,
        target: &str,
        tests: &[TestCase],
        examples: &[Example],
    ) -> Result<Implementation, AgentError> {
        let request = build_prompt(prompt, target, tests, examples);
        let mut session = AcpSession::start(&self.config)?;
        let reply = session.prompt(&request)?;
        extract_implementation(&reply, target)
    }

    fn convert(&self, request: &str) -> Result<String, AgentError> {
        let mut session = AcpSession::start(&self.config)?;
        session.prompt(request)
    }
}

/// Build the fulfillment request sent to the agent. The reply contract: exactly
/// one JSON object `{ "target": ..., "function": ... }`, optionally fenced.
pub fn build_prompt(prompt: &str, target: &str, tests: &[TestCase], examples: &[Example]) -> String {
    let tests_json = serde_json::to_string(tests).unwrap_or_else(|_| "[]".to_string());
    let examples_json = serde_json::to_string(examples).unwrap_or_else(|_| "[]".to_string());
    let shape = match target {
        "javascript" => "a JavaScript arrow function, e.g. (x) => x * 2",
        "python" => "a Python lambda, e.g. lambda x: x * 2",
        "rust" => "a Rust closure over json::Value, e.g. |x: Value| Value::Number(x.as_f64() * 2.0)",
        other => other,
    };
    format!(
        "Fulfill this DataFactory node. Reply with exactly one JSON object, optionally inside a ```json fence, and nothing else:\n\
         {{\"target\": \"{target}\", \"function\": \"<code>\"}}\n\
         - \"target\" must be exactly: {target}\n\
         - \"function\" is a single expression for that target: {shape}\n\
         - It must satisfy every test case and example below (input maps to expected/output).\n\n\
         Node prompt: {prompt}\n\n\
         Tests (input -> expected): {tests_json}\n\
         Examples (input -> output): {examples_json}\n"
    )
}

/// Extract an `Implementation` from the agent's reply text. Tolerant: accepts a
/// fenced ```json block or a bare JSON object anywhere in the text.
pub fn extract_implementation(text: &str, target: &str) -> Result<Implementation, AgentError> {
    let candidate = extract_json_object(text)
        .ok_or_else(|| AgentError::Protocol("agent reply contains no JSON object".to_string()))?;
    let obj: Value = serde_json::from_str(&candidate)
        .map_err(|e| AgentError::Protocol(format!("agent reply JSON is invalid: {e}")))?;
    let function = obj
        .get("function")
        .and_then(|f| f.as_str())
        .ok_or_else(|| AgentError::Protocol("agent reply has no \"function\"".to_string()))?;
    let reply_target = obj.get("target").and_then(|t| t.as_str()).unwrap_or(target);
    if reply_target != target {
        return Err(AgentError::Protocol(format!(
            "agent replied for target '{reply_target}', expected '{target}'"
        )));
    }
    Ok(Implementation {
        target: target.to_string(),
        function: function.to_string(),
    })
}

pub fn extract_json_object(text: &str) -> Option<String> {
    let fenced = text
        .split("```")
        .find(|b| b.trim_start().starts_with("json"))
        .map(|b| b.trim_start_matches("json").trim().to_string())
        .filter(|b| b.contains('{'));
    let haystack = fenced.unwrap_or_else(|| text.to_string());
    let start = haystack.find('{')?;
    let end = haystack.rfind('}')?;
    if end > start {
        Some(haystack[start..=end].to_string())
    } else {
        None
    }
}
