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
    // A gate with nothing to check would pass vacuously, so it refuses ...
    assert!(c(&["gate", &f, "ai", "javascript", "--agent", "mock"]).is_err());
    // ... until the node has a case to be checked against.
    assert!(c(&["test", &f, "ai", "\"hey\"", "\"hey!\""]).is_ok());
    let out = c(&["gate", &f, "ai", "javascript", "--agent", "mock"]).unwrap();
    assert!(out.contains("frozen"));
    assert_eq!(c(&["validate", &f]).unwrap(), "valid");
    let out = c(&["run", &f, "javascript", "\"hey\""]).unwrap();
    assert_eq!(out, "\"hey!\"");
}

#[test]
fn adding_a_test_drops_the_frozen_record() {
    let f = tmpfile("retest.json");
    let c = |args: &[&str]| run_command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert!(c(&["new", &f]).is_ok());
    assert!(c(&["add", &f, "ai", "ai", "shout the value"]).is_ok());
    assert!(c(&["test", &f, "ai", "\"hey\"", "\"hey!\""]).is_ok());
    assert!(c(&["gate", &f, "ai", "javascript", "--agent", "mock"]).is_ok());
    assert!(c(&["validate", &f]).is_ok());

    // tests are part of the contract identity, so a new case un-freezes the node
    let out = c(&["test", &f, "ai", "\"yo\"", "\"yo!\""]).unwrap();
    assert!(out.contains("test 2"), "output: {out}");
    let g = datafactory_cli::load(std::path::Path::new(&f)).unwrap();
    let contract = g.node("ai").unwrap().contract.as_ref().unwrap();
    assert_eq!(contract.tests.len(), 2);
    assert!(!contract.is_frozen(), "a changed contract cannot stay frozen");
    // and the graph is blocked until it is gated again
    assert!(matches!(
        c(&["validate", &f]),
        Err(datafactory_cli::CliError::Format(_))
    ));
    assert!(c(&["gate", &f, "ai", "javascript", "--agent", "mock"]).is_ok());
    assert!(c(&["validate", &f]).is_ok());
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
    assert!(c(&["test", &f, "ai", "\"hey\"", "\"hey!\""]).is_ok());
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

/// A store/agent file in the temp dir (agents never touch the factory file).
fn write_agent_file(name: &str, json: &str) -> String {
    let p = tmpfile(name);
    std::fs::write(&p, json).unwrap();
    p
}

/// A store whose one agent cannot be spawned: if the gate reports that command
/// back, the store's launch spec (not the deterministic mock) was used.
const UNSPAWNABLE_STORE: &str = r#"{
  "main": "alpha",
  "agents": {
    "alpha": { "name": "Alpha", "command": "definitely-not-a-real-agent-binary-xyz", "args": ["acp"] }
  }
}"#;

fn gate_error(f: &str, extra: &[&str]) -> String {
    let mut args = vec![
        "gate".to_string(),
        f.to_string(),
        "ai".to_string(),
        "javascript".to_string(),
    ];
    args.extend(extra.iter().map(|s| s.to_string()));
    match run_command(&args) {
        Err(e) => e.to_string(),
        Ok(out) => panic!("expected the gate to fail, got: {out}"),
    }
}

#[test]
fn gate_uses_the_store_main_without_an_explicit_agent() {
    let f = build_sample_factory();
    let store = write_agent_file("store-main.json", UNSPAWNABLE_STORE);
    let err = gate_error(&f, &["--agent-config", &store]);
    assert!(
        err.contains("definitely-not-a-real-agent-binary-xyz"),
        "the store's main agent must run: {err}"
    );
}

#[test]
fn gate_uses_the_named_agent_from_the_store() {
    let f = build_sample_factory();
    let store = write_agent_file("store-named.json", UNSPAWNABLE_STORE);
    let err = gate_error(&f, &["--agent", "alpha", "--agent-config", &store]);
    assert!(
        err.contains("definitely-not-a-real-agent-binary-xyz"),
        "--agent <id> must pick that agent out of the store: {err}"
    );
}

#[test]
fn gate_accepts_the_legacy_single_agent_json() {
    let f = build_sample_factory();
    let cfg = write_agent_file(
        "legacy-agent.json",
        r#"{"command":"definitely-not-a-real-agent-binary-xyz","args":["acp"],"timeout_secs":60}"#,
    );
    let err = gate_error(&f, &["--agent-config", &cfg]);
    assert!(
        err.contains("definitely-not-a-real-agent-binary-xyz"),
        "the legacy single-agent JSON must still configure the gate: {err}"
    );
}

#[test]
fn gate_with_an_unknown_named_agent_is_a_usage_error() {
    let f = build_sample_factory();
    let store = write_agent_file("store-unknown.json", UNSPAWNABLE_STORE);
    let out = run_command(&[
        "gate".to_string(),
        f,
        "ai".to_string(),
        "javascript".to_string(),
        "--agent".to_string(),
        "beta".to_string(),
        "--agent-config".to_string(),
        store,
    ]);
    assert!(
        matches!(&out, Err(datafactory_cli::CliError::Usage(m)) if m.contains("unknown agent 'beta'")),
        "got {out:?}"
    );
}

#[test]
fn gate_with_an_empty_or_corrupt_store_errors_cleanly() {
    let f = build_sample_factory();
    let empty = write_agent_file("store-empty.json", r#"{"main":null,"agents":{}}"#);
    let out = run_command(&[
        "gate".to_string(),
        f.clone(),
        "ai".to_string(),
        "javascript".to_string(),
        "--agent-config".to_string(),
        empty,
    ]);
    assert!(
        matches!(&out, Err(datafactory_cli::CliError::Backend(m)) if m.contains("no agent is configured")),
        "got {out:?}"
    );

    let corrupt = write_agent_file("store-corrupt.json", "{not json");
    let out = run_command(&[
        "gate".to_string(),
        f,
        "ai".to_string(),
        "javascript".to_string(),
        "--agent-config".to_string(),
        corrupt,
    ]);
    assert!(
        matches!(&out, Err(datafactory_cli::CliError::Backend(m)) if m.contains("invalid agent config")),
        "got {out:?}"
    );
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

static EXT_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn ext_sandbox(name: &str) -> (String, String) {
    let base = std::env::temp_dir().join(format!(
        "df-ext-cli-{}-{}-{name}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&base);
    let store = base.join("store");
    let root = base.join("repo").join("extensions");
    let go_dist = root.join("go").join("dist");
    std::fs::create_dir_all(&go_dist).unwrap();
    std::fs::write(go_dist.join("extension.wasm"), b"fake-wasm-bytes").unwrap();
    std::fs::write(
        root.join("registry.json"),
        r#"{"extensions": [{"id": "go", "version": "0.1.0", "kind": "language", "target": "go",
            "summary": "Go target", "hosts": ["cli","mcp","app"], "artifact": "go/dist/extension.wasm", "sha256": null}]}"#,
    )
    .unwrap();
    std::env::set_var("DATAFACTORY_EXTENSION_DIR", &store);
    std::env::set_var("DATAFACTORY_REGISTRY", root.join("registry.json"));
    (store.to_string_lossy().to_string(), root.to_string_lossy().to_string())
}

#[test]
fn extension_list_search_install_remove_round_trip() {
    let _guard = EXT_ENV_LOCK.lock().unwrap();
    let (store, _root) = ext_sandbox("roundtrip");
    let c = |args: &[&str]| run_command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());

    let out = c(&["extension", "list"]).unwrap();
    assert!(out.contains("installed:\n  (none)"), "list output: {out}");
    assert!(out.contains("available:\n  go 0.1.0"), "list output: {out}");

    let out = c(&["extension", "search", "go"]).unwrap();
    assert!(out.contains("go 0.1.0"), "search output: {out}");
    let out = c(&["extension", "search", "cobol"]).unwrap();
    assert!(out.contains("no extensions matching"), "search output: {out}");

    let out = c(&["extension", "install", "go"]).unwrap();
    assert!(out.contains("installed go-0.1.0"), "install output: {out}");
    assert!(std::path::Path::new(&store).join("go-0.1.0/extension.wasm").exists());

    let out = c(&["extension", "list"]).unwrap();
    assert!(out.contains("go 0.1.0 [language]"), "list output: {out}");

    let out = c(&["extension", "install", "cobol"]);
    assert!(matches!(out, Err(datafactory_cli::CliError::Extension(_))));

    let out = c(&["extension", "remove", "go"]).unwrap();
    assert!(out.contains("removed 1"), "remove output: {out}");
    let out = c(&["extension", "list"]).unwrap();
    assert!(out.contains("installed:\n  (none)"), "list output: {out}");

    let _ = std::env::remove_var("DATAFACTORY_EXTENSION_DIR");
    let _ = std::env::remove_var("DATAFACTORY_REGISTRY");
}

#[test]
fn compile_with_extension_target_reaches_wasm_runtime() {
    let _guard = EXT_ENV_LOCK.lock().unwrap();
    let (_store, _root) = ext_sandbox("compile");
    let c = |args: &[&str]| run_command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert!(c(&["extension", "install", "go"]).is_ok());
    let f = build_sample_factory();
    assert!(c(&["test", &f, "ai", "\"hey\"", "\"hey!\""]).is_ok());
    assert!(c(&["gate", &f, "ai", "javascript"]).is_ok());
    // The installed artifact is not a real wasm component, so the runtime
    // must reject it through the extension error path, not UnsupportedTarget.
    let out = c(&["compile", &f, "go"]);
    match out {
        Err(datafactory_cli::CliError::Compile(m)) => assert!(m.contains("extension"), "error: {m}"),
        other => panic!("expected extension compile error, got {other:?}"),
    }
    // A target with no installed extension still reports UnsupportedTarget.
    let out = c(&["compile", &f, "cobol"]);
    assert!(matches!(
        out,
        Err(datafactory_cli::CliError::Compile(m)) if m.contains("unsupported target 'cobol'")
    ));
    let _ = std::env::remove_var("DATAFACTORY_EXTENSION_DIR");
    let _ = std::env::remove_var("DATAFACTORY_REGISTRY");
}

#[test]
fn disconnect_unwires_a_belt_and_reports_a_missing_one() {
    let f = build_sample_factory();
    let c = |args: &[&str]| run_command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    // the wire exists: it comes out, the nodes stay
    assert_eq!(
        c(&["disconnect", &f, "src", "ai"]),
        Ok("unwired src -> ai".to_string())
    );
    let graph = datafactory_cli::load(std::path::Path::new(&f)).unwrap();
    assert_eq!(graph.belts.len(), 1, "only the ai -> sink belt is left");
    assert!(graph.nodes.contains_key("src") && graph.nodes.contains_key("ai"));
    // unwiring it again is an error, not a silent success
    assert!(c(&["disconnect", &f, "src", "ai"]).is_err());
    // and the belt can be made again
    assert!(c(&["connect", &f, "src", "ai"]).is_ok());
}
