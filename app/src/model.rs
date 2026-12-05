//! Editor model: pure logic with no gpui types, so it is unit-testable headless.
//!
//! All graph semantics come from `datafactory-format` (the canonical layer).
//! Machine positions are view state: they are kept OUT of the canonical graph
//! and persisted in a sidecar `<file>.view.json`, which is interface-local and
//! disposable — the format invariant "no rendering state in the format" holds.

use crate::theme::{FontSlot, ThemeId, default_theme};
use datafactory_format::{Graph, Node, NodeId, NodeKind, PortRef};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const CELL_W: f32 = 120.0;
/// Square cells (issue #40): a grid square is as tall as it is wide, so the
/// stage grid reads as squares at any zoom and a "cell centre" snap target is
/// one point, not two different offsets.
pub const CELL_H: f32 = CELL_W;
pub const MACHINE_W: f32 = 76.0;
pub const MACHINE_H: f32 = 52.0;
pub const PORT_R: f32 = 10.0;
pub const BELT_W: f32 = 6.0;

/// UI scale (chrome only — the stage keeps its own wheel zoom). Applied as the
/// gpui window rem size; all gpui shorthands (`px_*`, `p_*`, `gap_*`, `text_*`)
/// are rem-based, so this scales the whole UI like zooming a web page.
///
/// App-global since issue #42: it lives in `config.json` next to the theme, so
/// every document renders at the same scale and it survives a restart (it used
/// to ride in the per-file sidecar, so each tab had its own and unsaved tabs
/// forgot it).
pub const REM_BASE: f32 = 16.0;
pub const MIN_UI_SCALE: f32 = 0.5;
pub const MAX_UI_SCALE: f32 = 2.5;
pub const UI_SCALE_STEP: f32 = 1.25;

/// Pane size limits in **rem** for the drag-to-resize splitters: the right panel
/// (settings/inspector), the output panel, and the project tree. Everything is
/// rem-based, so the panes keep following the UI scale. Values are clamped on
/// load and while dragging, so a stale or hand-edited sidecar can never leave a
/// pane unusable. (docs/UI.md "Panels")
pub const MIN_PANEL_W: f32 = 12.0;
pub const MAX_PANEL_W: f32 = 40.0;
pub const MIN_OUTPUT_H: f32 = 4.0;
pub const MAX_OUTPUT_H: f32 = 30.0;
pub const MIN_TREE_W: f32 = 8.0;
pub const MAX_TREE_W: f32 = 30.0;

/// World-space position of a machine's top-left corner (pre-zoom, pre-pan).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pos {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tool {
    Select,
    Stamp(NodeKind),
    Connect,
    Delete,
}

fn default_ui_scale() -> f32 {
    1.0
}

fn default_font_scale() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

fn default_right_panel_w() -> f32 {
    18.75
}

fn default_output_h() -> f32 {
    11.25
}

fn default_tree_w() -> f32 {
    13.0
}

/// Sidecar view state. Never written into the canonical graph file.
///
/// Document-local only: how a *particular* file is laid out and paned. Anything
/// that describes the app rather than the file (theme, UI scale, font size)
/// lives in the app-global `config.json` — a sidecar written before that move
/// still loads, its dropped keys are simply ignored by serde.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewState {
    #[serde(default)]
    pub positions: BTreeMap<NodeId, Pos>,
    #[serde(default = "default_true")]
    pub show_output: bool,
    #[serde(default = "default_true")]
    pub show_inspector: bool,
    /// Right panel (settings / inspector) width in rem — drag the splitter on
    /// its left edge. Default 18.75, clamped to `MIN_PANEL_W..MAX_PANEL_W` on
    /// load (old sidecars get the default).
    #[serde(default = "default_right_panel_w")]
    pub right_panel_w: f32,
    /// Output panel height in rem — drag the splitter above it. Default 11.25,
    /// clamped to `MIN_OUTPUT_H..MAX_OUTPUT_H` on load (old sidecars get the
    /// default).
    #[serde(default = "default_output_h")]
    pub output_h: f32,
    /// UI theme (see `theme.rs`). App-global now (`updates::AppConfig::theme`,
    /// docs/UI.md decision log 2026-12-04), so the sidecar **never writes** it:
    /// the field stays readable because a sidecar written before that move
    /// still carries a theme, and `sidecar_theme` seeds the global setting from
    /// it. Sidecars with no theme field default to pixel.
    #[serde(default = "default_theme", skip_serializing)]
    pub theme: ThemeId,
    /// Snap machine placement to the grid. Off by default (free placement);
    /// sidecars written before this field existed get `false`.
    #[serde(default)]
    pub snap_to_grid: bool,
    /// "Theme fonts" switch: when ON the theme-declared fonts (theme.rs) are
    /// used; when OFF the user-picked fonts below take precedence. Default ON;
    /// sidecars written before this field existed get `true`.
    #[serde(default = "default_true")]
    pub theme_fonts: bool,
    /// User-picked font families per slot (Settings font pickers). `None` =
    /// not customized; blank strings are treated as unset by resolve_font.
    /// Sidecars written before these fields existed get `None`.
    #[serde(default)]
    pub ui_font: Option<String>,
    #[serde(default)]
    pub machine_font: Option<String>,
    #[serde(default)]
    pub mono_font: Option<String>,
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            positions: BTreeMap::new(),
            show_output: true,
            show_inspector: true,
            right_panel_w: default_right_panel_w(),
            output_h: default_output_h(),
            theme: default_theme(),
            snap_to_grid: false,
            theme_fonts: true,
            ui_font: None,
            machine_font: None,
            mono_font: None,
        }
    }
}

/// Sidecar view-state path: `<file>.view.json` (so `foo.dfactory.view.json`).
/// Interface-local and disposable — never part of the canonical graph.
pub fn view_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_string_lossy().into_owned();
    s.push_str(".view.json");
    PathBuf::from(s)
}

/// Theme a `<file>.view.json` sidecar still pins, if any. Theme is app-global
/// now (docs/UI.md decision log 2026-12-04), so this is the one-time migration
/// read: `ViewState` no longer writes `theme`, but a sidecar that contains it
/// still deserializes and its theme seeds the global setting once.
pub fn sidecar_theme(path: &Path) -> Option<ThemeId> {
    #[derive(Deserialize)]
    struct LegacyTheme {
        #[serde(default)]
        theme: Option<ThemeId>,
    }
    let text = std::fs::read_to_string(view_path(path)).ok()?;
    serde_json::from_str::<LegacyTheme>(&text).ok()?.theme
}

pub fn kind_label(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Source => "Source",
        NodeKind::Filter => "Filter",
        NodeKind::Transform => "Transform",
        NodeKind::Ai => "AI Node",
        NodeKind::Sink => "Sink",
    }
}

pub fn kind_prefix(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Source => "src",
        NodeKind::Filter => "flt",
        NodeKind::Transform => "trn",
        NodeKind::Ai => "ai",
        NodeKind::Sink => "snk",
    }
}

/// One-line "what this stamp does", shown in the Inspector and in
/// Help → Getting Started. New users had no way to learn the kinds from inside
/// the app (issue #37); the words live here (pure, unit-tested) so the help text
/// cannot drift from the kinds it describes.
pub fn kind_help(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Source => {
            "Source — where data enters. It has no input port; its word says what to read (\"read rows of the orders table\")."
        }
        NodeKind::Filter => {
            "Filter — keeps the rows that match. One input, one output; its word is the condition (\"keep rows where total > 100\")."
        }
        NodeKind::Transform => {
            "Transform — maps each row to a new shape. One input, one output; its word is the mapping (\"sum quantity per customer\")."
        }
        NodeKind::Ai => {
            "AI Node — anything the other kinds do not cover. It stays BLOCKED until an agent fulfils it behind a test gate (Factory → Gate Selected Machine)."
        }
        NodeKind::Sink => {
            "Sink — where data leaves. It has no output port; its word says what to write (\"write results.csv\")."
        }
    }
}

/// Example word to type into a freshly stamped machine of this kind: the first
/// thing the Inspector asks for, so it may as well suggest an answer (issue #37).
pub fn kind_word_hint(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Source => "read rows of orders.csv",
        NodeKind::Filter => "keep rows where total > 100",
        NodeKind::Transform => "sum quantity per customer",
        NodeKind::Ai => "normalise the customer name to title case",
        NodeKind::Sink => "write results.csv",
    }
}

fn default_word(kind: &NodeKind) -> String {
    match kind {
        NodeKind::Source => "emit raw rows".to_string(),
        NodeKind::Filter => "keep matching rows".to_string(),
        NodeKind::Transform => "map each row".to_string(),
        NodeKind::Ai => "describe what this machine does".to_string(),
        NodeKind::Sink => "write the output".to_string(),
    }
}

pub struct EditorModel {
    pub graph: Graph,
    pub positions: BTreeMap<NodeId, Pos>,
    pub tool: Tool,
    pub selected: Option<NodeId>,
    pub connect_from: Option<NodeId>,
    pub path: Option<PathBuf>,
    pub status: String,
    pub target: String,
    pub input: String,
    pub output: String,
    /// Mirrors of the app-global `AppConfig` values every render reads
    /// (`ui_scale`, `font_scale`, `theme`): the view syncs them from
    /// `config.json` on load, on change and on document switch. They are never
    /// persisted per file — a per-tab UI scale reset on restart was issue #42.
    pub ui_scale: f32,
    pub font_scale: f32,
    pub show_output: bool,
    pub show_inspector: bool,
    /// Pane sizes in rem (drag-to-resize splitters; sidecar-persisted).
    pub right_panel_w: f32,
    pub output_h: f32,
    /// UI theme — a mirror of the app-global `AppConfig::theme` (the view syncs
    /// it on load, on theme change, and on document switch), kept because every
    /// render reads `model.theme`. Never persisted per file.
    pub theme: ThemeId,
    pub snap_to_grid: bool,
    pub theme_fonts: bool,
    pub ui_font: Option<String>,
    pub machine_font: Option<String>,
    pub mono_font: Option<String>,
    /// Unsaved-changes marker (drives the tab `*` and the close confirm strip).
    pub dirty: bool,
}

impl EditorModel {
    pub fn new_empty() -> Self {
        EditorModel {
            graph: Graph::new(),
            positions: BTreeMap::new(),
            tool: Tool::Select,
            selected: None,
            connect_from: None,
            path: None,
            status: "new factory — stamp machines from the top bar, wire them with Connect".to_string(),
            target: "javascript".to_string(),
            input: "[]".to_string(),
            output: String::new(),
            ui_scale: default_ui_scale(),
            font_scale: default_font_scale(),
            show_output: true,
            show_inspector: true,
            right_panel_w: default_right_panel_w(),
            output_h: default_output_h(),
            theme: default_theme(),
            snap_to_grid: false,
            theme_fonts: true,
            ui_font: None,
            machine_font: None,
            mono_font: None,
            dirty: false,
        }
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let graph = Graph::from_json(&text).map_err(|e| e.to_string())?;
        let sidecar = std::fs::read_to_string(view_path(path))
            .ok()
            .and_then(|t| serde_json::from_str::<ViewState>(&t).ok());
        let (positions, v) = match sidecar {
            Some(v) => (v.positions.clone(), v),
            None => (auto_layout(&graph), ViewState::default()),
        };
        let mut m = Self::new_empty();
        m.graph = graph;
        m.positions = positions;
        m.show_output = v.show_output;
        m.show_inspector = v.show_inspector;
        // pane sizes are clamped on load so a stale/hand-edited sidecar can
        // never leave a pane unusable (docs/UI.md "Panels")
        m.right_panel_w = clamp_panel_w(v.right_panel_w);
        m.output_h = clamp_output_h(v.output_h);
        // the sidecar's legacy per-file theme: the view mirrors the app-global
        // theme over this right after checkout (`FactoryView::sync_theme`), so
        // it only matters for the one-time migration seed.
        m.theme = v.theme;
        m.snap_to_grid = v.snap_to_grid;
        m.theme_fonts = v.theme_fonts;
        m.ui_font = v.ui_font;
        m.machine_font = v.machine_font;
        m.mono_font = v.mono_font;
        m.path = Some(path.to_path_buf());
        m.status = format!("opened {}", path.display());
        m.dirty = false;
        Ok(m)
    }

    /// Save the canonical graph to `path` and the view state to the sidecar.
    pub fn save(&mut self) -> Result<(), String> {
        let path = self
            .path
            .clone()
            .ok_or_else(|| "no file path — open a .dfactory file or use Save As".to_string())?;
        let text = self.graph.to_json().map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
        self.dirty = false;
        let vs = ViewState {
            positions: self.positions.clone(),
            show_output: self.show_output,
            show_inspector: self.show_inspector,
            right_panel_w: self.right_panel_w,
            output_h: self.output_h,
            theme: self.theme,
            snap_to_grid: self.snap_to_grid,
            theme_fonts: self.theme_fonts,
            ui_font: self.ui_font.clone(),
            machine_font: self.machine_font.clone(),
            mono_font: self.mono_font.clone(),
        };
        if let Ok(v) = serde_json::to_string_pretty(&vs) {
            let _ = std::fs::write(view_path(&path), v);
        }
        Ok(())
    }

    /// Save to a specific path (Save As for untitled docs), then behave as saved.
    /// A path with no extension is written as `<path>.dfactory` (`factory_save_path`).
    pub fn save_as(&mut self, path: PathBuf) -> Result<(), String> {
        self.path = Some(factory_save_path(&path));
        let r = self.save();
        if r.is_ok() {
            self.dirty = false;
        }
        r
    }

    /// User-picked font family for a slot (`None` = not customized).
    pub fn user_font(&self, slot: FontSlot) -> Option<&String> {
        match slot {
            FontSlot::Ui => self.ui_font.as_ref(),
            FontSlot::Machine => self.machine_font.as_ref(),
            FontSlot::Mono => self.mono_font.as_ref(),
        }
    }

    /// Set (Some) or clear (None) the user-picked font family for a slot.
    pub fn set_user_font(&mut self, slot: FontSlot, value: Option<String>) {
        match slot {
            FontSlot::Ui => self.ui_font = value,
            FontSlot::Machine => self.machine_font = value,
            FontSlot::Mono => self.mono_font = value,
        }
    }

    pub fn unique_id(&self, kind: &NodeKind) -> NodeId {
        let prefix = kind_prefix(kind);
        let mut n = 1;
        loop {
            let id = format!("{prefix}-{n}");
            if !self.graph.nodes.contains_key(&id) {
                return id;
            }
            n += 1;
        }
    }

    pub fn stamp(&mut self, kind: NodeKind, wx: f32, wy: f32) -> NodeId {
        let id = self.unique_id(&kind);
        let word = default_word(&kind);
        self.graph
            .add_node(Node {
                id: id.clone(),
                kind,
                word,
                contract: None,
            })
            .expect("unique id");
        // snap only when the setting is on; otherwise free placement centered on cursor
        let raw = Pos {
            x: wx - MACHINE_W / 2.0,
            y: wy - MACHINE_H / 2.0,
        };
        self.positions
            .insert(id.clone(), if self.snap_to_grid { snap(raw) } else { raw });
        self.selected = Some(id.clone());
        self.dirty = true;
        self.status = format!("stamped {id} — select it and type to set its word");
        id
    }

    pub fn connect(&mut self, from: &NodeId, to: &NodeId) -> Result<(), String> {
        self.graph
            .connect(
                PortRef {
                    node: from.clone(),
                    port: "out".to_string(),
                },
                PortRef {
                    node: to.clone(),
                    port: "in".to_string(),
                },
            )
            .map_err(|_| format!("belt {from} -> {to} already exists"))?;
        self.dirty = true;
        self.status = format!("wired {from} -> {to}");
        Ok(())
    }

    /// Remove a machine and every belt touching it. The format owns connectivity
    /// (`Graph::remove_node`), so the platforms a host drops stay in one place.
    /// Separate two machines: drop the belt `from -> to` and keep both nodes.
    /// The inverse of `connect`, and the reason Connect can toggle (issue #43).
    pub fn disconnect(&mut self, from: &NodeId, to: &NodeId) -> Result<(), String> {
        self.graph
            .disconnect(
                PortRef {
                    node: from.clone(),
                    port: "out".to_string(),
                },
                PortRef {
                    node: to.clone(),
                    port: "in".to_string(),
                },
            )
            .map_err(|_| format!("no belt {from} -> {to}"))?;
        self.dirty = true;
        self.status = format!("unwired {from} -> {to}");
        Ok(())
    }

    /// Remove the belt under a world point (Delete tool / "cut a belt" click).
    /// Returns the belt's `from -> to` label when one was removed.
    pub fn delete_belt_at(&mut self, wx: f32, wy: f32, slack: f32) -> Option<String> {
        let i = hit_belt(&self.graph, &self.positions, wx, wy, slack)?;
        let belt = self.graph.belts.remove(i);
        self.dirty = true;
        self.status = format!("unwired {} -> {}", belt.from.node, belt.to.node);
        Some(format!("{} -> {}", belt.from.node, belt.to.node))
    }

    pub fn delete_node(&mut self, id: &NodeId) {
        self.graph.remove_node(id);
        self.positions.remove(id);
        if self.selected.as_deref() == Some(id.as_str()) {
            self.selected = None;
        }
        if self.connect_from.as_deref() == Some(id.as_str()) {
            self.connect_from = None;
        }
        self.dirty = true;
        self.status = format!("deleted {id}");
    }

    pub fn set_word(&mut self, id: &NodeId, word: String) {
        if let Some(n) = self.graph.nodes.get_mut(id) {
            n.word = word;
            self.dirty = true;
            // A contract's prompt is the node's word at gate time (`fulfill_and_gate`
            // copies it), so a word that no longer matches means the frozen record
            // describes a different machine. Drop it rather than show it verified.
            if n.contract.as_ref().is_some_and(|c| c.prompt != n.word) {
                if let Some(c) = n.contract.as_mut() {
                    c.frozen = None;
                }
            }
        }
    }

    pub fn move_node(&mut self, id: &NodeId, pos: Pos) {
        self.positions.insert(id.clone(), pos);
        self.dirty = true;
    }

    pub fn validate_status(&self) -> Result<(), String> {
        datafactory_format::validate(&self.graph).map_err(|e| e.to_string())
    }

    /// Machines a compile to `target` cannot build: filter / transform / AI nodes
    /// with no `implementations` entry for that target. `validate` answers the
    /// graph-level question (is this document self-consistent?); this answers the
    /// target-level one compile asks, so Validate and Compile cannot disagree.
    pub fn unimplemented_for_target(&self, target: &str) -> Vec<NodeId> {
        let mut ids: Vec<NodeId> = self
            .graph
            .nodes
            .values()
            .filter(|n| matches!(n.kind, NodeKind::Filter | NodeKind::Transform | NodeKind::Ai))
            .filter(|n| {
                !n.contract
                    .as_ref()
                    .map(|c| c.implementations.iter().any(|i| i.target == target))
                    .unwrap_or(false)
            })
            .map(|n| n.id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// Take the frozen contract a gate produced for `id` onto the live graph.
    /// The agent ran off the UI thread, so refuse when the machine no longer
    /// reads what was gated — a result for someone else's word is not applied.
    /// Returns the frozen node version; the doc becomes dirty (the gate writes
    /// nothing to disk here — Save does that).
    pub fn apply_gated_contract(
        &mut self,
        id: &NodeId,
        gated_word: &str,
        gated: &Graph,
    ) -> Result<u32, String> {
        match self.graph.nodes.get(id) {
            Some(n) if n.word == gated_word => {}
            Some(_) => {
                return Err(format!(
                    "{id} changed while gating — nothing applied, gate it again"
                ))
            }
            None => return Err(format!("{id} was deleted while gating")),
        }
        let Some(contract) = gated.nodes.get(id).and_then(|n| n.contract.clone()) else {
            return Err(format!("{id} passed the gate but returned no contract"));
        };
        let version = contract
            .frozen
            .as_ref()
            .map(|f| f.node_version)
            .unwrap_or(1);
        if let Some(node) = self.graph.nodes.get_mut(id) {
            node.contract = Some(contract);
        }
        self.dirty = true;
        Ok(version)
    }

    /// Deterministic compile, same code path as the CLI. AI is never here.
    pub fn compile(&mut self) -> Result<(), String> {
        let code =
            datafactory_compilers::compile(&self.graph, &self.target).map_err(|e| e.to_string())?;
        self.output = code;
        Ok(())
    }

    /// Run exactly what is saved on disk, through the same CLI code path.
    pub fn run(&mut self) -> Result<(), String> {
        let path = self
            .path
            .clone()
            .ok_or_else(|| "save the factory first".to_string())?;
        self.save()?;
        let out = datafactory_cli::run_command(&[
            "run".to_string(),
            path.to_string_lossy().into_owned(),
            self.target.clone(),
            self.input.clone(),
        ])
        .map_err(|e| e.to_string())?;
        self.output = out;
        Ok(())
    }
}

/* ---------- pure geometry (unit-tested) ---------- */

pub fn clamp_ui_scale(s: f32) -> f32 {
    s.clamp(MIN_UI_SCALE, MAX_UI_SCALE)
}

/// One UI-scale step up (x1.25) or down (/1.25), clamped to [MIN, MAX].
pub fn step_ui_scale(s: f32, up: bool) -> f32 {
    let next = if up { s * UI_SCALE_STEP } else { s / UI_SCALE_STEP };
    clamp_ui_scale(next)
}

/// The gpui window rem size for a given UI scale.
pub fn rem_px(ui_scale: f32) -> f32 {
    REM_BASE * clamp_ui_scale(ui_scale)
}

/// Right panel (settings/inspector) width in rem, clamped to `[MIN, MAX]`.
pub fn clamp_panel_w(w: f32) -> f32 {
    w.clamp(MIN_PANEL_W, MAX_PANEL_W)
}

/// Output panel height in rem, clamped to `[MIN, MAX]`.
pub fn clamp_output_h(h: f32) -> f32 {
    h.clamp(MIN_OUTPUT_H, MAX_OUTPUT_H)
}

/// Project tree width in rem, clamped to `[MIN, MAX]`.
pub fn clamp_tree_w(w: f32) -> f32 {
    w.clamp(MIN_TREE_W, MAX_TREE_W)
}

/// One font-scale step up (x1.25) or down (/1.25), clamped to [MIN, MAX] —
/// same step/clamp semantics as the UI scale; the pref is applied to text
/// sizes only (the window rem stays REM_BASE x ui_scale), so font size scales
/// text WITHOUT scaling chrome layout.
pub fn step_font_scale(s: f32, up: bool) -> f32 {
    step_ui_scale(s, up)
}

/// Stage zoom after a wheel event, in whole wheel units (`delta_y` > 0 means
/// the wheel turned down). Scrolling **up zooms in**, scrolling down zooms out,
/// always: there is no direction setting and no system-preference sniffing
/// (issue #41 — "keep mouse wheels simple"). The step is exponential in the
/// wheel delta, so a fast flick and a slow turn both feel linear to the hand.
pub fn wheel_zoom(zoom: f32, delta_y: f32) -> f32 {
    (zoom * (1.0 - delta_y * 0.0015)).clamp(0.3, 2.5)
}

/// Snap a machine's top-left corner to the CENTRE of the grid cell it sits in
/// (issue #40: stamps used to land on the cell's top-left corner). Cells are
/// square and every tile is centred inside its cell, so a snapped machine reads
/// as "in a square", not "on a lattice point".
pub fn snap(p: Pos) -> Pos {
    let cx = ((p.x + MACHINE_W / 2.0) / CELL_W).round();
    let cy = ((p.y + MACHINE_H / 2.0) / CELL_H).round();
    Pos {
        x: cx * CELL_W + (CELL_W - MACHINE_W) / 2.0,
        y: cy * CELL_H + (CELL_H - MACHINE_H) / 2.0,
    }
}

/// The grid cell index containing a world point (cells are anchored at 0,0).
pub fn cell_of(wx: f32, wy: f32) -> (i64, i64) {
    ((wx / CELL_W).floor() as i64, (wy / CELL_H).floor() as i64)
}

/// Adaptive grid-line step in cells: powers of two that keep on-screen line
/// spacing >= ~44px, so the grid never turns to mush when zoomed out.
pub fn grid_step(cell_world: f32, zoom: f32) -> i64 {
    let mut step = 1i64;
    while cell_world * zoom * (step as f32) < 44.0 {
        step *= 2;
    }
    step
}

/// Max word characters that fit on a tile, given the tile's **on-screen** width
/// (`tile_px`, i.e. `MACHINE_W x zoom`) and the **on-screen** font size
/// (`word_px`). Both arguments are screen pixels, so the answer depends on the
/// shape of the tile, not on the zoom level: text scales WITH the tile, so a
/// machine shows the same words at 40% as at 200% (issue #38 — the arguments
/// used to be world width against screen font, which is why zooming out showed
/// more letters in a font too small to fit them). Char width is approximated at
/// 0.56 x font px; 8px side padding, both scaled with the tile.
pub fn word_max_chars(span: f32, tile_px: f32, word_px: f32) -> usize {
    let usable = (tile_px * span - 8.0 * tile_px / MACHINE_W).max(1.0);
    ((usable / (word_px * 0.56)).floor() as usize).max(4)
}

/// Truncate a word to `max_chars` with an ellipsis (same rule as the tile label).
pub fn truncate_word(word: &str, max_chars: usize) -> String {
    if word.chars().count() > max_chars {
        let keep = max_chars.saturating_sub(1);
        format!("{}…", word.chars().take(keep).collect::<String>())
    } else {
        word.to_string()
    }
}

pub fn out_port(p: Pos) -> (f32, f32) {
    (p.x + MACHINE_W, p.y + MACHINE_H / 2.0)
}

pub fn in_port(p: Pos) -> (f32, f32) {
    (p.x, p.y + MACHINE_H / 2.0)
}

/// Silhouette outline of a machine kind in local tile coords
/// (0..MACHINE_W x 0..MACHINE_H), as a closed polygon. This one pure function is
/// the single source for BOTH the shapes-canvas paint in `ui.rs` and the
/// shape-aware `hit_machine` below, so clicks hit exactly what is painted.
/// Source = disc (24-gon), Filter = right-pointing triangle, Transform =
/// hexagon, AI = diamond, Sink = square. Ports sit at the bounding-box edge
/// midpoints, which lie on every silhouette's boundary, so ports/belts are
/// unchanged. (docs/UI.md decision log 2026-12-03, item 2)
pub fn kind_outline(kind: &NodeKind) -> Vec<(f32, f32)> {
    const S: f32 = 1.0; // inset so the ~1.5px border stays inside the tile bounds
    let (w, h) = (MACHINE_W, MACHINE_H);
    match kind {
        NodeKind::Sink => vec![(S, S), (w - S, S), (w - S, h - S), (S, h - S)],
        NodeKind::Ai => vec![(w / 2.0, S), (w - S, h / 2.0), (w / 2.0, h - S), (S, h / 2.0)],
        NodeKind::Transform => vec![
            (w * 0.25, S),
            (w * 0.75, S),
            (w - S, h / 2.0),
            (w * 0.75, h - S),
            (w * 0.25, h - S),
            (S, h / 2.0),
        ],
        NodeKind::Filter => vec![(S, S), (S, h - S), (w - S, h / 2.0)],
        NodeKind::Source => (0..24)
            .map(|i| {
                let a = i as f32 / 24.0 * std::f32::consts::TAU;
                (
                    w / 2.0 + a.cos() * (w / 2.0 - S),
                    h / 2.0 + a.sin() * (h / 2.0 - S),
                )
            })
            .collect(),
    }
}

/// Fraction of MACHINE_W usable for the word text inside a kind's silhouette
/// (drives width-aware truncation on the tile).
pub fn kind_text_span(kind: &NodeKind) -> f32 {
    match kind {
        NodeKind::Source => 0.80,
        NodeKind::Filter => 0.55,
        NodeKind::Transform => 0.72,
        NodeKind::Ai => 0.62,
        NodeKind::Sink => 0.92,
    }
}

/// Point-in-polygon (ray casting) — exact hit-test for any silhouette.
pub fn point_in_poly(poly: &[(f32, f32)], x: f32, y: f32) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Inset a tile-local polygon by `d` world units (per-axis scale about the tile
/// center — exact for the rect, visually uniform for the convex silhouettes).
/// Used to paint the border as outer-fill + inset-fill (gpui 0.2.2 `paint_path`
/// fills; there is no stroke primitive).
pub fn inset_outline(pts: &[(f32, f32)], w: f32, h: f32, d: f32) -> Vec<(f32, f32)> {
    let sx = ((w - 2.0 * d) / w).max(0.0);
    let sy = ((h - 2.0 * d) / h).max(0.0);
    pts.iter()
        .map(|(x, y)| (w / 2.0 + (x - w / 2.0) * sx, h / 2.0 + (y - h / 2.0) * sy))
        .collect()
}

/// Shape-aware hit test: a click hits a machine iff the world point is inside
/// its kind's silhouette (not the old bounding rect).
pub fn hit_machine(graph: &Graph, positions: &BTreeMap<NodeId, Pos>, wx: f32, wy: f32) -> Option<NodeId> {
    positions
        .iter()
        .filter(|(id, p)| match graph.nodes.get(*id) {
            Some(n) => {
                let poly = kind_outline(&n.kind);
                point_in_poly(&poly, wx - p.x, wy - p.y)
            }
            None => false,
        })
        .map(|(id, _)| id.clone())
        .next()
}

/// Returns (node, is_out_port) when the world point is on a port dot.
pub fn hit_port(positions: &BTreeMap<NodeId, Pos>, wx: f32, wy: f32) -> Option<(NodeId, bool)> {
    for (id, p) in positions {
        let (ox, oy) = out_port(*p);
        if (wx - ox).hypot(wy - oy) <= PORT_R {
            return Some((id.clone(), true));
        }
        let (ix, iy) = in_port(*p);
        if (wx - ix).hypot(wy - iy) <= PORT_R {
            return Some((id.clone(), false));
        }
    }
    None
}

/// Distance from `p` to the segment `a -> b` (world units): the belt hit test.
pub fn point_seg_dist(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 <= f32::EPSILON {
        return (p.0 - a.0).hypot(p.1 - a.1);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    (p.0 - cx).hypot(p.1 - cy)
}

/// Index into `graph.belts` of the belt under a world point, or `None`.
///
/// The same `belt_points` polyline the belts canvas paints is hit-tested, so a
/// click lands on the belt it looks like it landed on. `slack` is in world units
/// (the caller passes the belt's painted half-width plus a screen-pixel
/// tolerance divided by the zoom), and the *nearest* belt wins when two pass
/// under the cursor — belts used to be undismissable (issue #43).
pub fn hit_belt(
    graph: &Graph,
    positions: &BTreeMap<NodeId, Pos>,
    wx: f32,
    wy: f32,
    slack: f32,
) -> Option<usize> {
    let mut best: Option<(f32, usize)> = None;
    for (i, belt) in graph.belts.iter().enumerate() {
        let (Some(p1), Some(p2)) = (positions.get(&belt.from.node), positions.get(&belt.to.node))
        else {
            continue;
        };
        let pts = belt_points(out_port(*p1), in_port(*p2));
        for w in pts.windows(2) {
            let d = point_seg_dist(w[0], w[1], (wx, wy));
            if d <= slack && best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, i));
            }
        }
    }
    best.map(|(_, i)| i)
}

pub fn screen_to_world(sx: f32, sy: f32, pan: (f32, f32), zoom: f32) -> (f32, f32) {
    ((sx - pan.0) / zoom, (sy - pan.1) / zoom)
}

pub fn world_to_screen(wx: f32, wy: f32, pan: (f32, f32), zoom: f32) -> (f32, f32) {
    (wx * zoom + pan.0, wy * zoom + pan.1)
}

/// Sampled cubic bezier from out-port to in-port with horizontal handles.
pub fn belt_points(p1: (f32, f32), p2: (f32, f32)) -> Vec<(f32, f32)> {
    let dx = ((p2.0 - p1.0).abs() * 0.5).max(48.0);
    let c1 = (p1.0 + dx, p1.1);
    let c2 = (p2.0 - dx, p2.1);
    (0..=16)
        .map(|i| {
            let t = i as f32 / 16.0;
            let mt = 1.0 - t;
            let x = mt * mt * mt * p1.0 + 3.0 * mt * mt * t * c1.0 + 3.0 * mt * t * t * c2.0 + t * t * t * p2.0;
            let y = mt * mt * mt * p1.1 + 3.0 * mt * mt * t * c1.1 + 3.0 * mt * t * t * c2.1 + t * t * t * p2.1;
            (x, y)
        })
        .collect()
}

/// One constant-width belt segment as a closed 4-corner quad polygon.
pub fn seg_quad(a: (f32, f32), b: (f32, f32), half: f32) -> [(f32, f32); 4] {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = dx.hypot(dy).max(1e-6);
    let nx = -dy / len * half;
    let ny = dx / len * half;
    [
        (a.0 + nx, a.1 + ny),
        (b.0 + nx, b.1 + ny),
        (b.0 - nx, b.1 - ny),
        (a.0 - nx, a.1 - ny),
    ]
}

/// Joint cap at `p`: a filled polygon — square in the pixel theme, otherwise a
/// `sides`-gon approximating a disc of radius `half`.
pub fn cap_polygon(p: (f32, f32), half: f32, sides: u32, pixel: bool) -> Vec<(f32, f32)> {
    if pixel {
        return vec![
            (p.0 - half, p.1 - half),
            (p.0 + half, p.1 - half),
            (p.0 + half, p.1 + half),
            (p.0 - half, p.1 + half),
        ];
    }
    (0..sides.max(3))
        .map(|i| {
            let ang = i as f32 / sides.max(3) as f32 * std::f32::consts::TAU;
            (p.0 + ang.cos() * half, p.1 + ang.sin() * half)
        })
        .collect()
}

/// A belt as filled polygons: one constant-width quad per centerline segment
/// plus a cap at every joint, so the cable is exactly `width` thick everywhere
/// (a miter offset polygon pinches at joints and spikes at the ends).
pub fn belt_polygons(points: &[(f32, f32)], width: f32, pixel: bool) -> Vec<Vec<(f32, f32)>> {
    let half = width / 2.0;
    let mut out = Vec::new();
    for w in points.windows(2) {
        let len = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        if len > 1e-6 {
            out.push(seg_quad(w[0], w[1], half).to_vec());
        }
    }
    for p in points {
        out.push(cap_polygon(*p, half, 12, pixel));
    }
    out
}

/// Deterministic layout when no sidecar exists: topological depth → column.
pub fn auto_layout(graph: &Graph) -> BTreeMap<NodeId, Pos> {
    let order = datafactory_compilers::topo_order(graph);
    let mut depth: BTreeMap<&str, i32> = BTreeMap::new();
    for id in &order {
        let d = graph
            .belts
            .iter()
            .filter(|b| b.to.node == *id)
            .map(|b| depth.get(b.from.node.as_str()).copied().unwrap_or(0) + 1)
            .max()
            .unwrap_or(0);
        depth.insert(id, d);
    }
    let mut per_col: BTreeMap<i32, i32> = BTreeMap::new();
    let mut positions = BTreeMap::new();
    for id in &order {
        let d = *depth.get(id.as_str()).unwrap_or(&0);
        let row = per_col.entry(d).or_insert(0);
        positions.insert(
            id.clone(),
            Pos {
                x: 40.0 + d as f32 * (CELL_W + 40.0),
                y: 40.0 + *row as f32 * (CELL_H + 24.0),
            },
        );
        *row += 1;
    }
    positions
}


/* ---------- workspace: files, folders, tabs (pure, unit-tested) ---------- */

/// Content sniff, kept for `.json` backward compatibility: a text is a factory
/// iff it parses as a canonical graph JSON.
pub fn classify_text(text: &str) -> DocKind {
    if Graph::from_json(text).is_ok() {
        DocKind::Factory
    } else {
        DocKind::Text
    }
}

/// What a file opens as, by extension first (docs/FORMAT.md, "Files on disk"):
/// - `.dfactory` (`datafactory_format::FILE_EXTENSION`) => factory — parsed as
///   canonical graph JSON by `EditorModel::open`;
/// - `.json` => content sniff (`classify_text`), for backward compatibility;
/// - any other extension, or none => text document.
pub fn classify_file(path: &Path, text: &str) -> DocKind {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case(datafactory_format::FILE_EXTENSION) => {
            DocKind::Factory
        }
        Some(ext) if ext.eq_ignore_ascii_case("json") => classify_text(text),
        _ => DocKind::Text,
    }
}

/// The path a factory is saved to: with no extension, `<path>.dfactory`; an
/// explicit extension is kept as-is (same rule as `df new`). Idempotent.
pub fn factory_save_path(path: &Path) -> PathBuf {
    match path.extension() {
        Some(ext) if !ext.is_empty() => path.to_path_buf(),
        _ => {
            let mut s = path.as_os_str().to_os_string();
            s.push(".");
            s.push(datafactory_format::FILE_EXTENSION);
            PathBuf::from(s)
        }
    }
}

/// Seed for a save panel: the folder to start in and the name to suggest. A
/// document that already has a path saves next to itself under its own name; an
/// untitled one starts in `fallback_dir` (the working directory) as `fallback_name`.
pub fn save_panel_seed(
    path: Option<&Path>,
    fallback_dir: &Path,
    fallback_name: &str,
) -> (PathBuf, String) {
    match path {
        Some(p) => (
            p.parent()
                .filter(|d| !d.as_os_str().is_empty())
                .map(|d| d.to_path_buf())
                .unwrap_or_else(|| fallback_dir.to_path_buf()),
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| fallback_name.to_string()),
        ),
        None => (fallback_dir.to_path_buf(), fallback_name.to_string()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocKind {
    Factory,
    Text,
}

/// A parked (non-active) open document. The active tab is `Doc::Active` — its
/// live state is checked out into the view so the existing editor code keeps
/// working unchanged.
pub enum Doc {
    Factory(Box<EditorModel>),
    Text(TextDoc),
    /// Placeholder for the active tab (state lives in `FactoryView`).
    Active,
}

impl Doc {
    pub fn path(&self) -> Option<&Path> {
        match self {
            Doc::Factory(m) => m.path.as_deref(),
            Doc::Text(t) => t.path.as_deref(),
            Doc::Active => None,
        }
    }
}

/// A plain-text document tab.
pub struct TextDoc {
    pub path: Option<PathBuf>,
    pub content: String,
    pub dirty: bool,
}

impl TextDoc {
    pub fn untitled() -> Self {
        TextDoc {
            path: None,
            content: String::new(),
            dirty: false,
        }
    }

    pub fn new(path: PathBuf, content: String) -> Self {
        TextDoc {
            path: Some(path),
            content,
            dirty: false,
        }
    }

    /// Lite editing (same model as node words): append one char.
    pub fn type_char(&mut self, c: char) {
        self.content.push(c);
        self.dirty = true;
    }

    pub fn backspace(&mut self) {
        if self.content.pop().is_some() {
            self.dirty = true;
        }
    }

    pub fn save(&mut self) -> Result<(), String> {
        let p = self
            .path
            .clone()
            .ok_or_else(|| "untitled — use Save As (pick a path)".to_string())?;
        std::fs::write(&p, &self.content).map_err(|e| format!("write {}: {e}", p.display()))?;
        self.dirty = false;
        Ok(())
    }

    pub fn save_as(&mut self, path: PathBuf) -> Result<(), String> {
        self.path = Some(path);
        self.save()
    }
}

/// Outcome of trying to close a tab. (Used by tests; the view checks the
/// live active tab's dirty flag and calls `close_tab_force` directly.)
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseTab {
    Closed,
    /// Tab is dirty — confirm first (inline strip, never a modal).
    NeedsConfirm,
}

/// The app workspace: open documents (tabs), optional project folder, and
/// session-only chrome (tree/tab visibility, expanded dirs). Configured agents
/// are app-global user config (`agents.json`), never part of the workspace.
pub struct Workspace {
    /// Project root when opened as a folder.
    pub root: Option<PathBuf>,
    pub docs: Vec<Doc>,
    /// Parallel to `docs` (the active entry is `Doc::Active` but keeps its kind).
    pub kinds: Vec<DocKind>,
    pub active: usize,
    pub show_tree: bool,
    pub show_tabs: bool,
    /// Project tree width in rem (session-only: the tree has no sidecar of its
    /// own). Drag the splitter between the tree and the stage.
    pub tree_w: f32,
    /// Expanded directories in the project tree (session-only).
    pub expanded: std::collections::BTreeSet<PathBuf>,
}

impl Workspace {
    pub fn new() -> Self {
        Workspace {
            root: None,
            docs: Vec::new(),
            kinds: Vec::new(),
            active: 0,
            show_tree: true,
            show_tabs: true,
            tree_w: default_tree_w(),
            expanded: std::collections::BTreeSet::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    pub fn kind(&self, i: usize) -> DocKind {
        self.kinds[i]
    }

    /// Open a file as a document tab (classified by `classify_file`: `.dfactory`
    /// => factory, `.json` => content sniff, anything else => text).
    /// If the file is already open, just point `active` at it.
    pub fn open_file(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("read {}: {e}", path.display()))?;
        if let Some(i) = self.docs.iter().position(|d| d.path() == Some(path)) {
            self.active = i;
            return Ok(());
        }
        let (doc, kind) = match classify_file(path, &text) {
            DocKind::Factory => (
                Doc::Factory(Box::new(EditorModel::open(path)?)),
                DocKind::Factory,
            ),
            DocKind::Text => (Doc::Text(TextDoc::new(path.to_path_buf(), text)), DocKind::Text),
        };
        self.docs.push(doc);
        self.kinds.push(kind);
        self.active = self.docs.len() - 1;
        Ok(())
    }

    /// Open a folder as a project (tree sidebar appears).
    pub fn open_folder(&mut self, dir: &Path) -> Result<(), String> {
        if !dir.is_dir() {
            return Err(format!("not a directory: {}", dir.display()));
        }
        self.root = Some(dir.to_path_buf());
        self.expanded.insert(dir.to_path_buf());
        Ok(())
    }

    /// CLI-arg entry: file or folder.
    pub fn open_path(&mut self, path: &Path) -> Result<(), String> {
        if path.is_dir() {
            self.open_folder(path)
        } else {
            self.open_file(path)
        }
    }

    /// Push a new untitled factory tab and make it active.
    pub fn new_factory_tab(&mut self) {
        let mut m = EditorModel::new_empty();
        m.dirty = true; // unsaved until Save As
        self.docs.push(Doc::Factory(Box::new(m)));
        self.kinds.push(DocKind::Factory);
        self.active = self.docs.len() - 1;
    }

    /// Push a converted graph as an unsaved factory tab and make it active.
    pub fn push_converted(&mut self, graph: Graph, source_name: &str) {
        let mut m = EditorModel::new_empty();
        m.graph = graph;
        m.positions = auto_layout(&m.graph);
        m.path = None;
        m.dirty = true;
        m.status = format!(
            "converted from {source_name} — unsaved; Save (Ctrl+S) to write it to a file"
        );
        self.docs.push(Doc::Factory(Box::new(m)));
        self.kinds.push(DocKind::Factory);
        self.active = self.docs.len() - 1;
    }

    pub fn dirty(&self, i: usize) -> bool {
        match &self.docs[i] {
            Doc::Factory(m) => m.dirty,
            Doc::Text(t) => t.dirty,
            Doc::Active => false, // live state lives in the view; the view checks it
        }
    }

    /// Tab label: file name, or "untitled".
    pub fn tab_name(&self, i: usize) -> String {
        match &self.docs[i] {
            Doc::Factory(m) => m
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "untitled factory".to_string()),
            Doc::Text(t) => t
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "untitled text".to_string()),
            Doc::Active => "…".to_string(),
        }
    }

    /// Close tab `i` if it is clean; report `NeedsConfirm` when dirty.
    /// Adjusts `active` after removal.
    #[cfg(test)]
    pub fn close_tab(&mut self, i: usize) -> CloseTab {
        if self.dirty(i) {
            return CloseTab::NeedsConfirm;
        }
        self.close_tab_force(i);
        CloseTab::Closed
    }

    /// Close without asking (after a confirm-strip "Don't save").
    pub fn close_tab_force(&mut self, i: usize) {
        if i >= self.docs.len() {
            return;
        }
        self.docs.remove(i);
        self.kinds.remove(i);
        if self.docs.is_empty() {
            self.active = 0;
        } else if self.active >= self.docs.len() {
            self.active = self.docs.len() - 1;
        } else if self.active > i {
            self.active -= 1;
        }
    }
}

/// One row of the project tree sidebar.
pub struct TreeEntry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
}

/// Names never shown in the tree.
fn tree_skip(name: &str) -> bool {
    name.starts_with('.') || name == "target" || name == "node_modules"
}

/// Recursive listing of `root` following `expanded` (the root itself is always
/// expanded). Dirs first, then files, each alphabetically (case-insensitive).
pub fn scan_tree(root: &Path, expanded: &std::collections::BTreeSet<PathBuf>) -> Vec<TreeEntry> {
    let mut out = Vec::new();
    fn walk(
        dir: &Path,
        depth: usize,
        expanded: &std::collections::BTreeSet<PathBuf>,
        out: &mut Vec<TreeEntry>,
    ) {
        let mut entries: Vec<(String, PathBuf, bool)> = match std::fs::read_dir(dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .map(|e| {
                    let p = e.path();
                    let name = e.file_name().to_string_lossy().into_owned();
                    let is_dir = p.is_dir();
                    (name, p, is_dir)
                })
                .filter(|(name, _, _)| !tree_skip(name))
                .collect(),
            Err(_) => return,
        };
        entries.sort_by(|a, b| {
            b.2.cmp(&a.2).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });
        for (name, path, is_dir) in entries {
            out.push(TreeEntry {
                path: path.clone(),
                name,
                depth,
                is_dir,
            });
            if is_dir && expanded.contains(&path) {
                walk(&path, depth + 1, expanded, out);
            }
        }
    }
    walk(root, 0, expanded, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_centres_the_machine_in_a_square_cell() {
        // issue #40: a snapped machine sits in the MIDDLE of its cell, not on
        // the cell's top-left corner
        assert_eq!(CELL_W, CELL_H, "grid cells are square");
        let mid = Pos {
            x: (CELL_W - MACHINE_W) / 2.0,
            y: (CELL_H - MACHINE_H) / 2.0,
        };
        assert_eq!(snap(Pos { x: 0.0, y: 0.0 }), mid);
        // a point anywhere inside cell (1,1) snaps to that cell's centre
        assert_eq!(
            snap(Pos {
                x: CELL_W + 3.0,
                y: CELL_H + 3.0,
            }),
            Pos {
                x: CELL_W + mid.x,
                y: CELL_H + mid.y,
            }
        );
        // the snapped position puts the machine dead centre in its cell
        let c = snap(Pos { x: 130.0, y: 90.0 });
        assert_eq!(c.x + MACHINE_W / 2.0, CELL_W * 1.5, "cell (1,1) centre x");
        assert_eq!(c.y + MACHINE_H / 2.0, CELL_H * 1.5, "cell (1,1) centre y");
    }

    #[test]
    fn word_truncation_is_width_aware() {
        // wider span => more chars fit (tile + font in screen px)
        let wide = word_max_chars(0.92, MACHINE_W, 8.0);
        let narrow = word_max_chars(0.55, MACHINE_W, 8.0);
        assert!(wide > narrow);
        assert!(wide >= 4, "always at least a few chars");
        // a bigger font on the same tile fits fewer chars
        assert!(word_max_chars(0.92, MACHINE_W, 13.0) < wide);
        // issue #38: text and tile scale together, so the word a machine shows
        // is the SAME at every zoom level (it used to change with zoom)
        for zoom in [0.3, 0.5, 1.0, 2.5] {
            assert_eq!(
                word_max_chars(0.92, MACHINE_W * zoom, 8.0 * zoom),
                wide,
                "zoom {zoom} must not change how much label fits"
            );
        }
        assert_eq!(truncate_word("short", 10), "short");
        assert_eq!(truncate_word("a very long word indeed", 8), "a very …");
        assert_eq!(truncate_word("abcde", 5), "abcde");
        assert_eq!(truncate_word("abcdef", 5), "abcd…");
        assert_eq!(truncate_word("abc", 1), "…");
    }

    #[test]
    fn hit_machine_and_ports() {
        let mut g = Graph::new();
        g.add_node(Node { id: "a".into(), kind: NodeKind::Sink, word: "w".into(), contract: None }).unwrap();
        g.add_node(Node { id: "b".into(), kind: NodeKind::Source, word: "w".into(), contract: None }).unwrap();
        let mut pos = BTreeMap::new();
        pos.insert("a".to_string(), Pos { x: 0.0, y: 0.0 });
        pos.insert("b".to_string(), Pos { x: 200.0, y: 0.0 });
        // rect (sink) hits its bounding corner; disc (source) does not
        assert_eq!(hit_machine(&g, &pos, 2.0, 2.0), Some("a".to_string()));
        assert_eq!(hit_machine(&g, &pos, 202.0, 2.0), None, "disc corner is outside the silhouette");
        assert_eq!(hit_machine(&g, &pos, 238.0, 26.0), Some("b".to_string()), "disc center hits");
        assert_eq!(hit_machine(&g, &pos, 400.0, 10.0), None);
        // ports are unchanged (bounding-box edge midpoints lie on every silhouette)
        assert_eq!(hit_port(&pos, MACHINE_W, MACHINE_H / 2.0), Some(("a".to_string(), true)));
        assert_eq!(hit_port(&pos, 0.0, MACHINE_H / 2.0), Some(("a".to_string(), false)));
        assert_eq!(hit_port(&pos, 40.0, 26.0), None);
    }

    #[test]
    fn kind_outlines_are_bounded_distinct_and_hit_testable() {
        let kinds = [NodeKind::Source, NodeKind::Filter, NodeKind::Transform, NodeKind::Ai, NodeKind::Sink];
        let mut outlines: Vec<Vec<(f32, f32)>> = Vec::new();
        for k in &kinds {
            let poly = kind_outline(k);
            assert!(poly.len() >= 3);
            for (x, y) in &poly {
                assert!(*x >= 0.0 && *x <= MACHINE_W && *y >= 0.0 && *y <= MACHINE_H, "outline in bounds: {k:?}");
            }
            // tile center is inside every silhouette
            assert!(point_in_poly(&poly, MACHINE_W / 2.0, MACHINE_H / 2.0), "center inside: {k:?}");
            // edge midpoints (where the ports sit) are inside or on the boundary
            assert!(point_in_poly(&poly, 3.0, MACHINE_H / 2.0), "in-port edge: {k:?}");
            assert!(point_in_poly(&poly, MACHINE_W - 3.0, MACHINE_H / 2.0), "out-port edge: {k:?}");
            outlines.push(poly);
        }
        // all five silhouettes are distinct
        for i in 0..outlines.len() {
            for j in i + 1..outlines.len() {
                assert_ne!(outlines[i], outlines[j], "silhouettes must differ");
            }
        }
        // shape specifics: rect corner inside for sink, outside for disc/diamond;
        // triangle excludes its top-right corner
        let sink = kind_outline(&NodeKind::Sink);
        let disc = kind_outline(&NodeKind::Source);
        let dia = kind_outline(&NodeKind::Ai);
        let tri = kind_outline(&NodeKind::Filter);
        assert!(point_in_poly(&sink, 2.0, 2.0));
        assert!(!point_in_poly(&disc, 2.0, 2.0));
        assert!(!point_in_poly(&dia, 2.0, 2.0));
        assert!(!point_in_poly(&tri, MACHINE_W - 2.0, 2.0));
        assert!(point_in_poly(&tri, 2.0, MACHINE_H / 2.0), "triangle left edge");
    }

    #[test]
    fn point_in_poly_and_inset_outline() {
        let sq = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        assert!(point_in_poly(&sq, 5.0, 5.0));
        assert!(!point_in_poly(&sq, 15.0, 5.0));
        assert!(!point_in_poly(&sq[..2], 5.0, 5.0), "degenerate");
        assert!(!point_in_poly(&[], 0.0, 0.0));
        // concave: arrow-ish polygon
        let concave = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (5.0, 5.0), (0.0, 10.0)];
        assert!(point_in_poly(&concave, 2.0, 2.0));
        assert!(!point_in_poly(&concave, 8.0, 9.0), "notch is outside");
        // inset of a rect by d moves every corner inward by d (per-axis)
        let ins = inset_outline(&sq, 10.0, 10.0, 1.0);
        assert_eq!(ins[0], (1.0, 1.0));
        assert_eq!(ins[2], (9.0, 9.0));
        // over-inset clamps to the center, never negative
        let ins2 = inset_outline(&sq, 10.0, 10.0, 99.0);
        assert!(ins2.iter().all(|(x, y)| *x == 5.0 && *y == 5.0));
    }

    #[test]
    fn screen_world_round_trip() {
        let pan = (30.0, -10.0);
        let zoom = 1.5;
        let (wx, wy) = (200.0, 80.0);
        let (sx, sy) = world_to_screen(wx, wy, pan, zoom);
        let (bx, by) = screen_to_world(sx, sy, pan, zoom);
        assert!((bx - wx).abs() < 1e-4 && (by - wy).abs() < 1e-4);
    }

    #[test]
    fn belt_points_endpoints_and_monotone_progress() {
        let pts = belt_points((0.0, 0.0), (300.0, 100.0));
        assert_eq!(pts.len(), 17);
        assert_eq!(pts[0], (0.0, 0.0));
        assert_eq!(pts[16], (300.0, 100.0));
        for w in pts.windows(2) {
            assert!(w[1].0 >= w[0].0 - 1e-4, "x should not go backwards");
        }
    }

    #[test]
    fn belt_polygons_have_constant_width_everywhere() {
        // a curve, like a real belt: the old miter polygon pinched here
        let pts = belt_points((0.0, 0.0), (300.0, 100.0));
        let polys = belt_polygons(&pts, BELT_W, false);
        // one quad per segment (16) + one cap per point (17)
        assert_eq!(polys.len(), 16 + 17);
        for seg in &polys[..16] {
            assert_eq!(seg.len(), 4);
            // opposite quad edges are the two "width" edges: length == BELT_W
            let w1 = (seg[0].0 - seg[3].0).hypot(seg[0].1 - seg[3].1);
            let w2 = (seg[1].0 - seg[2].0).hypot(seg[1].1 - seg[2].1);
            assert!((w1 - BELT_W).abs() < 1e-3 && (w2 - BELT_W).abs() < 1e-3);
        }
        // caps: 12-gon discs of radius BELT_W/2 (base), squares (pixel)
        let cap = &polys[16];
        assert_eq!(cap.len(), 12);
        for p in cap {
            let r = (p.0 - pts[0].0).hypot(p.1 - pts[0].1);
            assert!((r - BELT_W / 2.0).abs() < 1e-3);
        }
        let sq = belt_polygons(&pts, BELT_W, true);
        assert_eq!(sq[16].len(), 4, "pixel caps are squares");
        let c = &sq[16];
        assert!((c[1].0 - c[0].0 - BELT_W).abs() < 1e-3);
    }

    #[test]
    fn belt_polygons_handle_degenerate_input() {
        assert!(belt_polygons(&[], BELT_W, false).is_empty());
        assert!(belt_polygons(&[(1.0, 1.0)], BELT_W, false).len() == 1, "single point = cap only");
        let dup = vec![(5.0, 5.0), (5.0, 5.0)];
        assert_eq!(belt_polygons(&dup, BELT_W, false).len(), 2, "zero-length seg skipped, caps kept");
    }

    #[test]
    fn stamp_connect_delete_through_the_format() {
        let mut m = EditorModel::new_empty();
        let a = m.stamp(NodeKind::Source, 60.0, 44.0);
        let b = m.stamp(NodeKind::Sink, 300.0, 44.0);
        assert!(m.connect(&a, &b).is_ok());
        assert!(m.connect(&a, &b).is_err(), "duplicate belt rejected");
        assert_eq!(m.graph.belts.len(), 1);
        assert!(m.validate_status().is_ok());
        m.delete_node(&a);
        assert_eq!(m.graph.belts.len(), 0);
        assert!(m.graph.nodes.get(&a).is_none());
    }

    #[test]
    fn nodes_can_be_separated_again_without_deleting_them() {
        // issue #43: wiring was one-way — this is the missing inverse
        let mut m = EditorModel::new_empty();
        let a = m.stamp(NodeKind::Source, 60.0, 44.0);
        let b = m.stamp(NodeKind::Sink, 300.0, 44.0);
        m.connect(&a, &b).unwrap();
        assert_eq!(m.graph.belts.len(), 1);
        m.disconnect(&a, &b).expect("belt exists");
        assert!(m.graph.belts.is_empty());
        assert_eq!(m.graph.nodes.len(), 2, "separating keeps both machines");
        assert!(m.status.contains("unwired"));
        // disconnecting what is not wired is an error, not a silent success
        assert!(m.disconnect(&a, &b).is_err());
        // ... and the belt can be made again
        m.connect(&a, &b).unwrap();
        assert_eq!(m.graph.belts.len(), 1);
    }

    #[test]
    fn a_belt_can_be_clicked_and_cut_where_it_is_painted() {
        let mut m = EditorModel::new_empty();
        let a = m.stamp(NodeKind::Source, 60.0, 44.0);
        let b = m.stamp(NodeKind::Sink, 420.0, 44.0);
        m.connect(&a, &b).unwrap();
        // the middle of the painted curve, in world coords
        let p1 = out_port(m.positions[&a]);
        let p2 = in_port(m.positions[&b]);
        let pts = belt_points(p1, p2);
        let mid = pts[pts.len() / 2];
        // a click far off the belt hits nothing
        assert!(hit_belt(&m.graph, &m.positions, mid.0, mid.1 + 200.0, 9.0).is_none());
        assert_eq!(hit_belt(&m.graph, &m.positions, mid.0, mid.1, 9.0), Some(0));
        let cut = m.delete_belt_at(mid.0, mid.1, 9.0).expect("belt cut");
        assert_eq!(cut, format!("{a} -> {b}"));
        assert!(m.graph.belts.is_empty());
        assert!(m.dirty);
        // nothing left to cut
        assert!(m.delete_belt_at(mid.0, mid.1, 9.0).is_none());
    }

    #[test]
    fn every_kind_explains_itself_and_suggests_a_word() {
        // issue #37: the help text exists for every kind and names it
        for kind in [
            NodeKind::Source,
            NodeKind::Filter,
            NodeKind::Transform,
            NodeKind::Ai,
            NodeKind::Sink,
        ] {
            let help = kind_help(&kind);
            assert!(help.starts_with(kind_label(&kind)), "{help}");
            assert!(help.len() > 40, "one useful sentence per kind");
            assert!(!kind_word_hint(&kind).is_empty());
        }
    }

    #[test]
    fn unverified_ai_node_blocks_validation() {
        let mut m = EditorModel::new_empty();
        let a = m.stamp(NodeKind::Source, 60.0, 44.0);
        let ai = m.stamp(NodeKind::Ai, 300.0, 44.0);
        let b = m.stamp(NodeKind::Sink, 540.0, 44.0);
        m.connect(&a, &ai).unwrap();
        m.connect(&ai, &b).unwrap();
        assert!(m.validate_status().is_err());
        assert!(m.compile().is_err(), "unverified AI node blocks compile");
    }

    #[test]
    fn save_panel_seed_starts_beside_a_saved_doc_and_in_cwd_for_untitled() {
        let cwd = Path::new("/work");
        // untitled: working directory + the default name
        assert_eq!(
            save_panel_seed(None, cwd, "untitled.dfactory"),
            (PathBuf::from("/work"), "untitled.dfactory".to_string())
        );
        // already saved: its own folder and file name, so saving keeps its place
        assert_eq!(
            save_panel_seed(Some(Path::new("/work/factories/demo.dfactory")), cwd, "untitled.dfactory"),
            (PathBuf::from("/work/factories"), "demo.dfactory".to_string())
        );
        // a bare relative name has no parent to start in
        assert_eq!(
            save_panel_seed(Some(Path::new("demo.json")), cwd, "untitled.dfactory"),
            (PathBuf::from("/work"), "demo.json".to_string())
        );
    }

    #[test]
    fn gate_result_is_applied_only_to_the_machine_it_was_drafted_for() {
        let mut m = EditorModel::new_empty();
        let f = m.stamp(NodeKind::Filter, 300.0, 44.0);
        m.target = "rust".to_string();
        let word = m.graph.nodes.get(&f).unwrap().word.clone();

        // a gated graph carrying a frozen rust contract for `f`
        let mut gated = m.graph.clone();
        let mut contract = datafactory_format::NodeContract {
            prompt: word.clone(),
            tests: vec![],
            examples: vec![],
            implementations: vec![datafactory_format::Implementation {
                target: "rust".to_string(),
                function: "|v| v".to_string(),
            }],
            frozen: None,
        };
        datafactory_backend::freeze_node(&mut contract);
        gated.nodes.get_mut(&f).unwrap().contract = Some(contract);

        // a stale result (machine renamed meanwhile) is refused, not applied
        m.dirty = false; // stamping dirtied it; nothing below may dirty it again
        assert!(m.apply_gated_contract(&f, "some older word", &gated).is_err());
        assert!(m.graph.nodes.get(&f).unwrap().contract.is_none());
        assert!(!m.dirty);

        // the matching one lands, freezes at v1, dirties the doc, and unblocks
        assert_eq!(m.apply_gated_contract(&f, &word, &gated), Ok(1));
        assert!(m.dirty);
        assert!(m.graph.nodes.get(&f).unwrap().contract.as_ref().unwrap().is_frozen());
        assert!(m.unimplemented_for_target("rust").is_empty());

        // an unknown machine is refused too
        assert!(m.apply_gated_contract(&"nope".to_string(), &word, &gated).is_err());
    }

    #[test]
    fn retyping_a_word_drops_the_frozen_record() {
        let mut m = EditorModel::new_empty();
        let f = m.stamp(NodeKind::Filter, 300.0, 44.0);
        m.graph.nodes.get_mut(&f).unwrap().contract = Some(datafactory_format::NodeContract {
            prompt: "keep .asc files".to_string(),
            tests: vec![],
            examples: vec![],
            implementations: vec![datafactory_format::Implementation {
                target: "python".to_string(),
                function: "lambda xs: xs".to_string(),
            }],
            frozen: None,
        });
        let contract = m
            .graph
            .nodes
            .get_mut(&f)
            .unwrap()
            .contract
            .as_mut()
            .unwrap();
        datafactory_backend::freeze_node(contract);
        assert!(m
            .graph
            .nodes
            .get(&f)
            .unwrap()
            .contract
            .as_ref()
            .unwrap()
            .is_frozen());

        // the same word leaves the verification alone
        m.set_word(&f, "keep .asc files".to_string());
        assert!(m
            .graph
            .nodes
            .get(&f)
            .unwrap()
            .contract
            .as_ref()
            .unwrap()
            .is_frozen());

        // a new word describes a different machine, so the stamp must go
        m.set_word(&f, "keep .png files".to_string());
        let c = m.graph.nodes.get(&f).unwrap().contract.as_ref().unwrap();
        assert!(c.frozen.is_none(), "retyping the word must not stay verified");
        assert!(!c.is_frozen());
        assert!(m.dirty);
    }

    #[test]
    fn valid_graph_can_still_name_machines_that_block_a_target() {
        let mut m = EditorModel::new_empty();
        let a = m.stamp(NodeKind::Source, 60.0, 44.0);
        let f = m.stamp(NodeKind::Filter, 300.0, 44.0);
        let b = m.stamp(NodeKind::Sink, 540.0, 44.0);
        m.connect(&a, &f).unwrap();
        m.connect(&f, &b).unwrap();
        // Self-consistent document: validation is graph-level and says so ...
        assert!(m.validate_status().is_ok());
        // ... while compile asks per target, and the filter has no recipe yet.
        m.target = "rust".to_string();
        assert_eq!(m.unimplemented_for_target("rust"), vec![f.clone()]);
        assert!(m.compile().is_err());
        // A recipe for one target only satisfies that target.
        m.graph.nodes.get_mut(&f).unwrap().contract = Some(datafactory_format::NodeContract {
            prompt: "keep matching rows".to_string(),
            tests: vec![],
            examples: vec![],
            implementations: vec![datafactory_format::Implementation {
                target: "javascript".to_string(),
                function: "(x) => x".to_string(),
            }],
            frozen: None,
        });
        assert!(m.unimplemented_for_target("javascript").is_empty());
        assert_eq!(m.unimplemented_for_target("rust"), vec![f.clone()]);
    }

    #[test]
    fn save_and_open_round_trip_keeps_positions_in_sidecar_not_graph() {
        let dir = std::env::temp_dir().join(format!("df-app-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("factory.json");
        let mut m = EditorModel::new_empty();
        m.path = Some(f.clone());
        let a = m.stamp(NodeKind::Source, 60.0, 44.0);
        m.ui_scale = 1.5;
        m.font_scale = 1.25;
        m.show_output = false;
        m.show_inspector = false;
        m.right_panel_w = 22.5;
        m.output_h = 16.0;
        m.theme = ThemeId::Base;
        m.snap_to_grid = true;
        m.theme_fonts = false;
        m.ui_font = Some("Comic Sans MS".to_string());
        m.mono_font = Some("Fira Code".to_string());
        m.save().unwrap();
        // canonical file holds no view state
        let raw = std::fs::read_to_string(&f).unwrap();
        assert!(!raw.contains("positions"));
        assert!(!raw.contains("ui_scale"));
        assert!(!raw.contains("font_scale"));
        assert!(!raw.contains("show_output"));
        assert!(!raw.contains("right_panel_w"));
        assert!(!raw.contains("output_h"));
        assert!(!raw.contains("\"theme\""));
        assert!(!raw.contains("natural_scroll"));
        assert!(!raw.contains("snap_to_grid"));
        assert!(!raw.contains("theme_fonts"));
        assert!(!raw.contains("ui_font"));
        assert!(!raw.contains("Comic Sans"));
        assert!(raw.contains("format_version"));
        // sidecar holds them
        assert!(view_path(&f).exists());
        let sidecar = std::fs::read_to_string(view_path(&f)).unwrap();
        assert!(!sidecar.contains("\"theme\""), "theme is app-global, never in the sidecar");
        assert!(
            !sidecar.contains("ui_scale") && !sidecar.contains("font_scale"),
            "UI scale + font size are app-global (issue #42), never per file"
        );
        assert_eq!(sidecar_theme(&f), None, "saving drops the legacy theme key");
        let mut m2 = EditorModel::open(&f).unwrap();
        assert_eq!(m2.positions.get(&a), m.positions.get(&a));
        assert_eq!(m2.ui_scale, 1.0, "reopening does not resurrect a per-file scale");
        assert_eq!(m2.font_scale, 1.0);
        assert!(!m2.show_output && !m2.show_inspector);
        assert!((m2.right_panel_w - 22.5).abs() < 1e-6, "pane width round-trips");
        assert!((m2.output_h - 16.0).abs() < 1e-6, "output height round-trips");
        assert_eq!(m2.theme, ThemeId::Pixel, "theme does not round-trip through the sidecar");
        assert!(m2.snap_to_grid);
        assert!(!m2.theme_fonts, "theme_fonts round-trips through the sidecar");
        assert_eq!(m2.ui_font.as_deref(), Some("Comic Sans MS"));
        assert_eq!(m2.machine_font, None);
        assert_eq!(m2.mono_font.as_deref(), Some("Fira Code"));
        assert_eq!(m2.user_font(FontSlot::Ui).map(|s| s.as_str()), Some("Comic Sans MS"));
        assert_eq!(m2.user_font(FontSlot::Machine), None);
        m2.set_user_font(FontSlot::Machine, Some("Inter".to_string()));
        assert_eq!(m2.user_font(FontSlot::Machine).map(|s| s.as_str()), Some("Inter"));
        m2.set_user_font(FontSlot::Machine, None);
        assert_eq!(m2.user_font(FontSlot::Machine), None);
        assert_eq!(m2.graph.nodes.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn legacy_sidecar_theme_is_read_for_migration_and_never_written() {
        let dir = std::env::temp_dir().join(format!("df-app-theme-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("factory.dfactory");
        let mut g = EditorModel::new_empty();
        g.path = Some(f.clone());
        g.save().unwrap();
        // a sidecar written before the theme moved into the app-global config
        std::fs::write(
            view_path(&f),
            r#"{"positions":{},"ui_scale":1.25,"theme":"blueprint"}"#,
        )
        .unwrap();
        assert_eq!(
            sidecar_theme(&f),
            Some(ThemeId::Blueprint),
            "a sidecar that still contains theme deserializes"
        );
        // the model reads it only so the view can seed the global theme from it
        let mut m = EditorModel::open(&f).unwrap();
        assert_eq!(m.theme, ThemeId::Blueprint);
        // saving keeps positions and drops the theme key (and the old per-file
        // scales, which moved to `config.json`)
        m.save().unwrap();
        assert_eq!(sidecar_theme(&f), None, "saving drops the legacy theme key");
        let sidecar = std::fs::read_to_string(view_path(&f)).unwrap();
        assert!(sidecar.contains("positions"));
        assert!(!sidecar.contains("\"theme\""));
        // serialising view state never emits a theme either (theme_fonts stays)
        let raw = serde_json::to_string(&ViewState { theme: ThemeId::Base, ..ViewState::default() })
            .unwrap();
        assert!(!raw.contains("\"theme\":"));
        assert!(raw.contains("\"theme_fonts\":"));
        // nothing to seed: a sidecar without a theme, and no sidecar at all
        std::fs::write(view_path(&f), r#"{"positions":{}}"#).unwrap();
        assert_eq!(sidecar_theme(&f), None);
        assert_eq!(sidecar_theme(&dir.join("never-saved.dfactory")), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn ui_scale_steps_clamp_and_defaults() {
        assert!((step_ui_scale(1.0, true) - 1.25).abs() < 1e-6);
        assert!((step_ui_scale(1.25, false) - 1.0).abs() < 1e-6);
        assert_eq!(step_ui_scale(MAX_UI_SCALE, true), MAX_UI_SCALE);
        assert_eq!(step_ui_scale(MIN_UI_SCALE, false), MIN_UI_SCALE);
        assert_eq!(clamp_ui_scale(99.0), MAX_UI_SCALE);
        assert!((rem_px(1.0) - REM_BASE).abs() < 1e-6);
        assert!((rem_px(2.0) - 32.0).abs() < 1e-6);
        // sidecars written before these fields existed get defaults
        let old: ViewState = serde_json::from_str(r#"{"positions":{}}"#).unwrap();
        assert!((step_font_scale(1.0, true) - 1.25).abs() < 1e-6);
        assert_eq!(step_font_scale(MAX_UI_SCALE, true), MAX_UI_SCALE);
        assert_eq!(step_font_scale(MIN_UI_SCALE, false), MIN_UI_SCALE);
        assert!(old.show_output && old.show_inspector);
        assert_eq!(old.right_panel_w, 18.75, "old sidecars default the right panel");
        assert_eq!(old.output_h, 11.25, "old sidecars default the output panel");
        assert_eq!(old.theme, ThemeId::Pixel, "old sidecars default to pixel");
        assert!(!old.snap_to_grid, "old sidecars default to free placement");
        assert!(old.theme_fonts, "old sidecars default theme_fonts to ON");
        assert_eq!(old.ui_font, None, "old sidecars default fonts to unset");
        assert_eq!(old.machine_font, None);
        assert_eq!(old.mono_font, None);
        // the model's scales are mirrors of the app-global config, so a fresh
        // model starts at 100% and the view overrides it from `config.json`
        assert_eq!(EditorModel::new_empty().ui_scale, 1.0);
        assert_eq!(EditorModel::new_empty().font_scale, 1.0);
        assert_eq!(ViewState::default().theme, ThemeId::Pixel);
        assert!(!ViewState::default().snap_to_grid);
        assert_eq!(EditorModel::new_empty().theme, ThemeId::Pixel);
        assert!(!EditorModel::new_empty().snap_to_grid);
        assert!(ViewState::default().theme_fonts);
        assert_eq!(ViewState::default().ui_font, None);
        assert!(EditorModel::new_empty().theme_fonts);
        assert_eq!(EditorModel::new_empty().mono_font, None);
        assert_eq!(ViewState::default().right_panel_w, 18.75);
        assert_eq!(ViewState::default().output_h, 11.25);
        assert_eq!(EditorModel::new_empty().right_panel_w, 18.75);
        assert_eq!(EditorModel::new_empty().output_h, 11.25);
        assert_eq!(Workspace::new().tree_w, 13.0);
    }

    #[test]
    fn pane_sizes_clamp_on_load() {
        // pure clamps (drag + load share them)
        assert_eq!(clamp_panel_w(1.0), MIN_PANEL_W);
        assert_eq!(clamp_panel_w(999.0), MAX_PANEL_W);
        assert_eq!(clamp_panel_w(20.0), 20.0);
        assert_eq!(clamp_output_h(0.5), MIN_OUTPUT_H);
        assert_eq!(clamp_output_h(99.0), MAX_OUTPUT_H);
        assert_eq!(clamp_output_h(11.25), 11.25);
        assert_eq!(clamp_tree_w(1.0), MIN_TREE_W);
        assert_eq!(clamp_tree_w(99.0), MAX_TREE_W);
        assert_eq!(clamp_tree_w(13.0), 13.0);
        // a sidecar with wild pane sizes loads clamped (docs/UI.md "Panels")
        let dir = test_dir("panes");
        let f = dir.join("factory.dfactory");
        let mut m = EditorModel::new_empty();
        m.path = Some(f.clone());
        m.save().unwrap();
        let mut vs: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(view_path(&f)).unwrap()).unwrap();
        vs["right_panel_w"] = serde_json::json!(99.0);
        vs["output_h"] = serde_json::json!(0.0);
        std::fs::write(view_path(&f), serde_json::to_string(&vs).unwrap()).unwrap();
        let m2 = EditorModel::open(&f).unwrap();
        assert_eq!(m2.right_panel_w, MAX_PANEL_W, "pane width clamps on load");
        assert_eq!(m2.output_h, MIN_OUTPUT_H, "output height clamps on load");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn grid_step_keeps_lines_readable_at_any_zoom() {
        assert_eq!(grid_step(CELL_W, 1.0), 1);
        assert_eq!(grid_step(CELL_W, 0.3), 2, "36px cells step up to 72px");
        assert_eq!(grid_step(CELL_H, 0.3), 2, "26px cells step up to 53px");
        assert_eq!(grid_step(CELL_W, 0.1), 4, "12px cells step to 48px");
        assert_eq!(grid_step(CELL_W, 2.5), 1, "never subdivide when zoomed in");
        // spacing invariant
        for z in [0.3, 0.5, 1.0, 1.7, 2.5] {
            let s = grid_step(CELL_W, z);
            assert!(CELL_W * z * s as f32 >= 44.0 || s == 1);
            assert_eq!(s & (s - 1), 0, "step must be a power of two");
        }
    }

    #[test]
    fn stamp_respects_the_snap_setting() {
        let mut m = EditorModel::new_empty();
        // default: free placement, centered on cursor, no snap
        let a = m.stamp(NodeKind::Source, 130.0, 90.0);
        let p = m.positions[&a];
        assert!((p.x - (130.0 - MACHINE_W / 2.0)).abs() < 1e-4);
        assert!((p.y - (90.0 - MACHINE_H / 2.0)).abs() < 1e-4);
        // snap on: lands in the CENTRE of the cell under the cursor (issue #40)
        m.snap_to_grid = true;
        let b = m.stamp(NodeKind::Sink, 130.0, 90.0);
        assert_eq!(
            m.positions[&b],
            snap(Pos {
                x: 130.0 - MACHINE_W / 2.0,
                y: 90.0 - MACHINE_H / 2.0,
            })
        );
        let p = m.positions[&b];
        // cell (1, 1) is 120..240 on both axes, so its centre is 180, 180
        assert_eq!(p.x + MACHINE_W / 2.0, CELL_W * 1.5);
        assert_eq!(p.y + MACHINE_H / 2.0, CELL_H * 1.5);
    }

    #[test]
    fn cell_of_anchors_at_origin() {
        assert_eq!(cell_of(0.0, 0.0), (0, 0));
        assert_eq!(cell_of(CELL_W - 0.1, CELL_H - 0.1), (0, 0));
        assert_eq!(cell_of(CELL_W, CELL_H), (1, 1));
        assert_eq!(cell_of(-1.0, -1.0), (-1, -1));
    }

    #[test]
    fn wheel_zoom_is_one_way_and_clamped() {
        // issue #41: no direction setting — the wheel up always zooms in
        let up = -72.0;
        let down = 72.0;
        assert!(wheel_zoom(1.0, up) > 1.0, "scroll up zooms in");
        assert!(wheel_zoom(1.0, down) < 1.0, "scroll down zooms out");
        // a click back up brings it back, and a bigger wheel delta zooms further
        assert!((wheel_zoom(wheel_zoom(1.0, down), up) - 1.0).abs() < 0.02);
        assert!(wheel_zoom(1.0, up * 2.0) > wheel_zoom(1.0, up));
        // clamped at both ends
        assert_eq!(wheel_zoom(2.5, up), 2.5);
        assert_eq!(wheel_zoom(0.3, down), 0.3);
        // nothing to do at the limits: the handler compares before repainting
        assert_eq!(wheel_zoom(2.5, 0.0), 2.5);
    }

    #[test]
    fn auto_layout_orders_by_depth() {
        let mut g = Graph::new();
        g.add_node(Node { id: "s".into(), kind: NodeKind::Source, word: "s".into(), contract: None }).unwrap();
        g.add_node(Node { id: "t".into(), kind: NodeKind::Transform, word: "t".into(), contract: None }).unwrap();
        g.add_node(Node { id: "k".into(), kind: NodeKind::Sink, word: "k".into(), contract: None }).unwrap();
        g.connect(PortRef { node: "s".into(), port: "out".into() }, PortRef { node: "t".into(), port: "in".into() }).unwrap();
        g.connect(PortRef { node: "t".into(), port: "out".into() }, PortRef { node: "k".into(), port: "in".into() }).unwrap();
        let pos = auto_layout(&g);
        assert!(pos["s"].x < pos["t"].x && pos["t"].x < pos["k"].x);
    }
    fn test_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "df-ws-test-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn classify_text_factory_vs_text() {
        let graph_json = r#"{"format_version":2,"nodes":{},"belts":[]}"#;
        assert_eq!(classify_text(graph_json), DocKind::Factory);
        assert_eq!(classify_text("fn main() { println!(\"hi\"); }"), DocKind::Text);
        assert_eq!(classify_text(""), DocKind::Text);
        assert_eq!(classify_text("{\"not\": \"a graph\"}"), DocKind::Text);
    }

    #[test]
    fn classify_file_extension_rules() {
        let graph_json = r#"{"format_version":2,"nodes":{},"belts":[]}"#;
        let p = |name: &str| PathBuf::from(name);
        // .dfactory => factory by extension (parsed as graph JSON on open)
        assert_eq!(classify_file(&p("a.dfactory"), graph_json), DocKind::Factory);
        assert_eq!(classify_file(&p("a.DFACTORY"), graph_json), DocKind::Factory);
        // .json => content sniff (backward compatibility)
        assert_eq!(classify_file(&p("b.json"), graph_json), DocKind::Factory);
        assert_eq!(classify_file(&p("c.json"), "not json"), DocKind::Text);
        assert_eq!(classify_file(&p("d.JSON"), graph_json), DocKind::Factory);
        // any other extension, or none => text, even with graph-looking content
        assert_eq!(classify_file(&p("e.txt"), graph_json), DocKind::Text);
        assert_eq!(classify_file(&p("f.rs"), graph_json), DocKind::Text);
        assert_eq!(classify_file(&p("noext"), graph_json), DocKind::Text);
    }

    #[test]
    fn factory_save_path_and_view_path_naming() {
        assert_eq!(
            factory_save_path(Path::new("/x/demo")),
            PathBuf::from("/x/demo.dfactory")
        );
        // explicit extensions kept; idempotent
        assert_eq!(
            factory_save_path(Path::new("/x/demo.dfactory")),
            PathBuf::from("/x/demo.dfactory")
        );
        assert_eq!(
            factory_save_path(Path::new("/x/demo.json")),
            PathBuf::from("/x/demo.json")
        );
        let once = factory_save_path(Path::new("/x/demo"));
        assert_eq!(factory_save_path(&once), once);
        // sidecar stays <file>.view.json, so foo.dfactory.view.json
        assert_eq!(
            view_path(Path::new("/x/demo.dfactory")),
            PathBuf::from("/x/demo.dfactory.view.json")
        );
        assert_eq!(
            view_path(Path::new("/x/demo.json")),
            PathBuf::from("/x/demo.json.view.json")
        );
    }

    #[test]
    fn neither_the_graph_nor_the_sidecar_records_agents() {
        // Format invariant 1: configured agents are app-global user config and
        // never reach the canonical graph or the interface-local sidecar.
        let d = test_dir("no-agents");
        let f = d.join("factory.dfactory");
        let mut m = EditorModel::new_empty();
        m.path = Some(f.clone());
        m.save().unwrap();
        let graph = std::fs::read_to_string(&f).unwrap().to_lowercase();
        assert!(!graph.contains("agent"), "graph mentions agents: {graph}");
        let sidecar: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(view_path(&f)).unwrap()).unwrap();
        let keys: Vec<String> = sidecar
            .as_object()
            .expect("sidecar is an object")
            .keys()
            .map(|k| k.to_lowercase())
            .collect();
        for banned in ["agent", "command", "args", "env", "main"] {
            assert!(
                !keys.iter().any(|k| k == banned),
                "sidecar records '{banned}': {keys:?}"
            );
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn save_as_extensionless_writes_dfactory_plus_sidecar() {
        let d = test_dir("saveas");
        let target = d.join("demo"); // no extension
        let mut m = EditorModel::new_empty();
        m.stamp(NodeKind::Source, 10.0, 10.0);
        m.save_as(target.clone()).unwrap();
        let written = d.join("demo.dfactory");
        assert!(written.exists(), "factory must be written as demo.dfactory");
        assert!(!target.exists(), "extensionless path must not be written");
        assert_eq!(m.path.as_deref(), Some(written.as_path()));
        assert!(view_path(&written).exists(), "sidecar demo.dfactory.view.json");
        let raw = std::fs::read_to_string(&written).unwrap();
        assert!(raw.contains("format_version"));
        // reopening the .dfactory classifies as a factory
        let mut ws = Workspace::new();
        ws.open_file(&written).unwrap();
        assert_eq!(ws.kind(0), DocKind::Factory);
        // an explicit extension is kept as-is
        let t2 = d.join("named.json");
        let mut m2 = EditorModel::new_empty();
        m2.save_as(t2.clone()).unwrap();
        assert!(t2.exists());
        assert!(!d.join("named.json.dfactory").exists());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn workspace_open_file_classifies_by_extension() {
        let d = test_dir("classify");
        let graph_json = r#"{"format_version":2,"nodes":{},"belts":[]}"#;
        let f_df = d.join("a.dfactory");
        let f_json_graph = d.join("b.json");
        let f_json_text = d.join("c.json");
        let f_txt_graph = d.join("d.txt");
        let f_noext = d.join("e");
        std::fs::write(&f_df, graph_json).unwrap();
        std::fs::write(&f_json_graph, graph_json).unwrap();
        std::fs::write(&f_json_text, "just text").unwrap();
        std::fs::write(&f_txt_graph, graph_json).unwrap(); // graph content, wrong extension
        std::fs::write(&f_noext, graph_json).unwrap(); // graph content, no extension
        let mut ws = Workspace::new();
        ws.open_file(&f_df).unwrap();
        ws.open_file(&f_json_graph).unwrap();
        ws.open_file(&f_json_text).unwrap();
        ws.open_file(&f_txt_graph).unwrap();
        ws.open_file(&f_noext).unwrap();
        let kinds: Vec<DocKind> = (0..ws.docs.len()).map(|i| ws.kind(i)).collect();
        assert_eq!(
            kinds,
            vec![
                DocKind::Factory, // .dfactory
                DocKind::Factory, // .json sniffed as graph
                DocKind::Text,    // .json sniffed as text
                DocKind::Text,    // .txt
                DocKind::Text,    // no extension
            ]
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn workspace_open_file_classifies_and_reuses_tabs() {
        let d = test_dir("open");
        let fjson = d.join("a.json");
        let frs = d.join("b.rs");
        std::fs::write(&fjson, r#"{"format_version":2,"nodes":{},"belts":[]}"#).unwrap();
        std::fs::write(&frs, "fn main() {}").unwrap();
        let mut ws = Workspace::new();
        ws.open_file(&fjson).unwrap();
        ws.open_file(&frs).unwrap();
        assert_eq!(ws.docs.len(), 2);
        assert_eq!(ws.kind(0), DocKind::Factory);
        assert_eq!(ws.kind(1), DocKind::Text);
        assert_eq!(ws.active, 1);
        assert_eq!(ws.tab_name(1), "b.rs");
        // reopening the same file activates the existing tab instead of duplicating
        ws.open_file(&fjson).unwrap();
        assert_eq!(ws.docs.len(), 2);
        assert_eq!(ws.active, 0);
    }

    #[test]
    fn workspace_open_path_dispatches_file_vs_folder() {
        let d = test_dir("path");
        let f = d.join("x.txt");
        std::fs::write(&f, "hello").unwrap();
        let mut ws = Workspace::new();
        ws.open_path(&d).unwrap();
        assert_eq!(ws.root.as_deref(), Some(d.as_path()));
        assert!(ws.docs.is_empty());
        ws.open_path(&f).unwrap();
        assert_eq!(ws.docs.len(), 1);
        assert!(ws.open_path(&d.join("missing")).is_err());
    }

    #[test]
    fn workspace_close_tab_dirty_rules() {
        let d = test_dir("close");
        let f = d.join("t.txt");
        std::fs::write(&f, "abc").unwrap();
        let mut ws = Workspace::new();
        ws.open_file(&f).unwrap();
        // parked text doc starts clean; closing works
        assert_eq!(ws.close_tab(0), CloseTab::Closed);
        assert!(ws.is_empty());
        // dirty parked doc needs confirm
        ws.open_file(&f).unwrap();
        if let Doc::Text(t) = &mut ws.docs[0] {
            t.type_char('x');
        }
        assert!(ws.dirty(0));
        assert_eq!(ws.close_tab(0), CloseTab::NeedsConfirm);
        assert_eq!(ws.docs.len(), 1, "dirty tab is not closed without confirm");
        ws.close_tab_force(0);
        assert!(ws.is_empty());
    }

    #[test]
    fn text_doc_edit_and_save_round_trip() {
        let d = test_dir("edit");
        let f = d.join("edit.rs");
        std::fs::write(&f, "fn main() {}").unwrap();
        let mut t = TextDoc::new(f.clone(), std::fs::read_to_string(&f).unwrap());
        assert!(!t.dirty);
        t.type_char('!');
        t.backspace();
        t.type_char(' ');
        assert!(t.dirty);
        assert_eq!(t.content, "fn main() {} ");
        t.save().unwrap();
        assert!(!t.dirty);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "fn main() {} ");
        // untitled needs Save As
        let mut u = TextDoc::untitled();
        u.type_char('a');
        assert!(u.save().is_err());
        let target = d.join("out.txt");
        u.save_as(target.clone()).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "a");
        assert_eq!(u.path.as_deref(), Some(target.as_path()));
    }

    #[test]
    fn scan_tree_skips_and_sorts_and_follows_expansion() {
        let d = test_dir("tree");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::create_dir_all(d.join("target")).unwrap();
        std::fs::create_dir_all(d.join("node_modules")).unwrap();
        std::fs::create_dir_all(d.join("docs")).unwrap();
        std::fs::write(d.join("b.rs"), "").unwrap();
        std::fs::write(d.join("a.rs"), "").unwrap();
        std::fs::write(d.join("src").join("main.rs"), "").unwrap();
        std::fs::write(d.join("docs").join("x.md"), "").unwrap();
        std::fs::write(d.join(".hidden"), "").unwrap();
        let mut expanded = std::collections::BTreeSet::new();
        expanded.insert(d.clone());
        let tree = scan_tree(&d, &expanded);
        let names: Vec<&str> = tree.iter().map(|e| e.name.as_str()).collect();
        // dirs first (alpha), then files (alpha); hidden/build dirs skipped
        assert_eq!(names, ["docs", "src", "a.rs", "b.rs"]);
        assert!(tree.iter().all(|e| e.depth == 0));
        // expand src -> its child appears at depth 1
        expanded.insert(d.join("src"));
        let tree = scan_tree(&d, &expanded);
        let main = tree.iter().find(|e| e.name == "main.rs").unwrap();
        assert_eq!(main.depth, 1);
        assert!(!main.is_dir);
        // collapsed docs shows no x.md
        assert!(!tree.iter().any(|e| e.name == "x.md"));
    }

    #[test]
    fn factory_dirty_flag_set_on_mutations_and_cleared_on_save() {
        let d = test_dir("dirty");
        let f = d.join("f.json");
        let mut m = EditorModel::new_empty();
        m.path = Some(f.clone());
        assert!(!m.dirty);
        let a = m.stamp(NodeKind::Source, 10.0, 10.0);
        assert!(m.dirty, "stamp marks dirty");
        m.save().unwrap();
        assert!(!m.dirty, "save clears dirty");
        let b = m.stamp(NodeKind::Sink, 200.0, 10.0);
        m.connect(&a, &b).unwrap();
        assert!(m.dirty);
        m.set_word(&a, "read rows".into());
        m.move_node(&a, Pos { x: 1.0, y: 2.0 });
        m.delete_node(&b);
        assert!(m.dirty);
        // save_as sets the path and clears dirty
        let mut u = EditorModel::new_empty();
        u.stamp(NodeKind::Source, 0.0, 0.0);
        assert!(u.dirty && u.path.is_none());
        u.save_as(f.clone()).unwrap();
        assert!(!u.dirty);
        assert!(f.exists());
    }

    #[test]
    fn push_converted_adds_unsaved_factory_tab() {
        let mut ws = Workspace::new();
        let mut g = Graph::new();
        g.add_node(Node { id: "s".into(), kind: NodeKind::Source, word: "read".into(), contract: None }).unwrap();
        ws.push_converted(g, "main.rs");
        assert_eq!(ws.docs.len(), 1);
        assert_eq!(ws.kind(0), DocKind::Factory);
        assert_eq!(ws.active, 0);
        match &ws.docs[0] {
            Doc::Factory(m) => {
                assert!(m.dirty);
                assert!(m.path.is_none());
                assert_eq!(m.positions.len(), 1, "auto layout ran");
                assert!(m.status.contains("main.rs"));
            }
            _ => panic!("expected factory doc"),
        }
    }

}
