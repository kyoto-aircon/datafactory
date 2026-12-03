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
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=assets/icon.rc");
        println!("cargo:rerun-if-changed=assets/icon.ico");
        embed_resource::compile("assets/icon.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
