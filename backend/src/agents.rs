//! Named agent configuration (Zed-style) and the ACP agent registry.
//!
//! Agent identities, launch specs and credentials are **user config**: they live
//! in `agents.json` in the app data dir (or wherever the caller points), never in
//! the canonical graph or a `.view.json` sidecar (format invariant 1).
//!
//! The store holds a set of agents keyed by id plus exactly one `main` agent.
//! Resolution is deterministic: if `main` is missing or names a removed agent,
//! the alphabetically first remaining id becomes main (or none when empty).
//!
//! The registry (`https://agentclientprotocol.com/get-started/registry`) is
//! treated as data, not a dependency: fetch the JSON with `curl`, cache it with
//! a TTL, fall back to the cached copy offline, and verify `sha256` before
//! unpacking a binary distribution. A registry entry that ships no digest is
//! refused rather than installed unverified (the registry's `npx`/`uvx`
//! distributions are fetched by those package managers instead).

use crate::acp::AgentConfig;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const REGISTRY_URL: &str = "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
pub const REGISTRY_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/* ---------- data dir (same locations as the app log/config) ---------- */

/// App data dir: `%LOCALAPPDATA%\DataFactory` on Windows, `~/Library/Application
/// Support/DataFactory` on macOS, `$XDG_CONFIG_HOME/DataFactory` (or
/// `~/.config/DataFactory`) on Linux, temp dir as last resort.
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(dir).join("DataFactory");
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("DataFactory");
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg).join("DataFactory");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join("DataFactory");
    }
    std::env::temp_dir().join("DataFactory")
}

pub fn default_store_path() -> PathBuf {
    data_dir().join("agents.json")
}

pub fn registry_cache_path() -> PathBuf {
    data_dir().join("registry.json")
}

pub fn install_root() -> PathBuf {
    data_dir().join("agents")
}

/// Path of the agent store the CLI should use when no `--agent-config` was
/// passed: `$DATAFACTORY_AGENTS` when set, else the default store if it exists.
pub fn discover_store_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("DATAFACTORY_AGENTS").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let p = default_store_path();
    p.exists().then_some(p)
}

/* ---------- agent store ---------- */

/// One configured agent. The launch spec is an [`AgentConfig`] plus display and
/// provenance metadata (registry id/version) so Settings can label it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentEntry {
    #[serde(default)]
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl AgentEntry {
    pub fn to_config(&self) -> AgentConfig {
        AgentConfig {
            command: self.command.clone(),
            args: self.args.clone(),
            env: self.env.clone(),
            cwd: self.cwd.clone(),
            timeout_secs: self.timeout_secs,
        }
    }

    pub fn from_config(name: &str, config: AgentConfig) -> Self {
        AgentEntry {
            name: name.to_string(),
            command: config.command,
            args: config.args,
            env: config.env,
            cwd: config.cwd,
            timeout_secs: config.timeout_secs,
            registry_id: None,
            version: None,
        }
    }
}

/// The named agent set: `agents` keyed by stable id, `main` naming the default.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentStore {
    #[serde(default)]
    pub main: Option<String>,
    #[serde(default)]
    pub agents: BTreeMap<String, AgentEntry>,
}

impl AgentStore {
    pub fn new() -> Self {
        AgentStore::default()
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let mut store: AgentStore =
            serde_json::from_str(text).map_err(|e| format!("invalid agents config: {e}"))?;
        store.normalize();
        Ok(store)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read agent config {}: {e}", path.display()))?;
        Self::from_json(&text)
    }

    /// Load a store, accepting the legacy single-agent `AgentConfig` JSON and
    /// Zed-style `agent_servers` maps as one-agent stores.
    pub fn load_compatible(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read agent config {}: {e}", path.display()))?;
        let as_value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| format!("invalid agent config: {e}"))?;
        let is_store = as_value.get("agents").map(|a| a.is_object()).unwrap_or(false);
        if is_store {
            return Self::from_json(&text);
        }
        if let Some(servers) = as_value.get("agent_servers").and_then(|s| s.as_object()) {
            let mut store = AgentStore::new();
            for (id, spec) in servers {
                let command = spec
                    .get("command")
                    .and_then(|c| c.as_str())
                    .ok_or_else(|| format!("agent_servers.{id} has no command"))?;
                let args = spec
                    .get("args")
                    .and_then(|a| a.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let env = spec
                    .get("env")
                    .and_then(|e| e.as_object())
                    .map(|e| {
                        e.iter()
                            .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                            .collect()
                    })
                    .unwrap_or_default();
                store.upsert(
                    id,
                    AgentEntry {
                        name: id.clone(),
                        command: command.to_string(),
                        args,
                        env,
                        ..Default::default()
                    },
                );
            }
            return Ok(store);
        }
        let config: AgentConfig = serde_json::from_str(&text)
            .map_err(|e| format!("invalid agent config: {e}"))?;
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("agent")
            .to_string();
        let mut store = AgentStore::new();
        store.upsert(&id, AgentEntry::from_config(&id, config));
        Ok(store)
    }

    /// Load a store, returning `None` when the file is absent (a present but
    /// unreadable or corrupt file is an error, never silently empty).
    pub fn load_optional(path: &Path) -> Result<Option<Self>, String> {
        if path.exists() {
            Self::load_compatible(path).map(Some)
        } else {
            Ok(None)
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))
    }

    /// Deterministic main selection: keep a still-present `main`, otherwise use
    /// the alphabetically first remaining id, otherwise none.
    pub fn normalize(&mut self) {
        let valid = self
            .main
            .as_ref()
            .map(|m| self.agents.contains_key(m))
            .unwrap_or(false);
        if !valid {
            self.main = self.agents.keys().next().cloned();
        }
    }

    pub fn add(&mut self, id: &str, entry: AgentEntry) -> Result<(), String> {
        let id = id.trim();
        if id.is_empty() {
            return Err("agent id must not be empty".to_string());
        }
        if self.agents.contains_key(id) {
            return Err(format!("agent '{id}' already exists"));
        }
        self.agents.insert(id.to_string(), entry);
        self.normalize();
        Ok(())
    }

    /// Insert or replace an entry (registry re-install keeps the same id).
    pub fn upsert(&mut self, id: &str, entry: AgentEntry) {
        self.agents.insert(id.trim().to_string(), entry);
        self.normalize();
    }

    /// Remove an agent. When it was main, the alphabetically first remaining
    /// agent becomes main; the store may end up empty.
    pub fn remove(&mut self, id: &str) -> Option<AgentEntry> {
        let removed = self.agents.remove(id);
        if removed.is_some() {
            self.normalize();
        }
        removed
    }

    pub fn set_main(&mut self, id: &str) -> Result<(), String> {
        if !self.agents.contains_key(id) {
            return Err(format!("unknown agent '{id}'"));
        }
        self.main = Some(id.to_string());
        Ok(())
    }

    pub fn main_id(&self) -> Option<&str> {
        self.main.as_deref()
    }

    pub fn main_agent(&self) -> Option<(&str, &AgentEntry)> {
        let id = self.main.as_deref()?;
        self.agents.get(id).map(|entry| (id, entry))
    }

    /// The main agent, or a clear error explaining how to configure one.
    pub fn resolve_main(&self) -> Result<(&str, &AgentEntry), String> {
        self.main_agent().ok_or_else(|| {
            "no agent is configured — add one in Settings or pass --agent-config <path>"
                .to_string()
        })
    }

    pub fn display_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.agents
            .get(id)
            .map(|e| {
                if e.name.is_empty() {
                    id
                } else {
                    e.name.as_str()
                }
            })
            .unwrap_or(id)
    }

    /// Install a registry agent for `platform`, store it, and make it main when
    /// the store was empty. Returns the stable agent id.
    pub fn install_registry(
        &mut self,
        agent: &RegistryAgent,
        platform: &str,
        install_root: &Path,
    ) -> Result<String, String> {
        let entry = install_registry_agent(agent, platform, install_root)?;
        self.upsert(&agent.id, entry);
        if self.main.is_none() {
            self.main = Some(agent.id.clone());
        }
        Ok(agent.id.clone())
    }
}

/* ---------- registry ---------- */

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Registry {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub agents: Vec<RegistryAgent>,
    #[serde(default)]
    pub extensions: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistryAgent {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub license_url: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub website: Option<String>,
    #[serde(default)]
    pub repository: Option<String>,
    pub distribution: Distribution,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Distribution {
    /// Platform key (`windows-x86_64`, `darwin-aarch64`, `linux-x86_64-musl`, ...)
    /// -> downloadable archive.
    #[serde(default)]
    pub binary: BTreeMap<String, BinaryTarget>,
    #[serde(default)]
    pub npx: Option<PackageDistribution>,
    #[serde(default)]
    pub uvx: Option<PackageDistribution>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BinaryTarget {
    pub archive: String,
    /// Program path inside the unpacked archive (`./foo.exe` is normalized).
    pub cmd: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Extra environment variables the registry lists for this platform.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackageDistribution {
    pub package: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// What installing a registry agent means on this platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallSource {
    Binary(BinaryTarget),
    Npx(PackageDistribution),
    Uvx(PackageDistribution),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPlan {
    pub id: String,
    pub name: String,
    pub version: String,
    pub platform: String,
    pub source: InstallSource,
}

impl RegistryAgent {
    /// Pick the distribution that works on `platform`: a matching binary first,
    /// then `npx`, then `uvx`. `None` means the agent cannot run here.
    pub fn plan(&self, platform: &str) -> Option<InstallPlan> {
        let source = if let Some(target) = self.distribution.binary.get(platform) {
            InstallSource::Binary(target.clone())
        } else if let Some(npx) = &self.distribution.npx {
            InstallSource::Npx(npx.clone())
        } else if let Some(uvx) = &self.distribution.uvx {
            InstallSource::Uvx(uvx.clone())
        } else {
            return None;
        };
        Some(InstallPlan {
            id: self.id.clone(),
            name: self.name.clone(),
            version: self.version.clone(),
            platform: platform.to_string(),
            source,
        })
    }
}

/// The platform key used by the registry.
pub fn current_platform() -> String {
    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "x86_64"
    };
    if cfg!(target_os = "linux") && cfg!(target_env = "musl") {
        format!("{os}-{arch}-musl")
    } else {
        format!("{os}-{arch}")
    }
}

fn npx_command() -> &'static str {
    if cfg!(windows) {
        "npx.cmd"
    } else {
        "npx"
    }
}

/// Install (or build the launch spec for) one registry agent.
pub fn install_registry_agent(
    agent: &RegistryAgent,
    platform: &str,
    install_root: &Path,
) -> Result<AgentEntry, String> {
    let plan = agent
        .plan(platform)
        .ok_or_else(|| format!("{} has no distribution for {platform}", agent.id))?;
    let mut entry = AgentEntry {
        name: agent.name.clone(),
        registry_id: Some(agent.id.clone()),
        version: Some(agent.version.clone()),
        ..Default::default()
    };
    match plan.source {
        InstallSource::Npx(pkg) => {
            entry.command = npx_command().to_string();
            entry.args.push("-y".to_string());
            entry.args.push(pkg.package);
            entry.args.extend(pkg.args);
            entry.env = pkg.env;
        }
        InstallSource::Uvx(pkg) => {
            entry.command = "uvx".to_string();
            entry.args.push(pkg.package);
            entry.args.extend(pkg.args);
            entry.env = pkg.env;
        }
        InstallSource::Binary(target) => {
            entry.command = install_binary(&agent.id, &target, install_root)?;
            entry.args = target.args;
            entry.env = target.env;
        }
    }
    Ok(entry)
}

/// Download, verify and unpack a binary distribution. Returns the command path.
pub fn install_binary(
    agent_id: &str,
    target: &BinaryTarget,
    install_root: &Path,
) -> Result<String, String> {
    let dir = install_root.join(safe_id(agent_id));
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let bin = dir.join(normalized_cmd(&target.cmd));
    if bin.exists() {
        return Ok(bin.display().to_string());
    }
    if target.sha256.is_empty() {
        return Err(format!(
            "the registry lists no sha256 for {agent_id}; refusing to install an unverified binary"
        ));
    }
    let archive = dir.join("download.part");
    download(&target.archive, &archive)?;
    let digest = sha256_file(&archive)?;
    if !digest.eq_ignore_ascii_case(&target.sha256) {
        std::fs::remove_file(&archive).ok();
        return Err(format!(
            "sha256 mismatch for {agent_id}: expected {}, got {digest}",
            target.sha256
        ));
    }
    let kind = archive_kind(&archive)?;
    match kind {
        ArchiveKind::Raw => {
            if let Some(parent) = bin.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::rename(&archive, &bin)
                .or_else(|_| std::fs::copy(&archive, &bin).map(|_| ()))
                .map_err(|e| format!("install {}: {e}", bin.display()))?;
            make_executable(&bin)?;
        }
        ArchiveKind::Zip | ArchiveKind::Tar => {
            extract(&archive, &dir, kind)?;
            std::fs::remove_file(&archive).ok();
            make_executable(&bin)?;
        }
    }
    if !bin.exists() {
        return Err(format!(
            "archive for {agent_id} did not contain {}",
            target.cmd
        ));
    }
    Ok(bin.display().to_string())
}

fn safe_id(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect()
}

fn normalized_cmd(cmd: &str) -> String {
    cmd.trim().trim_start_matches("./").replace('\\', "/")
}

fn make_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path)
            .map_err(|e| e.to_string())?
            .permissions();
        perms.set_mode(perms.mode() | 0o111);
        std::fs::set_permissions(path, perms).map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/* ---------- network + archives ---------- */

fn download(url: &str, dest: &Path) -> Result<(), String> {
    let status = std::process::Command::new("curl")
        .args(["-fsSL", "--retry", "2", "-o"])
        .arg(dest)
        .arg(url)
        .status()
        .map_err(|e| format!("cannot run curl (needed to download agents): {e}"))?;
    if !status.success() {
        std::fs::remove_file(dest).ok();
        return Err(format!("download failed for {url}"));
    }
    Ok(())
}

fn fetch_text(url: &str) -> Result<String, String> {
    let out = std::process::Command::new("curl")
        .args(["-fsSL", "--retry", "2", url])
        .output()
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "registry fetch failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("registry is not UTF-8: {e}"))
}

/// Fetch the registry with a TTL cache and offline fallback.
pub fn load_registry_cached(cache_path: &Path, ttl: Duration) -> Result<Registry, String> {
    let fresh = std::fs::metadata(cache_path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .map(|age| age < ttl)
        .unwrap_or(false);
    if fresh {
        if let Ok(text) = std::fs::read_to_string(cache_path) {
            if let Ok(registry) = serde_json::from_str::<Registry>(&text) {
                return Ok(registry);
            }
        }
    }
    match fetch_text(REGISTRY_URL) {
        Ok(text) => {
            if let Some(parent) = cache_path.parent() {
                std::fs::create_dir_all(parent).ok();
            }
            std::fs::write(cache_path, &text).ok();
            serde_json::from_str(&text).map_err(|e| format!("invalid registry JSON: {e}"))
        }
        Err(e) => {
            let text = std::fs::read_to_string(cache_path)
                .map_err(|_| format!("{e} (no cached registry available)"))?;
            serde_json::from_str(&text)
                .map_err(|parse| format!("{e}; cached registry is invalid: {parse}"))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    Tar,
    Raw,
}

/// Detect an archive by magic bytes (URLs with query strings still work).
pub fn archive_kind(path: &Path) -> Result<ArchiveKind, String> {
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut head = [0u8; 4];
    let n = file.read(&mut head).map_err(|e| e.to_string())?;
    let head = &head[..n];
    Ok(if head.starts_with(b"PK\x03\x04") {
        ArchiveKind::Zip
    } else if head.starts_with(&[0x1f, 0x8b]) || head.starts_with(b"BZh") {
        ArchiveKind::Tar
    } else {
        ArchiveKind::Raw
    })
}

fn extract(archive: &Path, dest: &Path, kind: ArchiveKind) -> Result<(), String> {
    // Windows and macOS ship bsdtar (zip + tar.*); Linux ships tar/unzip.
    let tar = std::process::Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .status();
    if matches!(tar, Ok(s) if s.success()) {
        return Ok(());
    }
    if kind == ArchiveKind::Zip {
        let unzip = std::process::Command::new("unzip")
            .args(["-o", "-q"])
            .arg(archive)
            .arg("-d")
            .arg(dest)
            .status();
        if matches!(unzip, Ok(s) if s.success()) {
            return Ok(());
        }
    }
    Err(format!(
        "cannot unpack {} (need tar, or unzip for zip archives)",
        archive.display()
    ))
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"{
      "version": "1.0.0",
      "extensions": [],
      "agents": [
        {
          "id": "binary-only",
          "name": "Binary Only",
          "version": "2.0.0",
          "description": "d",
          "authors": ["A"],
          "license": "MIT",
          "license_url": "",
          "icon": "",
          "distribution": {
            "binary": {
              "windows-x86_64": {
                "archive": "https://example.invalid/b.zip",
                "cmd": "./bin/agent.exe",
                "args": ["--acp"],
                "sha256": "abc"
              }
            }
          }
        },
        {
          "id": "npx-only",
          "name": "Npx Only",
          "version": "1.0.0",
          "distribution": {
            "npx": { "package": "pkg@1.0.0", "args": ["--acp"] }
          }
        }
      ]
    }"#;

    fn registry() -> Registry {
        serde_json::from_str(FIXTURE).unwrap()
    }

    fn entry(name: &str) -> AgentEntry {
        AgentEntry {
            name: name.to_string(),
            command: "cmd".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn registry_parses_and_picks_windows_binary() {
        let r = registry();
        assert_eq!(r.agents.len(), 2);
        let plan = r.agents[0].plan("windows-x86_64").unwrap();
        assert_eq!(plan.platform, "windows-x86_64");
        match plan.source {
            InstallSource::Binary(t) => assert_eq!(t.cmd, "./bin/agent.exe"),
            other => panic!("expected binary, got {other:?}"),
        }
    }

    #[test]
    fn registry_falls_back_to_npx_and_rejects_unknown_platform() {
        let r = registry();
        // No binary for linux and no npx on this entry -> unsupported here.
        assert!(r.agents[0].plan("linux-x86_64").is_none());
        let npx = r.agents[1].plan("linux-x86_64").unwrap();
        assert!(matches!(npx.source, InstallSource::Npx(_)));
        let no_dist = RegistryAgent {
            id: "x".into(),
            name: "X".into(),
            version: String::new(),
            description: String::new(),
            authors: vec![],
            license: String::new(),
            license_url: String::new(),
            icon: String::new(),
            website: None,
            repository: None,
            distribution: Distribution::default(),
        };
        assert!(no_dist.plan("windows-x86_64").is_none());
    }

    #[test]
    fn registry_npx_install_builds_a_launch_spec() {
        let r = registry();
        let entry = install_registry_agent(&r.agents[1], "windows-x86_64", Path::new("unused"))
            .expect("npx needs no download");
        assert_eq!(entry.registry_id.as_deref(), Some("npx-only"));
        assert!(entry.args.contains(&"-y".to_string()));
        assert!(entry.args.contains(&"pkg@1.0.0".to_string()));
        #[cfg(windows)]
        assert_eq!(entry.command, "npx.cmd");
    }

    #[test]
    fn store_round_trip_and_main_resolution() {
        let mut s = AgentStore::new();
        s.add("zeta", entry("Zeta")).unwrap();
        s.add("alpha", entry("Alpha")).unwrap();
        assert_eq!(s.main_id(), Some("zeta"), "adding does not steal main");
        s.set_main("alpha").unwrap();
        assert_eq!(s.main_id(), Some("alpha"));
        s.set_main("zeta").unwrap();
        assert_eq!(s.main_id(), Some("zeta"));

        let json = serde_json::to_string_pretty(&s).unwrap();
        let back = AgentStore::from_json(&json).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn removing_main_falls_back_deterministically() {
        let mut s = AgentStore::new();
        s.add("b", entry("B")).unwrap();
        s.add("a", entry("A")).unwrap();
        s.add("c", entry("C")).unwrap();
        s.set_main("b").unwrap();
        s.remove("b").unwrap();
        assert_eq!(s.main_id(), Some("a"));
        s.remove("a").unwrap();
        assert_eq!(s.main_id(), Some("c"));
        s.remove("c").unwrap();
        assert_eq!(s.main_id(), None);
        assert!(s.resolve_main().is_err());
    }

    #[test]
    fn legacy_single_agent_config_loads_as_a_store() {
        let dir = std::env::temp_dir().join(format!(
            "df-agents-legacy-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("solo.json");
        std::fs::write(
            &path,
            r#"{"command":"opencode","args":["acp"],"env":{"K":"V"}}"#,
        )
        .unwrap();
        let store = AgentStore::load_compatible(&path).unwrap();
        let (id, main) = store.main_agent().unwrap();
        assert_eq!(id, "solo");
        assert_eq!(main.command, "opencode");
        assert_eq!(main.env.get("K").map(String::as_str), Some("V"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn zed_agent_servers_import_as_a_store() {
        let dir = std::env::temp_dir().join(format!(
            "df-agents-zed-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("zed.json");
        std::fs::write(
            &path,
            r#"{"agent_servers":{"opencode":{"type":"custom","command":"opencode","args":["acp"]}}}"#,
        )
        .unwrap();
        let store = AgentStore::load_compatible(&path).unwrap();
        assert_eq!(store.main_id(), Some("opencode"));
        assert_eq!(store.main_agent().unwrap().1.command, "opencode");
        std::fs::remove_dir_all(dir).ok();
    }

    /// Unique temp dir for a test (the store/install code writes real files).
    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "df-agents-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// `file://` URL for a local path: curl reads it without touching the network,
    /// so the download + sha256 path stays testable offline.
    fn file_url(path: &Path) -> String {
        let s = path.to_string_lossy().replace('\\', "/");
        if s.starts_with('/') {
            format!("file://{s}")
        } else {
            format!("file:///{s}")
        }
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        format!("{:x}", hasher.finalize())
    }

    #[test]
    fn archive_kind_detects_zip_tar_and_raw() {
        let dir = std::env::temp_dir().join(format!(
            "df-agents-archives-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let cases: [(&str, &[u8], ArchiveKind); 3] = [
            ("a.zip", b"PK\x03\x04rest", ArchiveKind::Zip),
            ("a.gz", &[0x1f, 0x8b, 0x08, 0x00], ArchiveKind::Tar),
            ("a.exe", b"MZ\x90\x00", ArchiveKind::Raw),
        ];
        for (name, bytes, want) in cases {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            assert_eq!(archive_kind(&p).unwrap(), want, "{name}");
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn binary_install_verifies_sha256_and_lands_under_the_install_root() {
        let dir = scratch("binary-ok");
        let payload = dir.join("payload.bin");
        std::fs::write(&payload, b"pretend agent bytes\n").unwrap();
        let root = dir.join("install");
        let agent: RegistryAgent = serde_json::from_value(serde_json::json!({
            "id": "demo",
            "name": "Demo",
            "version": "1.2.3",
            "distribution": { "binary": { "linux-x86_64": {
                "archive": file_url(&payload),
                "cmd": "./bin/agent",
                "args": ["--acp"],
                "env": { "DEMO_TOKEN": "abc" },
                "sha256": sha256_hex(b"pretend agent bytes\n")
            }}}
        }))
        .unwrap();

        let entry = install_registry_agent(&agent, "linux-x86_64", &root).unwrap();
        let installed = root.join("demo").join("bin").join("agent");
        assert_eq!(PathBuf::from(&entry.command), installed);
        assert_eq!(std::fs::read(&installed).unwrap(), b"pretend agent bytes\n");
        // the registry's args and env reach the launch spec
        assert_eq!(entry.args, vec!["--acp".to_string()]);
        assert_eq!(
            entry.env.get("DEMO_TOKEN").map(String::as_str),
            Some("abc")
        );
        assert_eq!(entry.registry_id.as_deref(), Some("demo"));
        assert_eq!(entry.version.as_deref(), Some("1.2.3"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn binary_install_rejects_a_sha256_mismatch() {
        let dir = scratch("binary-bad");
        let payload = dir.join("payload.bin");
        std::fs::write(&payload, b"tampered\n").unwrap();
        let root = dir.join("install");
        let target = BinaryTarget {
            archive: file_url(&payload),
            cmd: "./agent".to_string(),
            args: vec![],
            env: BTreeMap::new(),
            sha256: "0".repeat(64),
        };
        let err = install_binary("demo", &target, &root).unwrap_err();
        assert!(err.contains("sha256 mismatch"), "{err}");
        assert!(
            !root.join("demo").join("agent").exists(),
            "a mismatched archive is never installed"
        );
        assert!(
            !root.join("demo").join("download.part").exists(),
            "the partial download is cleaned up"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn binary_install_refuses_a_target_without_sha256() {
        let dir = scratch("binary-nosha");
        let target = BinaryTarget {
            // unreachable on purpose: the digest check must fail before any download
            archive: "https://example.invalid/agent.zip".to_string(),
            cmd: "./agent".to_string(),
            args: vec![],
            env: BTreeMap::new(),
            sha256: String::new(),
        };
        let err = install_binary("unverified", &target, &dir.join("install")).unwrap_err();
        assert!(err.contains("no sha256"), "{err}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn app_data_paths_live_under_the_app_data_dir() {
        let dir = data_dir();
        assert_eq!(default_store_path(), dir.join("agents.json"));
        assert_eq!(registry_cache_path(), dir.join("registry.json"));
        assert_eq!(install_root(), dir.join("agents"));
        #[cfg(windows)]
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            assert!(
                dir.starts_with(&local),
                "app data must be under %LOCALAPPDATA%: {}",
                dir.display()
            );
        }
    }

    #[test]
    fn binary_install_reports_a_failed_download() {
        let dir = scratch("binary-download-fail");
        let target = BinaryTarget {
            // no such file: curl fails, which is the transport-error path a
            // network outage takes
            archive: file_url(&dir.join("absent.zip")),
            cmd: "./agent".to_string(),
            args: vec![],
            env: BTreeMap::new(),
            sha256: "a".repeat(64),
        };
        let err = install_binary("demo", &target, &dir.join("install")).unwrap_err();
        assert!(err.contains("download failed"), "{err}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn registry_cache_is_reused_without_network() {
        let dir = scratch("registry-cache");
        let cache = dir.join("registry.json");
        std::fs::write(&cache, FIXTURE).unwrap();
        // fresh cache: no fetch, so this passes offline
        let registry = load_registry_cached(&cache, Duration::from_secs(3600)).unwrap();
        assert_eq!(registry.agents.len(), 2);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn corrupt_store_and_unknown_ids_are_errors() {
        let dir = scratch("store-errors");
        let corrupt = dir.join("agents.json");
        std::fs::write(&corrupt, "{not json").unwrap();
        assert!(AgentStore::load_compatible(&corrupt).is_err());
        assert!(AgentStore::load_optional(&corrupt).is_err());
        assert!(AgentStore::load_optional(&dir.join("absent.json"))
            .unwrap()
            .is_none());

        let mut s = AgentStore::new();
        s.add("alpha", entry("Alpha")).unwrap();
        assert!(s.set_main("ghost").unwrap_err().contains("unknown agent"));
        assert!(s.remove("ghost").is_none());
        // an empty store has no main and says so
        let empty = AgentStore::new();
        assert_eq!(empty.main_id(), None);
        assert!(empty.resolve_main().is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}
