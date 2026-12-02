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
}
