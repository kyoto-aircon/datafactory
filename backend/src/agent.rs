use datafactory_format::{Example, Implementation, TestCase};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("agent failed: {0}")]
    Failed(String),
    #[error("cannot spawn agent '{0}': {1}")]
    Spawn(String, String),
    #[error("acp protocol error: {0}")]
    Protocol(String),
}

pub trait Agent {
    fn generate(
        &self,
        prompt: &str,
        target: &str,
        tests: &[TestCase],
        examples: &[Example],
    ) -> Result<Implementation, AgentError>;

    /// Analyze source text and reply with a complete canonical graph JSON
    /// document (the reply contract is described by `convert::build_convert_prompt`).
    /// Default: unsupported.
    fn convert(&self, _request: &str) -> Result<String, AgentError> {
        Err(AgentError::Failed(
            "this agent cannot convert text to a factory graph".to_string(),
        ))
    }
}

pub struct MockAgent;

impl Agent for MockAgent {
    fn generate(
        &self,
        prompt: &str,
        target: &str,
        _tests: &[TestCase],
        _examples: &[Example],
    ) -> Result<Implementation, AgentError> {
        let function = match target {
            "javascript" => format!("(x) => String(x) + '!' /* mock for: {prompt} */"),
            // no trailing comment: a `#` would swallow the call parens in generated code
            "python" => "lambda x: str(x) + '!'".to_string(),
            "rust" => format!("|x: Value| Value::String(x.as_string() + \"!\") /* mock for: {prompt} */"),
            other => return Err(AgentError::Failed(format!("mock agent has no target '{other}'"))),
        };
        Ok(Implementation {
            target: target.to_string(),
            function,
        })
    }

    fn convert(&self, _request: &str) -> Result<String, AgentError> {
        // canned source -> sink graph, valid against the format
        Ok(r#"{
  "format_version": 2,
  "nodes": {
    "src-1": { "id": "src-1", "kind": "source", "word": "read the input rows (mock)" },
    "snk-1": { "id": "snk-1", "kind": "sink", "word": "write the output (mock)" }
  },
  "belts": [
    { "from": { "node": "src-1", "port": "out" }, "to": { "node": "snk-1", "port": "in" } }
  ]
}"#
        .to_string())
    }
}
