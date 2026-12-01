use datafactory_format::{contract_hash, FrozenRecord, NodeContract};
use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GateError {
    #[error("no implementation for target '{0}'")]
    MissingImplementation(String),
    #[error("gate does not support target '{0}'")]
    UnsupportedTarget(String),
    #[error("gate runner '{0}' is not available on PATH")]
    MissingRunner(String),
    #[error("gate runner failed: {0}")]
    RunnerFailed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct GateReport {
    pub target: String,
    pub passed: bool,
    pub failures: Vec<String>,
}

pub fn run_gate(contract: &NodeContract, target: &str) -> Result<GateReport, GateError> {
    let implementation = contract
        .implementations
        .iter()
        .find(|i| i.target == target)
        .ok_or_else(|| GateError::MissingImplementation(target.to_string()))?;
    let (runner, script) = match target {
        "javascript" => ("node", js_gate_script(&implementation.function)),
        "python" => ("python3", py_gate_script(&implementation.function)),
        other => return Err(GateError::UnsupportedTarget(other.to_string())),
    };
    let cases: Vec<(Value, Value)> = contract
        .tests
        .iter()
        .map(|t| (t.input.clone(), t.expected.clone()))
        .collect();
    let failures = run_cases(runner, &script, &cases)?;
    Ok(GateReport {
        target: target.to_string(),
        passed: failures.is_empty(),
        failures,
    })
}

pub fn freeze_node(contract: &mut NodeContract) {
    let version = contract
        .frozen
        .as_ref()
        .map(|f| f.node_version + 1)
        .unwrap_or(1);
    contract.frozen = Some(FrozenRecord {
        contract_hash: contract_hash(contract),
        node_version: version,
    });
}

fn run_cases(runner: &str, script: &str, cases: &[(Value, Value)]) -> Result<Vec<String>, GateError> {
    let flag = if runner == "python3" { "-c" } else { "-e" };
    let mut child = Command::new(runner)
        .arg(flag)
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| GateError::MissingRunner(runner.to_string()))?;
    let payload = serde_json::to_string(cases).unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(payload.as_bytes())
        .map_err(|e| GateError::RunnerFailed(e.to_string()))?;
    let output = child.wait_with_output().map_err(|e| GateError::RunnerFailed(e.to_string()))?;
    if !output.status.success() {
        return Err(GateError::RunnerFailed(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    let results: Vec<GateCaseResult> = serde_json::from_slice(&output.stdout)
        .map_err(|e| GateError::RunnerFailed(e.to_string()))?;
    Ok(results
        .into_iter()
        .filter(|r| !r.passed)
        .map(|r| r.failure)
        .collect())
}

#[derive(Debug, serde::Deserialize)]
struct GateCaseResult {
    passed: bool,
    failure: String,
}

fn js_gate_script(function: &str) -> String {
    format!(
        "const f = ({function});\n\
         let buf = '';\n\
         process.stdin.on('data', d => buf += d);\n\
         process.stdin.on('end', () => {{\n\
         const cases = JSON.parse(buf);\n\
         const results = cases.map(([input, expected]) => {{\n\
         try {{\n\
         const got = f(input);\n\
         return {{ passed: JSON.stringify(got) === JSON.stringify(expected), failure: `input ${{JSON.stringify(input)}}: expected ${{JSON.stringify(expected)}}, got ${{JSON.stringify(got)}}` }};\n\
         }} catch (e) {{\n\
         return {{ passed: false, failure: `input ${{JSON.stringify(input)}}: threw ${{e.message}}` }};\n\
         }}\n\
         }});\n\
         process.stdout.write(JSON.stringify(results));\n\
         }});"
    )
}

fn py_gate_script(function: &str) -> String {
    [
        "import sys, json",
        &format!("f = {function}"),
        "cases = json.load(sys.stdin)",
        "results = []",
        "for inp, expected in cases:",
        "    try:",
        "        got = f(inp)",
        "        ok = got == expected",
        "        results.append({'passed': ok, 'failure': f'input {inp}: expected {expected}, got {got}'})",
        "    except Exception as e:",
        "        results.append({'passed': False, 'failure': f'input {inp}: threw {e}'})",
        "print(json.dumps(results))",
    ]
    .join("\n")
}
