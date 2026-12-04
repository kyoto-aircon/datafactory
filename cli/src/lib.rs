use datafactory_backend::{fulfill_and_gate, MockAgent};
use datafactory_format::{Graph, Node, NodeKind, PortRef};
use std::path::{Path, PathBuf};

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

/// Resolve a factory file path: with no extension the factory file is
/// `<path>.dfactory` (`datafactory_format::FILE_EXTENSION`); an explicit
/// extension is kept as-is. Idempotent.
pub fn factory_path(path: &Path) -> PathBuf {
    match path.extension() {
        Some(ext) if !ext.is_empty() => path.to_path_buf(),
        _ => {
            let mut s = path.as_os_str().to_os_string();
            s.push(".");
            s.push(datafactory_format::FILE_EXTENSION);
            PathBuf::from(s)
        }
    }
}

pub fn load(path: &Path) -> Result<Graph, CliError> {
    let path = factory_path(path);
    let text = std::fs::read_to_string(&path).map_err(|e| CliError::Io(e.to_string()))?;
    Graph::from_json(&text).map_err(|e| CliError::Format(e.to_string()))
}

pub fn save(path: &Path, graph: &Graph) -> Result<(), CliError> {
    let path = factory_path(path);
    let text = graph.to_json().map_err(|e| CliError::Format(e.to_string()))?;
    std::fs::write(&path, text).map_err(|e| CliError::Io(e.to_string()))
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
            let path = factory_path(Path::new(&arg(args, 1)?));
            save(&path, &Graph::new())?;
            Ok(format!("created {}", path.display()))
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
            let agent_flag = optional_flag(args, "--agent")?;
            let agent_config = optional_flag(args, "--agent-config")?;
            let mut g = load(Path::new(&path))?;
            let agent: Box<dyn datafactory_backend::Agent> = match agent_flag.as_deref() {
                Some("mock") => Box::new(MockAgent),
                Some(id) => {
                    let store_path = datafactory_backend::discover_store_path().ok_or_else(|| {
                        CliError::Usage(format!(
                            "agent '{id}' requested but no agent store exists (set DATAFACTORY_AGENTS)"
                        ))
                    })?;
                    let store = datafactory_backend::AgentStore::load_compatible(&store_path)
                        .map_err(CliError::Backend)?;
                    let entry = store
                        .agents
                        .get(id)
                        .ok_or_else(|| CliError::Usage(format!("unknown agent '{id}'")))?;
                    Box::new(datafactory_backend::AcpAgent::new(entry.to_config()))
                }
                None => {
                    // Explicit --agent-config (single agent JSON, legacy format,
                    // store, or Zed agent_servers) wins over the default store.
                    let store_path = agent_config
                        .as_ref()
                        .map(PathBuf::from)
                        .or_else(datafactory_backend::discover_store_path);
                    match store_path {
                        Some(p) => {
                            let store = datafactory_backend::AgentStore::load_compatible(&p)
                                .map_err(CliError::Backend)?;
                            let (_, entry) = store.resolve_main().map_err(CliError::Backend)?;
                            Box::new(datafactory_backend::AcpAgent::new(entry.to_config()))
                        }
                        // No configured agents: keep the deterministic mock for
                        // scripts and tests.
                        None => Box::new(MockAgent),
                    }
                }
            };
            let report = fulfill_and_gate(agent.as_ref(), &mut g, &node, &target)
                .map_err(|e| CliError::Backend(e.to_string()))?;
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
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "df-run-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let result = match target {
        "javascript" => {
            let path = dir.join("factory.js");
            std::fs::write(&path, code).map_err(|e| e.to_string())?;
            let script = format!(
                "const m = require({:?}); console.log(JSON.stringify(m.run({input})));",
                path
            );
            exec("node", &["-e", &script], "")
        }
        "python" => {
            let path = dir.join("factory.py");
            std::fs::write(&path, code).map_err(|e| e.to_string())?;
            let script = format!(
                "import importlib.util, json, sys; spec = importlib.util.spec_from_file_location('f', {:?}); m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m); print(json.dumps(m.run(json.loads({input:?}))))",
                path
            );
            exec("python3", &["-c", &script], "")
        }
        "rust" => {
            let src = dir.join("factory.rs");
            let bin = dir.join(if cfg!(windows) { "factory.exe" } else { "factory" });
            std::fs::write(&src, code).map_err(|e| e.to_string())?;
            let compiled = std::process::Command::new("rustc")
                .arg(&src)
                .arg("-o")
                .arg(&bin)
                .output()
                .map_err(|e| format!("rustc is not available: {e}"))?;
            if !compiled.status.success() {
                let stderr = String::from_utf8_lossy(&compiled.stderr).trim().to_string();
                std::fs::remove_dir_all(&dir).ok();
                return Err(stderr);
            }
            exec(&bin.to_string_lossy(), &[], input)
        }
        other => return Err(format!("no runner for target '{other}'")),
    };
    std::fs::remove_dir_all(&dir).ok();
    result
}

fn exec(runner: &str, args: &[&str], stdin_data: &str) -> Result<String, String> {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = std::process::Command::new(runner)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(stdin_data.as_bytes())
        .map_err(|e| e.to_string())?;
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

fn optional_flag(args: &[String], flag: &str) -> Result<Option<String>, CliError> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            return args
                .get(i + 1)
                .cloned()
                .map(Some)
                .ok_or_else(|| CliError::Usage(usage()));
        }
        i += 1;
    }
    Ok(None)
}

fn arg(args: &[String], i: usize) -> Result<String, CliError> {
    args.get(i)
        .cloned()
        .ok_or_else(|| CliError::Usage(usage()))
}

fn usage() -> String {
    "df <command> [args]\n\
     commands:\n\
     \x20 new <file[.dfactory]>\n\
     \x20 add <file> <id> <source|filter|transform|ai|sink> <word...>\n\
     \x20 connect <file> <from-id> <to-id>\n\
     \x20 validate <file>\n\
     \x20 compile <file> <javascript|python|rust>\n\
     \x20 gate <file> <node-id> <target> [--agent <id|mock>] [--agent-config <path.json>]\n\
     \x20 run <file> <target> <input-json>\n\
     \x20 doc <file>\n\
     \x20 diagram <file>"
        .to_string()
}
