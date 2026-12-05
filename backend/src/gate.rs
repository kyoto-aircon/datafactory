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
    #[error(
        "no tests: the gate checks a recipe against its tests, so with none it would pass \
         vacuously — add one with `df test <file> <node> <input-json> <expected-json>`"
    )]
    NoTests,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GateReport {
    pub target: String,
    pub passed: bool,
    pub failures: Vec<String>,
}

pub fn run_gate(contract: &NodeContract, target: &str) -> Result<GateReport, GateError> {
    // The gate's whole claim is "this recipe behaves as the tests say". With no
    // tests there is nothing to check, and `passed: failures.is_empty()` below
    // would report a vacuous pass that `fulfill_and_gate` then freezes. Refuse
    // instead, so "verified" always means at least one case was checked.
    if contract.tests.is_empty() {
        return Err(GateError::NoTests);
    }
    let implementation = contract
        .implementations
        .iter()
        .find(|i| i.target == target)
        .ok_or_else(|| GateError::MissingImplementation(target.to_string()))?;
    let cases: Vec<(Value, Value)> = contract
        .tests
        .iter()
        .map(|t| (t.input.clone(), t.expected.clone()))
        .collect();
    let failures = match target {
        "javascript" => {
            let script = js_gate_script(&implementation.function);
            run_cases("node", &["-e", &script], &cases)?
        }
        "python" => {
            let script = py_gate_script(&implementation.function);
            run_cases("python3", &["-c", &script], &cases)?
        }
        "rust" => run_cases_rust(&implementation.function, &cases)?,
        other => return Err(GateError::UnsupportedTarget(other.to_string())),
    };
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

fn run_cases(runner: &str, args: &[&str], cases: &[(Value, Value)]) -> Result<Vec<String>, GateError> {
    let mut child = Command::new(runner)
        .args(args)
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

/// The gate harness for the rust target: the implementation is compiled with
/// plain `rustc` (the embedded json module needs no external crates), then run
/// against the cases on stdin. The gate still runs in the app, never in the agent.
fn run_cases_rust(function: &str, cases: &[(Value, Value)]) -> Result<Vec<String>, GateError> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "df-gate-rust-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).map_err(|e| GateError::RunnerFailed(e.to_string()))?;
    let src = dir.join("gate.rs");
    std::fs::write(&src, rs_gate_harness(function))
        .map_err(|e| GateError::RunnerFailed(e.to_string()))?;
    let bin = dir.join(if cfg!(windows) { "gate.exe" } else { "gate" });
    let compiled = Command::new("rustc")
        .arg(&src)
        .arg("-o")
        .arg(&bin)
        .output()
        .map_err(|_| GateError::MissingRunner("rustc".to_string()))?;
    if !compiled.status.success() {
        let stderr = String::from_utf8_lossy(&compiled.stderr).trim().to_string();
        std::fs::remove_dir_all(&dir).ok();
        return Err(GateError::RunnerFailed(stderr));
    }
    let result = run_cases(&bin.to_string_lossy(), &[], cases);
    std::fs::remove_dir_all(&dir).ok();
    result
}

fn rs_gate_harness(function: &str) -> String {
    let harness = r#"#[allow(dead_code)]
__JSON_MODULE__
use json::Value;

fn main() {
    let f: fn(Value) -> Value = __FUNCTION__;
    let mut buf = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf).unwrap();
    let cases = json::parse(buf.trim()).unwrap();
    let mut results: Vec<String> = Vec::new();
    for pair in cases.as_array() {
        let inp = pair[0].clone();
        let expected = pair[1].clone();
        let got = f(inp.clone());
        let passed = got.to_string() == expected.to_string();
        let failure = if passed { String::new() } else { format!("input {}: expected {}, got {}", inp, expected, got) };
        let mut entry = String::from("{\"passed\":");
        entry.push_str(if passed { "true" } else { "false" });
        entry.push_str(",\"failure\":");
        entry.push_str(&Value::String(failure).to_string());
        entry.push('}');
        results.push(entry);
    }
    println!("[{}]", results.join(","));
}
"#;
    harness
        .replace("__JSON_MODULE__", datafactory_compilers::RUST_JSON_MODULE)
        .replace("__FUNCTION__", function)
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
