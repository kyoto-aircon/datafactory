//! Top-bar icons, embedded into the binary with `include_str!` so no asset
//! files are needed at runtime and rendering is identical on every platform.
//! Artwork: Heroicons v2 solid, 24x24, MIT License (c) Tailwind Labs,
//! https://heroicons.com. No emoji anywhere in the UI.
//!
//! The `lang-*.svg` marks are not heroicons: they are the official language
//! logos from Simple Icons v16.39.0 (CC0 1.0, https://simpleicons.org), so a
//! compile target shows its brand mark instead of a "JS" / "PY" / "RS" text
//! initialism. Single monochrome path on a 24x24 grid — see `lang_icon`.
//!
//! gpui 0.2 `svg().path(...)` takes an *asset path* (resolved through the
//! AssetSource), not raw path data — so `EmbeddedAssets` below serves these.

use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

macro_rules! icons {
    ($($name:ident => $file:literal),* $(,)?) => {
        $(pub const $name: &str = concat!("icons/", $file);)*

        /// Asset source serving the embedded icon SVGs.
        pub struct EmbeddedAssets;

        impl AssetSource for EmbeddedAssets {
            fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
                Ok(match path {
                    concat!("icons/", "cursor-arrow-rays.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "cursor-arrow-rays.svg")).as_bytes())),
                    concat!("icons/", "link.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "link.svg")).as_bytes())),
                    concat!("icons/", "trash.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "trash.svg")).as_bytes())),
                    concat!("icons/", "circle-stack.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "circle-stack.svg")).as_bytes())),
                    concat!("icons/", "funnel.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "funnel.svg")).as_bytes())),
                    concat!("icons/", "arrows-right-left.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "arrows-right-left.svg")).as_bytes())),
                    concat!("icons/", "sparkles.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "sparkles.svg")).as_bytes())),
                    concat!("icons/", "inbox.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "inbox.svg")).as_bytes())),
                    concat!("icons/", "check-circle.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "check-circle.svg")).as_bytes())),
                    concat!("icons/", "wrench-screwdriver.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "wrench-screwdriver.svg")).as_bytes())),
                    concat!("icons/", "play.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "play.svg")).as_bytes())),
                    concat!("icons/", "command-line.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "command-line.svg")).as_bytes())),
                    concat!("icons/", "cog-6-tooth.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "cog-6-tooth.svg")).as_bytes())),
                    concat!("icons/", "minus.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "minus.svg")).as_bytes())),
                    concat!("icons/", "plus.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "plus.svg")).as_bytes())),
                    // Binary asset (not SVG): the app icon PNG, embedded via app/src/icon.rs.
                    "icon.png" => Some(Cow::Borrowed(crate::icon::APP_ICON_PNG)),
                    concat!("icons/", "folder.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "folder.svg")).as_bytes())),
                    concat!("icons/", "document.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "document.svg")).as_bytes())),
                    concat!("icons/", "lang-javascript.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "lang-javascript.svg")).as_bytes())),
                    concat!("icons/", "lang-python.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "lang-python.svg")).as_bytes())),
                    concat!("icons/", "lang-rust.svg") => Some(Cow::Borrowed(include_str!(concat!("../assets/icons/", "lang-rust.svg")).as_bytes())),
                    _ => None,
                })
            }

            fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
                Ok(vec![])
            }
        }
    };
}

icons! {
    SELECT => "cursor-arrow-rays.svg",
    CONNECT => "link.svg",
    DELETE => "trash.svg",
    SOURCE => "circle-stack.svg",
    FILTER => "funnel.svg",
    TRANSFORM => "arrows-right-left.svg",
    AI => "sparkles.svg",
    SINK => "inbox.svg",
    VALIDATE => "check-circle.svg",
    COMPILE => "wrench-screwdriver.svg",
    RUN => "play.svg",
    OUTPUT => "command-line.svg",
    SETTINGS => "cog-6-tooth.svg",
    MINUS => "minus.svg",
    PLUS => "plus.svg",
    FOLDER => "folder.svg",
    DOCUMENT => "document.svg",
    LANG_JAVASCRIPT => "lang-javascript.svg",
    LANG_PYTHON => "lang-python.svg",
    LANG_RUST => "lang-rust.svg",
}

/// Brand mark for a compile target, or `None` for a target this build has no
/// artwork for (`lang_name` still renders it as text).
pub fn lang_icon(target: &str) -> Option<&'static str> {
    match target {
        "javascript" => Some(LANG_JAVASCRIPT),
        "python" => Some(LANG_PYTHON),
        "rust" => Some(LANG_RUST),
        _ => None,
    }
}

/// Display name of a compile target, spelled as Factory ▸ Compile Target does
/// ("Rust"). Unknown targets pass through unchanged.
pub fn lang_name(target: &str) -> &str {
    match target {
        "javascript" => "JavaScript",
        "python" => "Python",
        "rust" => "Rust",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: &[&str] = &[
        SELECT, CONNECT, DELETE, SOURCE, FILTER, TRANSFORM, AI, SINK, VALIDATE, COMPILE, RUN,
        OUTPUT, SETTINGS, MINUS, PLUS, FOLDER, DOCUMENT, LANG_JAVASCRIPT, LANG_PYTHON, LANG_RUST,
    ];

    /// A const the macro declares but `load` does not serve renders as a blank
    /// chip at runtime, never as a compile error — so pin the two lists together.
    #[test]
    fn every_icon_const_is_served() {
        for icon in ALL {
            let bytes = EmbeddedAssets.load(icon).unwrap();
            assert!(
                bytes.is_some_and(|b| !b.is_empty()),
                "{icon} is declared but EmbeddedAssets does not serve it"
            );
        }
    }

    #[test]
    fn every_compile_target_has_a_brand_mark() {
        for target in datafactory_compilers::SUPPORTED_TARGETS {
            assert!(lang_icon(target).is_some(), "no language icon for '{target}'");
            assert_ne!(lang_name(target), *target, "no display name for '{target}'");
        }
    }

    /// gpui paints an SVG as an alpha mask filled with `text_color`, so artwork
    /// has to be one monochrome path on the 24x24 grid — a multi-color or
    /// rasterized mark would collapse into a blob.
    #[test]
    fn language_marks_are_single_path_24_grid_svgs() {
        for target in datafactory_compilers::SUPPORTED_TARGETS {
            let path = lang_icon(target).unwrap();
            let bytes = EmbeddedAssets.load(path).unwrap().unwrap();
            let svg = std::str::from_utf8(&bytes).unwrap();
            assert!(svg.contains(r#"viewBox="0 0 24 24""#), "{path}: not on the 24 grid");
            assert_eq!(svg.matches("<path").count(), 1, "{path}: not a single path");
            assert!(!svg.contains("<title"), "{path}: carries a <title>");
            assert!(!svg.contains("<image"), "{path}: embeds a raster image");
        }
    }
}

