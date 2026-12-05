#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
//! DataFactory desktop app — first GUI host over the canonical graph format.
//! See docs/UI.md (design doctrine) and docs/PLAN.md (roadmap, Phase 1).
//!
//! Usage: `datafactory [file-or-folder]` — a file opens as a factory iff it
//! parses as a canonical graph JSON, otherwise as a text document; a folder
//! opens as a project (tree sidebar).

mod actions;
mod feedback;
mod icon;
mod icons;
mod logging;
mod model;
mod textfield;
mod theme;
mod titlebar;
mod ui;
mod updates;

use gpui::*;

fn main() {
    logging::init();
    let file = std::env::args().nth(1);
    Application::new()
        .with_assets(icons::EmbeddedAssets)
        .run(move |cx: &mut App| {
        // Native menu bar + keymap. Menu items show their bound keystroke
        // automatically; chips in the top bar call the same action handlers.
        cx.set_menus(actions::app_menus());
        cx.bind_keys(actions::key_bindings());
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // Linux only (ignored on macOS/Windows): ask the compositor for
                // client-side decorations so the system titlebar goes away.
                window_decorations: Some(WindowDecorations::Client),
                titlebar: Some(TitlebarOptions {
                    title: Some("DataFactory".into()),
                    // macOS: transparent, title-hidden titlebar with full-size
                    // content view; Windows: gpui's hide_title_bar (no caption,
                    // client area over the frame, resize border kept).
                    appears_transparent: true,
                    // macOS only: keep the native traffic lights at 9px/9px.
                    traffic_light_position: Some(point(px(9.0), px(9.0))),
                }),
                ..Default::default()
            },
            move |window, cx| {
                let focus = cx.focus_handle();
                let view = cx.new(|_cx| ui::FactoryView::new(file.clone(), focus.clone()));
                // "check for updates on start-up" toggle (Settings, app-global config)
                ui::FactoryView::check_on_startup(&view, cx);
                window.focus(&focus);
                view
            },
        )
        .expect("failed to open main window");
    });
}
