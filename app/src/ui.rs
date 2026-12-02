//! The GPUI view. Thin rendering layer over `EditorModel`; every graph
//! mutation goes through the canonical format. Positions/pan/zoom are view
//! state only — never written into the graph file.

use crate::actions::*;
use crate::model::*;
use crate::theme::{self as themes, Theme, ThemeId};
use datafactory_format::{NodeId, NodeKind};
use gpui::prelude::*;
use gpui::*;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

/// Corner radius: square in the pixel theme, `rem` radius in base.
fn rad(th: &Theme, rem: f32) -> AbsoluteLength {
    if th.pixel {
        px(0.0).into()
    } else {
        rems(rem).into()
    }
}

pub struct FactoryView {
    pub model: EditorModel,
    focus: FocusHandle,
    pan: (f32, f32),
    zoom: f32,
    drag: Option<Drag>,
    settings_open: bool,
    /// In-app menu bar state (Windows/Linux; macOS uses the native bar).
    /// Indices into `actions::menu_specs()` and the open menu's items.
    menu_open: Option<usize>,
    sub_open: Option<usize>,
    applied_ui_scale: f32,
    /// Grid cell under the cursor (for the snap-target highlight).
    hover_cell: Option<(i64, i64)>,
}

enum Drag {
    Pan { last: Point<Pixels> },
    Move { id: NodeId, grab_dx: f32, grab_dy: f32 },
}

impl FactoryView {
    pub fn new(file: Option<String>, focus: FocusHandle) -> Self {
        let model = match file {
            Some(f) => EditorModel::open(std::path::Path::new(&f))
                .unwrap_or_else(|e| {
                    let mut m = EditorModel::new_empty();
                    m.status = format!("could not open {f}: {e}");
                    m
                }),
            None => EditorModel::new_empty(),
        };
        FactoryView {
            model,
            focus,
            pan: (24.0, 24.0),
            zoom: 1.0,
            drag: None,
            settings_open: false,
            menu_open: None,
            sub_open: None,
            applied_ui_scale: 1.0,
            hover_cell: None,
        }
    }

    pub fn open_file(&mut self, path: PathBuf) {
        match EditorModel::open(&path) {
            Ok(m) => {
                self.model = m;
                self.pan = (24.0, 24.0);
                self.zoom = 1.0;
                self.drag = None;
                self.settings_open = false;
            }
            Err(e) => self.model.status = e,
        }
    }

    /* ---------- actions (menu / keymap / top-bar chips all land here) ---------- */

    fn do_new(&mut self) {
        let p = self.model.path.clone();
        self.model = EditorModel::new_empty();
        self.model.path = p;
        self.model.status = "new factory".to_string();
        self.settings_open = false;
    }

    fn do_save(&mut self) {
        self.model.status = match self.model.save() {
            Ok(()) => format!(
                "saved {}",
                self.model.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
            ),
            Err(e) => e,
        };
    }

    /// Open needs the App-level dialog + spawn, so the root binds `Open`
    /// manually (see render); the File menu dispatches the same action.
    fn open_dialog(this: &Entity<Self>, cx: &mut App) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let this = this.clone();
        let _ = cx.spawn(async move |cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(p) = paths.into_iter().next() {
                    let _ = this.update(cx, |v, cx| {
                        v.open_file(p);
                        cx.notify();
                    });
                }
            }
        });
    }

    fn do_validate(&mut self) {
        self.model.status = match self.model.validate_status() {
            Ok(()) => "valid".to_string(),
            Err(e) => e,
        };
    }

    fn do_compile(&mut self) {
        self.model.show_output = true;
        self.model.status = match self.model.compile() {
            Ok(()) => format!("compiled to {}", self.model.target),
            Err(e) => e,
        };
    }

    fn do_run(&mut self) {
        self.model.show_output = true;
        self.model.status = match self.model.run() {
            Ok(()) => "ran".to_string(),
            Err(e) => e,
        };
    }

    fn do_delete_selected(&mut self) {
        if let Some(id) = self.model.selected.clone() {
            self.model.delete_node(&id);
        }
    }

    fn do_cancel(&mut self) {
        if self.settings_open {
            self.settings_open = false;
        } else if self.menu_open.is_some() {
            self.menu_open = None;
            self.sub_open = None;
        } else {
            self.model.connect_from = None;
            self.model.selected = None;
            self.model.tool = Tool::Select;
        }
    }

    fn do_backspace(&mut self) {
        if let Some(id) = self.model.selected.clone() {
            let mut w = self.model.graph.nodes[&id].word.clone();
            w.pop();
            self.model.set_word(&id, w);
        } else {
            self.model.input.pop();
        }
    }

    fn do_settings(&mut self) {
        self.settings_open = !self.settings_open;
    }

    fn do_ui_zoom_in(&mut self) {
        self.model.ui_scale = step_ui_scale(self.model.ui_scale, true);
    }

    fn do_ui_zoom_out(&mut self) {
        self.model.ui_scale = step_ui_scale(self.model.ui_scale, false);
    }

    fn do_ui_zoom_reset(&mut self) {
        self.model.ui_scale = 1.0;
    }

    fn do_toggle_output(&mut self) {
        self.model.show_output = !self.model.show_output;
    }

    fn do_toggle_inspector(&mut self) {
        self.model.show_inspector = !self.model.show_inspector;
        if !self.model.show_inspector {
            self.settings_open = false;
        }
    }

    fn do_reset_stage_view(&mut self) {
        self.pan = (24.0, 24.0);
        self.zoom = 1.0;
        self.model.status = "stage view reset".to_string();
    }

    fn do_set_target(&mut self, target: &str) {
        self.model.target = target.to_string();
        self.model.status = format!("target: {target}");
    }

    fn do_set_tool(&mut self, tool: Tool) {
        self.model.tool = tool;
    }

    fn do_about(&mut self) {
        self.settings_open = true;
    }

    fn do_set_theme(&mut self, t: ThemeId) {
        self.model.theme = t;
        self.model.status = format!("theme: {}", t.name());
    }

    fn do_set_natural_scroll(&mut self, v: Option<bool>) {
        self.model.natural_scroll = v;
        self.model.status = match v {
            None => format!("natural scrolling: system ({})", if system_natural_scroll() { "on" } else { "off" }),
            Some(true) => "natural scrolling: on".to_string(),
            Some(false) => "natural scrolling: off".to_string(),
        };
    }

    fn do_set_snap(&mut self, on: bool) {
        self.model.snap_to_grid = on;
        self.model.status = format!("snap to grid: {}", if on { "on" } else { "off" });
    }

    /* ---------- event handlers (called via this.update) ---------- */

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, origin: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu_open = None;
        self.sub_open = None;
        let local = (ev.position.x - origin.x, ev.position.y - origin.y);
        let (lx, ly): (f32, f32) = (local.0.into(), local.1.into());
        let (wx, wy) = screen_to_world(lx, ly, self.pan, self.zoom);
        match self.model.tool.clone() {
            Tool::Select => {
                if let Some(id) = hit_machine(&self.model.positions, wx, wy) {
                    self.model.selected = Some(id.clone());
                    let p = self.model.positions[&id];
                    self.drag = Some(Drag::Move {
                        id,
                        grab_dx: wx - p.x,
                        grab_dy: wy - p.y,
                    });
                } else {
                    self.model.selected = None;
                    self.drag = Some(Drag::Pan { last: ev.position });
                }
                self.model.status = String::new();
            }
            Tool::Stamp(kind) => {
                if let Some(id) = hit_machine(&self.model.positions, wx, wy) {
                    // clicked an existing machine: select it instead of stamping
                    self.model.selected = Some(id);
                    self.model.tool = Tool::Select;
                } else {
                    self.model.stamp(kind, wx, wy);
                    // one-shot tool: back to Select so the new machine can be
                    // selected/moved/typed on immediately
                    self.model.tool = Tool::Select;
                }
            }
            Tool::Connect => {
                if let Some((id, is_out)) = hit_port(&self.model.positions, wx, wy) {
                    if is_out {
                        self.model.connect_from = Some(id.clone());
                        self.model.status = format!("connect from {id} — now click an input port");
                    } else if let Some(from) = self.model.connect_from.clone() {
                        match self.model.connect(&from, &id) {
                            Ok(()) => {
                                self.model.connect_from = None;
                                // one-shot tool: back to Select after a successful wire
                                self.model.tool = Tool::Select;
                            }
                            Err(e) => self.model.status = e,
                        }
                    }
                } else if let Some(id) = hit_machine(&self.model.positions, wx, wy) {
                    self.model.connect_from = Some(id.clone());
                    self.model.status = format!("connect from {id} — now click an input port");
                }
            }
            Tool::Delete => {
                if let Some(id) = hit_machine(&self.model.positions, wx, wy) {
                    self.model.delete_node(&id);
                }
            }
        }
        cx.notify();
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, origin: Point<Pixels>, cx: &mut Context<Self>) {
        let local = (ev.position.x - origin.x, ev.position.y - origin.y);
        let (lx, ly): (f32, f32) = (local.0.into(), local.1.into());
        let (wx, wy) = screen_to_world(lx, ly, self.pan, self.zoom);
        // track the hovered grid cell for the snap-target highlight
        let cell = cell_of(wx, wy);
        if self.hover_cell != Some(cell) {
            self.hover_cell = Some(cell);
            if self.drag.is_none() {
                cx.notify();
            }
        }
        match self.drag.take() {
            Some(Drag::Pan { last }) => {
                self.pan = (
                    self.pan.0 + f32::from(ev.position.x - last.x),
                    self.pan.1 + f32::from(ev.position.y - last.y),
                );
                self.drag = Some(Drag::Pan { last: ev.position });
            }
            Some(Drag::Move { id, grab_dx, grab_dy }) => {
                // snap live while dragging when the setting is on
                let mut p = Pos { x: wx - grab_dx, y: wy - grab_dy };
                if self.model.snap_to_grid {
                    p = snap(p);
                }
                self.model.move_node(&id, p);
                self.drag = Some(Drag::Move { id, grab_dx, grab_dy });
            }
            None => return,
        }
        cx.notify();
    }

    fn on_mouse_up(&mut self, _ev: &MouseUpEvent, cx: &mut Context<Self>) {
        if let Some(Drag::Move { id, .. }) = self.drag.take() {
            // snap on release only when the setting is on (live snap already
            // applied during the drag); otherwise free placement
            if self.model.snap_to_grid {
                if let Some(p) = self.model.positions.get(&id).copied() {
                    let s = snap(p);
                    self.model.move_node(&id, s);
                }
            }
        }
        self.drag = None;
        cx.notify();
    }

    fn on_scroll(&mut self, ev: &ScrollWheelEvent, origin: Point<Pixels>, cx: &mut Context<Self>) {
        let delta_y: f32 = match ev.delta {
            ScrollDelta::Lines(p) => p.y * 24.0,
            ScrollDelta::Pixels(p) => p.y.into(),
        };
        // natural scrolling flips the wheel direction (pure fn, unit-tested)
        let new_zoom = wheel_zoom(self.zoom, delta_y, self.model.natural_scroll);
        if (new_zoom - self.zoom).abs() < 1e-6 {
            return;
        }
        let anchor = (
            f32::from(ev.position.x - origin.x),
            f32::from(ev.position.y - origin.y),
        );
        let k = new_zoom / self.zoom;
        self.pan = (
            anchor.0 - (anchor.0 - self.pan.0) * k,
            anchor.1 - (anchor.1 - self.pan.1) * k,
        );
        self.zoom = new_zoom;
        cx.notify();
    }

    /// Printable characters only. Discrete keys (delete/escape/backspace) and
    /// all modifier combos are keymap actions handled on the root element —
    /// see `actions.rs` and the `bind!` block in `render`.
    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        if ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt {
            return;
        }
        if let Some(ch) = &ks.key_char {
            if ch.chars().count() == 1 {
                let c = ch.chars().next().unwrap();
                if let Some(id) = self.model.selected.clone() {
                    let mut w = self.model.graph.nodes[&id].word.clone();
                    w.push(c);
                    self.model.set_word(&id, w);
                } else {
                    self.model.input.push(c);
                }
                cx.notify();
            }
        }
    }

    /* ---------- small builders ---------- */

    fn chip(
        this: &Entity<Self>,
        th: &Theme,
        id: &str,
        label: &str,
        active: bool,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let this = this.clone();
        div()
            .id(ElementId::Name(format!("chip-{id}").into()))
            .px_2()
            .py_1()
            .rounded(rad(th, 0.375))
            .bg(if active { rgba(th.chip_active_bg) } else { rgba(th.chip_bg) })
            .border_1()
            .border_color(if active { rgba(th.accent) } else { rgba(th.border_strong) })
            .text_xs()
            .text_color(rgba(th.text_body))
            .cursor_pointer()
            .hover(|s| s.bg(rgba(th.hover)))
            .on_click(move |_, _, cx| {
                this.update(cx, |v, cx| {
                    action(v, cx);
                    v.menu_open = None;
                    v.sub_open = None;
                    cx.notify();
                });
            })
            .child(label.to_string())
    }

    fn machine_div(&self, id: &NodeId, pos: Pos) -> Div {
        let th = themes::theme(self.model.theme);
        let (lx, ly) = world_to_screen(pos.x, pos.y, self.pan, self.zoom);
        let w = MACHINE_W * self.zoom;
        let h = MACHINE_H * self.zoom;
        let node = &self.model.graph.nodes[id];
        let color = th.kind_color(&node.kind);
        let selected = self.model.selected.as_deref() == Some(id.as_str());
        let connect_from = self.model.connect_from.as_deref() == Some(id.as_str());
        let blocked = matches!(node.kind, NodeKind::Ai)
            && !node
                .contract
                .as_ref()
                .map(|c| c.is_frozen())
                .unwrap_or(false);
        let border_color = if blocked {
            rgba(th.danger)
        } else if selected || connect_from {
            rgba(th.accent_bright)
        } else {
            rgba(th.machine_border)
        };
        let word = if node.word.chars().count() > 16 {
            format!("{}…", node.word.chars().take(15).collect::<String>())
        } else {
            node.word.clone()
        };
        div()
            .absolute()
            .left(px(lx))
            .top(px(ly))
            .w(px(w))
            .h(px(h))
            .rounded(if th.pixel {
                px(0.0)
            } else {
                px((8.0 * self.zoom).max(4.0))
            })
            .bg(rgba(color))
            .border(if selected || connect_from { px(2.0) } else { px(1.5) })
            .border_color(border_color)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .child(
                div()
                    .text_size(px(9.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(th.machine_label))
                    .child(kind_label(&node.kind).to_string()),
            )
            .child(
                div()
                    .text_size(px(8.0))
                    .text_color(rgba(th.machine_word))
                    .child(word),
            )
            .when(blocked, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(1.0))
                        .right(px(2.0))
                        .text_size(px(7.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(th.danger_bright))
                        .child("BLOCKED"),
                )
            })
    }

    /// Hard offset pixel shadow behind a machine tile (pixel theme only).
    fn machine_shadow_div(&self, pos: Pos) -> Div {
        let th = themes::theme(self.model.theme);
        let (lx, ly) = world_to_screen(pos.x, pos.y, self.pan, self.zoom);
        let sh = 4.0 * self.zoom;
        div()
            .absolute()
            .left(px(lx + sh))
            .top(px(ly + sh))
            .w(px(MACHINE_W * self.zoom))
            .h(px(MACHINE_H * self.zoom))
            .rounded(px(0.0))
            .bg(rgba(th.machine_shadow))
    }
}

/// Grid lines at cell corners, with an adaptive step so on-screen spacing stays
/// readable at any zoom (`grid_step`). Shared by both themes (the pixel theme
/// draws them faint under the dots).
fn grid_lines(size: Size<Pixels>, pan: (f32, f32), zoom: f32) -> Vec<((f32, f32), (f32, f32))> {
    let mut lines = Vec::new();
    let w: f32 = size.width.into();
    let h: f32 = size.height.into();
    let sx = grid_step(CELL_W, zoom) as f32;
    let sy = grid_step(CELL_H, zoom) as f32;
    let cw = CELL_W * zoom * sx;
    let ch = CELL_H * zoom * sy;
    let x0 = (-(pan.0 / cw)).floor() as i32;
    let x1 = ((w - pan.0) / cw).ceil() as i32;
    for k in x0..=x1 {
        let x = k as f32 * cw + pan.0;
        lines.push(((x, 0.0), (x, h)));
    }
    let y0 = (-(pan.1 / ch)).floor() as i32;
    let y1 = ((h - pan.1) / ch).ceil() as i32;
    for k in y0..=y1 {
        let y = k as f32 * ch + pan.1;
        lines.push(((0.0, y), (w, y)));
    }
    lines
}

/// Pixel-theme stage backdrop: one small square per grid **corner** (the same
/// intersections the lines and snap use), colored by the deterministic beam
/// field (`themes::pixel_cell_color`) — faint dots plus dithered diagonal beams.
/// Returns screen-space (cx, cy, side, rgba).
fn grid_marks(
    size: Size<Pixels>,
    pan: (f32, f32),
    zoom: f32,
    th: &Theme,
) -> Vec<(f32, f32, f32, u32)> {
    let mut marks = Vec::new();
    let w: f32 = size.width.into();
    let h: f32 = size.height.into();
    let x0 = -(pan.0 / (CELL_W * zoom)).floor() as i64;
    let x1 = ((w - pan.0) / (CELL_W * zoom)).ceil() as i64;
    let y0 = -(pan.1 / (CELL_H * zoom)).floor() as i64;
    let y1 = ((h - pan.1) / (CELL_H * zoom)).ceil() as i64;
    let side = (4.0 * zoom).clamp(2.0, 10.0);
    for k in x0..=x1 {
        for l in y0..=y1 {
            let (wx, wy) = (k as f32 * CELL_W, l as f32 * CELL_H);
            let (sx, sy) = world_to_screen(wx, wy, pan, zoom);
            marks.push((sx, sy, side, themes::pixel_cell_color(th, k, l)));
        }
    }
    marks
}

impl Render for FactoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().clone();
        let stage_origin = Rc::new(Cell::new(point(px(0.0), px(0.0))));

        // UI scale = window rem size. gpui's shorthands are all rem-based, so
        // this scales the chrome (top bar/inspector/status); the stage keeps its
        // own wheel zoom and machine tiles stay in world px.
        if (self.applied_ui_scale - self.model.ui_scale).abs() > 1e-6 {
            window.set_rem_size(px(rem_px(self.model.ui_scale)));
            self.applied_ui_scale = self.model.ui_scale;
        }

        /* ----- single top bar: menus (Win/Linux) | separator | chips ----- */
        let th = themes::theme(self.model.theme);
        let show_menubar = cfg!(not(target_os = "macos"));
        let rem = rem_px(self.model.ui_scale);
        let specs = menu_specs();
        // dropdown top = bar height: py_1 (2x .25rem) + menu button 1.75rem + 1px border
        let menu_h = 2.25 * rem + 1.0;
        let mut topbar = div()
            .id(ElementId::Name("topbar".into()))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .bg(rgba(th.panel))
            .border_b_1()
            .border_color(rgba(th.border));
        if show_menubar {
            for (i, spec) in specs.iter().enumerate() {
                let open = self.menu_open == Some(i);
                let this_mb = this.clone();
                topbar = topbar.child(
                    div()
                        .id(ElementId::Name(format!("menu-{i}").into()))
                        .w(rems(5.0))
                        .px_1()
                        .h(rems(1.75))
                        .flex()
                        .items_center()
                        .rounded(rad(th, 0.125))
                        .bg(if open { rgba(th.chip_active_bg) } else { rgba(th.panel) })
                        .text_xs()
                        .text_color(if open { rgba(th.accent) } else { rgba(th.text_body) })
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(th.hover)))
                        .on_click(move |_, _, cx| {
                            this_mb.update(cx, |v, cx| {
                                v.menu_open = if v.menu_open == Some(i) { None } else { Some(i) };
                                v.sub_open = None;
                                cx.notify();
                            });
                        })
                        .child(spec.name.to_string()),
                );
            }
            // separator between the menus and the chips
            topbar = topbar.child(div().w(px(1.0)).h(rems(1.25)).mx_1().bg(rgba(th.border)));
        }
        // dropdown panels paint last (gpui has no z-index; order is tree order)
        let mut dropdowns: Vec<AnyElement> = Vec::new();
        if let Some(mi) = self.menu_open {
            let x = rem * (0.5 + mi as f32 * 5.25); // px_2 pad + i * (w 5rem + gap .25rem)
            dropdowns.push(self.dropdown_panel(&format!("dd-{mi}"), &specs[mi].items, x, menu_h, &this).into_any_element());
            if let Some(si) = self.sub_open {
                if let Some(SpecItem::Sub { items, .. }) = specs[mi].items.get(si) {
                    dropdowns.push(
                        self.dropdown_panel(&format!("sub-{mi}-{si}"), items, x + rem * 14.0, menu_h, &this)
                            .into_any_element(),
                    );
                }
            }
        }

        /* ----- top-bar chips -----
           New/Open…/Save are NOT duplicated here — they live in the File menu
           with their keystrokes shown. The bar carries what has no menu home or
           is used constantly: graph ops, tools (no keybinds), targets, panels. */
        topbar = topbar
            .child(Self::chip(&this, th, "validate", "Validate", false, |v, _| v.do_validate()))
            .child(Self::chip(&this, th, "compile", "Compile", false, |v, _| v.do_compile()))
            .child(Self::chip(&this, th, "run", "Run", false, |v, _| v.do_run()));

        // tool chips
        let current_tool = self.model.tool.clone();
        topbar = topbar
            .child(Self::chip(&this, th, "tool-select", "Select", current_tool == Tool::Select, |v, _| {
                v.do_set_tool(Tool::Select);
            }))
            .child(Self::chip(&this, th, "tool-src", "Source", current_tool == Tool::Stamp(NodeKind::Source), |v, _| {
                v.do_set_tool(Tool::Stamp(NodeKind::Source));
            }))
            .child(Self::chip(&this, th, "tool-flt", "Filter", current_tool == Tool::Stamp(NodeKind::Filter), |v, _| {
                v.do_set_tool(Tool::Stamp(NodeKind::Filter));
            }))
            .child(Self::chip(&this, th, "tool-trn", "Transform", current_tool == Tool::Stamp(NodeKind::Transform), |v, _| {
                v.do_set_tool(Tool::Stamp(NodeKind::Transform));
            }))
            .child(Self::chip(&this, th, "tool-ai", "AI Node", current_tool == Tool::Stamp(NodeKind::Ai), |v, _| {
                v.do_set_tool(Tool::Stamp(NodeKind::Ai));
            }))
            .child(Self::chip(&this, th, "tool-snk", "Sink", current_tool == Tool::Stamp(NodeKind::Sink), |v, _| {
                v.do_set_tool(Tool::Stamp(NodeKind::Sink));
            }))
            .child(Self::chip(&this, th, "tool-connect", "Connect", current_tool == Tool::Connect, |v, _| {
                v.do_set_tool(Tool::Connect);
            }))
            .child(Self::chip(&this, th, "tool-delete", "Delete", current_tool == Tool::Delete, |v, _| {
                v.do_set_tool(Tool::Delete);
            }));

        // target chips
        for (label, target) in [("JS", "javascript"), ("PY", "python"), ("RS", "rust")] {
            let active = self.model.target == target;
            let target = target.to_string();
            topbar = topbar.child(Self::chip(&this, th, &format!("tgt-{label}"), label, active, move |v, _| {
                v.do_set_target(&target);
            }));
        }

        topbar = topbar.child(Self::chip(&this, th, "output", "Output", self.model.show_output, |v, _| {
            v.do_toggle_output();
        }));

        // UI scale group: UI − · <pct> (click resets) · UI +
        let ui_pct = format!("{:.0}%", self.model.ui_scale * 100.0);
        topbar = topbar
            .child(Self::chip(&this, th, "ui-out", "UI −", false, |v, _| v.do_ui_zoom_out()))
            .child(Self::chip(&this, th, "ui-reset", &ui_pct, self.model.ui_scale != 1.0, |v, _| {
                v.do_ui_zoom_reset();
            }))
            .child(Self::chip(&this, th, "ui-in", "UI +", false, |v, _| v.do_ui_zoom_in()));

        // settings chip
        topbar = topbar.child(Self::chip(&this, th, "settings", "Settings", self.settings_open, |v, _| {
            v.do_settings();
        }));

        /* ----- stage ----- */
        let this_grid = this.clone();
        let origin_grid = stage_origin.clone();
        let grid_canvas = canvas(
            move |bounds, _window, cx| {
                origin_grid.set(bounds.origin);
                let v = this_grid.read(cx);
                let th = themes::theme(v.model.theme);
                // lines in both themes (faint under the dots in pixel theme)
                let lines = grid_lines(bounds.size, v.pan, v.zoom);
                let marks = if th.pixel {
                    grid_marks(bounds.size, v.pan, v.zoom, th)
                } else {
                    Vec::new()
                };
                // snap-target highlight: hovered cell, only when snapping is on
                let hl = if v.model.snap_to_grid { v.hover_cell } else { None };
                (
                    bounds.origin,
                    lines,
                    th.grid,
                    marks,
                    hl,
                    th.accent,
                    v.pan,
                    v.zoom,
                )
            },
            |_bounds, (origin, lines, grid_color, marks, hl, hl_color, pan, zoom), window, _cx| {
                for (a, b) in lines {
                    let mut p = Path::new(point(origin.x + px(a.0), origin.y + px(a.1)));
                    p.line_to(point(origin.x + px(b.0), origin.y + px(b.1)));
                    window.paint_path(p, rgba(grid_color));
                }
                for (mx, my, side, color) in marks {
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(origin.x + px(mx - side / 2.0), origin.y + px(my - side / 2.0)),
                            size: size(px(side), px(side)),
                        },
                        px(0.0),
                        rgba(color),
                        px(0.0),
                        rgba(0),
                        BorderStyle::Solid,
                    ));
                }
                if let Some((cx, cy)) = hl {
                    let (sx, sy) = world_to_screen(cx as f32 * CELL_W, cy as f32 * CELL_H, pan, zoom);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(origin.x + px(sx), origin.y + px(sy)),
                            size: size(px(CELL_W * zoom), px(CELL_H * zoom)),
                        },
                        px(0.0),
                        rgba(0),
                        px(1.5),
                        rgba(hl_color),
                        BorderStyle::Solid,
                    ));
                }
            },
        )
        .absolute()
        .inset_0();

        // pixel theme: a hard offset shadow div behind each machine tile
        let machines: Vec<Div> = self
            .model
            .positions
            .iter()
            .flat_map(|(id, pos)| {
                let mut v = Vec::new();
                if th.pixel {
                    v.push(self.machine_shadow_div(*pos));
                }
                v.push(self.machine_div(id, *pos));
                v
            })
            .collect();

        let this_belts = this.clone();
        let belts_canvas = canvas(
            move |bounds, _window, cx| {
                let v = this_belts.read(cx);
                let th = themes::theme(v.model.theme);
                let mut belts = Vec::new();
                for belt in &v.model.graph.belts {
                    if let (Some(p1), Some(p2)) = (
                        v.model.positions.get(&belt.from.node),
                        v.model.positions.get(&belt.to.node),
                    ) {
                        let w1 = out_port(*p1);
                        let w2 = in_port(*p2);
                        let pts = belt_points(w1, w2);
                        // pixel theme: stepped right-angle belt on an 8-unit grid
                        let pts = if th.pixel {
                            themes::step_polyline(&pts, 8.0)
                        } else {
                            pts
                        };
                        let poly = thick_polyline(&pts, BELT_W);
                        let screen: Vec<(f32, f32)> = poly
                            .iter()
                            .map(|(x, y)| world_to_screen(*x, *y, v.pan, v.zoom))
                            .collect();
                        belts.push(screen);
                    }
                }
                let mut ports = Vec::new();
                for (id, p) in &v.model.positions {
                    let hot = v.model.selected.as_deref() == Some(id.as_str())
                        || v.model.connect_from.as_deref() == Some(id.as_str());
                    let (ox, oy) = world_to_screen(out_port(*p).0, out_port(*p).1, v.pan, v.zoom);
                    let (ix, iy) = world_to_screen(in_port(*p).0, in_port(*p).1, v.pan, v.zoom);
                    ports.push((ox, oy, true, hot));
                    ports.push((ix, iy, false, hot));
                }
                (
                    bounds.origin,
                    belts,
                    th.belt,
                    ports,
                    (th.port_out, th.port_in, th.port_hot, th.port_ring),
                    v.zoom,
                    th.pixel,
                )
            },
            |_bounds, (origin, belts, belt_color, ports, port_colors, zoom, pixel), window, _cx| {
                for poly in belts {
                    if poly.len() < 2 {
                        continue;
                    }
                    let mut path = Path::new(point(origin.x + px(poly[0].0), origin.y + px(poly[0].1)));
                    for p in &poly[1..] {
                        path.line_to(point(origin.x + px(p.0), origin.y + px(p.1)));
                    }
                    path.line_to(point(origin.x + px(poly[0].0), origin.y + px(poly[0].1)));
                    window.paint_path(path, rgba(belt_color));
                }
                let (out_c, in_c, hot_c, ring_c) = port_colors;
                for (x, y, is_out, hot) in ports {
                    let r = (PORT_R * zoom).max(5.0);
                    let cxp = origin.x + px(x);
                    let cyp = origin.y + px(y);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(cxp - px(r), cyp - px(r)),
                            size: size(px(r * 2.0), px(r * 2.0)),
                        },
                        if pixel { px(0.0) } else { px(r) },
                        if hot {
                            rgba(hot_c)
                        } else if is_out {
                            rgba(out_c)
                        } else {
                            rgba(in_c)
                        },
                        px(1.0),
                        rgba(ring_c),
                        BorderStyle::Solid,
                    ));
                }
            },
        )
        .absolute()
        .inset_0();

        let this_down = this.clone();
        let origin_down = stage_origin.clone();
        let this_move = this.clone();
        let origin_move = stage_origin.clone();
        let this_up = this.clone();
        let this_wheel = this.clone();
        let origin_wheel = stage_origin.clone();
        let this_key = this.clone();

        let stage = div()
            .id(ElementId::Name("stage".into()))
            .relative()
            .flex_1()
            .overflow_hidden()
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, move |ev, _window, cx| {
                let origin = origin_down.get();
                this_down.update(cx, |v, cx| v.on_mouse_down(ev, origin, cx));
            })
            .on_mouse_move(move |ev, _window, cx| {
                let origin = origin_move.get();
                this_move.update(cx, |v, cx| v.on_mouse_move(ev, origin, cx));
            })
            .on_mouse_up(MouseButton::Left, move |ev, _window, cx| {
                this_up.update(cx, |v, cx| v.on_mouse_up(ev, cx));
            })
            .on_scroll_wheel(move |ev, _window, cx| {
                let origin = origin_wheel.get();
                this_wheel.update(cx, |v, cx| v.on_scroll(ev, origin, cx));
            })
            .child(grid_canvas)
            .children(machines)
            .child(belts_canvas);

        /* ----- right panel: settings (when open) else inspector ----- */
        let right_panel: AnyElement = if self.settings_open {
            self.settings_panel(&this).into_any_element()
        } else if self.model.show_inspector {
            self.inspector_panel(&this).into_any_element()
        } else {
            div().into_any_element()
        };

        /* ----- status + output ----- */
        let status_bar = div()
            .flex()
            .flex_row()
            .gap_3()
            .px_2()
            .py_1()
            .text_xs()
            .text_color(rgba(th.text_muted))
            .bg(rgba(th.panel_alt))
            .border_t_1()
            .border_color(rgba(th.border_soft))
            .child(format!("{}", self.model.status))
            .child(format!(
                "tool: {} — {}",
                tool_name(&self.model.tool),
                tool_hint(&self.model.tool)
            ))
            .child(format!("target: {}", self.model.target))
            .child(format!("zoom: {:.0}%", self.zoom * 100.0))
            .child(format!("ui: {:.0}%", self.model.ui_scale * 100.0))
            .child(format!("snap: {}", if self.model.snap_to_grid { "on" } else { "off" }))
            .child(format!("run input: {}", self.model.input));

        let output_panel = if self.model.show_output {
            div()
                .h(rems(11.25))
                .w_full()
                .overflow_hidden()
                .border_t_1()
                .border_color(rgba(th.border_soft))
                .bg(rgba(th.panel_deep))
                .p_2()
                .text_xs()
                .text_color(rgba(th.output_text))
                .child(self.model.output.clone())
                .into_any_element()
        } else {
            div().into_any_element()
        };

        // Menus and keymap dispatch these actions; they bubble to the root.
        // Toolbar chips call the same do_* methods directly.
        macro_rules! bind {
            ($root:expr, $act:ty, $method:ident) => {{
                let this = this.clone();
                $root.on_action::<$act>(move |_, _, cx| {
                    this.update(cx, |v: &mut FactoryView, cx: &mut Context<FactoryView>| {
                        v.$method();
                        v.menu_open = None;
                        v.sub_open = None;
                        cx.notify();
                    });
                })
            }};
            ($root:expr, $act:ty, $method:ident, $arg:expr) => {{
                let this = this.clone();
                $root.on_action::<$act>(move |_, _, cx| {
                    this.update(cx, |v: &mut FactoryView, cx: &mut Context<FactoryView>| {
                        v.$method($arg);
                        v.menu_open = None;
                        v.sub_open = None;
                        cx.notify();
                    });
                })
            }};
        }

        let root = div()
            .id(ElementId::Name("root".into()))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgba(th.bg))
            .text_color(rgba(th.text))
            .track_focus(&self.focus)
            .on_key_down(move |ev, _window, cx| {
                this_key.update(cx, |v, cx| v.on_key(ev, cx));
            });
        // Open opens a native path dialog: handle at App level (needs &mut App).
        let root = {
            let this = this.clone();
            root.on_action::<Open>(move |_, _, cx| {
                FactoryView::open_dialog(&this, cx);
            })
        };
        let root = bind!(root, New, do_new);
        let root = bind!(root, Save, do_save);
        let root = bind!(root, DeleteSelected, do_delete_selected);
        let root = bind!(root, Cancel, do_cancel);
        let root = bind!(root, Backspace, do_backspace);
        let root = bind!(root, Settings, do_settings);
        let root = bind!(root, UiZoomIn, do_ui_zoom_in);
        let root = bind!(root, UiZoomOut, do_ui_zoom_out);
        let root = bind!(root, UiZoomReset, do_ui_zoom_reset);
        let root = bind!(root, ToggleOutput, do_toggle_output);
        let root = bind!(root, ToggleInspector, do_toggle_inspector);
        let root = bind!(root, ResetStageView, do_reset_stage_view);
        let root = bind!(root, Validate, do_validate);
        let root = bind!(root, Compile, do_compile);
        let root = bind!(root, Run, do_run);
        let root = bind!(root, TargetJavaScript, do_set_target, "javascript");
        let root = bind!(root, TargetPython, do_set_target, "python");
        let root = bind!(root, TargetRust, do_set_target, "rust");
        let root = bind!(root, ToolSelect, do_set_tool, Tool::Select);
        let root = bind!(root, ToolSource, do_set_tool, Tool::Stamp(NodeKind::Source));
        let root = bind!(root, ToolFilter, do_set_tool, Tool::Stamp(NodeKind::Filter));
        let root = bind!(root, ToolTransform, do_set_tool, Tool::Stamp(NodeKind::Transform));
        let root = bind!(root, ToolAi, do_set_tool, Tool::Stamp(NodeKind::Ai));
        let root = bind!(root, ToolSink, do_set_tool, Tool::Stamp(NodeKind::Sink));
        let root = bind!(root, ToolConnect, do_set_tool, Tool::Connect);
        let root = bind!(root, ToolDelete, do_set_tool, Tool::Delete);
        let root = bind!(root, SetThemeBase, do_set_theme, ThemeId::Base);
        let root = bind!(root, SetThemePixel, do_set_theme, ThemeId::Pixel);
        let root = bind!(root, NaturalScrollSystem, do_set_natural_scroll, None);
        let root = bind!(root, NaturalScrollOn, do_set_natural_scroll, Some(true));
        let root = bind!(root, NaturalScrollOff, do_set_natural_scroll, Some(false));
        let root = bind!(root, SnapToGridOn, do_set_snap, true);
        let root = bind!(root, SnapToGridOff, do_set_snap, false);
        let root = bind!(root, About, do_about);

        let mut root = root;
        root = root
            .child(topbar)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(stage)
                    .child(right_panel),
            )
            .child(output_panel)
            .child(status_bar);
        for d in dropdowns {
            root = root.child(d);
        }
        root
    }
}

fn tool_name(t: &Tool) -> String {
    match t {
        Tool::Select => "select".to_string(),
        Tool::Stamp(k) => format!("stamp {}", kind_label(k).to_lowercase()),
        Tool::Connect => "connect".to_string(),
        Tool::Delete => "delete".to_string(),
    }
}

/// Render a keymap string ("secondary-s", "delete") as a menu shortcut label.
fn key_label(k: &str) -> String {
    let mod_txt = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    if let Some(rest) = k.strip_prefix("secondary-") {
        format!("{mod_txt}+{}", rest.to_uppercase())
    } else {
        match k {
            "delete" => "Del".to_string(),
            "escape" => "Esc".to_string(),
            "backspace" => "Backspace".to_string(),
            other => other.to_string(),
        }
    }
}

/// Short mouse hint for the status bar. Keybinds live in the menu bar, not here.
fn tool_hint(t: &Tool) -> &'static str {
    match t {
        Tool::Select => "click machine to select, drag to move, wheel zooms stage, drag empty space pans",
        Tool::Stamp(_) => "click the grid to stamp a machine — returns to Select",
        Tool::Connect => "click an out-port (or machine), then an in-port — returns to Select after wiring",
        Tool::Delete => "click a machine to delete it",
    }
}

impl FactoryView {
    /// A menu dropdown panel. `make` dispatches the same actions the keymap
    /// and the native (macOS) menu use, so every entry point stays in sync.
    fn dropdown_panel(
        &self,
        id_prefix: &str,
        items: &[SpecItem],
        x: f32,
        top: f32,
        this: &Entity<Self>,
    ) -> Stateful<Div> {
        let th = themes::theme(self.model.theme);
        let mut dd = div()
            .id(ElementId::Name(format!("{id_prefix}").into()))
            .absolute()
            .left(px(x))
            .top(px(top))
            .w(rems(14.0))
            .flex()
            .flex_col()
            .p_1()
            .bg(rgba(th.panel))
            .border_1()
            .border_color(rgba(th.border_strong))
            .rounded(rad(th, 0.375));
        for (j, item) in items.iter().enumerate() {
            match item {
                SpecItem::Sep => {
                    dd = dd.child(div().w_full().h(px(1.0)).my_1().bg(rgba(th.border)));
                }
                SpecItem::Sub { label, .. } => {
                    let open = self.sub_open == Some(j);
                    let this_s = this.clone();
                    dd = dd.child(
                        div()
                            .id(ElementId::Name(format!("{id_prefix}-sub-{j}").into()))
                            .w_full()
                            .h(rems(1.75))
                            .px_2()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .items_center()
                            .rounded(rad(th, 0.125))
                            .bg(if open { rgba(th.chip_active_bg) } else { rgba(th.panel) })
                            .text_xs()
                            .text_color(rgba(th.text_body))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(th.hover)))
                            .on_click(move |_, _, cx| {
                                this_s.update(cx, |v, cx| {
                                    v.sub_open = if v.sub_open == Some(j) { None } else { Some(j) };
                                    cx.notify();
                                });
                            })
                            .child(label.to_string())
                            .child(div().text_xs().text_color(rgba(th.text_faint)).child(">")),
                    );
                }
                SpecItem::Item { label, key, make } => {
                    let make = *make;
                    let keytxt = key.map(key_label).unwrap_or_default();
                    dd = dd.child(
                        div()
                            .id(ElementId::Name(format!("{id_prefix}-item-{j}").into()))
                            .w_full()
                            .h(rems(1.75))
                            .px_2()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .items_center()
                            .rounded(rad(th, 0.125))
                            .text_xs()
                            .text_color(rgba(th.text_body))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(th.hover)))
                            .on_click(move |_, window, cx| {
                                window.dispatch_action(make(), cx);
                            })
                            .child(label.to_string())
                            .child(div().text_xs().text_color(rgba(th.text_faint)).child(keytxt)),
                    );
                }
            }
        }
        dd
    }

    fn section_label(th: &Theme, text: &str) -> Div {
        div()
            .text_xs()
            .font_weight(FontWeight::BOLD)
            .text_color(rgba(th.text_muted))
            .child(text.to_string())
    }

    fn row(children: Vec<AnyElement>) -> Div {
        let mut r = div().flex().flex_row().items_center().gap_1();
        for c in children {
            r = r.child(c);
        }
        r
    }

    /// Settings surface — an in-window panel (not a modal), per the doctrine:
    /// settings never interrupt the canvas. Shown in place of the inspector.
    fn settings_panel(&self, this: &Entity<Self>) -> Div {
        let th = themes::theme(self.model.theme);
        let mut p = div()
            .w(rems(18.75))
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgba(th.panel_alt))
            .border_l_1()
            .border_color(rgba(th.border_soft))
            .overflow_hidden();

        p = p.child(Self::row(vec![
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(th.accent))
                .child("Settings".to_string())
                .into_any_element(),
            Self::chip(this, th, "settings-close", "Close", false, |v, _| v.do_settings())
                .into_any_element(),
        ]));

        // theme (persisted in the sidecar on Save; default is pixel)
        let theme_chips: Vec<AnyElement> = themes::ALL_THEMES
            .iter()
            .map(|t| {
                let t = *t;
                let label = if t == ThemeId::default() {
                    format!("{} (default)", t.name())
                } else {
                    t.name().to_string()
                };
                Self::chip(this, th, &format!("set-theme-{t:?}"), &label, self.model.theme == t, move |v, _| {
                    v.do_set_theme(t);
                })
                .into_any_element()
            })
            .collect();
        p = p
            .child(Self::section_label(th, "Theme"))
            .child(Self::row(theme_chips));

        // natural scrolling: system (default) / on / off
        let scroll_opts: [(Option<bool>, &str); 3] = [
            (None, "System (default)"),
            (Some(true), "On"),
            (Some(false), "Off"),
        ];
        let scroll_chips: Vec<AnyElement> = scroll_opts
            .iter()
            .map(|(v, label)| {
                let v = *v;
                Self::chip(this, th, &format!("set-scroll-{v:?}"), label, self.model.natural_scroll == v, move |vw, _| {
                    vw.do_set_natural_scroll(v);
                })
                .into_any_element()
            })
            .collect();
        p = p
            .child(Self::section_label(th, "Natural scrolling (stage wheel)"))
            .child(Self::row(scroll_chips));

        // snap to grid: off by default (free placement)
        let snap_chips: Vec<AnyElement> = [(false, "Off (default)"), (true, "On")]
            .iter()
            .map(|(v, label)| {
                let v = *v;
                Self::chip(this, th, &format!("set-snap-{v}"), label, self.model.snap_to_grid == v, move |vw, _| {
                    vw.do_set_snap(v);
                })
                .into_any_element()
            })
            .collect();
        p = p
            .child(Self::section_label(th, "Snap to grid (machine placement)"))
            .child(Self::row(snap_chips));

        // UI scale
        let ui_pct = format!("{:.0}%", self.model.ui_scale * 100.0);
        p = p
            .child(Self::section_label(th, "UI scale (chrome; stage zoom is the wheel)"))
            .child(Self::row(vec![
                Self::chip(this, th, "set-ui-out", "−", false, |v, _| v.do_ui_zoom_out())
                    .into_any_element(),
                Self::chip(this, th, "set-ui-reset", &ui_pct, self.model.ui_scale != 1.0, |v, _| {
                    v.do_ui_zoom_reset();
                })
                .into_any_element(),
                Self::chip(this, th, "set-ui-in", "+", false, |v, _| v.do_ui_zoom_in()).into_any_element(),
            ]));

        // compile target
        let targets: Vec<AnyElement> = ["javascript", "python", "rust"]
            .iter()
            .map(|t| {
                Self::chip(this, th, &format!("set-tgt-{t}"), t, &self.model.target == t, {
                    let t = t.to_string();
                    move |v, _| v.do_set_target(&t)
                })
                .into_any_element()
            })
            .collect();
        p = p
            .child(Self::section_label(th, "Compile target"))
            .child(Self::row(targets));

        // panels
        p = p
            .child(Self::section_label(th, "Panels"))
            .child(Self::row(vec![
                Self::chip(this, th, "set-output", "Output", self.model.show_output, |v, _| {
                    v.do_toggle_output();
                })
                .into_any_element(),
                Self::chip(this, th, "set-inspector", "Inspector", self.model.show_inspector, |v, _| {
                    v.do_toggle_inspector();
                })
                .into_any_element(),
            ]))
            .child(Self::row(vec![Self::chip(
                this,
                th,
                "set-stage-reset",
                "Reset stage view",
                false,
                |v, _| v.do_reset_stage_view(),
            )
            .into_any_element()]));

        // about
        let path_txt = self
            .model
            .path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "unsaved".to_string());
        p = p
            .child(Self::section_label(th, "About"))
            .child(
                div()
                    .text_xs()
                    .text_color(rgba(th.text_body))
                    .child("DataFactory 0.1.0 — GPUI desktop host over the canonical graph format.".to_string()),
            )
            .child(div().text_xs().text_color(rgba(th.text_muted)).child(format!("graph: {path_txt}")))
            .child(
                div()
                    .text_xs()
                    .text_color(rgba(th.text_muted))
                    .child("docs: docs/UI.md (doctrine) · docs/FORMAT.md (format) · docs/PLAN.md (roadmap)".to_string()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgba(th.text_faint))
                    .child("shortcuts are shown in the menu bar; open it with Alt".to_string()),
            );
        p
    }

    fn inspector_panel(&self, this: &Entity<Self>) -> Div {
        let th = themes::theme(self.model.theme);
        let mut panel = div()
            .w(rems(18.75))
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgba(th.panel_alt))
            .border_l_1()
            .border_color(rgba(th.border_soft))
            .overflow_hidden();
        match &self.model.selected {
            Some(id) => {
                if let Some(node) = self.model.graph.nodes.get(id) {
                    let blocked = matches!(node.kind, NodeKind::Ai)
                        && !node.contract.as_ref().map(|c| c.is_frozen()).unwrap_or(false);
                    panel = panel
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(th.accent))
                                .child(format!("{} ({})", id, kind_label(&node.kind))),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgba(th.text_dim))
                                .child("word (select + type to edit):"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgba(th.text_word))
                                .child(node.word.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(if blocked { rgba(th.danger_bright) } else { rgba(th.ok) })
                                .child(if blocked {
                                    "BLOCKED: unverified AI node — gate it with `df gate <file> <id> <target>` (CLI), then reopen".to_string()
                                } else {
                                    match &node.contract {
                                        Some(c) if c.is_frozen() => format!(
                                            "frozen v{} · {} test(s) · targets: {}",
                                            c.frozen.as_ref().unwrap().node_version,
                                            c.tests.len(),
                                            c.implementations.iter().map(|i| i.target.clone()).collect::<Vec<_>>().join(", ")
                                        ),
                                        Some(_) => "contract present, not frozen".to_string(),
                                        None => "no contract yet".to_string(),
                                    }
                                }),
                        )
                        .child(Self::chip(this, th, &format!("del-{id}"), "Delete node", false, {
                            let id = id.clone();
                            move |v, _| v.model.delete_node(&id)
                        }));
                }
            }
            None => {
                panel = panel.child(
                    div()
                        .text_xs()
                        .text_color(rgba(th.text_muted))
                        .child("No machine selected. Stamp machines from the top bar, wire them with belts, Save writes the canonical graph (positions live in a sidecar)."),
                );
            }
        }
        panel
    }
}
