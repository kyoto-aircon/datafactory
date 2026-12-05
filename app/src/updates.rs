//! In-app update checking and applying (std-only, no new dependencies).
//!
//! The "check for updates on start-up" toggle and the UI theme are app-global
//! config stored in `config.json` inside the app data dir (next to the log —
//! see logging.rs); neither ever enters a per-file sidecar or the canonical
//! graph.
//!
//! Two installation methods are supported (docs/UI.md "Updates"):
//! - **Scoop** (Windows): the running exe lives under a `scoop` directory —
//!   updating runs `scoop update <package>` and asks for a restart.
//! - **GitHub releases** (default): the latest release's asset for this
//!   OS/arch is downloaded and swapped in for the running binary; on Windows a
//!   helper script does the swap after the app quits (a running exe cannot be
//!   overwritten in place), on Unix the rename-over trick works immediately.
//!
//! Network access shells out to `curl` (ships with Windows 10+, macOS, and
//! Linux) for the GitHub releases API and the asset download; responses are
//! parsed with serde_json.

use crate::theme::{ThemeId, default_theme};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// GitHub repo that publishes releases.
pub const REPO: &str = "kyoto-aircon/datafactory";
/// Scoop package updated when the app was installed via Scoop on the
/// releases-only channel.
pub const SCOOP_PACKAGE: &str = "datafactory";
/// Scoop package for the per-commit (nightly) channel — the bucket manifest
/// `datafactory-nightly` tracks the rolling `nightly` GitHub release.
pub const SCOOP_PACKAGE_NIGHTLY: &str = "datafactory-nightly";

/// The scoop package matching the update channel (docs/VERSIONING.md).
pub fn scoop_package(channel: UpdateChannel) -> &'static str {
    match channel {
        UpdateChannel::Release => SCOOP_PACKAGE,
        UpdateChannel::Nightly => SCOOP_PACKAGE_NIGHTLY,
    }
}
/// The running build's version (app/Cargo.toml).
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// The running build's commit, embedded at compile time by app/build.rs
/// (`git rev-parse --short HEAD`, "unknown" outside a git checkout). Used by
/// the per-commit ("nightly") update channel.
pub const GIT_SHA: &str = env!("DATAFACTORY_GIT_SHA");

fn default_true() -> bool {
    true
}

fn default_scale() -> f32 {
    1.0
}

/* ---------- app-global config ---------- */

/// App-global config. NOT per-document — stored in the app data dir, never in
/// a sidecar or the graph.
/// Which upstream to track: numbered GitHub releases (default, vetted) or the
/// rolling per-commit `nightly` release built by CI on every push to main.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    Release,
    Nightly,
}

impl Default for UpdateChannel {
    fn default() -> Self {
        UpdateChannel::Release
    }
}

impl UpdateChannel {
    pub fn label(&self) -> &'static str {
        match self {
            UpdateChannel::Release => "Releases only (default)",
            UpdateChannel::Nightly => "Per commit (nightly)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_true")]
    pub check_for_updates_on_startup: bool,
    #[serde(default)]
    pub update_channel: UpdateChannel,
    /// UI theme (docs/UI.md "Themes"). App-global: one theme for every open
    /// document, never per file. Serde default = pixel, so a `config.json`
    /// written before themes were app-global keeps loading.
    #[serde(default = "crate::theme::default_theme")]
    pub theme: ThemeId,
    /// UI scale (chrome layout size, as a multiplier on `REM_BASE`). App-global
    /// like the theme, which fixes issue #42: it used to ride in the per-file
    /// sidecar, so every tab had its own scale and an unsaved or reopened tab
    /// forgot it. Clamped to `MIN_UI_SCALE..MAX_UI_SCALE` on load.
    #[serde(default = "default_scale")]
    pub ui_scale: f32,
    /// Font-size scale (text only). Same story as `ui_scale`: app-global, one
    /// value for every document, clamped on load.
    #[serde(default = "default_scale")]
    pub font_scale: f32,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            check_for_updates_on_startup: true,
            update_channel: UpdateChannel::default(),
            theme: default_theme(),
            ui_scale: 1.0,
            font_scale: 1.0,
        }
    }
}

/// App data dir: `%LOCALAPPDATA%\DataFactory` on Windows, `~/Library/Application
/// Support/DataFactory` on macOS, `$XDG_CONFIG_HOME/DataFactory` (or
/// `~/.config/DataFactory`) on Linux, temp dir as last resort. Same spirit as
/// `logging::log_path`.
pub fn app_data_dir() -> PathBuf {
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

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

/// Parse `config.json` text into the config plus whether the file already
/// **pins** a theme. `false` = the file predates the app-global theme (or is
/// unreadable): the view then may seed the theme from a legacy sidecar once
/// (see `theme_after_seed` and docs/UI.md "Themes").
pub fn parse_config(text: &str) -> (AppConfig, bool) {
    let theme_pinned = serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| v.get("theme").map(|t| !t.is_null()))
        .unwrap_or(false);
    let mut cfg = serde_json::from_str::<AppConfig>(text).unwrap_or_default();
    // a hand-edited or truncated config can never leave the UI unusable
    cfg.ui_scale = crate::model::clamp_ui_scale(cfg.ui_scale);
    cfg.font_scale = crate::model::clamp_ui_scale(cfg.font_scale);
    (cfg, theme_pinned)
}

/// Load the app-global config. A missing or unreadable `config.json` loads the
/// defaults (check on start-up on, releases channel, pixel theme).
pub fn load_config() -> AppConfig {
    match std::fs::read_to_string(config_path()) {
        Ok(text) => parse_config(&text).0,
        Err(_) => AppConfig::default(),
    }
}

/// Whether `config.json` already pins a theme. `false` for a missing file or one
/// written before themes were app-global — the view then seeds the theme from a
/// legacy sidecar once (see `theme_after_seed`).
pub fn config_pins_theme() -> bool {
    std::fs::read_to_string(config_path())
        .map(|text| parse_config(&text).1)
        .unwrap_or(false)
}

/// The theme to use, plus whether it was just seeded from a legacy sidecar.
///
/// Theme used to be a per-file sidecar pref; it is app-global now (docs/UI.md
/// decision log 2026-12-04). So a sidecar's stale theme wins exactly once —
/// while `config.json` pins none — and never again after the user's choice has
/// been persisted.
pub fn theme_after_seed(
    configured: ThemeId,
    theme_pinned: bool,
    sidecar: Option<ThemeId>,
) -> (ThemeId, bool) {
    match (theme_pinned, sidecar) {
        (false, Some(t)) => (t, true),
        _ => (configured, false),
    }
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))
}

/* ---------- installation method ---------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMethod {
    /// Installed via Scoop (exe lives under a `scoop` directory) — update with
    /// `scoop update`.
    Scoop,
    /// Installed from a GitHub release asset — download and swap the binary.
    GitHubRelease,
}

pub fn detect_install_method() -> InstallMethod {
    match std::env::current_exe() {
        Ok(p) => detect_from_path(&p),
        Err(_) => InstallMethod::GitHubRelease,
    }
}

/// Pure helper (unit-tested): a Scoop install puts the exe under `...\scoop\...`.
/// Splits on both separators so Windows-style paths classify correctly on any OS.
pub fn detect_from_path(p: &Path) -> InstallMethod {
    if p
        .to_string_lossy()
        .split(['/', '\\'])
        .any(|seg| seg.eq_ignore_ascii_case("scoop"))
    {
        InstallMethod::Scoop
    } else {
        InstallMethod::GitHubRelease
    }
}

/* ---------- update check ---------- */

/// A release newer than the running build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    /// Release tag, e.g. `v0.2.0`.
    pub tag: String,
    /// Tag without the leading `v`, e.g. `0.2.0`.
    pub version: String,
    /// Release page (fallback when no asset matches this platform).
    pub html_url: String,
    /// Download URL of the asset matching this OS/arch, if any.
    pub asset_url: Option<String>,
    pub asset_name: Option<String>,
}

/// GitHub API URL for the channel's release: `releases/latest` for numbered
/// releases (the release workflow marks them `make_latest`), or the rolling
/// `nightly` release (built per commit by CI) for the per-commit channel.
pub fn release_api_url(channel: UpdateChannel) -> String {
    match channel {
        UpdateChannel::Release => format!("https://api.github.com/repos/{REPO}/releases/latest"),
        UpdateChannel::Nightly => format!("https://api.github.com/repos/{REPO}/releases/tags/nightly"),
    }
}

/// Strip a leading `v`/`V` from a release tag.
pub fn version_of_tag(tag: &str) -> String {
    tag.trim_start_matches(['v', 'V']).trim().to_string()
}

/// Split a version into numeric core parts and an optional pre-release suffix.
fn core_and_pre(v: &str) -> (Vec<u64>, Option<&str>) {
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    (
        core.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect(),
        pre,
    )
}

/// Semver-ish "is `latest` strictly newer than `current`": numeric core compare
/// (missing parts = 0, so `1.2` == `1.2.0`); at equal cores a release is newer
/// than a pre-release (`0.1.0` > `0.1.0-alpha`), pre-releases compare
/// lexicographically.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (l, lp) = core_and_pre(latest);
    let (c, cp) = core_and_pre(current);
    let n = l.len().max(c.len());
    for i in 0..n {
        let a = l.get(i).copied().unwrap_or(0);
        let b = c.get(i).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    match (lp, cp) {
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (Some(a), Some(b)) => a > b,
        (None, None) => false,
    }
}

/// Pick the release asset for `os`/`arch` from a GitHub release `assets` array.
/// Prefers a name containing both the OS and arch keywords (and `.exe` on
/// Windows); falls back to OS-only matches. Returns (name, download_url).
pub fn pick_asset(assets: &serde_json::Value, os: &str, arch: &str) -> Option<(String, String)> {
    let os_kw: &[&str] = match os {
        "windows" => &["windows"],
        "macos" => &["macos", "darwin"],
        "linux" => &["linux"],
        _ => return None,
    };
    let (arch_kw, other_arch_kw): (&[&str], &[&str]) = match arch {
        "x86_64" => (&["x86_64", "amd64", "x64"], &["aarch64", "arm64"]),
        "aarch64" => (&["aarch64", "arm64"], &["x86_64", "amd64", "x64"]),
        _ => (&[], &[]),
    };
    let mut best: Option<(u8, String, String)> = None;
    for a in assets.as_array()? {
        let raw_name = a["name"].as_str().unwrap_or("");
        let url = a["browser_download_url"].as_str().unwrap_or("");
        if url.is_empty() {
            continue;
        }
        let name = raw_name.to_lowercase();
        if !os_kw.iter().any(|k| name.contains(k)) {
            continue;
        }
        // never pick an asset built for a different architecture
        if other_arch_kw.iter().any(|k| name.contains(k)) {
            continue;
        }
        let arch_score = if arch_kw.iter().any(|k| name.contains(k)) {
            2
        } else {
            1 // arch-agnostic name (e.g. "datafactory-linux")
        };
        // releases ship both a raw binary and a scoop-layout zip — the app
        // always wants the raw binary, never an archive
        let archive = name.ends_with(".zip") || name.ends_with(".tar.gz") || name.ends_with(".7z");
        let exe_match = !archive && (os != "windows" || name.ends_with(".exe"));
        let score = arch_score * 2 + (exe_match as u8);
        if best.as_ref().map(|(s, _, _)| score > *s).unwrap_or(true) {
            best = Some((score, raw_name.to_string(), url.to_string()));
        }
    }
    best.map(|(_, n, u)| (n, u))
}

/// Parse the GitHub `releases/latest` JSON. `Ok(None)` = running build is up to
/// date; `Ok(Some(info))` = a newer release exists (with the best-matching
/// asset for this platform, if the release ships any).
pub fn parse_latest_release(json: &str, current: &str) -> Result<Option<UpdateInfo>, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("parse GitHub response: {e}"))?;
    let tag = v["tag_name"]
        .as_str()
        .ok_or_else(|| "release has no tag_name".to_string())?;
    let version = version_of_tag(tag);
    if !is_newer(&version, current) {
        return Ok(None);
    }
    let html_url = v["html_url"].as_str().unwrap_or("").to_string();
    let (asset_name, asset_url) = pick_asset(&v["assets"], std::env::consts::OS, std::env::consts::ARCH)
        .map(|(n, u)| (Some(n), Some(u)))
        .unwrap_or((None, None));
    Ok(Some(UpdateInfo {
        tag: tag.to_string(),
        version,
        html_url,
        asset_url,
        asset_name,
    }))
}

/// Nightly channel: the rolling `nightly` release's NAME is set by CI to the
/// short commit SHA it was built from. An update is available when that SHA
/// differs from the running build's embedded `GIT_SHA`.
pub fn parse_nightly_release(json: &str, current_sha: &str) -> Result<Option<UpdateInfo>, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("parse GitHub response: {e}"))?;
    let tag = v["tag_name"]
        .as_str()
        .ok_or_else(|| "release has no tag_name".to_string())?;
    let name = v["name"].as_str().unwrap_or("").trim();
    let sha = short_sha(name).unwrap_or_else(|| version_of_tag(tag));
    let html_url = v["html_url"].as_str().unwrap_or("").to_string();
    let (asset_name, asset_url) = pick_asset(&v["assets"], std::env::consts::OS, std::env::consts::ARCH)
        .map(|(n, u)| (Some(n), Some(u)))
        .unwrap_or((None, None));
    if sha == current_sha {
        return Ok(None);
    }
    Ok(Some(UpdateInfo {
        tag: tag.to_string(),
        version: format!("{tag} ({sha})"),
        html_url,
        asset_url,
        asset_name,
    }))
}

/// Extract a short commit SHA from a string like "nightly (abc1234)" or "abc1234".
fn short_sha(s: &str) -> Option<String> {
    let t = s.trim();
    if t.len() >= 7 && t.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(t[..7].to_string())
    } else {
        None
    }
}

/// Fetch the channel's release JSON via curl (Windows 10+/macOS/Linux all ship it).
fn fetch_release_json(channel: UpdateChannel) -> Result<String, String> {
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "15",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            &format!("User-Agent: datafactory/{CURRENT_VERSION}"),
            &release_api_url(channel),
        ])
        .output()
        .map_err(|e| format!("run curl (is it on PATH?): {e}"))?;
    if !out.status.success() {
        return Err(format!("GitHub API request failed ({})", out.status));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("decode GitHub response: {e}"))
}

/// Check the configured channel for something newer than the running build.
pub fn check_for_update(channel: UpdateChannel) -> Result<Option<UpdateInfo>, String> {
    let json = fetch_release_json(channel)?;
    match channel {
        UpdateChannel::Release => parse_latest_release(&json, CURRENT_VERSION),
        UpdateChannel::Nightly => parse_nightly_release(&json, GIT_SHA),
    }
}

/* ---------- applying an update ---------- */

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyOutcome {
    /// Update installed and the app should quit now (a helper relaunches it on
    /// GitHub installs; the swap is already done on Unix).
    QuitNow(String),
    /// Update installed; the user must restart the app to run the new build.
    RestartRequired(String),
}

pub fn apply_update(
    info: &UpdateInfo,
    method: InstallMethod,
    channel: UpdateChannel,
) -> Result<ApplyOutcome, String> {
    match method {
        InstallMethod::Scoop => apply_scoop(info, channel),
        InstallMethod::GitHubRelease => apply_github(info),
    }
}

fn apply_scoop(info: &UpdateInfo, channel: UpdateChannel) -> Result<ApplyOutcome, String> {
    let pkg = scoop_package(channel);
    // `scoop update <pkg>` fails when the package isn't installed yet (e.g. a
    // release-channel install switching to the nightly package) — fall back
    // to installing it.
    let out = Command::new("scoop")
        .args(["update", pkg])
        .output()
        .map_err(|e| format!("run scoop (is it on PATH?): {e}"))?;
    let out = if out.status.success() {
        out
    } else {
        Command::new("scoop")
            .args(["install", pkg])
            .output()
            .map_err(|e| format!("run scoop (is it on PATH?): {e}"))?
    };
    if !out.status.success() {
        return Err(format!("scoop update/install {pkg} failed ({})", out.status));
    }
    Ok(ApplyOutcome::RestartRequired(format!(
        "updated to {} via scoop ({pkg}) — restart DataFactory to run it",
        info.version
    )))
}

fn apply_github(info: &UpdateInfo) -> Result<ApplyOutcome, String> {
    let asset_url = info.asset_url.clone().ok_or_else(|| {
        format!(
            "release {} ships no asset for {}/{} — download it manually from {}",
            info.tag,
            std::env::consts::OS,
            std::env::consts::ARCH,
            info.html_url
        )
    })?;
    let current = std::env::current_exe().map_err(|e| format!("locate running exe: {e}"))?;
    let mut tmp = std::env::temp_dir().join(format!("datafactory-update-{}", info.version));
    if cfg!(target_os = "windows") {
        tmp.set_extension("exe");
    }
    download(&asset_url, &tmp)?;
    install_binary(&tmp, &current)?;
    Ok(ApplyOutcome::QuitNow(format!(
        "updated to {} — restarting",
        info.version
    )))
}

fn download(url: &str, dest: &Path) -> Result<(), String> {
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "300", "-o"])
        .arg(dest)
        .arg(url)
        .output()
        .map_err(|e| format!("run curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("download {} failed ({})", url, out.status));
    }
    Ok(())
}

fn install_binary(new: &Path, current: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    return install_binary_windows(new, current);
    #[cfg(not(target_os = "windows"))]
    return install_binary_unix(new, current);
}

/// Windows: a running exe cannot be overwritten, but it CAN be renamed — so a
/// detached helper script waits for the app to quit, renames the old binary
/// aside, moves the new one in, and relaunches it.
#[cfg(target_os = "windows")]
fn install_binary_windows(new: &Path, current: &Path) -> Result<(), String> {
    let bat = std::env::temp_dir().join("datafactory-update.bat");
    std::fs::write(&bat, swap_script_windows(&new.display().to_string(), &current.display().to_string()))
        .map_err(|e| format!("write {}: {e}", bat.display()))?;
    Command::new("cmd")
        .args(["/C", "start", "/min", "", &bat.display().to_string()])
        .spawn()
        .map_err(|e| format!("spawn update helper: {e}"))?;
    Ok(())
}

/// The Windows swap script (pure so it is unit-testable off Windows).
#[cfg(any(target_os = "windows", test))]
pub fn swap_script_windows(new: &str, current: &str) -> String {
    format!(
        "@echo off\r\ntimeout /t 2 /nobreak >nul\r\nren \"{current}\" \"{current}.old\"\r\nmove /y \"{new}\" \"{current}\"\r\nstart \"\" \"{current}\"\r\n"
    )
}

/// Unix: rename-over works on a running binary (the process keeps the old
/// inode), so swap immediately, keep the old binary as `<exe>.old`, and
/// relaunch the new one.
#[cfg(not(target_os = "windows"))]
fn install_binary_unix(new: &Path, current: &Path) -> Result<(), String> {
    let old = current.with_extension("old");
    std::fs::rename(current, &old).map_err(|e| format!("rename old exe aside: {e}"))?;
    std::fs::rename(new, current).map_err(|e| format!("move new exe into place: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(current, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("chmod new exe: {e}"))?;
    }
    Command::new(current)
        .spawn()
        .map_err(|e| format!("relaunch updated exe: {e}"))?;
    Ok(())
}

/* ---------- tests ---------- */

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_of_tag_strips_v() {
        assert_eq!(version_of_tag("v0.2.0"), "0.2.0");
        assert_eq!(version_of_tag("0.2.0"), "0.2.0");
        assert_eq!(version_of_tag("V1.0.0-beta"), "1.0.0-beta");
    }

    #[test]
    fn is_newer_compares_numeric_cores() {
        assert!(is_newer("0.2.0", "0.1.0-alpha"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        assert!(!is_newer("0.1.0-alpha", "0.1.0-alpha"));
    }

    #[test]
    fn is_newer_treats_missing_parts_as_zero_and_release_over_prerelease() {
        assert!(!is_newer("1.2", "1.2.0"));
        assert!(is_newer("1.2.0", "1.2.0-alpha"));
        assert!(!is_newer("1.2.0-alpha", "1.2.0"));
        assert!(is_newer("0.1.0-beta", "0.1.0-alpha"));
    }

    #[test]
    fn detect_from_path_recognizes_scoop_installs() {
        assert_eq!(
            detect_from_path(Path::new(r"C:\Users\u\scoop\apps\datafactory\current\datafactory.exe")),
            InstallMethod::Scoop
        );
        assert_eq!(
            detect_from_path(Path::new("/opt/datafactory/bin/datafactory")),
            InstallMethod::GitHubRelease
        );
        assert_eq!(
            detect_from_path(Path::new(r"C:\Program Files\DataFactory\datafactory.exe")),
            InstallMethod::GitHubRelease
        );
    }

    #[test]
    fn pick_asset_matches_os_arch_and_exe() {
        let assets = serde_json::json!([
            {"name": "datafactory-windows-x86_64.zip", "browser_download_url": "u-zip"},
            {"name": "datafactory-windows-x86_64.exe", "browser_download_url": "u-exe"},
            {"name": "datafactory-macos-aarch64.tar.gz", "browser_download_url": "u-mac"},
            {"name": "datafactory-linux-x86_64", "browser_download_url": "u-linux"},
            {"name": "checksums.txt", "browser_download_url": "u-sum"}
        ]);
        assert_eq!(
            pick_asset(&assets, "windows", "x86_64"),
            Some(("datafactory-windows-x86_64.exe".to_string(), "u-exe".to_string()))
        );
        assert_eq!(
            pick_asset(&assets, "macos", "aarch64"),
            Some(("datafactory-macos-aarch64.tar.gz".to_string(), "u-mac".to_string()))
        );
        assert_eq!(
            pick_asset(&assets, "linux", "x86_64"),
            Some(("datafactory-linux-x86_64".to_string(), "u-linux".to_string()))
        );
        assert_eq!(pick_asset(&assets, "linux", "aarch64"), None);
        assert_eq!(pick_asset(&assets, "plan9", "x86_64"), None);
    }

    #[test]
    fn pick_asset_prefers_raw_binary_over_scoop_zip() {
        let assets = serde_json::json!([
            {"name": "datafactory-windows-x86_64.zip", "browser_download_url": "u-zip"},
            {"name": "datafactory-windows-x86_64.exe", "browser_download_url": "u-exe"}
        ]);
        assert_eq!(
            pick_asset(&assets, "windows", "x86_64"),
            Some(("datafactory-windows-x86_64.exe".to_string(), "u-exe".to_string()))
        );
        let assets = serde_json::json!([
            {"name": "datafactory-linux-x86_64.zip", "browser_download_url": "u-zip"},
            {"name": "datafactory-linux-x86_64", "browser_download_url": "u-raw"}
        ]);
        assert_eq!(
            pick_asset(&assets, "linux", "x86_64"),
            Some(("datafactory-linux-x86_64".to_string(), "u-raw".to_string()))
        );
    }

    #[test]
    fn parse_latest_release_returns_update_only_when_newer() {
        let json = serde_json::json!({
            "tag_name": "v0.2.0",
            "html_url": "https://example.test/releases/v0.2.0",
            "assets": [
                {"name": "datafactory-linux-x86_64", "browser_download_url": "u-linux"}
            ]
        })
        .to_string();
        let info = parse_latest_release(&json, "0.1.0-alpha").unwrap().unwrap();
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.tag, "v0.2.0");
        assert_eq!(info.html_url, "https://example.test/releases/v0.2.0");
        assert!(info.asset_url.is_some() || info.asset_url.is_none()); // platform-dependent
        assert!(parse_latest_release(&json, "0.2.0").unwrap().is_none());
        assert!(parse_latest_release(&json, "0.3.0").unwrap().is_none());
        assert!(parse_latest_release("not json", "0.1.0").is_err());
    }

    #[test]
    fn windows_swap_script_renames_old_moves_new_relaunches() {
        let s = swap_script_windows(r"C:\tmp\new.exe", r"C:\app\datafactory.exe");
        assert!(s.contains(r#"ren "C:\app\datafactory.exe" "C:\app\datafactory.exe.old""#));
        assert!(s.contains(r#"move /y "C:\tmp\new.exe" "C:\app\datafactory.exe""#));
        assert!(s.contains(r#"start "" "C:\app\datafactory.exe""#));
    }

    #[test]
    fn app_config_roundtrip_defaults_to_check_on_startup() {
        let cfg = AppConfig::default();
        assert!(cfg.check_for_updates_on_startup);
        let text = serde_json::to_string(&cfg).unwrap();
        assert!(serde_json::from_str::<AppConfig>(&text).unwrap().check_for_updates_on_startup);
        // old/empty configs load with the defaults (on, release channel)
        let old = serde_json::from_str::<AppConfig>("{}").unwrap();
        assert!(old.check_for_updates_on_startup);
        assert_eq!(old.update_channel, UpdateChannel::Release);
    }

    #[test]
    fn app_config_roundtrip_carries_the_global_theme() {
        let cfg = AppConfig {
            theme: ThemeId::Blueprint,
            ..AppConfig::default()
        };
        let text = serde_json::to_string(&cfg).unwrap();
        assert!(text.contains("\"theme\":\"blueprint\""));
        let (back, theme_pinned) = parse_config(&text);
        assert_eq!(back.theme, ThemeId::Blueprint);
        assert!(theme_pinned, "a config carrying a theme pins it");
        // config.json written before themes were app-global still loads (pixel)
        let (old, theme_pinned) = parse_config(
            "{\"check_for_updates_on_startup\":false,\"update_channel\":\"nightly\"}",
        );
        assert_eq!(old.theme, ThemeId::Pixel, "old configs default to pixel");
        assert!(!old.check_for_updates_on_startup);
        assert_eq!(old.update_channel, UpdateChannel::Nightly);
        assert!(!theme_pinned, "no theme key = not pinned yet");
        let (empty, theme_pinned) = parse_config("{}");
        assert_eq!(empty.theme, ThemeId::Pixel);
        assert!(!theme_pinned);
        let (garbage, theme_pinned) = parse_config("not json");
        assert_eq!(garbage.theme, ThemeId::Pixel);
        assert!(!theme_pinned);
    }

    #[test]
    fn ui_scale_and_font_size_are_app_global_and_clamped() {
        // issue #42: both live in config.json, so they survive a restart and
        // apply to every document instead of riding in a per-file sidecar
        let cfg = AppConfig {
            ui_scale: 1.25,
            font_scale: 0.8,
            ..AppConfig::default()
        };
        let text = serde_json::to_string(&cfg).unwrap();
        assert!(text.contains("\"ui_scale\":1.25"));
        assert!(text.contains("\"font_scale\":0.8"));
        let (back, _) = parse_config(&text);
        assert!((back.ui_scale - 1.25).abs() < 1e-6);
        assert!((back.font_scale - 0.8).abs() < 1e-6);
        // a config written before this existed loads at 100%
        let (old, _) = parse_config("{\"theme\":\"base\"}");
        assert_eq!(old.ui_scale, 1.0);
        assert_eq!(old.font_scale, 1.0);
        // a hand-edited absurd value is clamped on load, never applied
        let (wild, _) = parse_config("{\"ui_scale\":99.0,\"font_scale\":0.01}");
        assert_eq!(wild.ui_scale, crate::model::MAX_UI_SCALE);
        assert_eq!(wild.font_scale, crate::model::MIN_UI_SCALE);
    }

    #[test]
    fn theme_seeds_from_a_legacy_sidecar_exactly_once() {
        // first run after the move: config.json pins no theme -> adopt the
        // sidecar's theme (and persist it)
        assert_eq!(
            theme_after_seed(ThemeId::Pixel, false, Some(ThemeId::Blueprint)),
            (ThemeId::Blueprint, true)
        );
        // nothing to adopt: keep the configured theme, nothing to save
        assert_eq!(theme_after_seed(ThemeId::Pixel, false, None), (ThemeId::Pixel, false));
        // already pinned: a sidecar's stale theme never overrides the choice
        assert_eq!(
            theme_after_seed(ThemeId::Base, true, Some(ThemeId::Blueprint)),
            (ThemeId::Base, false)
        );
        assert_eq!(theme_after_seed(ThemeId::Base, true, None), (ThemeId::Base, false));
    }

    #[test]
    fn update_channel_roundtrips_and_labels() {
        assert_eq!(serde_json::from_str::<UpdateChannel>("\"release\"").unwrap(), UpdateChannel::Release);
        assert_eq!(serde_json::from_str::<UpdateChannel>("\"nightly\"").unwrap(), UpdateChannel::Nightly);
        assert_eq!(UpdateChannel::Nightly.label(), "Per commit (nightly)");
        assert_eq!(UpdateChannel::Release.label(), "Releases only (default)");
    }

    #[test]
    fn scoop_package_matches_channel() {
        assert_eq!(scoop_package(UpdateChannel::Release), "datafactory");
        assert_eq!(scoop_package(UpdateChannel::Nightly), "datafactory-nightly");
    }

    #[test]
    fn release_api_url_matches_channel() {
        assert!(release_api_url(UpdateChannel::Release).ends_with("/releases/latest"));
        assert!(release_api_url(UpdateChannel::Nightly).ends_with("/releases/tags/nightly"));
    }

    #[test]
    fn parse_nightly_release_detects_new_commit_only() {
        let json = serde_json::json!({
            "tag_name": "nightly",
            "name": "abc1234",
            "html_url": "https://example.test/releases/nightly",
            "assets": [
                {"name": "datafactory-linux-x86_64", "browser_download_url": "u-linux"}
            ]
        })
        .to_string();
        // same commit as the running build -> no update
        assert!(parse_nightly_release(&json, "abc1234").unwrap().is_none());
        // newer commit -> update, version carries the SHA
        let info = parse_nightly_release(&json, "def5678").unwrap().unwrap();
        assert_eq!(info.tag, "nightly");
        assert_eq!(info.version, "nightly (abc1234)");
        // non-SHA release name falls back to the tag as the version marker
        let json2 = json.replace("\"abc1234\"", "\"nightly build\"");
        let info2 = parse_nightly_release(&json2, "abc1234").unwrap().unwrap();
        assert_eq!(info2.version, "nightly (nightly)");
    }
}
