use datafactory_extensions::*;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

fn tmpdir(name: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "df-ext-test-{}-{}-{name}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const MANIFEST: &str = r#"
id = "go"
name = "Go language support"
version = "0.1.0"
kind = "language"
target = "go"
hosts = ["cli", "mcp", "app"]
summary = "Compiles factories to self-contained Go"

[capabilities]
subprocess = true
"#;

fn registry_json() -> String {
    r#"{
  "extensions": [
    {
      "id": "go",
      "name": "Go language support",
      "version": "0.1.0",
      "kind": "language",
      "target": "go",
      "summary": "Compiles factories to self-contained Go",
      "hosts": ["cli", "mcp", "app"],
      "artifact": "go/dist/extension.wasm",
      "sha256": null
    },
    {
      "id": "lua",
      "version": "0.2.0",
      "kind": "language",
      "target": "lua",
      "summary": "Lua target for scripting machines",
      "hosts": ["cli", "mcp", "app"],
      "artifact": "lua/dist/extension.wasm",
      "sha256": null
    }
  ]
}"#
    .to_string()
}

#[test]
fn manifest_parses_and_round_trips() {
    let m = parse_manifest(MANIFEST).unwrap();
    assert_eq!(m.id, "go");
    assert_eq!(m.kind, ExtensionKind::Language);
    assert_eq!(m.target.as_deref(), Some("go"));
    assert_eq!(m.hosts, vec!["cli", "mcp", "app"]);
    assert!(m.capabilities.subprocess);
    assert!(!m.capabilities.network);
    let text = write_manifest(&m).unwrap();
    let m2 = parse_manifest(&text).unwrap();
    assert_eq!(m, m2);
}

#[test]
fn registry_find_picks_highest_version_and_search_filters() {
    let reg = ExtensionRegistry::from_json(&registry_json()).unwrap();
    assert_eq!(reg.find("go").unwrap().version, "0.1.0");
    assert!(reg.find("cobol").is_none());
    let hits = reg.search("lua");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, "lua");
    assert_eq!(reg.search("target").len(), 1);
    assert_eq!(reg.search("go").len(), 1);
    assert!(version_key("0.10.0") > version_key("0.9.9"));
}

fn seed_registry_root() -> (PathBuf, ExtensionRegistry) {
    let root = tmpdir("registry");
    let go_dist = root.join("go").join("dist");
    std::fs::create_dir_all(&go_dist).unwrap();
    std::fs::write(go_dist.join("extension.wasm"), b"fake-wasm-bytes").unwrap();
    let lua_dist = root.join("lua").join("dist");
    std::fs::create_dir_all(&lua_dist).unwrap();
    std::fs::write(lua_dist.join("extension.wasm"), b"fake-lua-wasm").unwrap();
    std::fs::write(root.join("registry.json"), registry_json()).unwrap();
    let reg = ExtensionRegistry::load(&root.join("registry.json")).unwrap();
    (root, reg)
}

#[test]
fn install_list_find_remove_round_trip() {
    let (root, reg) = seed_registry_root();
    let store = tmpdir("store");
    let entry = reg.find("go").unwrap();
    let ext = install(entry, &root, &store).unwrap();
    assert_eq!(ext.manifest.id, "go");
    assert!(ext.wasm_path.exists());
    assert!(store.join("go-0.1.0").join(MANIFEST_FILE).exists());

    let installed = list_installed(&store).unwrap();
    assert_eq!(installed.len(), 1);

    let found = find_language(&store, "go").unwrap().unwrap();
    assert_eq!(found.manifest.version, "0.1.0");
    assert!(find_language(&store, "cobol").unwrap().is_none());

    assert_eq!(remove(&store, "go").unwrap(), 1);
    assert!(list_installed(&store).unwrap().is_empty());
    assert_eq!(remove(&store, "go").unwrap(), 0);
}

#[test]
fn install_verifies_sha256_when_present() {
    let (root, mut reg) = seed_registry_root();
    let store = tmpdir("store2");
    reg.extensions[0].sha256 = Some("00".repeat(32));
    let err = install(&reg.extensions[0], &root, &store).unwrap_err();
    assert!(matches!(err, ExtensionError::ChecksumMismatch(_)));

    let digest: String = Sha256::digest(b"fake-wasm-bytes")
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    reg.extensions[0].sha256 = Some(digest);
    assert!(install(&reg.extensions[0], &root, &store).is_ok());
}

#[test]
fn list_installed_tolerates_missing_store_dir() {
    let missing = Path::new("/nonexistent-df-store-dir-xyz");
    assert!(list_installed(missing).unwrap().is_empty());
    assert!(find_language(missing, "go").unwrap().is_none());
}

#[test]
fn compile_language_extension_reports_missing_target() {
    let store = tmpdir("store3");
    let err = compile_language_extension_in(&store, "cobol", "{}").unwrap_err();
    assert!(matches!(err, ExtensionError::NoExtensionForTarget(t) if t == "cobol"));
}

/// The artifact committed at `extensions/go/dist/extension.wasm`, pinned by
/// `extensions/registry.json` — the exact bytes `df extension install go`
/// copies into the store. Rebuild it from `extensions/go/`
/// (`cargo build --release --target wasm32-wasip2`; see extensions/README.md).
const GO_COMPONENT: &[u8] = include_bytes!("../../extensions/go/dist/extension.wasm");

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

#[test]
fn real_wasm_component_compiles_graph() {
    let graph = r#"{"nodes": {"a": {"id": "a", "kind": "source", "word": "read rows"}, "b": {"id": "b", "kind": "sink", "word": "write csv"}}}"#;
    let (target, code) = run_language_component(GO_COMPONENT, graph).unwrap();
    assert_eq!(target, "go");
    assert_eq!(
        code,
        "package main\n\nimport \"fmt\"\n\nfunc run(input any) any {\n\t_ = fmt.Sprint(\"read rows\") // a: read rows\n\t_ = fmt.Sprint(\"write csv\") // b: write csv\n\treturn input\n}\n\nfunc main() {}\n"
    );
    // A compiler is a pure function of the graph: same input, same code.
    let (_, again) = run_language_component(GO_COMPONENT, graph).unwrap();
    assert_eq!(again, code);
}

#[test]
fn shipped_registry_installs_go_extension_and_compiles_demo_factory() {
    let root = repo_root().join("extensions");
    let reg = ExtensionRegistry::load(&root.join("registry.json")).unwrap();
    let store = tmpdir("e2e-store");
    // registry.json pins the artifact sha256, so this install verifies the bytes.
    let installed = install(reg.find("go").unwrap(), &root, &store).unwrap();
    assert_eq!(installed.manifest.target.as_deref(), Some("go"));

    // examples/demo-factory.json is the committed demo factory.
    let demo = repo_root().join("examples").join("demo-factory.json");
    let graph = std::fs::read_to_string(demo).unwrap();
    let code = compile_language_extension_in(&store, "go", &graph).unwrap();
    assert!(code.starts_with("package main\n"), "code: {code}");
    assert!(code.contains("func run(input any) any {"), "code: {code}");
    for id in ["src-index", "trn-parse", "ai-summary", "snk-report"] {
        assert!(code.contains(&format!("// {id}: ")), "missing {id} in: {code}");
    }

    // A target no installed extension provides still reports the typed error.
    let err = compile_language_extension_in(&store, "cobol", "{}").unwrap_err();
    assert!(matches!(err, ExtensionError::NoExtensionForTarget(t) if t == "cobol"));
}
