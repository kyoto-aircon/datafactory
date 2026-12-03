//! Top-bar icons, embedded into the binary with `include_str!` so no asset
//! files are needed at runtime and rendering is identical on every platform.
//! Artwork: Heroicons v2 solid, 24x24, MIT License (c) Tailwind Labs,
//! https://heroicons.com. No emoji anywhere in the UI.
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
}
