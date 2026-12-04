use datafactory_cli::run_command;

fn tmpfile(name: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir()
        .join(format!(
            "df-cli-test-{}-{name}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ))
        .to_string_lossy()
        .to_string()
}

fn build_sample_factory() -> String {
    let f = tmpfile("factory.json");
    let _ = std::fs::remove_file(&f);
    let c = |args: &[&str]| run_command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert!(c(&["new", &f]).is_ok());
    assert!(c(&["add", &f, "src", "source", "read rows"]).is_ok());
    assert!(c(&["add", &f, "ai", "ai", "shout the value"]).is_ok());
    assert!(c(&["add", &f, "sink", "sink", "write csv"]).is_ok());
    assert!(c(&["connect", &f, "src", "ai"]).is_ok());
    assert!(c(&["connect", &f, "ai", "sink"]).is_ok());
    f
}

#[test]
fn build_wire_validate_save_round_trip() {
    let f = build_sample_factory();
    let out = run_command(&["validate".to_string(), f.clone()]);
    assert_eq!(out, Err(datafactory_cli::CliError::Format(
        datafactory_format::ValidationError::UnverifiedAiNode("ai".to_string()).to_string()
    )));
}

#[test]
fn gate_then_validate_passes_and_run_executes() {
    let f = tmpfile("gated.json");
    let c = |args: &[&str]| run_command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert!(c(&["new", &f]).is_ok());
    assert!(c(&["add", &f, "src", "source", "read rows"]).is_ok());
    assert!(c(&["add", &f, "ai", "ai", "shout the value"]).is_ok());
    assert!(c(&["add", &f, "sink", "sink", "write csv"]).is_ok());
    assert!(c(&["connect", &f, "src", "ai"]).is_ok());
    assert!(c(&["connect", &f, "ai", "sink"]).is_ok());
    let out = c(&["validate", &f]);
    assert!(out.is_err());
    let out = c(&["gate", &f, "ai", "javascript", "--agent", "mock"]).unwrap();
    assert!(out.contains("frozen"));
    assert_eq!(c(&["validate", &f]).unwrap(), "valid");
    let out = c(&["run", &f, "javascript", "\"hey\""]).unwrap();
    assert_eq!(out, "\"hey!\"");
}

#[test]
fn compile_and_doc_commands() {
    let f = build_sample_factory();
    let c = |args: &[&str]| run_command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let compile_out = c(&["compile", &f, "javascript"]);
    assert!(compile_out.is_err());
    let doc = c(&["doc", &f]).unwrap();
    assert!(doc.contains("| `ai` | ai | shout the value"));
    let mmd = c(&["diagram", &f]).unwrap();
    assert!(mmd.contains("src --> ai"));
}

#[test]
fn run_rust_target_compiles_and_executes() {
    if std::process::Command::new("rustc").arg("--version").output().is_err() {
        return;
    }
    let f = tmpfile("rust-run.json");
    let c = |args: &[&str]| run_command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert!(c(&["new", &f]).is_ok());
    assert!(c(&["add", &f, "src", "source", "read rows"]).is_ok());
    assert!(c(&["add", &f, "ai", "ai", "shout the value"]).is_ok());
    assert!(c(&["add", &f, "sink", "sink", "write csv"]).is_ok());
    assert!(c(&["connect", &f, "src", "ai"]).is_ok());
    assert!(c(&["connect", &f, "ai", "sink"]).is_ok());
    let out = c(&["gate", &f, "ai", "rust", "--agent", "mock"]).unwrap();
    assert!(out.contains("frozen"), "gate output: {out}");
    assert_eq!(c(&["validate", &f]).unwrap(), "valid");
    let out = c(&["run", &f, "rust", "\"hey\""]).unwrap();
    assert_eq!(out, "\"hey!\"");
}

#[test]
fn gate_with_missing_agent_config_errors_cleanly() {
    let f = build_sample_factory();
    let out = run_command(&[
        "gate".to_string(),
        f,
        "ai".to_string(),
        "javascript".to_string(),
        "--agent-config".to_string(),
        "/nonexistent/agent.json".to_string(),
    ]);
    assert!(matches!(out, Err(datafactory_cli::CliError::Backend(_))));
}

#[test]
fn unknown_command_shows_usage() {
    let out = run_command(&["frobnicate".to_string()]);
    assert!(matches!(out, Err(datafactory_cli::CliError::Usage(_))));
}

#[test]
fn factory_path_appends_dfactory_only_when_extension_missing() {
    use std::path::Path;
    assert_eq!(
        datafactory_cli::factory_path(Path::new("/tmp/x/f")),
        Path::new("/tmp/x/f.dfactory")
    );
    // explicit extensions are kept as-is
    assert_eq!(
        datafactory_cli::factory_path(Path::new("/tmp/x/f.json")),
        Path::new("/tmp/x/f.json")
    );
    assert_eq!(
        datafactory_cli::factory_path(Path::new("/tmp/x/f.dfactory")),
        Path::new("/tmp/x/f.dfactory")
    );
    // idempotent
    let once = datafactory_cli::factory_path(Path::new("/tmp/x/f"));
    assert_eq!(datafactory_cli::factory_path(&once), once);
}

#[test]
fn new_without_extension_writes_dfactory_and_commands_resolve_it() {
    let base = tmpfile("plain"); // no extension
    let _ = std::fs::remove_file(&base);
    let dfactory = format!("{base}.dfactory");
    let _ = std::fs::remove_file(&dfactory);
    let c = |args: &[&str]| run_command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let out = c(&["new", &base]).unwrap();
    assert!(out.contains(".dfactory"), "output should name the created file: {out}");
    assert!(std::path::Path::new(&dfactory).exists(), "expected {dfactory}");
    assert!(!std::path::Path::new(&base).exists(), "extensionless file must not be created");
    // follow-up commands resolve the same extensionless path to the .dfactory file
    assert!(c(&["add", &base, "src", "source", "read rows"]).is_ok());
    assert_eq!(c(&["validate", &base]).unwrap(), "valid");
    let _ = std::fs::remove_file(&dfactory);
}

#[test]
fn new_with_explicit_extension_keeps_it() {
    let f = tmpfile("keep.json");
    let _ = std::fs::remove_file(&f);
    let _ = std::fs::remove_file(format!("{f}.dfactory"));
    let out = run_command(&["new".to_string(), f.clone()]).unwrap();
    assert_eq!(out, format!("created {f}"));
    assert!(std::path::Path::new(&f).exists());
    assert!(!std::path::Path::new(&format!("{f}.dfactory")).exists());
    let _ = std::fs::remove_file(&f);
}
