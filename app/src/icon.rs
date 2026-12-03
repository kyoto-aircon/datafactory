//! App icon as embedded binary assets (`include_bytes!`) — no asset files
//! needed at runtime, identical on every platform. Artwork: hand-drawn pixel
//! art (python3 + PIL, 32x32 grid) — a belt carrying source -> transform ->
//! sink machine tiles on the Pixel theme's `#050408` background with `#ffd27a`
//! highlights; drawn pixels only, no emoji (see docs/UI.md decision log,
//! 2026-12-03, "app icon").
//!
//! On Windows the same artwork is additionally compiled into the .exe as
//! resource ID 1 by `build.rs` (embed-resource, from `assets/icon.ico` —
//! the multi-size 256/48/32/16 ICO): gpui 0.2.2 has no runtime window-icon
//! API and loads the window-class icon from that exe resource. The PNG is
//! served through `icons::EmbeddedAssets` as `"icon.png"` so the UI can
//! render it with `img("icon.png")`.

/// 256x256 PNG (32x32 pixel grid upscaled 8x, nearest-neighbor).
pub const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");
