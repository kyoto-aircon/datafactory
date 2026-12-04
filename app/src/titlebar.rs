//! Custom titlebar — replaces the system titlebar (docs/UI.md "Titlebar").
//!
//! Rendered as the topmost row of `FactoryView`. Left: app name + active doc
//! name. Right: minimize / maximize-restore / close in Windows/Linux order.
//!
//! Drag, per OS (gpui 0.2.2 surface, verified against the crate source, and on
//! Windows measured on the live window's `WM_NCHITTEST` answers): the
//! left/middle strip carries a `WindowControlArea::Drag` hitbox — on Windows
//! that maps to `HTCAPTION` in gpui's `WM_NCHITTEST` handler — and every OS also
//! runs the strip's own mouse-down handler. On Linux that handler calls
//! `Window::start_window_move()`; on macOS gpui 0.2.2 has no programmatic move
//! API (`start_window_move` is a no-op outside Linux), so the documented
//! fallback is double-click → toggle maximize. On Windows `start_window_move`
//! is a no-op, `zoom()` is `ShowWindowAsync(SW_MAXIMIZE)` only (it never
//! restores), and the HTCAPTION press the OS sends for the strip is swallowed
//! by the input dispatch, so the handler starts the caption drag itself and
//! owns the maximize/restore toggle — see the `win32` module.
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
/// `windows-sys`: the handful of user32 entry points the titlebar needs.
///
/// gpui 0.2.2's `Window::zoom()` on Windows is `ShowWindowAsync(SW_MAXIMIZE)`
/// — it cannot restore — and `start_window_move()` is a no-op there, so the
/// titlebar starts its own caption drag and owns the maximize/restore toggle.
/// It also re-asserts the maximized rectangle after a drag, which needs the
/// monitor/work-area and DPI metrics below (see `fill_work_area_if_maximized`).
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
    /// `MonitorFromWindow` flag: nearest monitor when the window is off-monitor.
    pub const MONITOR_DEFAULTTONEAREST: u32 = 2;
    /// `GetSystemMetricsForDpi` indices for the resize border (`SM_CXPADDEDBORDER`
    /// is the extra padding Windows adds outside it).
    pub const SM_CXSIZEFRAME: i32 = 32;
    pub const SM_CYSIZEFRAME: i32 = 33;
    pub const SM_CXPADDEDBORDER: i32 = 92;
    /// `SetWindowPos` flags: keep the z-order and the input focus, and let the
    /// window recalculate its non-client area (gpui owns it via `WM_NCCALCSIZE`).
    pub const SWP_NOZORDER: u32 = 0x0004;
    pub const SWP_NOACTIVATE: u32 = 0x0010;
    pub const SWP_FRAMECHANGED: u32 = 0x0020;

    #[repr(C)]
    pub struct POINT {
        pub x: i32,
        pub y: i32,
    }

    #[repr(C)]
    pub struct RECT {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    /// `MONITORINFO` (the `MONITORINFOEXW` tail is not needed here, and
    /// `cbSize` selects the shape the OS fills in).
    #[repr(C)]
    pub struct MONITORINFO {
        pub cb_size: u32,
        pub rc_monitor: RECT,
        pub rc_work: RECT,
        pub dw_flags: u32,
    }

    /// `LPARAM` for the two coordinates of a mouse message: each is a signed
    /// 16-bit screen coordinate packed low/high (screen coordinates are negative
    /// on monitors left of or above the primary one).
    pub fn make_lparam(x: i32, y: i32) -> isize {
        (((y as i16 as u16) as isize) << 16) | ((x as i16 as u16) as isize)
    }

    #[link(name = "user32")]
    extern "system" {
        pub fn ReleaseCapture() -> i32;
        pub fn SendMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
        pub fn ShowWindowAsync(hwnd: *mut c_void, cmd: i32) -> i32;
        pub fn IsZoomed(hwnd: *mut c_void) -> i32;
        pub fn GetCursorPos(point: *mut POINT) -> i32;
        pub fn MonitorFromWindow(hwnd: *mut c_void, flags: u32) -> *mut c_void;
        pub fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MONITORINFO) -> i32;
        pub fn GetWindowRect(hwnd: *mut c_void, rect: *mut RECT) -> i32;
        pub fn GetClientRect(hwnd: *mut c_void, rect: *mut RECT) -> i32;
        pub fn GetDpiForWindow(hwnd: *mut c_void) -> u32;
        pub fn GetSystemMetricsForDpi(index: i32, dpi: u32) -> i32;
        pub fn SetWindowPos(
            hwnd: *mut c_void,
            insert_after: *mut c_void,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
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

/// Start a native window move (caption drag) on Windows; returns the `HWND` when
/// the gesture left the window maximized, which the caller then has to fit to its
/// work area (see `fill_work_area_if_maximized`).
///
/// These are the two calls the OS itself makes for a press on a real caption:
/// drop the current mouse capture, then a non-client caption press. The press
/// point goes in `lParam` as screen pixels (`MAKELPARAM`), exactly as Windows
/// sends it — that is the anchor the OS drags, snaps and restores against, and
/// passing 0 there (as this did until issue #30) anchored every drag at the
/// top-left corner of the desktop instead of at the pointer.
#[cfg(target_os = "windows")]
fn start_drag(window: &Window) -> Option<*mut c_void> {
    let hwnd = hwnd(window)?;
    unsafe {
        // The same two calls the OS makes for a caption press: drop the current
        // mouse capture, then ask for a non-client caption press on our HWND.
        win32::ReleaseCapture();
        let mut point = win32::POINT { x: 0, y: 0 };
        // The pointer is on the strip right now: this is the press position.
        win32::GetCursorPos(&mut point);
        win32::SendMessageW(
            hwnd,
            win32::WM_NCLBUTTONDOWN,
            win32::HTCAPTION,
            win32::make_lparam(point.x, point.y),
        );
        // This returns when the OS modal move loop ends, so a snap-to-the-top
        // that maximized the window can be reported to the caller.
        if win32::IsZoomed(hwnd) != 0 {
            Some(hwnd)
        } else {
            None
        }
    }
}

/// Whether gpui's idea of the window's size is behind the window itself.
///
/// gpui learns a new size in its resize callback, and that callback is dropped
/// when the resize arrives inside the input dispatch the drag ends in, so right
/// after a gesture that maximized the window this normally says `true`. Compared
/// in physical pixels (gpui's viewport is logical, the client area is physical).
#[cfg(target_os = "windows")]
fn gpui_missed_resize(window: &Window) -> bool {
    let Some(hwnd) = hwnd(window) else {
        return false;
    };
    let mut client: win32::RECT = unsafe { std::mem::zeroed() };
    if unsafe { win32::GetClientRect(hwnd, &mut client) } == 0 {
        return false;
    }
    let viewport = window.viewport_size();
    let scale = window.scale_factor();
    // One pixel of slack for the logical/physical round trip.
    (f32::from(viewport.width) * scale - (client.right - client.left) as f32).abs() > 1.0
        || (f32::from(viewport.height) * scale - (client.bottom - client.top) as f32).abs() > 1.0
}

/// If `hwnd` is maximized, put it on the work area of the monitor it is on,
/// outdented by the frame thickness the way Windows sizes a maximized window,
/// and make gpui re-measure the window.
///
/// All values are physical pixels (this process is per-monitor DPI aware), so
/// the result is right on any monitor at any scaling: the work area and the frame
/// metrics both come from the window's own DPI.
///
/// Needed because a drag that the OS ends by maximizing can leave the window
/// logically maximized (`IsZoomed`) yet still sized and positioned as its old
/// windowed rectangle at the work-area origin — the "quarter size in the
/// top-left quadrant" of issue #30. Windows re-applies the maximized rectangle
/// when such a window is next activated (which is why Alt-Tab used to "fix" it);
/// this does the same thing at the end of the gesture.
///
/// `gpui_missed_resize` is only consulted when the rectangle is already right:
/// then the window still has to be resized by a pixel and back, because the
/// `WM_SIZE` that moved it may have been the one gpui dropped, and a window that
/// is the right size drawing its old, smaller layout is the same bug.
#[cfg(target_os = "windows")]
fn fill_work_area_if_maximized(hwnd: *mut c_void, gpui_missed_resize: bool) {
    unsafe {
        if win32::IsZoomed(hwnd) == 0 {
            return;
        }
        let monitor = win32::MonitorFromWindow(hwnd, win32::MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return;
        }
        let mut info: win32::MONITORINFO = std::mem::zeroed();
        info.cb_size = std::mem::size_of::<win32::MONITORINFO>() as u32;
        if win32::GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
        let dpi = win32::GetDpiForWindow(hwnd);
        let padding = win32::GetSystemMetricsForDpi(win32::SM_CXPADDEDBORDER, dpi);
        let frame_x = win32::GetSystemMetricsForDpi(win32::SM_CXSIZEFRAME, dpi) + padding;
        let frame_y = win32::GetSystemMetricsForDpi(win32::SM_CYSIZEFRAME, dpi) + padding;
        // A maximized window is outdented past the work area on all four edges,
        // so that its client area is exactly the work area.
        let want = win32::RECT {
            left: info.rc_work.left - frame_x,
            top: info.rc_work.top - frame_y,
            right: info.rc_work.right + frame_x,
            bottom: info.rc_work.bottom + frame_y,
        };
        let width = want.right - want.left;
        let height = want.bottom - want.top;
        let flags = win32::SWP_NOZORDER | win32::SWP_NOACTIVATE | win32::SWP_FRAMECHANGED;
        let mut now: win32::RECT = std::mem::zeroed();
        if win32::GetWindowRect(hwnd, &mut now) == 0 {
            return;
        }
        // One pixel of slack: the OS rounds its own outdent per DPI.
        let near = |a: i32, b: i32| (a - b).abs() <= 1;
        let placed = near(now.left, want.left)
            && near(now.top, want.top)
            && near(now.right, want.right)
            && near(now.bottom, want.bottom);
        let no_zorder = std::ptr::null_mut();
        if !placed {
            win32::SetWindowPos(hwnd, no_zorder, want.left, want.top, width, height, flags);
        } else if gpui_missed_resize {
            win32::SetWindowPos(hwnd, no_zorder, want.left, want.top, width - 1, height, flags);
            win32::SetWindowPos(hwnd, no_zorder, want.left, want.top, width, height, flags);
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
        // Windows: this hitbox is HTCAPTION in gpui's hit test (measured), but
        // gpui swallows that caption press on dispatch, so the mouse-down handler
        // below is what actually starts the native drag. No-op on macOS/Linux.
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |ev, window, cx| {
            if ev.click_count >= 2 {
                // Cross-platform fallback (the only maximize gesture on macOS):
                // double-click the titlebar toggles maximize/restore.
                #[cfg(target_os = "windows")]
                toggle_zoom(window);
                #[cfg(not(target_os = "windows"))]
                window.zoom_window();
            } else {
                // Linux (Wayland/X11): hand the move to the compositor.
                // Windows: start the caption drag ourselves — gpui's HTCAPTION
                // press is swallowed by the input dispatch and
                // `start_window_move` is a no-op there. No-op on macOS.
                #[cfg(target_os = "windows")]
                if let Some(hwnd) = start_drag(window) {
                    // The gesture ended maximized, so its client area must be the
                    // work area of the monitor it is on (issue #30: an Aero snap
                    // to the top could leave it windowed-sized at the top-left).
                    // Checked and repaired from a spawned task, not here: the
                    // resize sends `WM_SIZE`, and arriving inside this mouse-down
                    // dispatch that resize is dropped — gpui's resize callback
                    // re-enters the window it is already updating — so done here
                    // the window would end up the right size with the UI still
                    // laid out at the old one.
                    let missed_resize = gpui_missed_resize(window);
                    let hwnd = hwnd as usize;
                    cx.spawn(async move |_cx| {
                        fill_work_area_if_maximized(hwnd as *mut c_void, missed_resize);
                    })
                    .detach();
                }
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
                // Windows: `zoom_window()` there is `SW_MAXIMIZE`-only and never
                // restores, so the toggle is Win32 (`IsZoomed` → SW_RESTORE /
                // SW_MAXIMIZE).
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
/// The `area` hitbox makes the button a native platform control — on Windows
/// HTMINBUTTON/HTMAXBUTTON/HTCLOSE in gpui's `WM_NCHITTEST` handler (measured on
/// the live window). Each button also carries an `on_click` handler, which is
/// what actually runs: on Windows `minimize_window` / a Win32 maximize-restore
/// toggle (gpui's `zoom()` there is SW_MAXIMIZE-only and never restores) /
/// `remove_window`. On macOS and Linux the hit-test callback is a no-op, the
/// buttons stay client area, and the `on_click` handlers run
/// (`minimize_window` / `zoom_window`, which do toggle there, / `remove_window`).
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
