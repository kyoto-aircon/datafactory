//! Themes: pure data, no gpui types, so they are unit-testable headless.
//!
//! Every color in `ui.rs` comes from here — hardcoded `rgb(0x…)` in the view is
//! a bug (see docs/UI.md "Themes"). All tokens are `u32` RGBA (`0xRRGGBBAA`);
//! paint them with `gpui::rgba(token)`.
//!
//! - `Base` — the bare-minimum theme: the prototype-anchored palette, zero
//!   decoration. Reference implementation of every component in its simplest form.
//! - `Pixel` — the DEFAULT theme, inspired by rebased.gitlab.com: near-black
//!   page, hairline-edged square tiles, and a uniform dot/line grid. Square
//!   ports, stepped belts, pixel-shadowed tiles.
//! - `Blueprint` — classic blueprint look: deep blue `#0b3d91` family, white
//!   hairline grid, white machine outlines over pale per-kind fills.
//!
//! Adding a theme = one `ThemeId` variant + one `Theme` constant.

use datafactory_format::NodeKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeId {
    Base,
    Pixel,
    Blueprint,
}

impl Default for ThemeId {
    fn default() -> Self {
        ThemeId::Pixel
    }
}

/// Serde default for the sidecar `theme` field: old sidecars (no theme field)
/// get the default theme, pixel.
pub fn default_theme() -> ThemeId {
    ThemeId::Pixel
}

pub const ALL_THEMES: [ThemeId; 3] = [ThemeId::Base, ThemeId::Pixel, ThemeId::Blueprint];

/// The three font slots themes can declare fonts for (Settings shows a picker
/// per slot; the "Theme fonts" switch decides whether theme or user fonts win).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontSlot {
    /// chrome: menus, chips, tabs, settings, status bar
    Ui,
    /// stage: machine kind labels + words
    Machine,
    /// output panel + text documents
    Mono,
}

impl FontSlot {
    pub fn name(self) -> &'static str {
        match self {
            FontSlot::Ui => "UI / chrome",
            FontSlot::Machine => "Machines",
            FontSlot::Mono => "Output / text",
        }
    }
}

/// Platform mono stack (gpui resolves unknown families via fallback, but these
/// are the real mono faces on each desktop OS).
pub const MONO_FONT: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(windows) {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

/// Generic UI face name; falls back to the platform default if unresolved.
pub const SYSTEM_UI_FONT: &str = "system-ui";

/// Resolve the effective font for a slot: `theme_fonts` ON = the theme-declared
/// font wins; OFF = the user-chosen font takes precedence (theme font as
/// fallback when the user slot is unset/blank).
pub fn resolve_font(th: &Theme, slot: FontSlot, theme_fonts: bool, user: Option<&str>) -> String {
    if theme_fonts {
        return th.font(slot).to_string();
    }
    match user {
        Some(u) if !u.trim().is_empty() => u.trim().to_string(),
        _ => th.font(slot).to_string(),
    }
}

impl ThemeId {
    pub fn name(self) -> &'static str {
        match self {
            ThemeId::Base => "Base",
            ThemeId::Pixel => "Pixel",
            ThemeId::Blueprint => "Blueprint",
        }
    }
}

pub struct Theme {
    pub id: ThemeId,
    /// Pixel-canvas stage style (square ports, stepped belts, shadows).
    pub pixel: bool,
    /* ----- chrome ----- */
    pub bg: u32,            // root background
    pub panel: u32,         // top bar, dropdowns
    pub panel_alt: u32,     // inspector / settings / status bar
    pub panel_deep: u32,    // output panel
    pub border: u32,        // panel edges (strong-ish)
    pub border_soft: u32,   // status/output/panel separators
    pub border_strong: u32, // dropdown outline, chip border
    pub text: u32,          // root default text
    pub text_body: u32,     // chips, dropdown items, about text
    pub text_muted: u32,    // status bar, section labels
    pub text_faint: u32,    // keystroke labels, submenu arrows
    pub text_dim: u32,      // inspector field labels
    pub text_word: u32,     // selected node word
    pub accent: u32,
    pub accent_bright: u32,
    pub chip_bg: u32,
    pub chip_active_bg: u32,
    pub hover: u32,
    /* ----- stage ----- */
    pub grid: u32, // base theme grid lines (pixel theme paints dots instead)
    pub belt: u32,
    pub port_out: u32,
    pub port_in: u32,
    pub port_hot: u32,
    pub port_ring: u32, // port outline = stage bg
    pub danger: u32,
    pub danger_bright: u32,
    pub ok: u32,
    pub machine_border: u32,
    pub machine_label: u32,
    pub machine_word: u32,
    pub machine_shadow: u32, // pixel theme only
    pub output_text: u32,
    /// Per-kind machine colors: source, filter, transform, ai, sink.
    pub kinds: [u32; 5],
    /* ----- fonts (per-slot families; applied via .font_family in ui.rs) ----- */
    pub ui_font: &'static str,      // chrome text
    pub machine_font: &'static str, // stage machine label/word
    pub mono_font: &'static str,    // output panel / text docs
    /* ----- stage grid (one uniform dot colour, every theme) ----- */
    pub dot: u32, // faint grid dot
}

impl Theme {
    pub fn font(&self, slot: FontSlot) -> &'static str {
        match slot {
            FontSlot::Ui => self.ui_font,
            FontSlot::Machine => self.machine_font,
            FontSlot::Mono => self.mono_font,
        }
    }

    pub fn kind_color(&self, kind: &NodeKind) -> u32 {
        match kind {
            NodeKind::Source => self.kinds[0],
            NodeKind::Filter => self.kinds[1],
            NodeKind::Transform => self.kinds[2],
            NodeKind::Ai => self.kinds[3],
            NodeKind::Sink => self.kinds[4],
        }
    }
}

pub fn theme(id: ThemeId) -> &'static Theme {
    match id {
        ThemeId::Base => &BASE,
        ThemeId::Pixel => &PIXEL,
        ThemeId::Blueprint => &BLUEPRINT,
    }
}

/// Base theme — the prototype-anchored palette, bare minimum, zero decoration.
pub static BASE: Theme = Theme {
    id: ThemeId::Base,
    pixel: false,
    bg: 0x17161dff,
    panel: 0x201f27ff,
    panel_alt: 0x1b1a21ff,
    panel_deep: 0x14131aff,
    border: 0x33313dff,
    border_soft: 0x2a2833ff,
    border_strong: 0x403d4aff,
    text: 0xe8e4daff,
    text_body: 0xcfcad8ff,
    text_muted: 0x8f8a9cff,
    text_faint: 0x6f6a7dff,
    text_dim: 0x9a95a8ff,
    text_word: 0xffe9c9ff,
    accent: 0xe6a23cff,
    accent_bright: 0xffd27aff,
    chip_bg: 0x2c2b35ff,
    chip_active_bg: 0x322a1dff,
    hover: 0x3a3844ff,
    grid: 0x232230ff,
    belt: 0xe6a23cff,
    port_out: 0x8fce6fff,
    port_in: 0x6fa8ceff,
    port_hot: 0xffd27aff,
    port_ring: 0x17161dff,
    danger: 0xd05b5bff,
    danger_bright: 0xff9d9dff,
    ok: 0x8fce6fff,
    machine_border: 0x55525eff,
    machine_label: 0xffffffff,
    machine_word: 0xe8e4daff,
    machine_shadow: 0x000000ff,
    output_text: 0xd9e6c8ff,
    kinds: [0x5d8a46ff, 0xa08a2eff, 0xb06a1aff, 0x7a4fa0ff, 0x3e6a7aff],
    ui_font: SYSTEM_UI_FONT,
    machine_font: SYSTEM_UI_FONT,
    mono_font: MONO_FONT,
    dot: 0x232230ff,
};

/// Pixel theme — rebased.gitlab.com-inspired, and the default.
/// Palette sampled from the site's CSS vars (2026-12-03).
pub static PIXEL: Theme = Theme {
    id: ThemeId::Pixel,
    pixel: true,
    bg: 0x050408ff,          // --color-page
    panel: 0x0c0b10ff,       // --color-tile
    panel_alt: 0x131218ff,   // --color-tile-raised
    panel_deep: 0x08070cff,
    border: 0xf7f7f51f,    // --color-tile-edge (stronger)
    border_soft: 0xf7f7f514,
    border_strong: 0x2b2838ff, // --brand-gray-05
    text: 0xf7f7f5ff,        // --gl-color-brand-white-ish
    text_body: 0xd1d0d3ff,   // --brand-gray-01
    text_muted: 0xa2a1a6ff,  // --brand-gray-02
    text_faint: 0x74717aff,  // --brand-gray-03
    text_dim: 0x74717aff,
    text_word: 0xf7f7f5ff,
    accent: 0xfc6d26ff,      // --brand-orange-02
    accent_bright: 0xfca326ff, // --brand-orange-01
    chip_bg: 0x131218ff,
    chip_active_bg: 0xfc6d2626,
    hover: 0x1e1b28ff,
    grid: 0xf7f7f524, // hairline grid under the pixel dots (visible, subtle)
    belt: 0xfca326ff,
    port_out: 0x94c25eff,     // data-viz green-700
    port_in: 0x7992f5ff,      // data-viz blue-600
    port_hot: 0xf2b452ff,
    port_ring: 0x050408ff,
    danger: 0xe24329ff,       // --brand-orange-03
    danger_bright: 0xfcacc5ff, // data-viz magenta-800
    ok: 0x94c25eff,
    machine_border: 0xf7f7f540,
    machine_label: 0xffffffff,
    machine_word: 0xf7f7f5e6,
    machine_shadow: 0x000000aa,
    output_text: 0x93f2efff,  // data-viz aqua-900
    kinds: [
        0x94c25eff, // source  — data-viz green-700
        0xf2b452ff, // filter  — warm amber
        0xe07428ff, // transform — warm orange
        0xa989f5ff, // ai      — --brand-purple-01
        0x32c5d2ff, // sink    — data-viz aqua-700
    ],
    ui_font: MONO_FONT,      // pixel theme chrome is monospace microcopy
    machine_font: MONO_FONT,
    mono_font: MONO_FONT,
    dot: 0x9d99ad66,       // uniform grid dot, ~40% alpha (clearly visible, subtle)
};

/// Blueprint theme — classic blueprint look: deep blue page (#0b3d91 family),
/// white/cyan hairline grid + dots, white machine outlines over pale per-kind
/// fills with deep-blue label text, round ports, smooth bezier belts (not
/// pixel-styled). Pure data like Base/Pixel; selectable in Settings chips and
/// View -> Theme. (docs/UI.md decision log 2026-12-03, item 5)
pub static BLUEPRINT: Theme = Theme {
    id: ThemeId::Blueprint,
    pixel: false,
    bg: 0x0b3d91ff,          // classic blueprint blue
    panel: 0x092c66ff,       // darker blue chrome
    panel_alt: 0x0a3375ff,
    panel_deep: 0x072452ff,
    border: 0xffffff2e,    // white hairlines
    border_soft: 0xffffff1a,
    border_strong: 0xffffff4d,
    text: 0xf4f8ffff,
    text_body: 0xdbe9ffff,
    text_muted: 0xa9c6f2ff,
    text_faint: 0x7fa8ddff,
    text_dim: 0x9dbfebff,
    text_word: 0xffffffff,
    accent: 0xffd166ff,      // warm yellow pops on blue
    accent_bright: 0xffe29aff,
    chip_bg: 0x0f3f97ff,
    chip_active_bg: 0xffd16626,
    hover: 0xffffff14,
    grid: 0xffffff2e,        // white hairline grid
    belt: 0xf5f9ffff,        // near-white belts
    port_out: 0x9fe8ffff,    // cyan
    port_in: 0xffffffff,     // white
    port_hot: 0xffd166ff,
    port_ring: 0x0b3d91ff,   // = bg
    danger: 0xff9d94ff,
    danger_bright: 0xffc9c2ff,
    ok: 0x9fe8ffff,
    machine_border: 0xffffffff, // white machine outlines
    machine_label: 0x0b3d91ff,  // deep blue label on the pale kind fills
    machine_word: 0x123a6bff,
    machine_shadow: 0x062052ff,
    output_text: 0xeaf4ffff,
    kinds: [
        0xa9d6ff, // source  — pale blue
        0xfff3c4ff, // filter  — pale yellow
        0xffd9a8ff, // transform — pale orange
        0xe3ccffff, // ai      — pale lavender (RRGGBBAA, 8 digits)
        0xb8f1e3ff, // sink    — pale mint
    ],
    ui_font: SYSTEM_UI_FONT,
    machine_font: SYSTEM_UI_FONT,
    mono_font: MONO_FONT,
    dot: 0xffffff4d,         // white grid dots
};

/// Quantize a world point to the pixel step grid (used for stepped belts).
pub fn pixel_step(p: (f32, f32), step: f32) -> (f32, f32) {
    ((p.0 / step).round() * step, (p.1 / step).round() * step)
}

/// Turn a smooth polyline into a stepped (right-angle) one: between consecutive
/// quantized points, go horizontal first, then vertical.
pub fn step_polyline(points: &[(f32, f32)], step: f32) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    let mut prev: Option<(f32, f32)> = None;
    for p in points {
        let q = pixel_step(*p, step);
        if let Some(pr) = prev {
            if (q.0 - pr.0).abs() > 1e-6 {
                out.push((q.0, pr.1));
            }
            if (q.1 - pr.1).abs() > 1e-6 {
                out.push(q);
            }
        } else {
            out.push(q);
        }
        prev = Some(q);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_is_the_default_theme() {
        assert_eq!(ThemeId::default(), ThemeId::Pixel);
        assert_eq!(default_theme(), ThemeId::Pixel);
        // sidecar string form
        assert_eq!(serde_json::to_string(&ThemeId::Pixel).unwrap(), "\"pixel\"");
        assert_eq!(serde_json::to_string(&ThemeId::Base).unwrap(), "\"base\"");
        // old sidecars without a theme field get pixel
        let old: serde_json::Value = serde_json::from_str(r#"{"positions":{}}"#).unwrap();
        #[derive(Deserialize)]
        struct V {
            #[serde(default = "default_theme")]
            theme: ThemeId,
        }
        let v: V = serde_json::from_value(old).unwrap();
        assert_eq!(v.theme, ThemeId::Pixel);
    }

    #[test]
    fn themes_have_distinct_look_and_complete_tokens() {
        assert!(!theme(ThemeId::Base).pixel);
        assert!(theme(ThemeId::Pixel).pixel);
        assert_ne!(theme(ThemeId::Base).bg, theme(ThemeId::Pixel).bg);
        assert_eq!(ALL_THEMES.len(), 3);
        assert_eq!(ThemeId::Base.name(), "Base");
        assert_eq!(ThemeId::Pixel.name(), "Pixel");
        assert_eq!(ThemeId::Blueprint.name(), "Blueprint");
        assert!(!theme(ThemeId::Blueprint).pixel, "blueprint is not pixel-styled");
        assert_eq!(
            serde_json::to_string(&ThemeId::Blueprint).unwrap(),
            "\"blueprint\""
        );
        assert_ne!(theme(ThemeId::Blueprint).bg, theme(ThemeId::Pixel).bg);
        assert_ne!(theme(ThemeId::Blueprint).bg, theme(ThemeId::Base).bg);
        assert_eq!(theme(ThemeId::Base).id, ThemeId::Base);
        assert_eq!(theme(ThemeId::Pixel).id, ThemeId::Pixel);
        // every kind color is set in both themes (alpha FF => opaque tile)
        for t in ALL_THEMES {
            let th = theme(t);
            for k in [
                NodeKind::Source,
                NodeKind::Filter,
                NodeKind::Transform,
                NodeKind::Ai,
                NodeKind::Sink,
            ] {
                assert_eq!(th.kind_color(&k) & 0xff, 0xff, "kind color must be opaque");
            }
        }
    }

    #[test]
    fn font_slots_exist_per_theme_and_resolve_theme_vs_user() {
        for t in ALL_THEMES {
            let th = theme(t);
            assert!(!th.font(FontSlot::Ui).is_empty());
            assert!(!th.font(FontSlot::Machine).is_empty());
            assert!(!th.font(FontSlot::Mono).is_empty());
        }
        assert_eq!(FontSlot::Ui.name(), "UI / chrome");
        assert_eq!(FontSlot::Machine.name(), "Machines");
        assert_eq!(FontSlot::Mono.name(), "Output / text");
        let th = theme(ThemeId::Pixel);
        // pixel theme declares the mono stack for chrome
        assert_eq!(th.font(FontSlot::Ui), MONO_FONT);
        // ON: theme fonts win, user font ignored
        assert_eq!(
            resolve_font(th, FontSlot::Ui, true, Some("Comic Sans MS")),
            th.font(FontSlot::Ui)
        );
        // OFF: user font takes precedence; blank/None falls back to theme font
        assert_eq!(
            resolve_font(th, FontSlot::Ui, false, Some("Comic Sans MS")),
            "Comic Sans MS"
        );
        assert_eq!(resolve_font(th, FontSlot::Ui, false, Some("   ")), th.font(FontSlot::Ui));
        assert_eq!(resolve_font(th, FontSlot::Mono, false, None), th.font(FontSlot::Mono));
    }

    #[test]
    fn step_polyline_makes_right_angles() {
        let pts = vec![(0.0, 0.0), (37.0, 11.0), (90.0, 40.0)];
        let stepped = step_polyline(&pts, 8.0);
        assert_eq!(stepped[0], (0.0, 0.0));
        for w in stepped.windows(2) {
            // each segment is axis-aligned
            assert!(
                (w[1].0 - w[0].0).abs() < 1e-6 || (w[1].1 - w[0].1).abs() < 1e-6,
                "segment must be horizontal or vertical: {:?} -> {:?}",
                w[0],
                w[1]
            );
        }
        // endpoints preserved after quantization
        assert_eq!(stepped.last().unwrap().0, 88.0);
        assert_eq!(stepped.last().unwrap().1, 40.0);
        // degenerate input is safe
        assert!(step_polyline(&[], 8.0).is_empty());
        assert_eq!(step_polyline(&[(3.0, 4.0)], 8.0), vec![(0.0, 8.0)]);
    }
}
