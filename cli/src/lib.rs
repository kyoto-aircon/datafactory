use datafactory_backend::{fulfill_and_gate, MockAgent};
use datafactory_format::{Graph, Node, NodeKind, PortRef};
use std::path::Path;

#[derive(Debug, PartialEq)]
pub enum CliError {
    Usage(String),
    Io(String),
    Format(String),
    Compile(String),
    Backend(String),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::Usage(m) => write!(f, "usage error: {m}"),
            CliError::Io(m) => write!(f, "io error: {m}"),
            CliError::Format(m) => write!(f, "{m}"),
            CliError::Compile(m) => write!(f, "compile error: {m}"),
            CliError::Backend(m) => write!(f, "backend error: {m}"),
        }
    }
}

pub fn load(path: &Path) -> Result<Graph, CliError> {
    let text = std::fs::read_to_string(path).map_err(|e| CliError::Io(e.to_string()))?;
    Graph::from_json(&text).map_err(|e| CliError::Format(e.to_string()))
}

pub fn save(path: &Path, graph: &Graph) -> Result<(), CliError> {
    let text = graph.to_json().map_err(|e| CliError::Format(e.to_string()))?;
    std::fs::write(path, text).map_err(|e| CliError::Io(e.to_string()))
}

pub fn kind_from_str(s: &str) -> Result<NodeKind, CliError> {
    match s {
        "source" => Ok(NodeKind::Source),
        "filter" => Ok(NodeKind::Filter),
        "transform" => Ok(NodeKind::Transform),
        "ai" => Ok(NodeKind::Ai),
        "sink" => Ok(NodeKind::Sink),
        other => Err(CliError::Usage(format!("unknown kind '{other}'"))),
    }
}

pub fn run_command(args: &[String]) -> Result<String, CliError> {
    let cmd = args.first().ok_or_else(|| CliError::Usage(usage()))?;
    match cmd.as_str() {
        "new" => {
            let path = arg(args, 1)?;
            save(Path::new(&path), &Graph::new())?;
            Ok(format!("created {}", path))
        }
        "add" => {
            let path = arg(args, 1)?;
            let id = arg(args, 2)?;
            let kind = kind_from_str(&arg(args, 3)?)?;
            let word = args.get(4..).ok_or_else(|| CliError::Usage(usage()))?.join(" ");
            let mut g = load(Path::new(&path))?;
            g.add_node(Node {
                id: id.clone(),
                kind,
                word,
                contract: None,
            })
            .map_err(|id| CliError::Format(format!("node '{id}' already exists")))?;
            save(Path::new(&path), &g)?;
            Ok(format!("added {id}"))
        }
        "connect" => {
            let path = arg(args, 1)?;
            let from = arg(args, 2)?;
            let to = arg(args, 3)?;
            let mut g = load(Path::new(&path))?;
            g.connect(
                PortRef {
                    node: from.clone(),
                    port: "out".to_string(),
                },
                PortRef {
                    node: to.clone(),
                    port: "in".to_string(),
                },
            )
            .map_err(|_| CliError::Format("duplicate belt".to_string()))?;
            save(Path::new(&path), &g)?;
            Ok(format!("wired {from} -> {to}"))
        }
        "validate" => {
            let path = arg(args, 1)?;
            let g = load(Path::new(&path))?;
            datafactory_format::validate(&g).map_err(|e| CliError::Format(e.to_string()))?;
            Ok("valid".to_string())
        }
        "compile" => {
            let path = arg(args, 1)?;
            let target = arg(args, 2)?;
            let g = load(Path::new(&path))?;
            datafactory_compilers::compile(&g, &target).map_err(|e| CliError::Compile(e.to_string()))
        }
        "gate" => {
            let path = arg(args, 1)?;
            let node = arg(args, 2)?;
            let target = arg(args, 3)?;
            let mut g = load(Path::new(&path))?;
            let report =
                fulfill_and_gate(&MockAgent, &mut g, &node, &target).map_err(|e| CliError::Backend(e.to_string()))?;
            save(Path::new(&path), &g)?;
            if report.passed {
                Ok(format!("node '{node}' passed the gate and is frozen"))
            } else {
                Err(CliError::Backend(format!(
                    "gate failed for '{node}': {}",
                    report.failures.join("; ")
                )))
            }
        }
        "run" => {
            let path = arg(args, 1)?;
            let target = arg(args, 2)?;
            let input = arg(args, 3)?;
            let g = load(Path::new(&path))?;
            let code = datafactory_compilers::compile(&g, &target).map_err(|e| CliError::Compile(e.to_string()))?;
            run_code(&target, &code, &input).map_err(|e| CliError::Backend(e.to_string()))
        }
        "doc" => {
            let path = arg(args, 1)?;
            let g = load(Path::new(&path))?;
            Ok(datafactory_projections::to_markdown(&g))
        }
        "diagram" => {
            let path = arg(args, 1)?;
            let g = load(Path::new(&path))?;
            Ok(datafactory_projections::to_mermaid(&g))
        }
        _ => Err(CliError::Usage(usage())),
    }
}

fn run_code(target: &str, code: &str, input: &str) -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!("df-run-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (file, runner, flag) = match target {
        "javascript" => ("factory.js", "node", "-e"),
        "python" => ("factory.py", "python3", "-c"),
        other => return Err(format!("no runner for target '{other}'")),
    };
    let path = dir.join(file);
    std::fs::write(&path, code).map_err(|e| e.to_string())?;
    let script = match target {
        "javascript" => format!(
            "const m = require({:?}); console.log(JSON.stringify(m.run({input})));",
            path
        ),
        "python" => format!(
            "import importlib.util, json, sys; spec = importlib.util.spec_from_file_location('f', {:?}); m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m); print(json.dumps(m.run(json.loads({input:?}))))",
            path
        ),
        _ => unreachable!(),
    };
    let output = std::process::Command::new(runner)
        .arg(flag)
        .arg(script)
        .output()
        .map_err(|e| e.to_string())?;
    std::fs::remove_dir_all(&dir).ok();
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

fn arg(args: &[String], i: usize) -> Result<String, CliError> {
    args.get(i)
        .cloned()
        .ok_or_else(|| CliError::Usage(usage()))
}

fn usage() -> String {
    "df <command> [args]\n\
     commands:\n\
     \x20 new <file>\n\
     \x20 add <file> <id> <source|filter|transform|ai|sink> <word...>\n\
     \x20 connect <file> <from-id> <to-id>\n\
     \x20 validate <file>\n\
     \x20 compile <file> <javascript|python>\n\
     \x20 gate <file> <node-id> <target>\n\
     \x20 run <file> <target> <input-json>\n\
     \x20 doc <file>\n\
     \x20 diagram <file>"
        .to_string()
}
