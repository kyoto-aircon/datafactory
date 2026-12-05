//! ACP (Agent Client Protocol) client backed by the official
//! `agent-client-protocol` SDK (protocol v1, stdio transport, newline-delimited
//! JSON-RPC owned by the SDK).
//!
//! Agent-agnostic by config: `command` + `args` name any ACP agent (opencode,
//! Vibe CLI, a registry agent). The graph never records which agent fulfilled a
//! node; credentials live only inside the agent subprocess, never in the config
//! file or the graph.

use crate::agent::{Agent, AgentError};
use agent_client_protocol as acp;
use datafactory_format::{Example, Implementation, TestCase};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

const DEFAULT_TIMEOUT_SECS: u64 = 120;

/// Runtime config for the agent subprocess. Lives beside the app (e.g. next to
/// the factory file or in a config dir), never inside the graph.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct AgentConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Extra environment variables for the agent process. Values are passed to
    /// the child only; they are never written to the graph.
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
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

/// An `Agent` backed by a real ACP agent subprocess, selected by runtime config.
pub struct AcpAgent {
    config: AgentConfig,
}

impl AcpAgent {
    pub fn new(config: AgentConfig) -> Self {
        AcpAgent { config }
    }

    /// Send one prompt to a fresh agent session and return the reply text.
    fn prompt(&self, text: &str) -> Result<String, AgentError> {
        run_with_agent(&self.config, text)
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
        let reply = self.prompt(&request)?;
        extract_implementation(&reply, target)
    }

    fn convert(&self, request: &str) -> Result<String, AgentError> {
        self.prompt(request)
    }
}

/// Resolve the session `cwd`. The ACP spec requires an absolute path; fall back
/// to the process working directory when the config does not set one.
fn resolve_cwd(config: &AgentConfig) -> Result<PathBuf, AgentError> {
    let raw = config
        .cwd
        .clone()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    std::path::absolute(&raw).map_err(|e| {
        AgentError::Protocol(format!(
            "cannot resolve agent working directory {}: {e}",
            raw.display()
        ))
    })
}

fn map_acp_error(command: &str, e: acp::Error) -> AgentError {
    let msg = e.to_string();
    let lower = msg.to_lowercase();
    // The SDK reports a missing executable differently per platform
    // ("No such file or directory" on Unix, "program not found" on Windows).
    if lower.contains("spawn")
        || lower.contains("program not found")
        || lower.contains("no such file")
    {
        AgentError::Spawn(command.to_string(), msg)
    } else {
        AgentError::Protocol(msg)
    }
}

/// Drive one one-shot ACP session synchronously: spawn the agent, initialize,
/// create a session, send the prompt, collect reply text until the stop reason.
fn run_with_agent(config: &AgentConfig, prompt_text: &str) -> Result<String, AgentError> {
    let timeout = Duration::from_secs(config.timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS));
    let command = config.command.clone();
    let args = config.args.clone();
    let env = config.env.clone();
    let cwd = resolve_cwd(config)?;
    let prompt_text = prompt_text.to_string();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| AgentError::Protocol(format!("cannot start async runtime: {e}")))?;
    let result = runtime.block_on(async move {
        tokio::time::timeout(timeout, async move {
            let local = tokio::task::LocalSet::new();
            local
                .run_until(run_client(command, args, env, cwd, prompt_text))
                .await
        })
        .await
    });
    match result {
        Err(_) => Err(AgentError::Failed(format!(
            "agent timed out after {}s",
            timeout.as_secs()
        ))),
        Ok(Err(e)) => Err(map_acp_error(&config.command, e)),
        Ok(Ok(text)) => Ok(text),
    }
}

async fn run_client(
    command: String,
    args: Vec<String>,
    env: std::collections::BTreeMap<String, String>,
    cwd: PathBuf,
    prompt_text: String,
) -> Result<String, acp::Error> {
    use acp::schema::v1::{
        ContentBlock, Implementation as ClientInfo, InitializeRequest, RequestPermissionOutcome,
        RequestPermissionRequest, RequestPermissionResponse, SessionNotification, SessionUpdate,
        StopReason,
    };
    use acp::schema::ProtocolVersion;

    let agent = acp::AcpAgent::new(
        acp::AcpAgentConfig::new(command)
            .args(args)
            .envs(env),
    );
    acp::Client
        .builder()
        .name("datafactory")
        // Non-interactive gate: answer every permission request with `cancelled`
        // so tool-using agents never deadlock waiting for a response.
        .on_receive_request(
            async |_req: RequestPermissionRequest, responder, _cx| {
                responder.respond(RequestPermissionResponse::new(
                    RequestPermissionOutcome::Cancelled,
                ))?;
                Ok(())
            },
            acp::on_receive_request!(),
        )
        .connect_with(agent, async move |cx| {
            // ACP requires initialize before session setup; check the negotiated
            // version and refuse to continue on a mismatch.
            let init = cx
                .send_request(
                    InitializeRequest::new(ProtocolVersion::V1)
                        .client_info(ClientInfo::new("datafactory", env!("CARGO_PKG_VERSION"))),
                )
                .block_task()
                .await?;
            if init.protocol_version != ProtocolVersion::V1 {
                return Err(acp::Error::internal_error().data(format!(
                    "agent negotiated unsupported protocol version {:?}, client supports v1",
                    init.protocol_version
                )));
            }
            let mut session = cx.build_session(cwd).block_task().start_session().await?;
            session.send_prompt(prompt_text)?;
            let mut text = String::new();
            loop {
                match session.read_update().await? {
                    acp::SessionMessage::StopReason(stop) => {
                        if stop != StopReason::EndTurn {
                            return Err(acp::Error::internal_error()
                                .data(format!("agent stopped with {stop:?}")));
                        }
                        break;
                    }
                    acp::SessionMessage::SessionMessage(dispatch) => {
                        let _ = acp::util::MatchDispatch::new(dispatch)
                            .if_notification(async |notif: SessionNotification| {
                                if let SessionUpdate::AgentMessageChunk(chunk) = notif.update {
                                    if let ContentBlock::Text(t) = chunk.content {
                                        text.push_str(&t.text);
                                    }
                                }
                                Ok(())
                            })
                            .await;
                    }
                    _ => {}
                }
            }
            Ok(text)
        })
        .await
}

/// Build the fulfillment request sent to the agent. The reply contract: exactly
/// one JSON object `{ "target": ..., "function": ... }`, optionally fenced.
pub fn build_prompt(
    prompt: &str,
    target: &str,
    tests: &[TestCase],
    examples: &[Example],
) -> String {
    let tests_json = serde_json::to_string(tests).unwrap_or_else(|_| "[]".to_string());
    let examples_json = serde_json::to_string(examples).unwrap_or_else(|_| "[]".to_string());
    let shape = match target {
        "javascript" => "a JavaScript arrow function, e.g. (x) => x * 2",
        "python" => "a Python lambda, e.g. lambda x: x * 2",
        "rust" => {
            "a Rust closure over json::Value, e.g. |x: Value| Value::Number(x.as_f64() * 2.0)"
        }
        other => other,
    };
    // The rust target compiles the closure against a small embedded value type,
    // not serde_json: name its surface, or an agent writes `as_str`/`get` on
    // `Value` and `rustc` answers E0599.
    let api = match target {
        "rust" => concat!(
            "\n- The rust target builds with plain rustc against an embedded `json::Value` ",
            "(no external crates, no `use serde_json`). Its surface:\n",
            "  `Value::{Null, Bool(bool), Number(f64), String(String), Array(Vec<Value>), Object(BTreeMap<String, Value>)}`;\n",
            "  constructors `Value::from(\"text\" | String | bool | i64 | u64 | f64 | Vec<Value>)`;\n",
            "  reading `as_str() -> Option<&str>`, `as_string() -> String`, `as_f64() -> f64`,\n",
            "  `as_i64()/as_u64() -> Option<_>`, `as_bool() -> Option<bool>`,\n",
            "  `as_array() -> &Vec<Value>`, `as_object() -> Option<&BTreeMap<String, Value>>`,\n",
            "  `get(\"field\") -> Option<&Value>`, `at(i) -> Option<&Value>`, `is_null/is_bool/is_number/is_string/is_array/is_object`;\n",
            "  indexing `x[\"field\"]` (a missing field is null) and `x[i]`; `Display` prints JSON."
        ),
        _ => "",
    };
    format!(
        "Fulfill this DataFactory node. Reply with exactly one JSON object, optionally inside a ```json fence, and nothing else:\n\
         {{\"target\": \"{target}\", \"function\": \"<code>\"}}\n\
         - \"target\" must be exactly: {target}\n\
         - \"function\" is a single expression for that target: {shape}\n\
         - It must satisfy every test case and example below (input maps to expected/output).{api}\n\n\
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
