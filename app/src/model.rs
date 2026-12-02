//! Editor model: pure logic with no gpui types, so it is unit-testable headless.
//!
//! All graph semantics come from `datafactory-format` (the canonical layer).
//! Machine positions are view state: they are kept OUT of the canonical graph
//! and persisted in a sidecar `<file>.view.json`, which is interface-local and
//! disposable — the format invariant "no rendering state in the format" holds.

use crate::theme::{ThemeId, default_theme};
use datafactory_format::{Graph, Node, NodeId, NodeKind, PortRef};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const CELL_W: f32 = 120.0;
pub const CELL_H: f32 = 88.0;
pub const MACHINE_W: f32 = 76.0;
pub const MACHINE_H: f32 = 52.0;
pub const PORT_R: f32 = 10.0;
pub const BELT_W: f32 = 6.0;

/// UI scale (chrome only — the stage keeps its own wheel zoom). Applied as the
/// gpui window rem size; all gpui shorthands (`px_*`, `p_*`, `gap_*`, `text_*`)
/// are rem-based, so this scales the whole UI like zooming a web page.
pub const REM_BASE: f32 = 16.0;
pub const MIN_UI_SCALE: f32 = 0.5;
pub const MAX_UI_SCALE: f32 = 2.5;
pub const UI_SCALE_STEP: f32 = 1.25;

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

fn default_true() -> bool {
    true
}

/// Sidecar view state. Never written into the canonical graph file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewState {
    #[serde(default)]
    pub positions: BTreeMap<NodeId, Pos>,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    #[serde(default = "default_true")]
    pub show_output: bool,
    #[serde(default = "default_true")]
    pub show_inspector: bool,
    /// UI theme (see `theme.rs`). Sidecars written before themes existed
    /// default to the default theme (pixel).
    #[serde(default = "default_theme")]
    pub theme: ThemeId,
    /// Natural scrolling: `None` = follow the system, `Some(true/false)` =
    /// on/off. Sidecars written before this field existed get `None` (system).
    #[serde(default)]
    pub natural_scroll: Option<bool>,
    /// Snap machine placement to the grid. Off by default (free placement);
    /// sidecars written before this field existed get `false`.
    #[serde(default)]
    pub snap_to_grid: bool,
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            positions: BTreeMap::new(),
            ui_scale: default_ui_scale(),
            show_output: true,
            show_inspector: true,
            theme: default_theme(),
            natural_scroll: None,
            snap_to_grid: false,
        }
    }
}

pub fn view_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_string_lossy().into_owned();
    s.push_str(".view.json");
    PathBuf::from(s)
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
    pub ui_scale: f32,
    pub show_output: bool,
    pub show_inspector: bool,
    pub theme: ThemeId,
    pub natural_scroll: Option<bool>,
    pub snap_to_grid: bool,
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
            show_output: true,
            show_inspector: true,
            theme: default_theme(),
            natural_scroll: None,
            snap_to_grid: false,
        }
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let graph = Graph::from_json(&text).map_err(|e| e.to_string())?;
        let sidecar = std::fs::read_to_string(view_path(path))
            .ok()
            .and_then(|t| serde_json::from_str::<ViewState>(&t).ok());
        let (positions, ui_scale, show_output, show_inspector, theme, natural_scroll, snap) =
            match sidecar {
                Some(v) => (
                    v.positions,
                    v.ui_scale,
                    v.show_output,
                    v.show_inspector,
                    v.theme,
                    v.natural_scroll,
                    v.snap_to_grid,
                ),
                None => (
                    auto_layout(&graph),
                    default_ui_scale(),
                    true,
                    true,
                    default_theme(),
                    None,
                    false,
                ),
            };
        let mut m = Self::new_empty();
        m.graph = graph;
        m.positions = positions;
        m.ui_scale = ui_scale;
        m.show_output = show_output;
        m.show_inspector = show_inspector;
        m.theme = theme;
        m.natural_scroll = natural_scroll;
        m.snap_to_grid = snap;
        m.path = Some(path.to_path_buf());
        m.status = format!("opened {}", path.display());
        Ok(m)
    }

    /// Save the canonical graph to `path` and the view state to the sidecar.
    pub fn save(&self) -> Result<(), String> {
        let path = self
            .path
            .clone()
            .ok_or_else(|| "no file path — start the app with a file argument or use Open".to_string())?;
        let text = self.graph.to_json().map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
        let vs = ViewState {
            positions: self.positions.clone(),
            ui_scale: self.ui_scale,
            show_output: self.show_output,
            show_inspector: self.show_inspector,
            theme: self.theme,
            natural_scroll: self.natural_scroll,
            snap_to_grid: self.snap_to_grid,
        };
        if let Ok(v) = serde_json::to_string_pretty(&vs) {
            let _ = std::fs::write(view_path(&path), v);
        }
        Ok(())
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
        self.status = format!("wired {from} -> {to}");
        Ok(())
    }

    pub fn delete_node(&mut self, id: &NodeId) {
        self.graph.nodes.remove(id);
        self.graph
            .belts
            .retain(|b| b.from.node != *id && b.to.node != *id);
        self.positions.remove(id);
        if self.selected.as_deref() == Some(id.as_str()) {
            self.selected = None;
        }
        if self.connect_from.as_deref() == Some(id.as_str()) {
            self.connect_from = None;
        }
        self.status = format!("deleted {id}");
    }

    pub fn set_word(&mut self, id: &NodeId, word: String) {
        if let Some(n) = self.graph.nodes.get_mut(id) {
            n.word = word;
        }
    }

    pub fn move_node(&mut self, id: &NodeId, pos: Pos) {
        self.positions.insert(id.clone(), pos);
    }

    pub fn validate_status(&self) -> Result<(), String> {
        datafactory_format::validate(&self.graph).map_err(|e| e.to_string())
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

/// The OS-level "natural scrolling" preference, resolved once and cached.
/// macOS: `defaults read -g com.apple.swipescrolldirection` (1 = natural; the key
/// is absent by default and macOS ships with natural ON, so a missing key = true).
/// Windows/Linux have no user-facing wheel-direction preference → false.
pub fn system_natural_scroll() -> bool {
    static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHED.get_or_init(|| {
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("defaults")
                .args(["read", "-g", "com.apple.swipescrolldirection"])
                .output()
                .ok()
                .map(|o| {
                    let txt = String::from_utf8_lossy(&o.stdout);
                    if o.status.success() {
                        !txt.trim().ends_with('0')
                    } else {
                        true // key absent: macOS default is natural on
                    }
                })
                .unwrap_or(true)
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    })
}

/// Resolve the tri-state setting: `None` = follow the system.
pub fn effective_natural_scroll(setting: Option<bool>) -> bool {
    setting.unwrap_or_else(system_natural_scroll)
}

/// Stage zoom after a wheel event. `delta_y` > 0 = scroll down. Traditional
/// direction: scroll up zooms in; natural inverts that (see docs/UI.md).
pub fn wheel_zoom(zoom: f32, delta_y: f32, natural_scroll: Option<bool>) -> f32 {
    let dy = if effective_natural_scroll(natural_scroll) {
        -delta_y
    } else {
        delta_y
    };
    (zoom * (1.0 - dy * 0.0015)).clamp(0.3, 2.5)
}

pub fn snap(p: Pos) -> Pos {
    Pos {
        x: (p.x / CELL_W).round() * CELL_W,
        y: (p.y / CELL_H).round() * CELL_H,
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

pub fn out_port(p: Pos) -> (f32, f32) {
    (p.x + MACHINE_W, p.y + MACHINE_H / 2.0)
}

pub fn in_port(p: Pos) -> (f32, f32) {
    (p.x, p.y + MACHINE_H / 2.0)
}

pub fn hit_machine(positions: &BTreeMap<NodeId, Pos>, wx: f32, wy: f32) -> Option<NodeId> {
    positions
        .iter()
        .filter(|(_, p)| {
            wx >= p.x && wx <= p.x + MACHINE_W && wy >= p.y && wy <= p.y + MACHINE_H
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

/// Offset polygon around a polyline (miter joins), for filling a thick belt.
pub fn thick_polyline(points: &[(f32, f32)], width: f32) -> Vec<(f32, f32)> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let half = width / 2.0;
    let mut left = Vec::with_capacity(points.len());
    let mut right = Vec::with_capacity(points.len());
    for i in 0..points.len() {
        let prev = points[i.saturating_sub(1)];
        let next = points[((i + 1) % points.len()).min(points.len() - 1)];
        let dx = next.0 - prev.0;
        let dy = next.1 - prev.1;
        let len = dx.hypot(dy).max(1e-6);
        let nx = -dy / len;
        let ny = dx / len;
        left.push((points[i].0 + nx * half, points[i].1 + ny * half));
        right.push((points[i].0 - nx * half, points[i].1 - ny * half));
    }
    left.into_iter().chain(right.into_iter().rev()).collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_rounds_to_grid() {
        assert_eq!(snap(Pos { x: 130.0, y: 90.0 }), Pos { x: 120.0, y: 88.0 });
        assert_eq!(snap(Pos { x: 0.0, y: 0.0 }), Pos { x: 0.0, y: 0.0 });
    }

    #[test]
    fn hit_machine_and_ports() {
        let mut pos = BTreeMap::new();
        pos.insert("a".to_string(), Pos { x: 0.0, y: 0.0 });
        assert_eq!(hit_machine(&pos, 10.0, 10.0), Some("a".to_string()));
        assert_eq!(hit_machine(&pos, 200.0, 10.0), None);
        assert_eq!(hit_port(&pos, MACHINE_W, MACHINE_H / 2.0), Some(("a".to_string(), true)));
        assert_eq!(hit_port(&pos, 0.0, MACHINE_H / 2.0), Some(("a".to_string(), false)));
        assert_eq!(hit_port(&pos, 40.0, 26.0), None);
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
    fn thick_polyline_brackets_the_line() {
        let pts = vec![(0.0, 0.0), (100.0, 0.0)];
        let poly = thick_polyline(&pts, 6.0);
        assert_eq!(poly.len(), 4);
        assert!(poly.iter().any(|p| (p.1 - 3.0).abs() < 1e-4));
        assert!(poly.iter().any(|p| (p.1 + 3.0).abs() < 1e-4));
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
    fn save_and_open_round_trip_keeps_positions_in_sidecar_not_graph() {
        let dir = std::env::temp_dir().join(format!("df-app-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("factory.json");
        let mut m = EditorModel::new_empty();
        m.path = Some(f.clone());
        let a = m.stamp(NodeKind::Source, 60.0, 44.0);
        m.ui_scale = 1.5;
        m.show_output = false;
        m.show_inspector = false;
        m.theme = ThemeId::Base;
        m.natural_scroll = Some(true);
        m.snap_to_grid = true;
        m.save().unwrap();
        // canonical file holds no view state
        let raw = std::fs::read_to_string(&f).unwrap();
        assert!(!raw.contains("positions"));
        assert!(!raw.contains("ui_scale"));
        assert!(!raw.contains("show_output"));
        assert!(!raw.contains("\"theme\""));
        assert!(!raw.contains("natural_scroll"));
        assert!(!raw.contains("snap_to_grid"));
        assert!(raw.contains("format_version"));
        // sidecar holds them
        assert!(view_path(&f).exists());
        let m2 = EditorModel::open(&f).unwrap();
        assert_eq!(m2.positions.get(&a), m.positions.get(&a));
        assert!((m2.ui_scale - 1.5).abs() < 1e-6);
        assert!(!m2.show_output && !m2.show_inspector);
        assert_eq!(m2.theme, ThemeId::Base);
        assert_eq!(m2.natural_scroll, Some(true));
        assert!(m2.snap_to_grid);
        assert_eq!(m2.graph.nodes.len(), 1);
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
        assert_eq!(old.ui_scale, 1.0);
        assert!(old.show_output && old.show_inspector);
        assert_eq!(old.theme, ThemeId::Pixel, "old sidecars default to pixel");
        assert_eq!(old.natural_scroll, None, "old sidecars default to system");
        assert!(!old.snap_to_grid, "old sidecars default to free placement");
        assert_eq!(ViewState::default().ui_scale, 1.0);
        assert_eq!(ViewState::default().theme, ThemeId::Pixel);
        assert_eq!(ViewState::default().natural_scroll, None);
        assert!(!ViewState::default().snap_to_grid);
        assert_eq!(EditorModel::new_empty().theme, ThemeId::Pixel);
        assert_eq!(EditorModel::new_empty().natural_scroll, None);
        assert!(!EditorModel::new_empty().snap_to_grid);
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
        // snap on: rounds to the cell corner
        m.snap_to_grid = true;
        let b = m.stamp(NodeKind::Sink, 130.0, 90.0);
        assert_eq!(m.positions[&b], snap(Pos { x: 130.0 - MACHINE_W / 2.0, y: 90.0 - MACHINE_H / 2.0 }));
        assert_eq!(m.positions[&b], Pos { x: 120.0, y: 88.0 });
    }

    #[test]
    fn cell_of_anchors_at_origin() {
        assert_eq!(cell_of(0.0, 0.0), (0, 0));
        assert_eq!(cell_of(119.9, 87.9), (0, 0));
        assert_eq!(cell_of(120.0, 88.0), (1, 1));
        assert_eq!(cell_of(-1.0, -1.0), (-1, -1));
    }

    #[test]
    fn natural_scroll_tri_state_resolves() {
        // explicit on/off always win
        assert!(effective_natural_scroll(Some(true)));
        assert!(!effective_natural_scroll(Some(false)));
        // None follows the system (cached; on this CI host: false, on macOS: the pref)
        assert_eq!(effective_natural_scroll(None), system_natural_scroll());
        // serialization: null = system
        assert_eq!(
            serde_json::to_string(&None::<bool>).unwrap(),
            "null"
        );
        let v: ViewState = serde_json::from_str(r#"{"natural_scroll":null}"#).unwrap();
        assert_eq!(v.natural_scroll, None);
        let v: ViewState = serde_json::from_str(r#"{"natural_scroll":false}"#).unwrap();
        assert_eq!(v.natural_scroll, Some(false));
    }

    #[test]
    fn wheel_zoom_direction_follows_the_setting() {
        // scroll up = delta_y < 0: traditional zooms in, natural zooms out
        let up = -72.0;
        let down = 72.0;
        assert!(wheel_zoom(1.0, up, Some(false)) > 1.0, "traditional: up = in");
        assert!(wheel_zoom(1.0, up, Some(true)) < 1.0, "natural: up = out");
        assert!(wheel_zoom(1.0, down, Some(false)) < 1.0, "traditional: down = out");
        assert!(wheel_zoom(1.0, down, Some(true)) > 1.0, "natural: down = in");
        // None resolves through the system pref (on this host: off/traditional)
        assert_eq!(
            wheel_zoom(1.0, up, None) > 1.0,
            !system_natural_scroll(),
            "system None must match the OS pref"
        );
        // clamped
        assert_eq!(wheel_zoom(2.5, up, Some(false)), 2.5);
        assert_eq!(wheel_zoom(0.3, down, Some(false)), 0.3);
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
}
