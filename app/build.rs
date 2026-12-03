//! Windows-only: embed the app icon into the .exe as resource ID 1.
//!
//! gpui 0.2.2 exposes no runtime window-icon API (`WindowOptions` has no
//! `window_icon`); on Windows it loads the window-class icon from the exe's
//! own resource ID 1 (`LoadImageW(GetModuleHandleW(None), 1, IMAGE_ICON, ..)`
//! in gpui's `platform/windows/platform.rs::load_icon`), so embedding the
//! icon here sets both the .exe icon and the window/taskbar icon.
//! macOS/Linux builds are unaffected: the embed-resource build-dependency is
//! target-gated in Cargo.toml and this block is compiled out elsewhere.
//! See docs/UI.md decision log (2026-12-03, app icon).

fn main() {
    // Embed the build commit (short SHA) so per-commit ("nightly") update
    // checks can tell whether the running binary is current — see
    // app/src/updates.rs. Falls back to "unknown" outside a git checkout.
    let sha = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=DATAFACTORY_GIT_SHA={sha}");

    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=assets/icon.rc");
        println!("cargo:rerun-if-changed=assets/icon.ico");
        embed_resource::compile("assets/icon.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
