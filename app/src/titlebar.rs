//! Custom titlebar — replaces the system titlebar (docs/UI.md "Titlebar").
//!
//! Rendered as the topmost row of `FactoryView`. Left: app name + active doc
//! name. Right: minimize / maximize-restore / close in Windows/Linux order.
//!
//! Drag, per OS (gpui 0.2.2 surface, verified against the crate source): the
//! left/middle strip carries a `WindowControlArea::Drag` hitbox — on Windows
//! that maps to `HTCAPTION` in gpui's `WM_NCHITTEST` handler — and every OS also
//! runs the strip's own mouse-down handler. On Linux that handler calls
//! `Window::start_window_move()`; on macOS gpui 0.2.2 has no programmatic move
//! API (`start_window_move` is a no-op outside Linux), so the documented
//! fallback is double-click → toggle maximize. On Windows neither gpui helper
//! does anything (the native hit-test path is not applied in this app,
//! `start_window_move` is a no-op there, and `zoom()` is
//! `ShowWindowAsync(SW_MAXIMIZE)` only, so it never restores), so the handlers
//! drive the window through Win32 instead — see the `win32` module.
//!
//! All colors come from `theme.rs`; glyphs are painted in code on a `canvas` —
//! no emoji, no icon assets.

use crate::theme::Theme;
use gpui::prelude::*;
use gpui::*;

#[cfg(target_os = "windows")]
use std::ffi::c_void;

/// Titlebar height in rems (chrome scales with UI scale like the top bar).
/// `pub` because `ui.rs` must add it to the top-bar height to place the menu
/// dropdowns below the menu row (the titlebar is the root's first row).
pub const BAR_H: f32 = 2.0;
/// Width of one window-control button, in rems.
const BTN_W: f32 = 2.75;
/// Extra left padding on macOS so the title clears the native traffic lights.
const MAC_PAD: f32 = 5.0;
/// Glyph box size, in rems.
const GLYPH: f32 = 0.8;

/// Win32 window-chrome calls (Windows only), declared here instead of pulling in
/// `windows-sys`: four functions from one library.
///
/// Needed because gpui 0.2.2's Windows backend never delivers the HTCAPTION /
/// HTMAXBUTTON hit-test results for our `WindowControlArea` hitboxes in this
/// app, and its `Window::zoom()` is `ShowWindowAsync(SW_MAXIMIZE)`-only — it
/// cannot restore. So the titlebar starts its own caption drag and owns the
/// maximize/restore toggle.
#[cfg(target_os = "windows")]
mod win32 {
    use std::ffi::c_void;

    /// Non-client left press: tells the OS a caption press happened here.
    pub const WM_NCLBUTTONDOWN: u32 = 0x00A1;
    /// Hit-test code "the press was on the caption".
    pub const HTCAPTION: usize = 2;
    /// `ShowWindowAsync` commands.
    pub const SW_MAXIMIZE: i32 = 3;
    pub const SW_RESTORE: i32 = 9;

    #[link(name = "user32")]
    extern "system" {
        pub fn ReleaseCapture() -> i32;
        pub fn SendMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
        pub fn ShowWindowAsync(hwnd: *mut c_void, cmd: i32) -> i32;
        pub fn IsZoomed(hwnd: *mut c_void) -> i32;
    }
}

/// Native `HWND` behind a gpui window (`gpui::Window: HasWindowHandle`).
#[cfg(target_os = "windows")]
fn hwnd(window: &Window) -> Option<*mut c_void> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    // Called as a trait method on purpose: `Window` also has an inherent
    // `window_handle()` that returns gpui's own `AnyWindowHandle`.
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as *mut c_void),
        _ => None,
    }
}

/// Start a native window move (caption drag) on Windows.
#[cfg(target_os = "windows")]
fn start_drag(window: &Window) {
    if let Some(hwnd) = hwnd(window) {
        // The same two calls the OS makes for a caption press: drop the current
        // mouse capture, then ask for a non-client caption press on our HWND.
        unsafe {
            win32::ReleaseCapture();
            win32::SendMessageW(hwnd, win32::WM_NCLBUTTONDOWN, win32::HTCAPTION, 0);
        }
    }
}

/// Toggle maximize/restore on Windows and repaint, so the glyph follows
/// `Window::is_maximized()`. (`Window::zoom_window()` only ever maximizes
/// there; `&mut App` has no `notify()`, so the window refreshes itself.)
#[cfg(target_os = "windows")]
fn toggle_zoom(window: &mut Window) {
    let Some(hwnd) = hwnd(window) else {
        window.zoom_window();
        return;
    };
    let cmd = unsafe {
        if win32::IsZoomed(hwnd) != 0 {
            win32::SW_RESTORE
        } else {
            win32::SW_MAXIMIZE
        }
    };
    unsafe { win32::ShowWindowAsync(hwnd, cmd) };
    // The OS — not gpui — changed the window state, so ask for a redraw.
    window.refresh();
}

/// Render the custom titlebar row. `doc` is the active document's display name
/// (with a trailing " *" when dirty); `maximized` switches the middle glyph
/// between maximize and restore. When `update_version` is `Some`, an "Update"
/// button appears to the LEFT of the window controls; clicking it fires
/// `on_update` (the view prompts to save unsaved files first — if the user
/// doesn't save, the update cancels).
pub fn render(
    th: &Theme,
    doc: &str,
    maximized: bool,
    update_version: Option<String>,
    on_update: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let drag = div()
        .id(ElementId::Name("titlebar-drag".into()))
        .flex_1()
        .h_full()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_2()
        .when(cfg!(target_os = "macos"), |d| d.pl(rems(MAC_PAD)))
        // Windows: this hitbox is HTCAPTION in gpui's hit test — harmless when
        // that path is skipped, since the mouse-down handler below starts the
        // same native drag itself. No-op on macOS and Linux.
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |ev, window, _cx| {
            if ev.click_count >= 2 {
                // Cross-platform fallback (the only maximize gesture on macOS):
                // double-click the titlebar toggles maximize/restore.
                #[cfg(target_os = "windows")]
                toggle_zoom(window);
                #[cfg(not(target_os = "windows"))]
                window.zoom_window();
            } else {
                // Linux (Wayland/X11): hand the move to the compositor.
                // Windows: drive the caption drag ourselves (gpui's HTCAPTION
                // hit test is not applied in this app and `start_window_move`
                // is a no-op there). No-op on macOS.
                #[cfg(target_os = "windows")]
                start_drag(window);
                #[cfg(not(target_os = "windows"))]
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |ev, window, _cx| {
            // Wayland: native window menu. No-op elsewhere.
            window.show_window_menu(ev.position);
        })
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgba(th.text_body))
                .child("DataFactory"),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgba(th.text_muted))
                .overflow_hidden()
                .text_ellipsis()
                .child(format!("— {doc}")),
        );

    let mut bar = div()
        .id(ElementId::Name("titlebar".into()))
        .flex()
        .flex_row()
        .w_full()
        .h(rems(BAR_H))
        .bg(rgba(th.panel))
        .border_b_1()
        .border_color(rgba(th.border))
        .child(drag);
    if let Some(v) = update_version {
        bar = bar.child(update_button(th, &format!("Update {v}"), on_update));
    }
    bar
        .child(ctrl_button(
            "tb-min",
            WindowControlArea::Min,
            Glyph::Min,
            rgba(th.text_muted),
            rgba(th.hover),
            |_ev, window, _cx| window.minimize_window(),
        ))
        .child(ctrl_button(
            "tb-max",
            WindowControlArea::Max,
            if maximized { Glyph::Restore } else { Glyph::Max },
            rgba(th.text_muted),
            rgba(th.hover),
            |_ev, window, _cx| {
                // Windows: the HTMAXBUTTON hit box is not reached in this app
                // and `zoom_window()` never restores there, so the toggle is
                // Win32 (`IsZoomed` → SW_RESTORE / SW_MAXIMIZE).
                #[cfg(target_os = "windows")]
                toggle_zoom(window);
                // macOS/Linux: gpui's `zoom()` toggles natively.
                #[cfg(not(target_os = "windows"))]
                window.zoom_window();
            },
        ))
        .child(ctrl_button(
            "tb-close",
            WindowControlArea::Close,
            Glyph::Close,
            rgba(th.text),
            rgba(th.danger),
            |_ev, window, _cx| window.remove_window(),
        ))
}

/// The update button: labeled text (not a canvas glyph) in the accent color,
/// sitting left of the minimize button. Plain client area — no
/// `window_control_area`, so the click always reaches our handler.
fn update_button(
    th: &Theme,
    label: &str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name("tb-update".into()))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .px_2()
        .cursor_pointer()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(th.accent_bright))
        .hover(|s| s.bg(rgba(th.chip_active_bg)))
        .on_click(move |ev, window, cx| on_click(ev, window, cx))
        .child(label.to_string())
}

/// One window-control button: square hit area, hover bg, canvas-drawn glyph.
///
/// The `area` hitbox makes the button a native platform control where gpui
/// applies it — on Windows HTMINBUTTON/HTMAXBUTTON/HTCLOSE in gpui's
/// `WM_NCHITTEST` handler. That path is not reached in this app, so each
/// button's `on_click` handler is what actually fires: on Windows
/// `minimize_window` / a Win32 maximize-restore toggle (gpui's `zoom()` there is
/// SW_MAXIMIZE-only and never restores) / `remove_window` — all still correct if
/// the native hit test ever does take over. On macOS and Linux the hit-test
/// callback is a no-op, the buttons stay client area, and the `on_click`
/// handlers run (`minimize_window` / `zoom_window`, which do toggle there, /
/// `remove_window`).
fn ctrl_button(
    id: &'static str,
    area: WindowControlArea,
    glyph: Glyph,
    glyph_color: Rgba,
    hover_bg: Rgba,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .w(rems(BTN_W))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .window_control_area(area)
        .hover(|s| s.bg(hover_bg))
        .on_click(move |ev, window, cx| on_click(ev, window, cx))
        .child(
            canvas(
                move |_bounds, _window, _cx| (glyph, glyph_color),
                |bounds, (glyph, color), window, _cx| paint_glyph(window, bounds, glyph, color),
            )
            .size(rems(GLYPH)),
        )
}

#[derive(Clone, Copy, PartialEq)]
enum Glyph {
    Min,
    Max,
    Restore,
    Close,
}

/// A filled bar from `a` to `b` with the given thickness (works for diagonals).
fn seg_path(a: (f32, f32), b: (f32, f32), t: f32) -> Path<Pixels> {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = (dx * dx + dy * dy).sqrt().max(1e-6);
    let nx = -dy / len * t / 2.0;
    let ny = dx / len * t / 2.0;
    let mut p = Path::new(point(px(a.0 + nx), px(a.1 + ny)));
    p.line_to(point(px(b.0 + nx), px(b.1 + ny)));
    p.line_to(point(px(b.0 - nx), px(b.1 - ny)));
    p.line_to(point(px(a.0 - nx), px(a.1 - ny)));
    p.line_to(point(px(a.0 + nx), px(a.1 + ny)));
    p
}

/// Paint a window-control glyph inside `bounds` (fractions of the box).
fn paint_glyph(window: &mut Window, bounds: Bounds<Pixels>, glyph: Glyph, color: Rgba) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let t = (w.min(h) * 0.14).max(1.2);
    let c = |x: f32, y: f32| (ox + x * w, oy + y * h);
    let mut segs: Vec<((f32, f32), (f32, f32))> = Vec::new();
    match glyph {
        Glyph::Min => {
            let (x0, y) = c(0.15, 0.5);
            let (x1, _) = c(0.85, 0.5);
            segs.push(((x0, y), (x1, y)));
        }
        Glyph::Max => {
            let (x0, y0) = c(0.18, 0.18);
            let (x1, y1) = c(0.82, 0.82);
            segs.extend([
                ((x0, y0), (x1, y0)),
                ((x1, y0), (x1, y1)),
                ((x1, y1), (x0, y1)),
                ((x0, y1), (x0, y0)),
            ]);
        }
        Glyph::Restore => {
            // back square (top-right): only its top and right edges, so the
            // lines never cross the front square's interior
            let (bx0, by0) = c(0.32, 0.14);
            let (bx1, by1) = c(0.86, 0.68);
            segs.extend([((bx0, by0), (bx1, by0)), ((bx1, by0), (bx1, by1))]);
            // front square (bottom-left): full outline
            let (fx0, fy0) = c(0.14, 0.32);
            let (fx1, fy1) = c(0.68, 0.86);
            segs.extend([
                ((fx0, fy0), (fx1, fy0)),
                ((fx1, fy0), (fx1, fy1)),
                ((fx1, fy1), (fx0, fy1)),
                ((fx0, fy1), (fx0, fy0)),
            ]);
        }
        Glyph::Close => {
            let (x0, y0) = c(0.2, 0.2);
            let (x1, y1) = c(0.8, 0.8);
            segs.push(((x0, y0), (x1, y1)));
            segs.push(((x1, y0), (x0, y1)));
        }
    }
    for (a, b) in segs {
        window.paint_path(seg_path(a, b, t), color);
    }
}
