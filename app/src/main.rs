#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
//! DataFactory desktop app — first GUI host over the canonical graph format.
//! See docs/UI.md (design doctrine) and docs/PLAN.md (roadmap, Phase 1).
//!
//! Usage: `datafactory [file-or-folder]` — a file opens as a factory iff it
//! parses as a canonical graph JSON, otherwise as a text document; a folder
//! opens as a project (tree sidebar).

mod actions;
mod icons;
mod logging;
mod model;
mod theme;
mod ui;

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
                titlebar: Some(TitlebarOptions {
                    title: Some("DataFactory".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                let focus = cx.focus_handle();
                let view = cx.new(|_cx| ui::FactoryView::new(file.clone(), focus.clone()));
                window.focus(&focus);
                view
            },
        )
        .expect("failed to open main window");
    });
}
