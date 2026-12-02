//! The GPUI view. Thin rendering layer over `EditorModel`; every graph
//! mutation goes through the canonical format. Positions/pan/zoom are view
//! state only — never written into the graph file.

use crate::model::*;
use datafactory_format::{NodeId, NodeKind};
use gpui::prelude::*;
use gpui::*;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

pub struct FactoryView {
    pub model: EditorModel,
    focus: FocusHandle,
    pan: (f32, f32),
    zoom: f32,
    drag: Option<Drag>,
    show_output: bool,
    applied_ui_scale: f32,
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
            show_output: false,
            applied_ui_scale: 1.0,
        }
    }

    pub fn open_file(&mut self, path: PathBuf) {
        match EditorModel::open(&path) {
            Ok(m) => {
                self.model = m;
                self.pan = (24.0, 24.0);
                self.zoom = 1.0;
                self.drag = None;
            }
            Err(e) => self.model.status = e,
        }
    }

    /* ---------- event handlers (called via this.update) ---------- */

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, origin: Point<Pixels>, cx: &mut Context<Self>) {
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
                if hit_machine(&self.model.positions, wx, wy).is_none() {
                    self.model.stamp(kind, wx, wy);
                }
            }
            Tool::Connect => {
                if let Some((id, is_out)) = hit_port(&self.model.positions, wx, wy) {
                    if is_out {
                        self.model.connect_from = Some(id.clone());
                        self.model.status = format!("connect from {id} — now click an input port");
                    } else if let Some(from) = self.model.connect_from.clone() {
                        match self.model.connect(&from, &id) {
                            Ok(()) => self.model.connect_from = None,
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
        match self.drag.take() {
            Some(Drag::Pan { last }) => {
                self.pan = (
                    self.pan.0 + f32::from(ev.position.x - last.x),
                    self.pan.1 + f32::from(ev.position.y - last.y),
                );
                self.drag = Some(Drag::Pan { last: ev.position });
            }
            Some(Drag::Move { id, grab_dx, grab_dy }) => {
                let (wx, wy) = screen_to_world(lx, ly, self.pan, self.zoom);
                self.model
                    .move_node(&id, Pos { x: wx - grab_dx, y: wy - grab_dy });
                self.drag = Some(Drag::Move { id, grab_dx, grab_dy });
            }
            None => return,
        }
        cx.notify();
    }

    fn on_mouse_up(&mut self, _ev: &MouseUpEvent, cx: &mut Context<Self>) {
        if let Some(Drag::Move { id, .. }) = self.drag.take() {
            if let Some(p) = self.model.positions.get(&id).copied() {
                let s = snap(p);
                self.model.move_node(&id, s);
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
        let new_zoom = (self.zoom * (1.0 - delta_y * 0.0015)).clamp(0.3, 2.5);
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

    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let modded = ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt;
        if modded && key == "s" {
            self.model.status = match self.model.save() {
                Ok(()) => format!("saved {}", self.model.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()),
                Err(e) => e,
            };
            cx.notify();
            return;
        }
        if modded {
            match key {
                "=" | "+" => self.model.ui_scale = step_ui_scale(self.model.ui_scale, true),
                "-" => self.model.ui_scale = step_ui_scale(self.model.ui_scale, false),
                "0" => self.model.ui_scale = 1.0,
                _ => {}
            }
            cx.notify();
            return;
        }
        match key {
            "escape" => {
                self.model.connect_from = None;
                self.model.selected = None;
                self.model.tool = Tool::Select;
            }
            "delete" => {
                if let Some(id) = self.model.selected.clone() {
                    self.model.delete_node(&id);
                }
            }
            "backspace" => {
                if let Some(id) = self.model.selected.clone() {
                    let mut w = self.model.graph.nodes[&id].word.clone();
                    w.pop();
                    self.model.set_word(&id, w);
                } else {
                    self.model.input.pop();
                }
            }
            _ => {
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
                    }
                }
            }
        }
        cx.notify();
    }

    /* ---------- small builders ---------- */

    fn chip(
        this: &Entity<Self>,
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
            .rounded_md()
            .bg(if active { rgb(0x322a1d) } else { rgb(0x2c2b35) })
            .border_1()
            .border_color(if active { rgb(0xe6a23c) } else { rgb(0x403d4a) })
            .text_xs()
            .text_color(rgb(0xcfcad8))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(0x3a3844)))
            .on_click(move |_, _, cx| {
                this.update(cx, |v, cx| {
                    action(v, cx);
                    cx.notify();
                });
            })
            .child(label.to_string())
    }

    fn machine_div(&self, id: &NodeId, pos: Pos) -> Div {
        let (lx, ly) = world_to_screen(pos.x, pos.y, self.pan, self.zoom);
        let w = MACHINE_W * self.zoom;
        let h = MACHINE_H * self.zoom;
        let node = &self.model.graph.nodes[id];
        let color = kind_color(&node.kind);
        let selected = self.model.selected.as_deref() == Some(id.as_str());
        let connect_from = self.model.connect_from.as_deref() == Some(id.as_str());
        let blocked = matches!(node.kind, NodeKind::Ai)
            && !node
                .contract
                .as_ref()
                .map(|c| c.is_frozen())
                .unwrap_or(false);
        let border_color = if blocked {
            rgb(0xd05b5b)
        } else if selected || connect_from {
            rgb(0xffd27a)
        } else {
            rgb(0x55525e)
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
            .rounded(px((8.0 * self.zoom).max(4.0)))
            .bg(rgb(color))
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
                    .text_color(rgb(0xffffff))
                    .child(kind_label(&node.kind).to_string()),
            )
            .child(
                div()
                    .text_size(px(8.0))
                    .text_color(rgb(0xe8e4da))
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
                        .text_color(rgb(0xff9d9d))
                        .child("BLOCKED"),
                )
            })
    }
}

fn grid_lines(size: Size<Pixels>, pan: (f32, f32), zoom: f32) -> Vec<((f32, f32), (f32, f32))> {
    let mut lines = Vec::new();
    let w: f32 = size.width.into();
    let h: f32 = size.height.into();
    let x0 = -(pan.0 / (CELL_W * zoom)).floor() as i32;
    let x1 = ((w - pan.0) / (CELL_W * zoom)).ceil() as i32;
    for k in x0..=x1 {
        let x = k as f32 * CELL_W * zoom + pan.0;
        lines.push(((x, 0.0), (x, h)));
    }
    let y0 = -(pan.1 / (CELL_H * zoom)).floor() as i32;
    let y1 = ((h - pan.1) / (CELL_H * zoom)).ceil() as i32;
    for k in y0..=y1 {
        let y = k as f32 * CELL_H * zoom + pan.1;
        lines.push(((0.0, y), (w, y)));
    }
    lines
}

impl Render for FactoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().clone();
        let stage_origin = Rc::new(Cell::new(point(px(0.0), px(0.0))));

        // UI scale = window rem size. gpui's shorthands are all rem-based, so
        // this scales the chrome (toolbar/inspector/status); the stage keeps its
        // own wheel zoom and machine tiles stay in world px.
        if (self.applied_ui_scale - self.model.ui_scale).abs() > 1e-6 {
            window.set_rem_size(px(rem_px(self.model.ui_scale)));
            self.applied_ui_scale = self.model.ui_scale;
        }

        /* ----- toolbar ----- */
        let mut toolbar = div()
            .id(ElementId::Name("toolbar".into()))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .bg(rgb(0x201f27))
            .border_b_1()
            .border_color(rgb(0x33313d));

        toolbar = toolbar
            .child(Self::chip(&this, "new", "New", false, |v, _| {
                let p = v.model.path.clone();
                v.model = EditorModel::new_empty();
                v.model.path = p;
                v.model.status = "new factory".to_string();
            }))
            .child({
                let this = this.clone();
                div()
                    .id(ElementId::Name("chip-open".into()))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(0x2c2b35))
                    .border_1()
                    .border_color(rgb(0x403d4a))
                    .text_xs()
                    .text_color(rgb(0xcfcad8))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(0x3a3844)))
                    .on_click(move |_, _window, cx| {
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
                    })
                    .child("Open")
            })
            .child(Self::chip(&this, "save", "Save", false, |v, _| {
                v.model.status = match v.model.save() {
                    Ok(()) => "saved".to_string(),
                    Err(e) => e,
                };
            }))
            .child(Self::chip(&this, "validate", "Validate", false, |v, _| {
                v.model.status = match v.model.validate_status() {
                    Ok(()) => "valid".to_string(),
                    Err(e) => e,
                };
            }))
            .child(Self::chip(&this, "compile", "Compile", false, |v, _| {
                v.show_output = true;
                v.model.status = match v.model.compile() {
                    Ok(()) => format!("compiled to {}", v.model.target),
                    Err(e) => e,
                };
            }))
            .child(Self::chip(&this, "run", "Run", false, |v, _| {
                v.show_output = true;
                v.model.status = match v.model.run() {
                    Ok(()) => "ran".to_string(),
                    Err(e) => e,
                };
            }));

        // tool chips
        let current_tool = self.model.tool.clone();
        toolbar = toolbar
            .child(Self::chip(&this, "tool-select", "Select", current_tool == Tool::Select, |v, _| {
                v.model.tool = Tool::Select;
            }))
            .child(Self::chip(&this, "tool-src", "Source", current_tool == Tool::Stamp(NodeKind::Source), |v, _| {
                v.model.tool = Tool::Stamp(NodeKind::Source);
            }))
            .child(Self::chip(&this, "tool-flt", "Filter", current_tool == Tool::Stamp(NodeKind::Filter), |v, _| {
                v.model.tool = Tool::Stamp(NodeKind::Filter);
            }))
            .child(Self::chip(&this, "tool-trn", "Transform", current_tool == Tool::Stamp(NodeKind::Transform), |v, _| {
                v.model.tool = Tool::Stamp(NodeKind::Transform);
            }))
            .child(Self::chip(&this, "tool-ai", "AI Node", current_tool == Tool::Stamp(NodeKind::Ai), |v, _| {
                v.model.tool = Tool::Stamp(NodeKind::Ai);
            }))
            .child(Self::chip(&this, "tool-snk", "Sink", current_tool == Tool::Stamp(NodeKind::Sink), |v, _| {
                v.model.tool = Tool::Stamp(NodeKind::Sink);
            }))
            .child(Self::chip(&this, "tool-connect", "Connect", current_tool == Tool::Connect, |v, _| {
                v.model.tool = Tool::Connect;
            }))
            .child(Self::chip(&this, "tool-delete", "Delete", current_tool == Tool::Delete, |v, _| {
                v.model.tool = Tool::Delete;
            }));

        // target chips
        for (label, target) in [("JS", "javascript"), ("PY", "python"), ("RS", "rust")] {
            let active = self.model.target == target;
            let target = target.to_string();
            toolbar = toolbar.child(Self::chip(&this, &format!("tgt-{label}"), label, active, move |v, _| {
                v.model.target = target.clone();
            }));
        }

        toolbar = toolbar.child(Self::chip(&this, "output", "Output", self.show_output, |v, _| {
            v.show_output = !v.show_output;
        }));

        // UI scale group: UI − · <pct> (click resets) · UI +
        let ui_pct = format!("{:.0}%", self.model.ui_scale * 100.0);
        toolbar = toolbar
            .child(Self::chip(&this, "ui-out", "UI −", false, |v, _| {
                v.model.ui_scale = step_ui_scale(v.model.ui_scale, false);
            }))
            .child(Self::chip(&this, "ui-reset", &ui_pct, self.model.ui_scale != 1.0, |v, _| {
                v.model.ui_scale = 1.0;
            }))
            .child(Self::chip(&this, "ui-in", "UI +", false, |v, _| {
                v.model.ui_scale = step_ui_scale(v.model.ui_scale, true);
            }));

        /* ----- stage ----- */
        let this_grid = this.clone();
        let origin_grid = stage_origin.clone();
        let grid_canvas = canvas(
            move |bounds, _window, cx| {
                origin_grid.set(bounds.origin);
                let v = this_grid.read(cx);
                (bounds.origin, grid_lines(bounds.size, v.pan, v.zoom))
            },
            |_bounds, (origin, lines), window, _cx| {
                for (a, b) in lines {
                    let mut p = Path::new(point(origin.x + px(a.0), origin.y + px(a.1)));
                    p.line_to(point(origin.x + px(b.0), origin.y + px(b.1)));
                    window.paint_path(p, rgb(0x232230));
                }
            },
        )
        .absolute()
        .inset_0();

        let machines: Vec<Div> = self
            .model
            .positions
            .iter()
            .map(|(id, pos)| self.machine_div(id, *pos))
            .collect();

        let this_belts = this.clone();
        let belts_canvas = canvas(
            move |bounds, _window, cx| {
                let v = this_belts.read(cx);
                let mut belts = Vec::new();
                for belt in &v.model.graph.belts {
                    if let (Some(p1), Some(p2)) = (
                        v.model.positions.get(&belt.from.node),
                        v.model.positions.get(&belt.to.node),
                    ) {
                        let w1 = out_port(*p1);
                        let w2 = in_port(*p2);
                        let poly = thick_polyline(&belt_points(w1, w2), BELT_W);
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
                (bounds.origin, belts, ports, v.zoom)
            },
            |_bounds, (origin, belts, ports, zoom), window, _cx| {
                for poly in belts {
                    if poly.len() < 2 {
                        continue;
                    }
                    let mut path = Path::new(point(origin.x + px(poly[0].0), origin.y + px(poly[0].1)));
                    for p in &poly[1..] {
                        path.line_to(point(origin.x + px(p.0), origin.y + px(p.1)));
                    }
                    path.line_to(point(origin.x + px(poly[0].0), origin.y + px(poly[0].1)));
                    window.paint_path(path, rgb(0xe6a23c));
                }
                for (x, y, is_out, hot) in ports {
                    let r = (PORT_R * zoom).max(5.0);
                    let cxp = origin.x + px(x);
                    let cyp = origin.y + px(y);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(cxp - px(r), cyp - px(r)),
                            size: size(px(r * 2.0), px(r * 2.0)),
                        },
                        px(r),
                        if hot {
                            rgb(0xffd27a)
                        } else if is_out {
                            rgb(0x8fce6f)
                        } else {
                            rgb(0x6fa8ce)
                        },
                        px(1.0),
                        rgb(0x17161d),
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

        /* ----- inspector ----- */
        let inspector = self.inspector_panel(&this);

        /* ----- status + output ----- */
        let status_bar = div()
            .flex()
            .flex_row()
            .gap_3()
            .px_2()
            .py_1()
            .text_xs()
            .text_color(rgb(0x8f8a9c))
            .bg(rgb(0x1b1a21))
            .border_t_1()
            .border_color(rgb(0x2a2833))
            .child(format!("{}", self.model.status))
            .child(format!("tool: {}", tool_name(&self.model.tool)))
            .child(format!("target: {}", self.model.target))
            .child(format!("zoom: {:.0}%", self.zoom * 100.0))
            .child(format!("ui: {:.0}%", self.model.ui_scale * 100.0))
            .child(format!("run input: {}", self.model.input));

        let output_panel = if self.show_output {
            div()
                .h(rems(11.25))
                .w_full()
                .overflow_hidden()
                .border_t_1()
                .border_color(rgb(0x2a2833))
                .bg(rgb(0x14131a))
                .p_2()
                .text_xs()
                .text_color(rgb(0xd9e6c8))
                .child(self.model.output.clone())
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let hint = "stamp: pick a machine tool, click the grid · wire: Connect tool, click out-port then in-port · pan: drag empty space · zoom: wheel · Del: delete selection · typing edits the selected node's word (or the run input when nothing is selected) · Ctrl+S saves · Ctrl +/−/0: UI scale";

        div()
            .id(ElementId::Name("root".into()))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x17161d))
            .text_color(rgb(0xe8e4da))
            .track_focus(&self.focus)
            .on_key_down(move |ev, _window, cx| {
                this_key.update(cx, |v, cx| v.on_key(ev, cx));
            })
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(stage)
                    .child(inspector),
            )
            .child(
                div()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .text_color(rgb(0x6f6a7d))
                    .bg(rgb(0x1b1a21))
                    .child(hint),
            )
            .child(output_panel)
            .child(status_bar)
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

impl FactoryView {
    fn inspector_panel(&self, this: &Entity<Self>) -> Div {
        let mut panel = div()
            .w(rems(18.75))
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgb(0x1b1a21))
            .border_l_1()
            .border_color(rgb(0x2a2833))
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
                                .text_color(rgb(0xe6a23c))
                                .child(format!("{} ({})", id, kind_label(&node.kind))),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0x9a95a8))
                                .child("word (select + type to edit):"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0xffe9c9))
                                .child(node.word.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(if blocked { rgb(0xff9d9d) } else { rgb(0x8fce6f) })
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
                        .child(Self::chip(this, &format!("del-{id}"), "Delete node", false, {
                            let id = id.clone();
                            move |v, _| v.model.delete_node(&id)
                        }));
                }
            }
            None => {
                panel = panel.child(
                    div()
                        .text_xs()
                        .text_color(rgb(0x8f8a9c))
                        .child("No machine selected. Stamp machines from the toolbar, wire them with belts, Save writes the canonical graph (positions live in a sidecar)."),
                );
            }
        }
        panel
    }
}
