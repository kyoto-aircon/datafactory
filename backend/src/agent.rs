use datafactory_format::{Example, Implementation, TestCase};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("agent failed: {0}")]
    Failed(String),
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
            "python" => format!("lambda x: str(x) + '!'  # mock for: {prompt}"),
            other => return Err(AgentError::Failed(format!("mock agent has no target '{other}'"))),
        };
        Ok(Implementation {
            target: target.to_string(),
            function,
        })
    }
}
