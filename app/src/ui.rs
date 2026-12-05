//! The GPUI view. Thin rendering layer over `EditorModel`; every graph
//! mutation goes through the canonical format. Positions/pan/zoom are view
//! state only — never written into the graph file.

use crate::actions::*;
use crate::feedback;
use crate::icons;
use crate::model::*;
use crate::textfield::{typed_char, FieldHit, FieldKey, TextField, TextFieldElement};
use crate::theme::{self as themes, FontSlot, Theme, ThemeId};
use crate::updates;
use datafactory_format::{Graph, NodeId, NodeKind};
use gpui::prelude::*;
use gpui::*;
use std::cell::{Cell, RefCell};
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

/// Inline chip glyph size (docs/UI.md "Icons"). Heroicons draw inside a padded
/// 24×24 box and read at 11px; a language mark is drawn to the edge of its box
/// (the JavaScript badge is full-bleed) and needs a step up to stay legible at
/// 1x DPI, where 11px sinks the Python and Rust detail into a blob.
const CHIP_ICON: f32 = 11.0;
const LANG_ICON: f32 = 14.0;

/// Font-size scale (`font_scale`, sidecar, Settings stepper) applied on top of
/// gpui's rem-based text shorthands at every text site in this file. The window
/// rem stays `REM_BASE x ui_scale`, so this scales TEXT ONLY — chrome layout is
/// untouched by it (gpui 0.2.2 has no window-level text-scale knob:
/// `with_text_style` refinements are overridden by every child that sets its own
/// `text_size`, so per-site multiplication is the simplest thing that works).
/// (docs/UI.md decision log 2026-12-03, item 4)
trait FsExt: Styled + Sized {
    /// text_xs (0.75rem) x fs
    fn t_xs(self, fs: f32) -> Self {
        self.text_size(rems(0.75 * fs))
    }
    /// text_sm (0.875rem) x fs
    fn t_sm(self, fs: f32) -> Self {
        self.text_size(rems(0.875 * fs))
    }
    /// an explicit px size x fs
    fn t_px(self, p: f32, fs: f32) -> Self {
        self.text_size(px(p * fs))
    }
}
impl<T: Styled> FsExt for T {}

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
    /// Workspace: open document tabs, optional project root, session chrome.
    pub ws: Workspace,
    /// Live state of the active TEXT document (factories live in `model`).
    pub text: TextDoc,
    /// Which tab is checked out into `model`/`text` (usize::MAX = none yet).
    loaded: usize,
    /// Tab awaiting a close confirmation (dirty) — inline strip, never a modal.
    confirm_close: Option<usize>,
    /// Settings font picker being edited: (slot, edit buffer).
    edit_font: Option<(FontSlot, TextField)>,
    /// Splitter drag in progress (pane edge being resized by the mouse).
    resize: Option<PaneResize>,
    /// App-global config (update check + theme) — persisted in the app data dir,
    /// never in a sidecar or the graph.
    app_config: updates::AppConfig,
    /// `config.json` already pins a theme. `false` on the first run after the
    /// theme left the sidecar, which enables the one-time migration seed.
    theme_pinned: bool,
    /// Newer release found (drives the titlebar Update button).
    update_available: Option<updates::UpdateInfo>,
    /// One-line result of the last update check (Settings panel).
    update_status: String,
    /// Update clicked with unsaved files — inline confirm strip, never a modal.
    confirm_update: bool,
    /// Configured agents (Zed-style set + one main). App-global user config:
    /// never written to the graph or the `.view.json` sidecar.
    agents: datafactory_backend::AgentStore,
    agents_path: PathBuf,
    /// True when the set came from `DATAFACTORY_AGENT_CONFIG` (legacy,
    /// session-only) and must not be persisted.
    agents_session_only: bool,
    /// Inline "Add custom agent" form (Settings panel).
    agent_draft: Option<AgentDraft>,
    agent_field: Option<AgentField>,
    /// ACP registry snapshot (Settings "Add from registry" list).
    registry: Option<datafactory_backend::Registry>,
    registry_status: String,
    registry_open: bool,
    /// Help → Send Feedback: the message being typed into the inline strip
    /// (`Some` while composing). Enter hands it to `feedback::open_issue`.
    feedback_draft: Option<TextField>,
    /// Inspector word field: the selected node plus its edit buffer
    /// (`None` when nothing is selected). Rebuilt from the graph, never a second
    /// copy of the document — see `sync_word_edit`.
    word_edit: Option<(NodeId, TextField)>,
    /// Where every field painted its text last frame (bounds, shaped line,
    /// scroll), keyed by the field's id — the hit-testing side of the ONE text
    /// field (`textfield.rs`), filled by `TextFieldElement::paint`.
    field_hits: Rc<RefCell<std::collections::BTreeMap<String, Rc<RefCell<FieldHit>>>>>,
    /// Left button is down inside this field id (drag-select in progress).
    field_selecting: Option<String>,
    /// Help → Getting Started / the welcome screen's guide chip: the in-app
    /// beginner guide, shown in the right panel in place of the inspector
    /// (issue #37).
    help_open: bool,
    /// Run was clicked on a document with no path yet: pick one in the save
    /// panel first, then run what was just saved.
    run_after_save: bool,
}

/// Settings "Add custom agent" draft. Values are edited in place by the lite
/// keystroke editor (gpui 0.2.2 has no text input widget).
#[derive(Clone, Default)]
struct AgentDraft {
    id: TextField,
    name: TextField,
    command: TextField,
    args: TextField,
    env: TextField,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AgentField {
    Id,
    Name,
    Command,
    Args,
    Env,
}

impl AgentField {
    fn label(self) -> &'static str {
        match self {
            AgentField::Id => "id",
            AgentField::Name => "name",
            AgentField::Command => "command",
            AgentField::Args => "args",
            AgentField::Env => "env",
        }
    }

    /// What the field expects, shown inside it as placeholder text.
    fn hint(self) -> &'static str {
        match self {
            AgentField::Id => "key to store it under, e.g. my-agent",
            AgentField::Name => "display name (defaults to the id)",
            AgentField::Command => "the ACP-speaking binary, e.g. opencode",
            AgentField::Args => "space-separated arguments, e.g. acp",
            AgentField::Env => "KEY=VALUE;KEY2=VALUE2 (optional)",
        }
    }

    fn next(self) -> Option<AgentField> {
        match self {
            AgentField::Id => Some(AgentField::Name),
            AgentField::Name => Some(AgentField::Command),
            AgentField::Command => Some(AgentField::Args),
            AgentField::Args => Some(AgentField::Env),
            AgentField::Env => None,
        }
    }
}

/// Load the configured agent store at startup. `DATAFACTORY_AGENT_CONFIG`
/// (legacy single-agent file) is session-only; `DATAFACTORY_AGENTS` names a
/// store file to persist to; otherwise the app-global `agents.json` is used.
/// A corrupt or unreadable file yields an empty store plus the reason, so the
/// status bar can say why the list is empty instead of silently dropping agents.
fn load_agents() -> (
    datafactory_backend::AgentStore,
    PathBuf,
    bool,
    Option<String>,
) {
    if let Ok(p) = std::env::var("DATAFACTORY_AGENT_CONFIG") {
        if !p.is_empty() {
            let path = PathBuf::from(p);
            let (store, err) = load_store(&path);
            return (store, path, true, err);
        }
    }
    let path = std::env::var_os("DATAFACTORY_AGENTS")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(datafactory_backend::default_store_path);
    let (store, err) = load_store(&path);
    (store, path, false, err)
}

fn load_store(path: &std::path::Path) -> (datafactory_backend::AgentStore, Option<String>) {
    match datafactory_backend::AgentStore::load_optional(path) {
        Ok(Some(store)) => (store, None),
        Ok(None) => (datafactory_backend::AgentStore::new(), None),
        Err(e) => (
            datafactory_backend::AgentStore::new(),
            Some(format!("agents: {e}")),
        ),
    }
}

impl AgentDraft {
    fn field_mut(&mut self, field: AgentField) -> &mut TextField {
        match field {
            AgentField::Id => &mut self.id,
            AgentField::Name => &mut self.name,
            AgentField::Command => &mut self.command,
            AgentField::Args => &mut self.args,
            AgentField::Env => &mut self.env,
        }
    }

    fn field(&self, field: AgentField) -> &TextField {
        match field {
            AgentField::Id => &self.id,
            AgentField::Name => &self.name,
            AgentField::Command => &self.command,
            AgentField::Args => &self.args,
            AgentField::Env => &self.env,
        }
    }

    fn entry(&self) -> Result<(String, datafactory_backend::AgentEntry), String> {
        let id = self.id.as_str().trim().to_string();
        if id.is_empty() {
            return Err("agent id is required".to_string());
        }
        let command = self.command.as_str().trim().to_string();
        if command.is_empty() {
            return Err("agent command is required".to_string());
        }
        let entry = datafactory_backend::AgentEntry {
            name: if self.name.as_str().trim().is_empty() {
                id.clone()
            } else {
                self.name.as_str().trim().to_string()
            },
            command,
            args: split_words(self.args.as_str()),
            env: parse_env(self.env.as_str())?,
            ..Default::default()
        };
        Ok((id, entry))
    }
}

/// Split a one-line args field on whitespace, honoring simple quotes.
fn split_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in text.chars() {
        match (quote, ch) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => quote = Some(ch),
            (None, c) if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Parse a one-line env field: `KEY=VALUE;KEY2=VALUE2` (commas also separate).
fn parse_env(text: &str) -> Result<std::collections::BTreeMap<String, String>, String> {
    let mut env = std::collections::BTreeMap::new();
    for part in text.split([';', ',']) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (k, v) = part
            .split_once('=')
            .ok_or_else(|| format!("env entry '{part}' must be KEY=VALUE"))?;
        if k.trim().is_empty() {
            return Err(format!("env entry '{part}' has an empty key"));
        }
        env.insert(k.trim().to_string(), v.trim().to_string());
    }
    Ok(env)
}

/// Which pane edge a splitter drag resizes (docs/UI.md "Panels").
#[derive(Clone, Copy)]
enum Pane {
    Tree,
    Right,
    Output,
}

/// A splitter drag: the pane, the cursor position at mouse-down (window px) and
/// the pane size at that moment (rem). Splitter mouse-down records it; the
/// root-level move handler applies the delta and the root-level up ends it, so
/// the stage's own mouse handlers are untouched.
#[derive(Clone, Copy)]
struct PaneResize {
    pane: Pane,
    start: (f32, f32),
    size: f32,
}

enum Drag {
    Pan { last: Point<Pixels> },
    Move { id: NodeId, grab_dx: f32, grab_dy: f32 },
}

impl FactoryView {
    pub fn new(file: Option<String>, focus: FocusHandle) -> Self {
        let mut ws = Workspace::new();
        let (agents, agents_path, agents_session_only, agents_err) = load_agents();
        let mut status_err = None;
        if let Some(f) = file {
            if let Err(e) = ws.open_path(std::path::Path::new(&f)) {
                status_err = Some(format!("could not open {f}: {e}"));
            }
        }
        let app_config = updates::load_config();
        let theme_pinned = updates::config_pins_theme();
        if status_err.is_none() {
            status_err = agents_err;
        }
        let mut v = FactoryView {
            model: EditorModel::new_empty(),
            text: TextDoc::untitled(),
            ws,
            loaded: usize::MAX,
            confirm_close: None,
            edit_font: None,
            resize: None,
            app_config,
            theme_pinned,
            update_available: None,
            update_status: String::new(),
            confirm_update: false,
            agents,
            agents_path,
            agents_session_only,
            agent_draft: None,
            agent_field: None,
            registry: None,
            registry_status: String::new(),
            registry_open: false,
            feedback_draft: None,
            word_edit: None,
            field_hits: Rc::new(RefCell::new(Default::default())),
            field_selecting: None,
            help_open: false,
            run_after_save: false,
            focus,
            pan: (24.0, 24.0),
            zoom: 1.0,
            drag: None,
            settings_open: false,
            menu_open: None,
            sub_open: None,
            applied_ui_scale: 1.0,
            hover_cell: None,
        };
        if let Some(e) = status_err {
            v.model.status = e;
        }
        v.sync_active();
        v.sync_globals();
        v
    }

    /// Park the loaded tab back into `ws.docs` and check out `ws.active`.
    fn sync_active(&mut self) {
        if self.ws.docs.is_empty() || self.loaded == self.ws.active {
            return;
        }
        if self.loaded < self.ws.docs.len() {
            match self.ws.kinds[self.loaded] {
                DocKind::Factory => {
                    self.ws.docs[self.loaded] = Doc::Factory(Box::new(std::mem::replace(
                        &mut self.model,
                        EditorModel::new_empty(),
                    )));
                }
                DocKind::Text => {
                    self.ws.docs[self.loaded] =
                        Doc::Text(std::mem::replace(&mut self.text, TextDoc::untitled()));
                }
            }
        }
        let i = self.ws.active;
        match std::mem::replace(&mut self.ws.docs[i], Doc::Active) {
            Doc::Factory(m) => self.model = *m,
            Doc::Text(t) => self.text = t,
            Doc::Active => {}
        }
        self.loaded = i;
        self.pan = (24.0, 24.0);
        self.zoom = 1.0;
        self.drag = None;
        self.confirm_close = None;
        self.edit_font = None;
        self.sync_globals();
    }

    /// Mirror the app-global preferences (theme, UI scale, font size) into the
    /// checked-out document's `EditorModel`, which every render reads. They live
    /// in `config.json`, never in a sidecar: one theme and one scale for the
    /// whole app, so a new tab or a restart does not reset them (issues #42).
    ///
    /// While `config.json` pins no theme yet, a legacy sidecar's theme is
    /// adopted — once — and persisted (docs/UI.md decision log 2026-12-04).
    fn sync_globals(&mut self) {
        let sidecar = if self.active_is_factory() {
            self.model.path.as_deref().and_then(sidecar_theme)
        } else {
            None
        };
        let (theme, seeded) =
            updates::theme_after_seed(self.app_config.theme, self.theme_pinned, sidecar);
        if seeded {
            self.app_config.theme = theme;
            self.theme_pinned = true;
            let _ = updates::save_config(&self.app_config);
        }
        self.model.theme = theme;
        self.model.ui_scale = clamp_ui_scale(self.app_config.ui_scale);
        self.model.font_scale = clamp_ui_scale(self.app_config.font_scale);
    }

    fn active_is_factory(&self) -> bool {
        !self.ws.is_empty() && self.ws.kind(self.ws.active) == DocKind::Factory
    }

    fn active_is_text(&self) -> bool {
        !self.ws.is_empty() && self.ws.kind(self.ws.active) == DocKind::Text
    }

    fn active_dirty(&self) -> bool {
        if self.ws.is_empty() {
            return false;
        }
        match self.ws.kind(self.ws.active) {
            DocKind::Factory => self.model.dirty,
            DocKind::Text => self.text.dirty,
        }
    }

    fn active_doc_name(&self) -> String {
        if self.ws.is_empty() {
            return "no document".to_string();
        }
        match self.ws.kind(self.ws.active) {
            DocKind::Factory => self
                .model
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "untitled factory".to_string()),
            DocKind::Text => self
                .text
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "untitled text".to_string()),
        }
    }

    fn activate_tab(&mut self, i: usize) {
        if i >= self.ws.docs.len() || i == self.ws.active {
            return;
        }
        self.ws.active = i;
        self.sync_active();
    }

    /// Close flow (Zed-copied): switching never prompts; closing a dirty tab
    /// asks via the inline confirm strip.
    fn request_close_tab(&mut self, i: usize) {
        if i >= self.ws.docs.len() {
            return;
        }
        self.ws.active = i;
        self.sync_active();
        if self.active_dirty() {
            self.confirm_close = Some(i);
        } else {
            self.ws.close_tab_force(i);
            self.after_removal(i);
        }
    }

    fn after_removal(&mut self, i: usize) {
        if self.loaded == i {
            self.loaded = usize::MAX;
        } else if self.loaded > i {
            self.loaded -= 1;
        }
        self.sync_active();
        self.confirm_close = None;
    }

    fn confirm_close_save(&mut self) {
        if let Some(i) = self.confirm_close {
            self.do_save();
            self.ws.close_tab_force(i);
            self.after_removal(i);
        }
    }

    fn confirm_close_discard(&mut self) {
        if let Some(i) = self.confirm_close {
            self.ws.close_tab_force(i);
            self.after_removal(i);
        }
    }

    fn confirm_close_cancel(&mut self) {
        self.confirm_close = None;
    }

    /* ---------- in-app updates (app/src/updates.rs) ---------- */

    /// Startup hook (called from main.rs): honor the Settings toggle.
    pub fn check_on_startup(this: &Entity<Self>, cx: &mut App) {
        let cfg = this.read(cx).app_config.clone();
        if cfg.check_for_updates_on_startup {
            Self::spawn_update_check(this.clone(), cfg.update_channel, cx);
        }
    }

    /// Run the update check for the given channel off the UI thread.
    fn spawn_update_check(this: Entity<Self>, channel: updates::UpdateChannel, cx: &mut App) {
        cx.spawn(async move |cx| {
            let result = cx
                .background_executor()
                .spawn(async move { updates::check_for_update(channel) })
                .await;
            let _ = this.update(cx, |v, cx| {
                match result {
                    Ok(Some(info)) => {
                        v.update_status = format!("update available: {}", info.version);
                        v.update_available = Some(info);
                    }
                    Ok(None) => {
                        v.update_status = format!("up to date ({})", updates::CURRENT_VERSION);
                    }
                    Err(e) => {
                        v.update_status = format!("update check failed: {e}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Settings "Check now" chip.
    fn do_check_for_updates(&mut self, cx: &mut Context<Self>) {
        self.update_status = "checking for updates…".to_string();
        let channel = self.app_config.update_channel;
        let this = cx.entity().clone();
        Self::spawn_update_check(this, channel, cx);
    }

    /// Settings update-channel chips (app-global config): numbered releases only
    /// (default) vs the rolling per-commit `nightly` release.
    fn do_set_update_channel(&mut self, ch: updates::UpdateChannel) {
        self.app_config.update_channel = ch;
        self.update_available = None;
        self.model.status = match updates::save_config(&self.app_config) {
            Ok(()) => format!("update channel: {}", ch.label()),
            Err(e) => format!("could not save config: {e}"),
        };
    }

    /// Settings "check for updates on start-up" toggle (app-global config).
    fn do_toggle_update_check(&mut self) {
        self.app_config.check_for_updates_on_startup = !self.app_config.check_for_updates_on_startup;
        let on = self.app_config.check_for_updates_on_startup;
        self.model.status = match updates::save_config(&self.app_config) {
            Ok(()) => format!("check for updates on start-up: {}", if on { "on" } else { "off" }),
            Err(e) => format!("could not save config: {e}"),
        };
    }

    /// Any open document with unsaved changes (active tab included).
    fn any_dirty(&self) -> bool {
        self.active_dirty()
            || (0..self.ws.docs.len()).any(|i| i != self.ws.active && self.ws.dirty(i))
    }

    fn dirty_count(&self) -> usize {
        (0..self.ws.docs.len())
            .filter(|&i| (i == self.ws.active && self.active_dirty()) || (i != self.ws.active && self.ws.dirty(i)))
            .count()
    }

    /// Titlebar Update button: prompt to save unsaved files first — if the
    /// user doesn't save, the update cancels.
    fn do_update(&mut self, cx: &mut Context<Self>) {
        if self.any_dirty() {
            self.confirm_update = true;
        } else {
            self.run_update(cx);
        }
    }

    /// "Save & Update": save every dirty document that has a path, then update.
    fn confirm_update_save(&mut self, cx: &mut Context<Self>) {
        self.confirm_update = false;
        let mut err: Option<String> = None;
        for i in 0..self.ws.docs.len() {
            if i == self.ws.active {
                continue;
            }
            match &mut self.ws.docs[i] {
                Doc::Factory(m) if m.dirty && m.path.is_some() => {
                    if let Err(e) = m.save() {
                        err = Some(e);
                    }
                }
                Doc::Text(t) if t.dirty && t.path.is_some() => {
                    if let Err(e) = t.save() {
                        err = Some(e);
                    }
                }
                _ => {}
            }
        }
        if self.active_dirty() {
            self.do_save();
        }
        if let Some(e) = err {
            self.model.status = e;
            return;
        }
        if self.any_dirty() {
            // untitled dirty docs can't be saved without a Save As path
            self.model.status =
                "update canceled — save the untitled document(s) first (Save As)".to_string();
            return;
        }
        self.run_update(cx);
    }

    /// "Cancel": don't save — the update cancels.
    fn confirm_update_cancel(&mut self) {
        self.confirm_update = false;
        self.model.status = "update canceled — unsaved files were not saved".to_string();
    }

    /// Help → Send Feedback: start composing in the inline strip. gpui 0.2.2 has
    /// no text input (docs/UI.md decision log 2026-12-02), so this reuses the
    /// Settings font-field typing surface: keystrokes append to a buffer
    /// (`on_key`), Backspace pops (`do_backspace`), Enter opens GitHub's
    /// pre-filled form (`do_feedback_send`), Esc cancels (`do_cancel`).
    fn do_feedback(&mut self) {
        self.feedback_draft = Some(TextField::new(""));
        self.model.status =
            "feedback: type your message — Enter opens GitHub's pre-filled issue form, Esc cancels"
                .to_string();
    }

    /// Enter or the strip's chip: open the pre-filled GitHub form in the user's
    /// browser. Nothing is posted from the app and no credentials are involved —
    /// the user reviews the issue and submits it on GitHub.
    fn do_feedback_send(&mut self) {
        let message = self
            .feedback_draft
            .take()
            .map(|f| f.text)
            .unwrap_or_default();
        self.model.status = match feedback::open_issue(&message) {
            Ok(()) => format!(
                "feedback: opened GitHub in your browser — review the issue, then submit (label: {})",
                feedback::LABEL
            ),
            Err(e) => format!("feedback: {e}"),
        };
    }

    fn do_feedback_cancel(&mut self) {
        self.feedback_draft = None;
        self.model.status = "feedback cancelled".to_string();
    }

    /// Apply the pending update per the installation method (Scoop vs GitHub
    /// release download), off the UI thread.
    fn run_update(&mut self, cx: &mut Context<Self>) {
        let Some(info) = self.update_available.clone() else {
            self.model.status = "no update available".to_string();
            return;
        };
        self.model.status = format!("updating to {}…", info.version);
        let method = updates::detect_install_method();
        let channel = self.app_config.update_channel;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { updates::apply_update(&info, method, channel) })
                .await;
            let _ = this.update(cx, |v, cx| {
                match result {
                    Ok(updates::ApplyOutcome::QuitNow(msg)) => {
                        v.update_available = None;
                        v.update_status = msg.clone();
                        v.model.status = msg;
                        cx.notify();
                        cx.quit();
                    }
                    Ok(updates::ApplyOutcome::RestartRequired(msg)) => {
                        v.update_available = None;
                        v.update_status = msg.clone();
                        v.model.status = msg;
                        cx.notify();
                    }
                    Err(e) => {
                        v.model.status = format!("update failed: {e}");
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn open_file(&mut self, path: PathBuf) {
        match self.ws.open_file(&path) {
            Ok(()) => {
                self.sync_active();
                self.settings_open = false;
            }
            Err(e) => self.model.status = e,
        }
    }

    pub fn open_folder(&mut self, dir: PathBuf) {
        match self.ws.open_folder(&dir) {
            Ok(()) => {
                self.ws.show_tree = true;
                self.model.status = format!("opened project {}", dir.display());
            }
            Err(e) => self.model.status = e,
        }
    }

    /* ---------- actions (menu / keymap / top-bar chips all land here) ---------- */

    fn do_new(&mut self) {
        self.ws.new_factory_tab();
        self.sync_active();
        self.settings_open = false;
    }

    fn do_save(&mut self) {
        if self.ws.is_empty() {
            self.model.status = "nothing to save".to_string();
            return;
        }
        self.model.status = match self.ws.kind(self.ws.active) {
            DocKind::Factory => match self.model.save() {
                Ok(()) => format!(
                    "saved {}",
                    self.model.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
                ),
                Err(e) => e,
            },
            DocKind::Text => match self.text.save() {
                Ok(()) => format!(
                    "saved {}",
                    self.text.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
                ),
                Err(e) => e,
            },
        };
    }

    fn needs_save_as(&self) -> bool {
        if self.ws.is_empty() {
            return false;
        }
        match self.ws.kind(self.ws.active) {
            DocKind::Factory => self.model.path.is_none(),
            DocKind::Text => self.text.path.is_none(),
        }
    }

    fn do_save_as(&mut self, p: PathBuf) {
        if self.ws.is_empty() {
            return;
        }
        let saved = match self.ws.kind(self.ws.active) {
            DocKind::Factory => match self.model.save_as(p.clone()) {
                Ok(()) => Ok(format!("saved as {}", p.display())),
                Err(e) => Err(e),
            },
            DocKind::Text => match self.text.save_as(p.clone()) {
                Ok(()) => Ok(format!("saved as {}", p.display())),
                Err(e) => Err(e),
            },
        };
        let run_now = self.run_after_save && saved.is_ok();
        self.run_after_save = false;
        self.model.status = match saved {
            Ok(msg) => msg,
            Err(e) => e,
        };
        if run_now {
            self.do_run();
        }
    }

    fn do_toggle_tree(&mut self) {
        self.ws.show_tree = !self.ws.show_tree;
    }

    fn do_toggle_tabs(&mut self) {
        self.ws.show_tabs = !self.ws.show_tabs;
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
        // NB: a dropped gpui Task is CANCELED (async-task semantics) — detach it so the
        // dialog result is actually processed (see docs/UI.md decision log 2026-12-03).
        cx.spawn(async move |cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(p) = paths.into_iter().next() {
                    let _ = this.update(cx, |v, cx| {
                        v.open_file(p);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn open_folder_dialog(this: &Entity<Self>, cx: &mut App) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        let this = this.clone();
        cx.spawn(async move |cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(p) = paths.into_iter().next() {
                    let _ = this.update(cx, |v, cx| {
                        v.open_folder(p);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn save_agents(&mut self) {
        if self.agents_session_only {
            return;
        }
        if let Err(e) = self.agents.save(&self.agents_path) {
            self.model.status = format!("agents: save failed: {e}");
        }
    }

    fn set_main_agent(&mut self, id: &str) {
        self.model.status = match self.agents.set_main(id) {
            Ok(()) => {
                self.save_agents();
                format!("main agent: {}", self.agents.display_name(id))
            }
            Err(e) => format!("agents: {e}"),
        };
    }

    fn remove_agent(&mut self, id: &str) {
        let removed = self.agents.display_name(id).to_string();
        if self.agents.remove(id).is_some() {
            self.save_agents();
            self.model.status = match self.agents.main_id() {
                Some(main) => format!("removed {removed}; main agent is now {main}"),
                None => format!("removed {removed}; no agents configured"),
            };
        }
    }

    fn start_agent_draft(&mut self) {
        self.agent_draft = Some(AgentDraft::default());
        self.agent_field = Some(AgentField::Id);
        self.registry_open = false;
        self.model.status =
            "new agent: type the id, Enter to continue; Esc cancels".to_string();
    }

    fn start_agent_field(&mut self, field: AgentField) {
        self.agent_field = Some(field);
        self.model.status = format!(
            "agent {}: type a value — Enter moves on, Esc cancels the form",
            field.label()
        );
    }

    fn save_agent_draft(&mut self) {
        let Some(draft) = self.agent_draft.clone() else {
            return;
        };
        match draft.entry() {
            Ok((id, entry)) => {
                if let Err(e) = self.agents.add(&id, entry) {
                    self.model.status = format!("agents: {e}");
                    return;
                }
                self.agent_draft = None;
                self.agent_field = None;
                self.save_agents();
                self.model.status = format!("added agent '{id}'");
            }
            Err(e) => self.model.status = format!("agents: {e}"),
        }
    }

    /// Load the ACP registry in the background (cached with offline fallback).
    fn load_registry(&mut self, cx: &mut Context<Self>) {
        if self.registry.is_some() {
            self.registry_open = !self.registry_open;
            return;
        }
        self.registry_open = true;
        self.registry_status = "loading ACP registry…".to_string();
        let cache = datafactory_backend::registry_cache_path();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    datafactory_backend::load_registry_cached(
                        &cache,
                        datafactory_backend::REGISTRY_TTL,
                    )
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                match result {
                    Ok(registry) => {
                        v.registry_status = format!(
                            "{} agents in the registry ({} for {})",
                            registry.agents.len(),
                            registry
                                .agents
                                .iter()
                                .filter(|a| a
                                    .plan(&datafactory_backend::current_platform())
                                    .is_some())
                                .count(),
                            datafactory_backend::current_platform()
                        );
                        v.registry = Some(registry);
                    }
                    Err(e) => v.registry_status = format!("registry: {e}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Install one registry agent in the background, then store it.
    fn install_registry(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(agent) = self
            .registry
            .as_ref()
            .and_then(|r| r.agents.iter().find(|a| a.id == id))
            .cloned()
        else {
            return;
        };
        let agent_id = agent.id.clone();
        self.registry_status = format!("installing {agent_id}…");
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let platform = datafactory_backend::current_platform();
                    datafactory_backend::install_registry_agent(
                        &agent,
                        &platform,
                        &datafactory_backend::install_root(),
                    )
                    .map(|entry| (platform, entry))
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                match result {
                    Ok((_platform, entry)) => {
                        v.agents.upsert(&agent_id, entry);
                        if v.agents.main_id().is_none() {
                            v.agents.main = Some(agent_id.clone());
                        }
                        v.save_agents();
                        v.registry_status = format!("installed {agent_id}");
                        v.model.status = format!("agent installed: {agent_id}");
                    }
                    Err(e) => v.registry_status = format!("install failed: {e}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Where a save panel should start, and the name to put in it: the active
    /// document's own folder when it has one, else the working directory.
    fn save_as_seed(&self) -> (PathBuf, String) {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        if self.ws.is_empty() {
            return (cwd, format!("untitled.{}", datafactory_format::FILE_EXTENSION));
        }
        match self.ws.kind(self.ws.active) {
            DocKind::Factory => save_panel_seed(
                self.model.path.as_deref(),
                &cwd,
                &format!("untitled.{}", datafactory_format::FILE_EXTENSION),
            ),
            DocKind::Text => save_panel_seed(self.text.path.as_deref(), &cwd, "untitled.md"),
        }
    }

    fn save_as_dialog(this: &Entity<Self>, cx: &mut App) {
        // A *save* panel: `prompt_for_paths` is the open panel and would force
        // picking an existing file.
        let (dir, name) = this.read(cx).save_as_seed();
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        let this = this.clone();
        cx.spawn(async move |cx| {
            if let Ok(Ok(Some(p))) = rx.await {
                let _ = this.update(cx, |v, cx| {
                    v.do_save_as(p);
                    cx.notify();
                });
            } else {
                // Cancelled: a Run that was waiting for a path must not fire on
                // some later, unrelated save.
                let _ = this.update(cx, |v, cx| {
                    if v.run_after_save {
                        v.run_after_save = false;
                        v.model.status = "run cancelled — save the factory first".to_string();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Inputs for Convert to Factory; Err carries a status-bar message.
    fn convert_inputs(&self) -> Result<(String, String, datafactory_backend::AgentConfig), String> {
        if !self.active_is_text() {
            return Err("convert to factory works on a text document — open a file first".to_string());
        }
        let name = self.active_doc_name();
        let source = self.text.content.clone();
        let (_, entry) = self.agents.resolve_main()?;
        Ok((name, source, entry.to_config()))
    }

    fn on_convert_result(
        &mut self,
        result: Result<Graph, datafactory_backend::AgentError>,
        source_name: String,
    ) {
        match result {
            Ok(graph) => {
                self.ws.push_converted(graph, &source_name);
                self.sync_active();
            }
            Err(e) => {
                self.model.status = format!("convert failed: {e}");
                self.model.output = format!("convert failed: {e}");
                self.model.show_output = true;
            }
        }
    }

    fn do_validate(&mut self) {
        if !self.active_is_factory() {
            self.model.status = "factory action — open a factory document".to_string();
            return;
        }
        let target = self.model.target.clone();
        self.model.status = match self.model.validate_status() {
            // A valid graph can still lack a recipe per machine. Compile asks for
            // one, so Validate reports it too instead of a bare "valid".
            Ok(()) => {
                let missing = self.model.unimplemented_for_target(&target);
                if missing.is_empty() {
                    format!("valid — every machine has a {target} recipe")
                } else {
                    format!(
                        "valid graph — no {target} recipe for: {} (gate them, or switch target)",
                        missing.join(", ")
                    )
                }
            }
            Err(e) => e,
        };
    }

    fn do_compile(&mut self) {
        if !self.active_is_factory() {
            self.model.status = "factory action — open a factory document".to_string();
            return;
        }
        self.model.show_output = true;
        let target = self.model.target.clone();
        self.model.status = match self.model.compile() {
            Ok(()) => format!("compiled to {target}"),
            Err(e) => {
                // Point at the machine that stops the compile; the inspector
                // then shows its state and the way out.
                let blocked = self.model.unimplemented_for_target(&target);
                if let Some(id) = blocked.first() {
                    self.model.selected = Some(id.clone());
                    format!("{e} — gate it from the CLI (df gate <file> {id} {target}), or switch target")
                } else {
                    e
                }
            }
        };
    }

    /// Gate the selected machine: the main agent drafts a recipe for the current
    /// target, the gate runs the machine's tests OUTSIDE the agent, and only a
    /// passing recipe is frozen into the graph. Same backend call as `df gate`
    /// (`datafactory_backend::fulfill_and_gate`); compile stays AI-free.
    fn do_gate(&mut self, cx: &mut Context<Self>) {
        if !self.active_is_factory() {
            self.model.status = "factory action — open a factory document".to_string();
            return;
        }
        let Some(id) = self.model.selected.clone() else {
            self.model.status = "select a machine to gate first".to_string();
            return;
        };
        let Some(node) = self.model.graph.nodes.get(&id) else {
            return;
        };
        if !matches!(node.kind, NodeKind::Filter | NodeKind::Transform | NodeKind::Ai) {
            self.model.status = format!(
                "{id} is a {} — only filter, transform and AI machines need a recipe",
                kind_label(&node.kind)
            );
            return;
        }
        let target = self.model.target.clone();
        let word = node.word.clone();
        let implemented = node
            .contract
            .as_ref()
            .map(|c| c.implementations.iter().any(|i| i.target == target))
            .unwrap_or(false);
        if implemented {
            self.model.status = format!("{id} already has a {target} recipe — change its word to re-gate");
            return;
        }
        let (agent_id, entry) = match self.agents.resolve_main() {
            Ok(v) => v,
            Err(e) => {
                self.model
                    .status = format!("gate: {e} — add an agent in Settings");
                return;
            }
        };
        let agent_name = self.agents.display_name(agent_id).to_string();
        let config = entry.to_config();
        let mut graph = self.model.graph.clone();
        self.model.show_output = true;
        self.model.status = format!("gating {id} for {target}…");
        self.model.output = format!("gating {id} ({:?}) for {target} with {agent_name}\n", node.kind);
        cx.spawn(async move |this, cx| {
            let gate_id = id.clone();
            let gate_target = target.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let agent = datafactory_backend::AcpAgent::new(config);
                    match datafactory_backend::fulfill_and_gate(
                        &agent,
                        &mut graph,
                        &gate_id,
                        &gate_target,
                    ) {
                        Ok(report) => Ok((graph, report)),
                        Err(e) => Err(e),
                    }
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.on_gate_result(&id, &word, &target, result);
                cx.notify();
            });
        })
        .detach();
    }

    /// Apply a gate result: a passing recipe is frozen onto the machine it was
    /// drafted for; a failing one is reported and nothing is written.
    fn on_gate_result(
        &mut self,
        id: &NodeId,
        word: &str,
        target: &str,
        result: Result<(Graph, datafactory_backend::GateReport), datafactory_backend::BackendError>,
    ) {
        let (graph, report) = match result {
            Ok(v) => v,
            Err(e) => {
                self.model.status = format!("gate failed: {e}");
                self.model.output = format!("gate failed for {id}: {e}\n");
                return;
            }
        };
        if !report.passed {
            self.model.status = format!("{id} failed the gate — nothing was written");
            self.model.output = format!(
                "{id} failed the gate for {target} ({} case(s)):\n{}",
                report.failures.len(),
                report.failures.join("\n")
            );
            return;
        }
        // The agent runs off the UI thread, so the machine may have moved on.
        match self.model.apply_gated_contract(id, word, &graph) {
            Ok(version) => {
                self.model.status = format!(
                    "{id} passed the gate — {target} recipe frozen (v{version}). Save to keep it"
                );
                self.model.output = format!(
                    "{id} passed the gate for {target} (frozen v{version})\ncompile it with Compile, or `df compile <file> {target}`"
                );
            }
            Err(e) => {
                self.model.status = e;
                self.model.output = format!("{id}: gate result not applied");
            }
        }
    }

    fn do_run(&mut self) {
        if !self.active_is_factory() {
            self.model.status = "factory action — open a factory document".to_string();
            return;
        }
        self.model.show_output = true;
        self.model.status = match self.model.run() {
            Ok(()) => "ran".to_string(),
            Err(e) => e,
        };
    }

    fn do_delete_selected(&mut self) {
        if !self.active_is_factory() {
            return;
        }
        if let Some(id) = self.model.selected.clone() {
            self.model.delete_node(&id);
        }
    }

    fn do_cancel(&mut self) {
        if self.agent_draft.take().is_some() {
            self.agent_field = None;
            self.model.status = "new agent cancelled".to_string();
            return;
        }
        if self.feedback_draft.is_some() {
            self.do_feedback_cancel();
            return;
        }
        if self.edit_font.take().is_some() {
            self.model.status = "font edit cancelled".to_string();
            return;
        }
        self.confirm_close = None;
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
        if let Some(key) = self.capturing_field() {
            self.field_apply(&key, |b| b.backspace());
            return;
        }
        if self.active_is_text() {
            self.text.backspace();
            return;
        }
        self.model.input.pop();
    }

    /// The word field is live whenever a factory node is selected: selecting a
    /// node focuses its word, so there is no click-to-focus step to lose.
    fn word_field_active(&self) -> bool {
        !self.active_is_text() && self.model.selected.is_some()
    }

    /* ---------- the one text field (issue #39) ----------
       Every editable surface — the inspector word, the feedback strip, the
       Settings font pickers and the custom-agent form — is the same
       `textfield::TextField`. These helpers are the only place that knows which
       buffer is which; the mechanics (typing, carets, selection, painting)
       live in `textfield.rs` and are unit-tested there. */

    const WORD_FIELD: &'static str = "word";
    const FEEDBACK_FIELD: &'static str = "feedback";

    fn field_key_font(slot: FontSlot) -> String {
        format!("font-{}", slot.name().to_lowercase())
    }

    fn field_key_agent(field: AgentField) -> String {
        format!("agent-{}", field.label())
    }

    /// The field that owns the keyboard right now, most specific first: the
    /// custom-agent form, the feedback strip, a font picker, the selected
    /// machine's word. `None` means the document itself has the keyboard.
    fn capturing_field(&self) -> Option<String> {
        if self.agent_draft.is_some() {
            return Some(Self::field_key_agent(
                self.agent_field.unwrap_or(AgentField::Id),
            ));
        }
        if self.feedback_draft.is_some() {
            return Some(Self::FEEDBACK_FIELD.to_string());
        }
        if let Some((slot, _)) = self.edit_font.as_ref() {
            return Some(Self::field_key_font(*slot));
        }
        if self.word_field_active() {
            return Some(Self::WORD_FIELD.to_string());
        }
        None
    }

    /// The live buffer for a field id (`None` when that field is not open).
    fn field_mut(&mut self, key: &str) -> Option<&mut TextField> {
        if key == Self::WORD_FIELD {
            return self.word_edit.as_mut().map(|(_, f)| f);
        }
        if key == Self::FEEDBACK_FIELD {
            return self.feedback_draft.as_mut();
        }
        for slot in [FontSlot::Ui, FontSlot::Machine, FontSlot::Mono] {
            if key == Self::field_key_font(slot) {
                return match self.edit_font.as_mut() {
                    Some((s, f)) if *s == slot => Some(f),
                    _ => None,
                };
            }
        }
        for field in [
            AgentField::Id,
            AgentField::Name,
            AgentField::Command,
            AgentField::Args,
            AgentField::Env,
        ] {
            if key == Self::field_key_agent(field) {
                return match self.agent_draft.as_mut() {
                    Some(draft) => Some(draft.field_mut(field)),
                    None => None,
                };
            }
        }
        None
    }

    /// Where a field painted itself last frame (click/drag hit-testing). The
    /// cell is created on the field's first paint and reused afterwards, so
    /// rendering never churns the map.
    fn field_hit(&self, key: &str) -> Rc<RefCell<FieldHit>> {
        self.field_hits
            .borrow_mut()
            .entry(key.to_string())
            .or_default()
            .clone()
    }

    /// Point the word buffer at the selected node's word. Runs once per render:
    /// it (re)builds the buffer when the selection moves or the word changed
    /// elsewhere, and drops it when nothing is selected, so the caret offsets
    /// always belong to the text on screen.
    fn sync_word_edit(&mut self) {
        let node = self
            .model
            .selected
            .clone()
            .and_then(|id| self.model.graph.nodes.get(&id).map(|n| (id, n.word.clone())));
        let Some((id, word)) = node else {
            self.word_edit = None;
            self.field_selecting = None;
            return;
        };
        let stale = match &self.word_edit {
            Some((cur, buf)) => *cur != id || buf.text != word,
            None => true,
        };
        if stale {
            self.word_edit = Some((id, TextField::new(word)));
        }
    }

    /// Run an edit on a field's buffer. The word field is special: the format
    /// owns the word, so a changed buffer is written straight back into the
    /// graph. Writing only when the text actually changed keeps caret moves —
    /// arrows, clicks, drags — from dirtying the document.
    fn field_apply(&mut self, key: &str, f: impl FnOnce(&mut TextField)) {
        if key == Self::WORD_FIELD {
            self.sync_word_edit();
        }
        let before = self.field_mut(key).map(|b| b.text.clone());
        if let Some(buf) = self.field_mut(key) {
            f(buf);
        }
        let after = self.field_mut(key).map(|b| b.text.clone());
        if key == Self::WORD_FIELD && before != after {
            if let Some((id, text)) = self
                .word_edit
                .as_ref()
                .map(|(id, b)| (id.clone(), b.text.clone()))
            {
                self.model.set_word(&id, text);
            }
        }
    }

    /// Press inside a field: put the caret where the click landed (Shift
    /// extends from the anchor) and start a drag-select.
    fn field_press(&mut self, key: &str, position: Point<Pixels>, shift: bool) {
        self.field_selecting = Some(key.to_string());
        self.field_caret_at(key, position, shift);
    }

    /// Mouse moved with the left button held: extend the selection to the
    /// pointer. Returns whether a field handled it.
    fn field_drag(&mut self, ev: &MouseMoveEvent) -> bool {
        let Some(key) = self.field_selecting.clone() else {
            return false;
        };
        if ev.pressed_button != Some(MouseButton::Left) {
            return false;
        }
        self.field_caret_at(&key, ev.position, true);
        true
    }

    /// Map a window-space point onto a caret offset, using the line the field
    /// last painted (same shaping, same scroll), so clicking between two glyphs
    /// puts the caret between those glyphs.
    fn field_caret_at(&mut self, key: &str, position: Point<Pixels>, extend: bool) {
        let index = {
            let hit = self.field_hit(key);
            let hit = hit.borrow();
            hit.index_at(position)
        };
        let Some(index) = index else {
            return;
        };
        self.field_apply(key, |b| b.move_to(index, extend));
    }

    /// Enter in a field: the host's commit action, per field.
    fn field_submit(&mut self, key: &str) {
        if self.agent_draft.is_some() {
            let field = self.agent_field.unwrap_or(AgentField::Id);
            match field.next() {
                Some(next) => self.start_agent_field(next),
                None => self.save_agent_draft(),
            }
            return;
        }
        if key == Self::FEEDBACK_FIELD {
            self.do_feedback_send();
            return;
        }
        if let Some((slot, buf)) = self.edit_font.clone() {
            self.apply_font_edit(slot, buf.as_str());
        }
    }

    /// Escape in a field: the host's cancel action, per field.
    fn field_cancel(&mut self, key: &str) {
        if self.agent_draft.is_some() {
            self.do_cancel();
            return;
        }
        if key == Self::FEEDBACK_FIELD {
            self.do_feedback_cancel();
            return;
        }
        if self.edit_font.take().is_some() {
            self.model.status = "font edit cancelled".to_string();
        }
    }

    fn do_settings(&mut self) {
        self.settings_open = !self.settings_open;
    }

    /// UI scale is app-global (issue #42): one value for the whole app, written
    /// to `config.json` and mirrored into the checked-out document, so a second
    /// tab, a reopened file and the next start-up all agree.
    fn set_ui_scale(&mut self, v: f32) {
        let v = clamp_ui_scale(v);
        self.app_config.ui_scale = v;
        self.model.ui_scale = v;
        self.model.status = match updates::save_config(&self.app_config) {
            Ok(()) => format!("UI scale: {:.0}%", v * 100.0),
            Err(e) => format!("could not save config: {e}"),
        };
    }

    /// Font size is app-global for the same reason (issue #42).
    fn set_font_scale(&mut self, v: f32) {
        let v = clamp_ui_scale(v);
        self.app_config.font_scale = v;
        self.model.font_scale = v;
        self.model.status = match updates::save_config(&self.app_config) {
            Ok(()) => format!("font size: {:.0}%", v * 100.0),
            Err(e) => format!("could not save config: {e}"),
        };
    }

    fn do_ui_zoom_in(&mut self) {
        self.set_ui_scale(step_ui_scale(self.model.ui_scale, true));
    }

    fn do_ui_zoom_out(&mut self) {
        self.set_ui_scale(step_ui_scale(self.model.ui_scale, false));
    }

    fn do_ui_zoom_reset(&mut self) {
        self.set_ui_scale(1.0);
    }

    fn do_font_scale_in(&mut self) {
        self.set_font_scale(step_font_scale(self.model.font_scale, true));
    }

    fn do_font_scale_out(&mut self) {
        self.set_font_scale(step_font_scale(self.model.font_scale, false));
    }

    fn do_font_scale_reset(&mut self) {
        self.set_font_scale(1.0);
    }

    /// Help → Getting Started (F1) and the welcome screen's guide chip: the
    /// in-app beginner guide, in the right panel where the inspector lives.
    fn do_help(&mut self) {
        self.help_open = !self.help_open;
        if self.help_open {
            self.settings_open = false;
            self.model.show_inspector = true;
        }
        self.model.status = if self.help_open {
            "getting started — Help → Getting Started (F1) closes it".to_string()
        } else {
            String::new()
        };
    }

    /// Copy the whole output panel to the clipboard. gpui 0.2.2 has no
    /// selectable text, so the panel copies all of it instead of pretending a
    /// drag selects (issue #44: the output could not be taken out of the box).
    fn do_copy_output(&mut self, cx: &mut Context<Self>) {
        let text = self.model.output.clone();
        if text.is_empty() {
            self.model.status = "output: nothing to copy".to_string();
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        self.model.status = format!("output: copied {} chars to the clipboard", text.len());
    }

    /// Clear the output panel (issue #44: there was no clear).
    fn do_clear_output(&mut self) {
        self.model.output.clear();
        self.model.status = "output: cleared".to_string();
    }

    fn do_toggle_theme_fonts(&mut self) {
        self.model.theme_fonts = !self.model.theme_fonts;
        self.model.status = format!(
            "theme fonts: {} ({})",
            if self.model.theme_fonts { "on" } else { "off" },
            if self.model.theme_fonts {
                "theme-declared fonts used"
            } else {
                "user-picked fonts take precedence"
            }
        );
    }

    /// Effective font family for a slot (docs/UI.md decision log 2026-12-03,
    /// item 6): theme fonts ON -> the theme-declared font; OFF -> the
    /// user-picked font when set, else the theme font.
    fn font_of(&self, slot: FontSlot) -> String {
        themes::resolve_font(
            themes::theme(self.model.theme),
            slot,
            self.model.theme_fonts,
            self.model.user_font(slot).map(|s| s.as_str()),
        )
    }

    /// Settings font field clicked: seed the buffer with the current user
    /// font (or empty); keystrokes edit it until Enter/Esc (see on_key).
    fn start_edit_font(&mut self, slot: FontSlot) {
        let buf = self.model.user_font(slot).cloned().unwrap_or_default();
        self.edit_font = Some((slot, TextField::new(buf)));
        self.model.status = format!(
            "{} font: type a font family name — Enter applies, Esc cancels",
            slot.name()
        );
    }

    /// Enter on a font field: blank clears the user font (back to theme),
    /// otherwise the trimmed name becomes the user font for the slot.
    fn apply_font_edit(&mut self, slot: FontSlot, buf: &str) {
        let trimmed = buf.trim();
        let v = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        self.model.set_user_font(slot, v.clone());
        self.edit_font = None;
        let shown = v.unwrap_or_else(|| themes::theme(self.model.theme).font(slot).to_string());
        self.model.status = format!("{} font: {}", slot.name(), shown);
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

    /// Settings theme chips and View → Theme ▸: the theme is app-global, so the
    /// change is persisted in `config.json` and mirrored into the open document
    /// (every other tab re-mirrors when it is checked out).
    fn do_set_theme(&mut self, t: ThemeId) {
        self.app_config.theme = t;
        self.theme_pinned = true;
        self.model.theme = t;
        self.model.status = match updates::save_config(&self.app_config) {
            Ok(()) => format!("theme: {}", t.name()),
            Err(e) => format!("could not save config: {e}"),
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
        // a press on the stage starts a new interaction: drop any stale splitter
        // drag (e.g. one released outside the window)
        self.resize = None;
        let local = (ev.position.x - origin.x, ev.position.y - origin.y);
        let (lx, ly): (f32, f32) = (local.0.into(), local.1.into());
        let (wx, wy) = screen_to_world(lx, ly, self.pan, self.zoom);
        match self.model.tool.clone() {
            Tool::Select => {
                if let Some(id) = hit_machine(&self.model.graph, &self.model.positions, wx, wy) {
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
                if let Some(id) = hit_machine(&self.model.graph, &self.model.positions, wx, wy) {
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
                // click a painted belt with Connect and it comes out: the gesture
                // that made a wire can undo it (issue #43)
                let slack = belt_slack(self.zoom);
                if let Some((id, is_out)) = hit_port(&self.model.positions, wx, wy) {
                    if is_out {
                        self.model.connect_from = Some(id.clone());
                        self.model.status = format!("connect from {id} — now click an input port");
                    } else if let Some(from) = self.model.connect_from.clone() {
                        if self.model.connect(&from, &id).is_ok() {
                            self.model.connect_from = None;
                            // one-shot tool: back to Select after a successful wire
                            self.model.tool = Tool::Select;
                        } else {
                            // already wired: the same click separates them again
                            match self.model.disconnect(&from, &id) {
                                Ok(()) => self.model.connect_from = None,
                                Err(e) => self.model.status = e,
                            }
                        }
                    }
                } else if let Some(id) =
                    hit_machine(&self.model.graph, &self.model.positions, wx, wy)
                {
                    self.model.connect_from = Some(id.clone());
                    self.model.status = format!("connect from {id} — now click an input port");
                } else {
                    self.model.delete_belt_at(wx, wy, slack);
                }
            }
            Tool::Delete => {
                let slack = belt_slack(self.zoom);
                if let Some(id) = hit_machine(&self.model.graph, &self.model.positions, wx, wy) {
                    self.model.delete_node(&id);
                } else {
                    // no machine here: cut the belt under the cursor instead
                    self.model.delete_belt_at(wx, wy, slack);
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

    /// Splitter mouse-down: remember which pane edge is being dragged, the
    /// cursor position (window px), and the pane size at that moment (rem).
    fn start_resize(&mut self, pane: Pane, ev: &MouseDownEvent) {
        let size = match pane {
            Pane::Tree => self.ws.tree_w,
            Pane::Right => self.model.right_panel_w,
            Pane::Output => self.model.output_h,
        };
        self.resize = Some(PaneResize {
            pane,
            start: (ev.position.x.into(), ev.position.y.into()),
            size,
        });
    }

    /// Root-level mouse move: resize the dragged pane by the cursor delta (px
    /// converted to rem, so UI scale keeps working), clamped by the pure
    /// `clamp_*` limits in `model.rs`. No-op unless a splitter drag is active;
    /// returns whether it handled the move.
    fn on_pane_resize_move(&mut self, ev: &MouseMoveEvent) -> bool {
        let Some(PaneResize { pane, start, size }) = self.resize else {
            return false;
        };
        let rem = rem_px(self.model.ui_scale);
        let dx = (f32::from(ev.position.x) - start.0) / rem;
        let dy = (f32::from(ev.position.y) - start.1) / rem;
        match pane {
            // tree: splitter on its right edge — drag right to grow
            Pane::Tree => self.ws.tree_w = clamp_tree_w(size + dx),
            // right panel: splitter on its left edge — drag left to grow
            Pane::Right => self.model.right_panel_w = clamp_panel_w(size - dx),
            // output panel: splitter on its top edge — drag up to grow
            Pane::Output => self.model.output_h = clamp_output_h(size - dy),
        }
        true
    }

    /// Root-level mouse up: end a splitter drag (the stage ends its own pan /
    /// move drag in its handler). Returns whether a resize was in progress.
    fn end_resize(&mut self) -> bool {
        self.resize.take().is_some()
    }

    fn on_scroll(&mut self, ev: &ScrollWheelEvent, origin: Point<Pixels>, cx: &mut Context<Self>) {
        let delta_y: f32 = match ev.delta {
            ScrollDelta::Lines(p) => p.y * 24.0,
            ScrollDelta::Pixels(p) => p.y.into(),
        };
        // scroll up zooms in, always (issue #41: no direction setting)
        let new_zoom = wheel_zoom(self.zoom, delta_y);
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

    /// Printable characters and caret movement. Discrete keys (delete/escape/
    /// backspace) and all other modifier combos are keymap actions handled on
    /// the root element — see `actions.rs` and the `bind!` block in `render`.
    ///
    /// While a text field is open it owns the keyboard: the keystroke goes to
    /// `TextField::on_key` (the ONE field contract, `textfield.rs`) and this
    /// method only routes the outcome — Enter commits, Escape cancels, edits
    /// repaint, everything else is swallowed so it cannot reach the document.
    fn on_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        if let Some(key) = self.capturing_field() {
            let outcome = match self.field_mut(&key) {
                Some(buf) => buf.on_key(ks),
                None => FieldKey::Ignored,
            };
            match outcome {
                FieldKey::Edited => cx.notify(),
                FieldKey::Submit => {
                    self.field_submit(&key);
                    cx.notify();
                }
                FieldKey::Cancel => {
                    self.field_cancel(&key);
                    cx.notify();
                }
                // a live field keeps the keyboard: never fall through to the
                // document's own typing
                FieldKey::Ignored => {}
            }
            return;
        }
        if ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt {
            return;
        }
        if let Some(c) = typed_char(ks) {
            if self.active_is_text() {
                self.text.type_char(c);
            } else {
                self.model.input.push(c);
            }
            cx.notify();
        }
    }

    /* ---------- small builders ---------- */

    fn chip(
        this: &Entity<Self>,
        th: &Theme,
        fs: f32,
        id: &str,
        label: &str,
        active: bool,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        Self::chip_x(this, th, fs, id, Some(label), active, None, None, action)
    }

    /// Chip with an optional inline vector icon (`path`, glyph size in px) and/or
    /// a color swatch. Convention (docs/UI.md): an icon marks a tool/action; a
    /// swatch marks a machine kind (the colored tile it stamps).
    #[allow(clippy::too_many_arguments)]
    fn chip_x(
        this: &Entity<Self>,
        th: &Theme,
        fs: f32,
        id: &str,
        label: Option<&str>,
        active: bool,
        icon: Option<(&'static str, f32)>,
        swatch: Option<u32>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let this = this.clone();
        let icon_color = if active { th.accent_bright } else { th.text_muted };
        let mut c = div()
            .id(ElementId::Name(format!("chip-{id}").into()))
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .rounded(rad(th, 0.375))
            .bg(if active { rgba(th.chip_active_bg) } else { rgba(th.chip_bg) })
            .border_1()
            .border_color(if active { rgba(th.accent) } else { rgba(th.border_strong) })
            .t_xs(fs)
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
            });
        if let Some((d, glyph)) = icon {
            c = c.child(svg().path(d).size(px(glyph)).text_color(rgba(icon_color)));
        }
        if let Some(color) = swatch {
            c = c.child(
                div()
                    .w(px(8.0))
                    .h(px(8.0))
                    .rounded(if th.pixel { px(0.0) } else { px(2.0) })
                    .bg(rgba(color)),
            );
        }
        if let Some(l) = label {
            c = c.child(l.to_string());
        }
        c
    }

    /// Hairline vertical divider between top-bar groups.
    fn vdiv(th: &Theme) -> Div {
        div().w(px(1.0)).h(rems(1.25)).mx_1().bg(rgba(th.border))
    }

    /// Tiny uppercase label naming a top-bar group ("tools", "stamp", ...).
    fn glabel(th: &Theme, fs: f32, text: &str) -> Div {
        div()
            .px_1()
            .t_px(9.0, fs)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgba(th.text_muted))
            .child(text.to_uppercase())
    }

    /// Text carrier for one machine tile. The silhouette itself (fill + border
    /// + pixel shadow) is painted on the shapes canvas from `kind_outline` — the
    /// same pure outline `hit_machine` uses — so what you see is what you click.
    fn machine_div(&self, id: &NodeId, pos: Pos) -> Div {
        let th = themes::theme(self.model.theme);
        let (lx, ly) = world_to_screen(pos.x, pos.y, self.pan, self.zoom);
        let w = MACHINE_W * self.zoom;
        let h = MACHINE_H * self.zoom;
        let node = &self.model.graph.nodes[id];
        let blocked = matches!(node.kind, NodeKind::Ai)
            && !node
                .contract
                .as_ref()
                .map(|c| c.is_frozen())
                .unwrap_or(false);
        // Node text scales WITH the tile, exactly: no legibility clamp, because a
        // clamp is what made zooming out show more letters in a font too small
        // to fit them (issue #38). Because label and tile scale by the same
        // factor, a machine shows the same word at every zoom level.
        let fs = self.model.font_scale;
        let label_px = 9.0 * self.zoom * fs;
        let word_px = 8.0 * self.zoom * fs;
        let badge_px = 7.0 * self.zoom * fs;
        let word = truncate_word(
            &node.word,
            word_max_chars(kind_text_span(&node.kind), w, word_px),
        );
        div()
            .absolute()
            .left(px(lx))
            .top(px(ly))
            .w(px(w))
            .h(px(h))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .font_family(self.font_of(FontSlot::Machine))
            .child(
                div()
                    .text_size(px(label_px))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(th.machine_label))
                    .child(kind_label(&node.kind).to_string()),
            )
            .child(
                div()
                    .text_size(px(word_px))
                    .text_color(rgba(th.machine_word))
                    .child(word),
            )
            .when(blocked, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(1.0))
                        .right(px(2.0))
                        .text_size(px(badge_px))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(th.danger_bright))
                        .child("BLOCKED"),
                )
            })
    }

}

/// Paint a closed polygon (screen-space points) as a filled path.
/// gpui 0.2.2 `paint_path` fills — there is no stroke primitive — so machine
/// borders are painted as outer outline (border color) + inset outline (fill).
fn paint_outline(window: &mut Window, pts: &[(f32, f32)], color: u32) {
    if pts.len() < 3 {
        return;
    }
    let mut path = Path::new(point(px(pts[0].0), px(pts[0].1)));
    for p in &pts[1..] {
        path.line_to(point(px(p.0), px(p.1)));
    }
    path.line_to(point(px(pts[0].0), px(pts[0].1)));
    window.paint_path(path, rgba(color));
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

/// Stage grid marks: one small square per grid **corner** (the same
/// intersections the lines and snap use). The dot color is UNIFORM
/// (`th.dot`) in every theme — clearly visible but subtle — so the grid never
/// blends into the background and no cell reads as a special block.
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
            marks.push((sx, sy, side, th.dot));
        }
    }
    marks
}

impl Render for FactoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().clone();
        let stage_origin = Rc::new(Cell::new(point(px(0.0), px(0.0))));
        // the word field follows the selection: rebuild its caret buffer here so
        // the panel below renders text and caret from the same state
        self.sync_word_edit();

        // UI scale = window rem size. gpui's shorthands are all rem-based, so
        // this scales the chrome (top bar/inspector/status); the stage keeps its
        // own wheel zoom and machine tiles stay in world px.
        if (self.applied_ui_scale - self.model.ui_scale).abs() > 1e-6 {
            window.set_rem_size(px(rem_px(self.model.ui_scale)));
            self.applied_ui_scale = self.model.ui_scale;
        }

        /* ----- single top bar: menus (Win/Linux) | separator | chips ----- */
        let th = themes::theme(self.model.theme);
        let fs = self.model.font_scale;
        let active_factory = self.active_is_factory();
        // Narrow window: drop group labels and chip text (icons/swatches remain),
        // so the bar stays ONE row instead of wrapping into a second bar.
        let compact = f32::from(window.bounds().size.width) < 1500.0;
        let show_menubar = cfg!(not(target_os = "macos"));
        let rem = rem_px(self.model.ui_scale);
        let specs = menu_specs();
        // Dropdown top = the row directly under the menu row, measured from the
        // root: custom titlebar (titlebar::BAR_H rem) + top-bar padding py_1
        // (2 × .25rem) + menu button 1.75rem + 1px border, so
        // (BAR_H + 2.25) * rem + 1px. The dropdowns are absolute children of the
        // root, whose FIRST row is the titlebar — leaving BAR_H out puts the
        // panel on top of its own menu button.
        let menu_h = (crate::titlebar::BAR_H + 2.25) * rem + 1.0;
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
                let this_mv = this.clone();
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
                        .t_xs(fs)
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
                        // Native menu-bar feel: while a dropdown is open, moving
                        // onto another menu button switches to it (closing any
                        // open submenu) without a click. With no menu open,
                        // hover does nothing — only a click opens one. Repaints
                        // only on a real switch, never on every mouse move.
                        .on_mouse_move(move |_, _, cx| {
                            this_mv.update(cx, |v, cx| {
                                if let Some(next) = menu_follow_hover(v.menu_open, i) {
                                    v.menu_open = Some(next);
                                    v.sub_open = None;
                                    cx.notify();
                                }
                            });
                        })
                        .child(spec.name.to_string()),
                );
            }
            // separator between the menus and the chips
            topbar = topbar.child(Self::vdiv(th));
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

        /* ----- top-bar chips, grouped (docs/UI.md) -----
           New/Open…/Save are NOT duplicated here — they live in the File menu
           with their keystrokes shown. One bar, five labeled groups separated
           by hairlines: TOOLS (modes; icon) · STAMP (machine kinds; kind-color
           swatch) · PROJECT (Validate/Compile/Run) · TARGET (one language mark
           per compile target) · VIEW (Output, Settings). Factory-only groups
           hide on text docs. */
        // group label only on wide windows (compact mode keeps one row)
        let gl = |t: &str| -> Option<gpui::Div> {
            if compact { None } else { Some(Self::glabel(th, fs, t)) }
        };
        // chip label only on wide windows when an icon/swatch carries the meaning
        let lab = |t: &'static str| -> Option<&'static str> {
            if compact { None } else { Some(t) }
        };
        if active_factory {
            let current_tool = self.model.tool.clone();
            // tools: modes, no keybinds — icon (+ label on wide windows)
            topbar = topbar
                .child(Self::vdiv(th))
                .children(gl("tools"))
                .child(Self::chip_x(&this, th, fs, "tool-select", lab("Select"), current_tool == Tool::Select, Some((icons::SELECT, CHIP_ICON)), None, |v, _| {
                    v.do_set_tool(Tool::Select);
                }))
                .child(Self::chip_x(&this, th, fs, "tool-connect", lab("Connect"), current_tool == Tool::Connect, Some((icons::CONNECT, CHIP_ICON)), None, |v, _| {
                    v.do_set_tool(Tool::Connect);
                }))
                .child(Self::chip_x(&this, th, fs, "tool-delete", lab("Delete"), current_tool == Tool::Delete, Some((icons::DELETE, CHIP_ICON)), None, |v, _| {
                    v.do_set_tool(Tool::Delete);
                }));
            // stamp: machine kinds — kind-color swatch (+ label on wide windows)
            topbar = topbar.child(Self::vdiv(th)).children(gl("stamp"));
            for (id, label, kind) in [
                ("tool-src", "Source", NodeKind::Source),
                ("tool-flt", "Filter", NodeKind::Filter),
                ("tool-trn", "Transform", NodeKind::Transform),
                ("tool-ai", "AI Node", NodeKind::Ai),
                ("tool-snk", "Sink", NodeKind::Sink),
            ] {
                let active = current_tool == Tool::Stamp(kind.clone());
                let swatch = th.kind_color(&kind);
                topbar = topbar.child(Self::chip_x(&this, th, fs, id, lab(label), active, None, Some(swatch), move |v, _| {
                    v.do_set_tool(Tool::Stamp(kind.clone()));
                }));
            }
            // project: graph ops
            topbar = topbar
                .child(Self::vdiv(th))
                .children(gl("project"))
                .child(Self::chip_x(&this, th, fs, "validate", lab("Validate"), false, Some((icons::VALIDATE, CHIP_ICON)), None, |v, _| v.do_validate()))
                .child(Self::chip_x(&this, th, fs, "compile", lab("Compile"), false, Some((icons::COMPILE, CHIP_ICON)), None, |v, _| v.do_compile()))
                .child(Self::chip_x(&this, th, fs, "run", lab("Run"), false, Some((icons::RUN, CHIP_ICON)), None, |v, _| v.do_run()));
            // target: each language's own brand mark instead of a "JS"/"PY"/"RS"
            // initialism — the words live in Factory ▸ Compile Target and in the
            // Settings list (docs/UI.md "Icons")
            topbar = topbar.child(Self::vdiv(th)).children(gl("target"));
            for target in datafactory_compilers::SUPPORTED_TARGETS {
                let active = self.model.target == *target;
                let icon = icons::lang_icon(target);
                // a target with no artwork falls back to its name, never a blank chip
                let label = if icon.is_some() { None } else { Some(icons::lang_name(target)) };
                let t = target.to_string();
                topbar = topbar.child(Self::chip_x(&this, th, fs, &format!("tgt-{target}"), label, active, icon.map(|i| (i, LANG_ICON)), None, move |v, _| {
                    v.do_set_target(&t);
                }));
            }
            topbar = topbar.child(Self::chip_x(&this, th, fs, "output", lab("Output"), self.model.show_output, Some((icons::OUTPUT, CHIP_ICON)), None, |v, _| {
                v.do_toggle_output();
            }));
        }

        // view group: always visible — Settings only. UI size and font size are
        // NOT top-bar chips anymore; they live in the Settings panel (the View menu
        // keeps UI Zoom In/Out/Reset + keybinds). (docs/UI.md item 4)
        topbar = topbar
            .child(Self::vdiv(th))
            .children(gl("view"))
            .child(Self::chip_x(&this, th, fs, "settings", lab("Settings"), self.settings_open, Some((icons::SETTINGS, CHIP_ICON)), None, |v, _| {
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
                // lines + uniform dots in every theme
                let lines = grid_lines(bounds.size, v.pan, v.zoom);
                let marks = grid_marks(bounds.size, v.pan, v.zoom, th);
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

        /* ----- shapes canvas: per-kind silhouettes (paint layer under the tiles) ----- */
        let this_shapes = this.clone();
        let shapes_canvas = canvas(
            move |bounds, _window, cx| {
                let v = this_shapes.read(cx);
                let th = themes::theme(v.model.theme);
                let mut shapes = Vec::new();
                for (id, p) in &v.model.positions {
                    let Some(node) = v.model.graph.nodes.get(id) else { continue };
                    let hot = v.model.selected.as_deref() == Some(id.as_str())
                        || v.model.connect_from.as_deref() == Some(id.as_str());
                    let blocked = matches!(node.kind, NodeKind::Ai)
                        && !node.contract.as_ref().map(|c| c.is_frozen()).unwrap_or(false);
                    let border = if blocked {
                        th.danger
                    } else if hot {
                        th.accent_bright
                    } else {
                        th.machine_border
                    };
                    let bw = if hot { 2.0 } else { 1.5 };
                    shapes.push((*p, node.kind.clone(), th.kind_color(&node.kind), border, bw));
                }
                (bounds.origin, shapes, th.pixel, th.machine_shadow, v.pan, v.zoom)
            },
            |_bounds, (origin, shapes, pixel, shadow_color, pan, zoom), window, _cx| {
                for (pos, kind, fill, border, bw) in &shapes {
                    let outline = kind_outline(kind);
                    let sh = if pixel { 4.0 * zoom } else { 0.0 };
                    // local tile coords -> screen px (dx/dy are screen-px offsets)
                    let map = |lx: f32, ly: f32, dx: f32, dy: f32| -> (f32, f32) {
                        let (sx, sy) = world_to_screen(pos.x + lx + dx / zoom, pos.y + ly + dy / zoom, pan, zoom);
                        (f32::from(origin.x) + sx, f32::from(origin.y) + sy)
                    };
                    if pixel {
                        let pts: Vec<(f32, f32)> =
                            outline.iter().map(|(x, y)| map(*x, *y, sh, sh)).collect();
                        paint_outline(window, &pts, shadow_color);
                    }
                    let outer: Vec<(f32, f32)> =
                        outline.iter().map(|(x, y)| map(*x, *y, 0.0, 0.0)).collect();
                    paint_outline(window, &outer, *border);
                    let inner_pts = inset_outline(&outline, MACHINE_W, MACHINE_H, *bw);
                    let inner: Vec<(f32, f32)> =
                        inner_pts.iter().map(|(x, y)| map(*x, *y, 0.0, 0.0)).collect();
                    paint_outline(window, &inner, *fill);
                }
            },
        )
        .absolute()
        .inset_0();

        // machine divs carry only the text; silhouettes are painted above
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
                        // constant-width segment quads + joint caps (no pinching)
                        let polys = belt_polygons(&pts, BELT_W, th.pixel);
                        let screen: Vec<Vec<(f32, f32)>> = polys
                            .iter()
                            .map(|poly| {
                                poly.iter()
                                    .map(|(x, y)| world_to_screen(*x, *y, v.pan, v.zoom))
                                    .collect()
                            })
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
                for polys in belts {
                    for poly in polys {
                        if poly.len() < 2 {
                            continue;
                        }
                        let mut path =
                            Path::new(point(origin.x + px(poly[0].0), origin.y + px(poly[0].1)));
                        for p in &poly[1..] {
                            path.line_to(point(origin.x + px(p.0), origin.y + px(p.1)));
                        }
                        path.line_to(point(origin.x + px(poly[0].0), origin.y + px(poly[0].1)));
                        window.paint_path(path, rgba(belt_color));
                    }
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
        // splitter resize runs at the ROOT: the splitter only starts the drag, so
        // the stage keeps its own mouse handlers (docs/UI.md "Panels")
        let this_resize_move = this.clone();
        let this_resize_up = this.clone();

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
            .child(shapes_canvas)
            .children(machines)
            .child(belts_canvas);

        /* ----- right side: splitter + settings (when open) else inspector ----- */
        let right_side: Vec<AnyElement> = if self.settings_open {
            vec![
                Self::splitter(&this, th, "right", Pane::Right).into_any_element(),
                self.settings_panel(&this).into_any_element(),
            ]
        } else if self.help_open {
            // the beginner guide takes the inspector's slot (issue #37)
            vec![
                Self::splitter(&this, th, "right", Pane::Right).into_any_element(),
                self.help_panel(&this).into_any_element(),
            ]
        } else if active_factory && self.model.show_inspector {
            vec![
                Self::splitter(&this, th, "right", Pane::Right).into_any_element(),
                self.inspector_panel(&this).into_any_element(),
            ]
        } else {
            Vec::new()
        };

        /* ----- tab strip + close-confirm strip ----- */
        let tab_strip: AnyElement = if self.ws.show_tabs && !self.ws.is_empty() {
            self.tab_strip(&this).into_any_element()
        } else {
            div().into_any_element()
        };

        let confirm_strip: AnyElement = if self.confirm_close.is_some() {
            let name = self.active_doc_name();
            let mut bar = div()
                .id(ElementId::Name("confirm-close".into()))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .bg(rgba(th.panel))
                .border_b_1()
                .border_color(rgba(th.border))
                .t_xs(fs)
                .text_color(rgba(th.text_body))
                .child(format!("unsaved changes in {name} —"));
            bar = bar
                .child(Self::chip(&this, th, fs, "confirm-save", "Save", false, |v, _| {
                    v.confirm_close_save();
                }))
                .child(Self::chip(&this, th, fs, "confirm-discard", "Don't save", false, |v, _| {
                    v.confirm_close_discard();
                }))
                .child(Self::chip(&this, th, fs, "confirm-cancel", "Cancel", false, |v, _| {
                    v.confirm_close_cancel();
                }));
            bar.into_any_element()
        } else {
            div().into_any_element()
        };

        /* ----- update confirm strip: save unsaved files or cancel the update ----- */
        let update_strip: AnyElement = if self.confirm_update {
            let n = self.dirty_count();
            let ver = self
                .update_available
                .as_ref()
                .map(|u| u.version.clone())
                .unwrap_or_default();
            let mut bar = div()
                .id(ElementId::Name("confirm-update".into()))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .bg(rgba(th.panel))
                .border_b_1()
                .border_color(rgba(th.border))
                .t_xs(fs)
                .text_color(rgba(th.text_body))
                .child(format!(
                    "update {ver} available — save {n} unsaved file{} first? (not saving cancels the update)",
                    if n == 1 { "" } else { "s" }
                ));
            bar = bar
                .child(Self::chip(&this, th, fs, "confirm-update-save", "Save & Update", false, |v, cx| {
                    v.confirm_update_save(cx);
                }))
                .child(Self::chip(&this, th, fs, "confirm-update-cancel", "Cancel", false, |v, _| {
                    v.confirm_update_cancel();
                }));
            bar.into_any_element()
        } else {
            div().into_any_element()
        };

        /* ----- feedback strip: type a message, Enter opens GitHub's form ----- */
        let feedback_strip: AnyElement = if let Some(buf) = self.feedback_draft.as_ref() {
            let mut bar = div()
                .id(ElementId::Name("feedback-strip".into()))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .bg(rgba(th.panel))
                .border_b_1()
                .border_color(rgba(th.border))
                .t_xs(fs)
                .text_color(rgba(th.text_body))
                .child("send feedback — a pre-filled GitHub issue opens in your browser (version, OS/arch and the log tail are added); you review and submit it there:");
            bar = bar
                .child(
                    // the shared text field (issue #39): same box, same caret,
                    // same selection as the inspector's word field
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.text_field(
                            &this,
                            th,
                            fs,
                            Self::FEEDBACK_FIELD,
                            buf,
                            true,
                            "what went wrong, in your own words",
                        ))
                        .into_any_element(),
                )
                .child(Self::chip(&this, th, fs, "feedback-send", "Open GitHub", false, |v, _| {
                    v.do_feedback_send();
                }))
                .child(Self::chip(&this, th, fs, "feedback-cancel", "Cancel", false, |v, _| {
                    v.do_feedback_cancel();
                }));
            bar.into_any_element()
        } else {
            div().into_any_element()
        };

        /* ----- main row: [tree | split] (stage | text pane | welcome) [split | right] ----- */
        let tree_side: Vec<AnyElement> = if self.ws.root.is_some() && self.ws.show_tree {
            vec![
                self.tree_panel(&this).into_any_element(),
                // drag to resize the tree (docs/UI.md "Panels")
                Self::splitter(&this, th, "tree", Pane::Tree).into_any_element(),
            ]
        } else {
            Vec::new()
        };

        let main_area: AnyElement = if self.ws.is_empty() {
            let msg = if self.ws.root.is_some() {
                "project open — pick a file in the tree (`.dfactory` opens as a factory), or File → Open…".to_string()
            } else {
                "no document — File → Open… (`.dfactory` = factory, `.json` sniffed, else text) / Open Folder…, or launch with a file or folder path".to_string()
            };
            div()
                .id(ElementId::Name("welcome".into()))
                .relative()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .p_4()
                .t_xs(fs)
                .text_color(rgba(th.text_muted))
                .child(
                    div()
                        .t_sm(fs)
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(th.accent))
                        .child("DataFactory"),
                )
                .child(
                    div()
                        .max_w(rems(34.0))
                        .text_center()
                        .child("Build a data program out of machines wired by belts. Stamp machines on the grid, give each one a word, then compile the graph to real code."),
                )
                .child(
                    div()
                        .max_w(rems(34.0))
                        .text_center()
                        .child(msg),
                )
                .child(Self::chip(&this, th, fs, "welcome-help", "Getting Started", self.help_open, |v, _| {
                    v.do_help();
                }))
                .into_any_element()
        } else if active_factory {
            stage.into_any_element()
        } else {
            self.text_pane(&this).into_any_element()
        };

        /* ----- status bar: only what has no other home (docs/UI.md) ----- */
        let mut status_bar = div()
            .flex()
            .flex_row()
            .gap_3()
            .px_2()
            .py_1()
            .t_xs(fs)
            .text_color(rgba(th.text_muted))
            .bg(rgba(th.panel_alt))
            .border_t_1()
            .border_color(rgba(th.border_soft))
            .child(format!("{}", self.model.status));
        if active_factory {
            // Doc name/dirty lives on the tab; target, UI scale and snap are in
            // the top-bar chips / View menu. Here: contextual tool hint, zoom, run input.
            status_bar = status_bar
                .child(format!(
                    "{} — {}",
                    tool_name(&self.model.tool),
                    tool_hint(&self.model.tool)
                ))
                .child(format!("zoom: {:.0}%", self.zoom * 100.0))
                .child(format!("run input: {}", self.model.input));
        } else if self.active_is_text() {
            status_bar = status_bar
                .child("text doc — type appends, Backspace deletes, Ctrl+S saves");
        }

        // drag the splitter above the output panel to resize it (docs/UI.md "Panels")
        let output_split: AnyElement = if self.model.show_output {
            Self::splitter(&this, th, "output", Pane::Output).into_any_element()
        } else {
            div().into_any_element()
        };
        let output_panel = if self.model.show_output {
            div()
                .id(ElementId::Name("output".into()))
                .w_full()
                .h(rems(self.model.output_h))
                .flex()
                .flex_col()
                .overflow_hidden()
                .border_t_1()
                .border_color(rgba(th.border_soft))
                .bg(rgba(th.panel_deep))
                .px_2()
                .py_1()
                .t_xs(fs)
                .font_family(self.font_of(FontSlot::Mono))
                // header: title, then the controls the output pane was missing
                // (issue #44: no way to get the text out, no way to clear it)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .pb_1()
                        .mb_1()
                        .border_b_1()
                        .border_color(rgba(th.border_soft))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .t_xs(fs)
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(th.text_muted))
                                .child("Output"),
                        )
                        .child(Self::chip(&this, th, fs, "output-copy", "Copy", false, |v, cx| {
                            v.do_copy_output(cx);
                        }))
                        .child(Self::chip(&this, th, fs, "output-clear", "Clear", false, |v, _| {
                            v.do_clear_output();
                        }))
                        .child(Self::chip(&this, th, fs, "output-close", "x", false, |v, _| {
                            v.do_toggle_output();
                        })),
                )
                .child(
                    // output text wraps inside the panel width and scrolls
                    // instead of being clipped (docs/UI.md "Panels")
                    div()
                        .id(ElementId::Name("output-text".into()))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .text_color(rgba(th.output_text))
                        .when(self.model.output.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_color(rgba(th.text_faint))
                                    .child("no output yet — Compile puts generated code here, Run puts what the program printed"),
                            )
                        })
                        .when(!self.model.output.is_empty(), |d| {
                            d.child(self.model.output.clone())
                        }),
                )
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
            .font_family(self.font_of(FontSlot::Ui))
            .track_focus(&self.focus)
            .on_key_down(move |ev, _window, cx| {
                this_key.update(cx, |v, cx| v.on_key(ev, cx));
            })
            .on_mouse_move(move |ev, _window, cx| {
                this_resize_move.update(cx, |v, cx| {
                    if v.on_pane_resize_move(ev) {
                        cx.notify();
                    }
                });
            })
            // capture phase: a splitter drag must end even when the button is
            // released over another child (no hover filter)
            .capture_any_mouse_up(move |ev, _window, cx| {
                if ev.button != MouseButton::Left {
                    return;
                }
                this_resize_up.update(cx, |v, cx| {
                    if v.end_resize() {
                        cx.notify();
                    }
                });
            });
        // Open opens a native path dialog: handle at App level (needs &mut App).
        let root = {
            let this = this.clone();
            root.on_action::<Open>(move |_, _, cx| {
                FactoryView::open_dialog(&this, cx);
            })
        };
        let root = bind!(root, New, do_new);
        let root = {
            let this = this.clone();
            root.on_action::<Save>(move |_, _, cx| {
                if this.read(cx).needs_save_as() {
                    FactoryView::save_as_dialog(&this, cx);
                } else {
                    this.update(cx, |v, cx| {
                        v.do_save();
                        cx.notify();
                    });
                }
            })
        };
        let root = {
            let this = this.clone();
            root.on_action::<SaveAs>(move |_, _, cx| {
                FactoryView::save_as_dialog(&this, cx);
            })
        };
        let root = {
            let this = this.clone();
            root.on_action::<OpenFolder>(move |_, _, cx| {
                FactoryView::open_folder_dialog(&this, cx);
            })
        };
        let root = {
            let this = this.clone();
            root.on_action::<Update>(move |_, _, cx| {
                this.update(cx, |v, cx| {
                    v.do_update(cx);
                    v.menu_open = None;
                    v.sub_open = None;
                    cx.notify();
                });
            })
        };
        let root = {
            let this = this.clone();
            root.on_action::<ConvertToFactory>(move |_, _, cx| {
                match this.read(cx).convert_inputs() {
                    Err(msg) => {
                        this.update(cx, |v, cx| {
                            v.model.status = msg;
                            cx.notify();
                        });
                    }
                    Ok((name, source, config)) => {
                        let this2 = this.clone();
                        let name_task = name.clone();
                        cx.spawn(async move |cx| {
                            let spec = include_str!("../../docs/FORMAT.md").to_string();
                            let result = cx
                                .background_executor()
                                .spawn(async move {
                                    let agent = datafactory_backend::AcpAgent::new(config);
                                    datafactory_backend::convert_source(&agent, &name_task, &source, &spec)
                                })
                                .await;
                            let _ = this2.update(cx, |v, cx| {
                                v.on_convert_result(result, name);
                                cx.notify();
                            });
                        })
                        .detach();
                    }
                }
            })
        };
        let root = bind!(root, DeleteSelected, do_delete_selected);
        let root = bind!(root, Cancel, do_cancel);
        let root = bind!(root, Backspace, do_backspace);
        let root = bind!(root, Settings, do_settings);
        let root = bind!(root, UiZoomIn, do_ui_zoom_in);
        let root = bind!(root, UiZoomOut, do_ui_zoom_out);
        let root = bind!(root, UiZoomReset, do_ui_zoom_reset);
        let root = bind!(root, ToggleOutput, do_toggle_output);
        let root = bind!(root, ToggleInspector, do_toggle_inspector);
        let root = bind!(root, ToggleTree, do_toggle_tree);
        let root = bind!(root, ToggleTabs, do_toggle_tabs);
        let root = bind!(root, ResetStageView, do_reset_stage_view);
        let root = bind!(root, Validate, do_validate);
        let root = bind!(root, Compile, do_compile);
        // Run needs a path: an unsaved document gets the save panel first, then runs.
        let root = {
            let this = this.clone();
            root.on_action::<Run>(move |_, _, cx| {
                if this.read(cx).needs_save_as() {
                    this.update(cx, |v, _| v.run_after_save = true);
                    FactoryView::save_as_dialog(&this, cx);
                } else {
                    this.update(cx, |v, cx| {
                        v.do_run();
                        cx.notify();
                    });
                }
            })
        };
        // Gate runs an agent off the UI thread, so it needs the view's Context.
        let root = {
            let this = this.clone();
            root.on_action::<Gate>(move |_, _, cx| {
                this.update(cx, |v, cx| {
                    v.menu_open = None;
                    v.sub_open = None;
                    v.do_gate(cx);
                    cx.notify();
                });
            })
        };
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
        let root = bind!(root, SetThemeBlueprint, do_set_theme, ThemeId::Blueprint);
        let root = bind!(root, SnapToGridOn, do_set_snap, true);
        let root = bind!(root, SnapToGridOff, do_set_snap, false);
        let root = bind!(root, GettingStarted, do_help);
        let root = bind!(root, About, do_about);
        let root = bind!(root, Feedback, do_feedback);

        /* ----- everything below the top bar -----
           One relative column (same layout as before) so an open menu can lay a
           click-away backdrop over the tab strip / stage / panels / status bar.
           The top bar stays OUTSIDE it, so the menu buttons keep taking clicks:
           another menu switches to it, the open one closes it. The dropdown
           panels are root children added after this container, so they paint
           above the backdrop and their items keep working. */
        let mut below_topbar = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(tab_strip)
            .child(confirm_strip)
            .child(update_strip)
            .child(feedback_strip)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .children(tree_side)
                    .child(main_area)
                    .children(right_side),
            )
            .child(output_split)
            .child(output_panel)
            .child(status_bar);
        if self.menu_open.is_some() {
            // Menu dismissal (docs/UI.md "Menus & settings"): any click below the
            // top bar closes the dropdown. `occlude` keeps that click from also
            // reaching the stage/panels under the backdrop, and the dropdown
            // panels occlude in turn so their items still get the click.
            let this_backdrop = this.clone();
            below_topbar = below_topbar.child(
                div()
                    .id(ElementId::Name("menu-backdrop".into()))
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        this_backdrop.update(cx, |v, cx| {
                            v.menu_open = None;
                            v.sub_open = None;
                            cx.notify();
                        });
                    }),
            );
        }

        let mut root = root;
        root = root
            // custom titlebar (window chrome) above the menu/chip bar — docs/UI.md "Titlebar"
            .child(crate::titlebar::render(
                th,
                &format!("{}{}", self.active_doc_name(), if self.active_dirty() { " *" } else { "" }),
                window.is_maximized(),
                self.update_available.as_ref().map(|u| u.version.clone()),
                |_, window, cx| window.dispatch_action(Box::new(Update), cx),
            ))
            .child(topbar)
            .child(below_topbar);
        for d in dropdowns {
            root = root.child(d);
        }
        root
    }
}

/// How far from a belt's painted centre line a click still counts, in world
/// units: half the belt plus a ~6px screen tolerance that shrinks as you zoom in.
fn belt_slack(zoom: f32) -> f32 {
    BELT_W / 2.0 + 6.0 / zoom.max(0.05)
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

/// Native menu-bar behaviour for an OPEN top-bar dropdown (docs/UI.md "Menus &
/// settings"): moving the mouse onto a menu button switches the open menu to it;
/// with no menu open, hovering does nothing (only a click opens one). Returns the
/// menu to open, or `None` when a move changes nothing (bar closed, or already on
/// that menu) so the caller repaints only on a real switch.
fn menu_follow_hover(open: Option<usize>, hovered: usize) -> Option<usize> {
    match open {
        Some(cur) if cur == hovered => None,
        Some(_) => Some(hovered),
        None => None,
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
        let fs = self.model.font_scale;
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
            .rounded(rad(th, 0.375))
            // In front of the click-away backdrop (render): block the mouse so a
            // click on an item is not also seen by the backdrop as a dismissal.
            .occlude();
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
                            .t_xs(fs)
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
                            .child(div().t_xs(fs).text_color(rgba(th.text_faint)).child(">")),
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
                            .t_xs(fs)
                            .text_color(rgba(th.text_body))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(th.hover)))
                            .on_click(move |_, window, cx| {
                                window.dispatch_action(make(), cx);
                            })
                            .child(label.to_string())
                            .child(div().t_xs(fs).text_color(rgba(th.text_faint)).child(keytxt)),
                    );
                }
            }
        }
        dd
    }

    fn section_label(th: &Theme, fs: f32, text: &str) -> Div {
        div()
            .t_xs(fs)
            .font_weight(FontWeight::BOLD)
            .text_color(rgba(th.text_muted))
            .child(text.to_string())
    }

    /// A settings/panel row of chips. Rows WRAP instead of clipping, so a pane
    /// narrowed by its splitter keeps every control reachable (docs/UI.md
    /// "Panels").
    fn row(children: Vec<AnyElement>) -> Div {
        let mut r = div().flex().flex_row().flex_wrap().items_center().gap_1();
        for c in children {
            r = r.child(c);
        }
        r
    }

    /// Pane header: the pane title left, an `x` close control right. Every pane
    /// (tree / settings / inspector / output) carries one; closing it is the
    /// same `do_*` toggle the View menu dispatches, which is also how it comes
    /// back. Panel visibility belongs in the View menu, never in Settings.
    fn pane_header(
        this: &Entity<Self>,
        th: &Theme,
        fs: f32,
        id: &str,
        title: &str,
        close: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Div {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .pb_1()
            .mb_1()
            .border_b_1()
            .border_color(rgba(th.border_soft))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .t_xs(fs)
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(th.text_muted))
                    .child(title.to_string()),
            )
            .child(Self::chip(this, th, fs, id, "x", false, close))
    }

    /// Pane splitter: a 5px (rem-based, so UI scale applies) grab handle on a
    /// pane edge. Mouse-down records the drag here; the ROOT-level move/up
    /// handlers do the resizing (`start_resize` / `on_pane_resize_move` /
    /// `end_resize`), so dragging a pane never disturbs the stage's own mouse
    /// handlers. Invisible at rest, accent while hovered.
    fn splitter(this: &Entity<Self>, th: &Theme, id: &str, pane: Pane) -> Stateful<Div> {
        let this_s = this.clone();
        let mut d = div()
            .id(ElementId::Name(format!("split-{id}").into()))
            .flex_none()
            .bg(rgba(th.bg))
            .hover(|s| s.bg(rgba(th.accent)))
            .on_mouse_down(MouseButton::Left, move |ev, _window, cx| {
                this_s.update(cx, |v, cx| {
                    v.start_resize(pane, ev);
                    cx.notify();
                });
            });
        if matches!(pane, Pane::Tree | Pane::Right) {
            // side-by-side panes: a thin vertical band you drag left/right
            d = d.w(rems(0.3125)).h_full().cursor(CursorStyle::ResizeLeftRight);
        } else {
            // stack panes: a thin horizontal band you drag up/down
            d = d.h(rems(0.3125)).w_full().cursor(CursorStyle::ResizeUpDown);
        }
        d
    }

    /// Closable tab strip (Zed-style; on by default, View → Tab Bar to hide).
    /// One div per tab: `[name ... x]` — the close `x` sits INSIDE the tab bounds
    /// (browser/Zed style), always rendered (faint on inactive tabs, accent on the
    /// active one, danger on hover). Clicking the tab activates it; clicking the x
    /// closes it (dirty → inline confirm) and stops propagation so it does not
    /// also activate. (docs/UI.md decision log 2026-12-03, item 3)
    fn tab_strip(&self, this: &Entity<Self>) -> Stateful<Div> {
        let fs = self.model.font_scale;
        let th = themes::theme(self.model.theme);
        let mut bar = div()
            .id(ElementId::Name("tabstrip".into()))
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .px_2()
            .pt_1()
            .bg(rgba(th.panel))
            .border_b_1()
            .border_color(rgba(th.border))
            .overflow_x_scroll();
        for i in 0..self.ws.docs.len() {
            let active = i == self.ws.active;
            let name = if active { self.active_doc_name() } else { self.ws.tab_name(i) };
            let dirty = if active { self.active_dirty() } else { self.ws.dirty(i) };
            let label = format!("{name}{}", if dirty { "*" } else { "" });
            let this_t = this.clone();
            let this_c = this.clone();
            bar = bar.child(
                div()
                    .id(ElementId::Name(format!("tab-{i}").into()))
                    .w(rems(9.0))
                    .h(rems(1.75))
                    .px_2()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .rounded(rad(th, 0.25))
                    .bg(if active { rgba(th.chip_active_bg) } else { rgba(th.chip_bg) })
                    .border_1()
                    .border_color(if active { rgba(th.accent) } else { rgba(th.border_strong) })
                    .t_xs(fs)
                    .text_color(if active { rgba(th.accent) } else { rgba(th.text_body) })
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(th.hover)))
                    .on_click(move |_, _, cx| {
                        this_t.update(cx, |v, cx| {
                            v.activate_tab(i);
                            cx.notify();
                        });
                    })
                    // name (takes the remaining width, truncated)
                    .child(div().flex_1().overflow_hidden().child(label))
                    // close x INSIDE the tab, at its right end
                    .child(
                        div()
                            .id(ElementId::Name(format!("tab-close-{i}").into()))
                            .w(rems(1.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(rad(th, 0.125))
                            .text_color(if active { rgba(th.accent) } else { rgba(th.text_faint) })
                            .cursor_pointer()
                            .hover(|st| st.bg(rgba(th.hover)).text_color(rgba(th.danger)))
                            .on_click(move |_, _, cx| {
                                // close this tab; do not also activate it
                                cx.stop_propagation();
                                this_c.update(cx, |v, cx| {
                                    v.request_close_tab(i);
                                    cx.notify();
                                });
                            })
                            .child("x"),
                    ),
            );
        }
        bar
    }

    /// Project tree sidebar (Zed-style): recursive, skips hidden/.git/target/
    /// node_modules; dirs expand/collapse; files open as tabs.
    fn tree_panel(&self, this: &Entity<Self>) -> Stateful<Div> {
        let fs = self.model.font_scale;
        let th = themes::theme(self.model.theme);
        let rem = rem_px(self.model.ui_scale);
        let root = self.ws.root.clone().unwrap_or_default();
        let entries = scan_tree(&root, &self.ws.expanded);
        let active_path: Option<PathBuf> = if self.ws.is_empty() {
            None
        } else {
            match self.ws.kind(self.ws.active) {
                DocKind::Factory => self.model.path.clone(),
                DocKind::Text => self.text.path.clone(),
            }
        };
        let mut p = div()
            .id(ElementId::Name("tree".into()))
            .w(rems(self.ws.tree_w))
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(rgba(th.border_soft))
            .bg(rgba(th.panel_alt))
            .p_1()
            .overflow_y_scroll();
        let root_name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.display().to_string());
        // pane header: project name + close `x` (View → Project Tree reopens it)
        p = p.child(Self::pane_header(this, th, fs, "tree-close", &root_name, |v, _| {
            v.do_toggle_tree();
        }));
        for e in entries {
            let is_active = !e.is_dir && active_path.as_deref() == Some(e.path.as_path());
            let expanded = e.is_dir && self.ws.expanded.contains(&e.path);
            let label = if e.is_dir {
                format!("{} {}", if expanded { "v" } else { ">" }, e.name)
            } else {
                e.name.clone()
            };
            let is_dir = e.is_dir;
            // Zed-style row (docs/UI.md decision log 2026-12-03, item 7):
            // one hairline indent guide per ancestor depth, then a folder /
            // document icon (Heroicons, EmbeddedAssets), then the label.
            let icon = if is_dir { icons::FOLDER } else { icons::DOCUMENT };
            let row_color = if is_active {
                th.accent
            } else if is_dir {
                th.text_body
            } else {
                th.text_dim
            };
            let seg_w = rem * 0.9;
            let guides: Vec<AnyElement> = (0..e.depth)
                .map(|_| {
                    div()
                        .w(px(seg_w))
                        .h_full()
                        .border_l_1()
                        .border_color(rgba(th.border_soft))
                        .into_any_element()
                })
                .collect();
            let path = e.path.clone();
            let this_e = this.clone();
            p = p.child(
                div()
                    .id(ElementId::Name(format!("tree-{}", e.path.display()).into()))
                    .w_full()
                    .h(rems(1.5))
                    .pr_1()
                    .flex()
                    .flex_row()
                    .items_center()
                    .rounded(rad(th, 0.125))
                    .bg(if is_active { rgba(th.chip_active_bg) } else { rgba(th.panel_alt) })
                    .t_xs(fs)
                    .text_color(rgba(row_color))
                    .cursor_pointer()
                    .hover(|st| st.bg(rgba(th.hover)))
                    .on_click(move |_, _, cx| {
                        this_e.update(cx, |v, cx| {
                            if is_dir {
                                if !v.ws.expanded.remove(&path) {
                                    v.ws.expanded.insert(path.clone());
                                }
                            } else {
                                v.open_file(path.clone());
                            }
                            cx.notify();
                        });
                    })
                    .children(guides)
                    .child(
                        svg()
                            .path(icon)
                            .size(px(11.0))
                            .flex_none()
                            .text_color(rgba(row_color)),
                    )
                    // label takes the remaining width and ellipsizes instead of
                    // clipping when the tree is narrowed (docs/UI.md "Panels")
                    .child(div().flex_1().px_1().truncate().child(label)),
            );
        }
        p
    }

    /// Text document pane: header (name, path, Convert to Factory) + scrollable
    /// buffer. Editing is lite: type appends, Backspace deletes last char.
    fn text_pane(&self, _this: &Entity<Self>) -> Stateful<Div> {
        let fs = self.model.font_scale;
        let th = themes::theme(self.model.theme);
        let name = self.active_doc_name();
        let dirty = self.active_dirty();
        let path_txt = self
            .text
            .path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "untitled".to_string());
        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(rgba(th.border))
            .bg(rgba(th.panel));
        header = header
            .child(
                div()
                    .t_xs(fs)
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(th.accent))
                    .child(format!("{name}{}", if dirty { "*" } else { "" })),
            )
            .child(div().t_xs(fs).text_color(rgba(th.text_faint)).child(path_txt))
            .child(div().flex_1());
        header = header.child(
            div()
                .id(ElementId::Name("chip-convert".into()))
                .px_2()
                .py_1()
                .rounded(rad(th, 0.375))
                .bg(rgba(th.chip_bg))
                .border_1()
                .border_color(rgba(th.border_strong))
                .t_xs(fs)
                .text_color(rgba(th.text_body))
                .cursor_pointer()
                .hover(|st| st.bg(rgba(th.hover)))
                .on_click(move |_, window, cx| {
                    window.dispatch_action(Box::new(ConvertToFactory), cx);
                })
                .child("Convert to Factory"),
        );
        div()
            .id(ElementId::Name("textpane".into()))
            .relative()
            .flex_1()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .id(ElementId::Name("text-content".into()))
                    .flex_1()
                    .overflow_y_scroll()
                    .p_2()
                    .t_xs(fs)
                    .font_family(self.font_of(FontSlot::Mono))
                    .text_color(rgba(th.output_text))
                    .bg(rgba(th.panel_deep))
                    .child(self.text.content.clone()),
            )
    }

    /// Settings surface — an in-window panel (not a modal), per the doctrine:
    /// settings never interrupt the canvas. Shown in place of the inspector.
    fn settings_panel(&self, this: &Entity<Self>) -> Stateful<Div> {
        let fs = self.model.font_scale;
        let th = themes::theme(self.model.theme);
        let mut p = div()
            .id(ElementId::Name("settings".into()))
            .w(rems(self.model.right_panel_w))
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgba(th.panel_alt))
            .border_l_1()
            .border_color(rgba(th.border_soft))
            // the header stays pinned: only the `settings-scroll` body below it
            // scrolls (docs/UI.md "Menus & settings")
            .overflow_hidden();

        // pane header: title + close `x` (same toggle as Edit → Settings…)
        p = p.child(Self::pane_header(this, th, fs, "settings-close", "Settings", |v, _| {
            v.do_settings();
        }));

        // Everything under the header scrolls: past 100% UI scale the theme /
        // fonts / agent / about rows are taller than the window, so the header
        // stays pinned and the sections live in a scrolling column. gpui 0.2.2
        // keeps a div's scroll offset in its element state, so the scrolling
        // div needs an `ElementId` (same pattern as `tree_panel`), and
        // `min_h_0` lets it shrink inside the panel's flex column instead of
        // growing to its content height. (docs/UI.md "Menus & settings")
        let mut body = div()
            .id(ElementId::Name("settings-scroll".into()))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .overflow_y_scroll();

        // theme (app-global `config.json` preference, applied to every open
        // document; default is pixel)
        let theme_chips: Vec<AnyElement> = themes::ALL_THEMES
            .iter()
            .map(|t| {
                let t = *t;
                let label = if t == ThemeId::default() {
                    format!("{} (default)", t.name())
                } else {
                    t.name().to_string()
                };
                Self::chip(this, th, fs, &format!("set-theme-{t:?}"), &label, self.model.theme == t, move |v, _| {
                    v.do_set_theme(t);
                })
                .into_any_element()
            })
            .collect();
        body = body
            .child(Self::section_label(th, fs, "Theme"))
            .child(Self::row(theme_chips));

        // snap to grid: off by default (free placement)
        let snap_chips: Vec<AnyElement> = [(false, "Off (default)"), (true, "On")]
            .iter()
            .map(|(v, label)| {
                let v = *v;
                Self::chip(this, th, fs, &format!("set-snap-{v}"), label, self.model.snap_to_grid == v, move |vw, _| {
                    vw.do_set_snap(v);
                })
                .into_any_element()
            })
            .collect();
        body = body
            .child(Self::section_label(th, fs, "Snap to grid (machine placement)"))
            .child(Self::row(snap_chips));

        // UI scale (chrome layout — the window rem size)
        let ui_pct = format!("{:.0}%", self.model.ui_scale * 100.0);
        body = body
            .child(Self::section_label(th, fs, "UI scale (chrome; stage zoom is the wheel)"))
            .child(Self::row(vec![
                Self::chip(this, th, fs, "set-ui-out", "−", false, |v, _| v.do_ui_zoom_out())
                    .into_any_element(),
                Self::chip(this, th, fs, "set-ui-reset", &ui_pct, self.model.ui_scale != 1.0, |v, _| {
                    v.do_ui_zoom_reset();
                })
                .into_any_element(),
                Self::chip(this, th, fs, "set-ui-in", "+", false, |v, _| v.do_ui_zoom_in()).into_any_element(),
            ]));

        // font size (text only — multiplies every text size; persisted as font_scale)
        let font_pct = format!("{:.0}%", self.model.font_scale * 100.0);
        body = body
            .child(Self::section_label(th, fs, "Font size (all text; UI scale is layout)"))
            .child(Self::row(vec![
                Self::chip(this, th, fs, "set-font-out", "−", false, |v, _| v.do_font_scale_out())
                    .into_any_element(),
                Self::chip(this, th, fs, "set-font-reset", &font_pct, self.model.font_scale != 1.0, |v, _| {
                    v.do_font_scale_reset();
                })
                .into_any_element(),
                Self::chip(this, th, fs, "set-font-in", "+", false, |v, _| v.do_font_scale_in()).into_any_element(),
            ]));

        // fonts: "Theme fonts" ON/OFF switch + one picker row per slot.
        // ON = theme-declared fonts (theme.rs) are used; OFF = the user-picked
        // font below takes precedence for that slot (sidecar-persisted).
        let tf_label = if self.model.theme_fonts {
            "Theme fonts: On"
        } else {
            "Theme fonts: Off"
        };
        body = body
            .child(Self::section_label(th, fs, "Fonts"))
            .child(Self::row(vec![Self::chip(
                this,
                th,
                fs,
                "set-theme-fonts",
                tf_label,
                self.model.theme_fonts,
                |v, _| v.do_toggle_theme_fonts(),
            )
            .into_any_element()]));
        for slot in [FontSlot::Ui, FontSlot::Machine, FontSlot::Mono] {
            let editing = matches!(self.edit_font, Some((s, _)) if s == slot);
            let key = Self::field_key_font(slot);
            // not being edited: show the effective family in a read-only box that
            // opens the editor on click, so the row looks like every other field
            let editing_buf = match self.edit_font.as_ref() {
                Some((_, buf)) => Some(buf),
                None => None,
            };
            let effective = TextField::new(self.font_of(slot));
            let shown: &TextField = if editing {
                editing_buf.unwrap_or(&effective)
            } else {
                &effective
            };
            let this_f = this.clone();
            let field = self.text_field(this, th, fs, &key, shown, editing, "font family");
            let field = if editing {
                field.into_any_element()
            } else {
                field
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        this_f.update(cx, |v, cx| {
                            v.start_edit_font(slot);
                            cx.notify();
                        });
                    })
                    .into_any_element()
            };
            body = body
                .child(Self::field_label(th, fs, slot.name()))
                .child(field);
        }
        body = body.child(
            div()
                .t_xs(fs)
                .text_color(rgba(th.text_muted))
                .child("Type a family name, Enter applies, Esc cancels; blank returns to the theme font."),
        );

        // compile target — language mark + full name; the top bar shows the
        // marks alone, so this is where the words live
        let targets: Vec<AnyElement> = datafactory_compilers::SUPPORTED_TARGETS
            .iter()
            .map(|t| {
                Self::chip_x(this, th, fs, &format!("set-tgt-{t}"), Some(icons::lang_name(t)), self.model.target == *t, icons::lang_icon(t).map(|i| (i, LANG_ICON)), None, {
                    let t = t.to_string();
                    move |v, _| v.do_set_target(&t)
                })
                .into_any_element()
            })
            .collect();
        body = body
            .child(Self::section_label(th, fs, "Compile target"))
            .child(Self::row(targets));

        // (pane visibility + stage reset live in the View menu, never in
        // Settings — docs/UI.md "Panels")

        // workspace chrome (session-only — not persisted in any sidecar)
        body = body
            .child(Self::section_label(th, fs, "Workspace (session)"))
            .child(Self::row(vec![
                Self::chip(this, th, fs, "set-tabs", "Tab bar", self.ws.show_tabs, |v, _| {
                    v.do_toggle_tabs();
                })
                .into_any_element(),
                Self::chip(this, th, fs, "set-tree", "Project tree", self.ws.show_tree, |v, _| {
                    v.do_toggle_tree();
                })
                .into_any_element(),
            ]));

        // agents: app-global user config (Zed-style set + one main). Never in
        // the graph or the .view.json sidecar (format invariant 1).
        body = body.child(Self::section_label(
            th,
            fs,
            "Agents (Convert to Factory + df gate)",
        ));
        let main_label = match self.agents.main_id() {
            Some(id) => format!("main: {}", self.agents.display_name(id)),
            None => "no agents configured — add a custom agent or install one from the registry"
                .to_string(),
        };
        body = body.child(Self::row(vec![div()
            .t_xs(fs)
            .text_color(rgba(th.text_muted))
            .child(main_label)
            .into_any_element()]));
        let agent_rows: Vec<(String, String, String, bool)> = self
            .agents
            .agents
            .iter()
            .map(|(id, entry)| {
                let name = if entry.name.is_empty() {
                    id.clone()
                } else {
                    format!("{} ({id})", entry.name)
                };
                let meta = match &entry.version {
                    Some(v) => format!("{} — {v}", entry.command),
                    None => entry.command.clone(),
                };
                let is_main = self.agents.main_id() == Some(id.as_str());
                (id.clone(), name, meta, is_main)
            })
            .collect();
        for (id, name, meta, is_main) in agent_rows {
            let main_id = id.clone();
            let remove_id = id.clone();
            let main_badge: AnyElement = if is_main {
                div()
                    .t_xs(fs)
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(th.accent_bright))
                    .child("MAIN")
                    .into_any_element()
            } else {
                Self::chip(
                    this,
                    th,
                    fs,
                    &format!("agent-main-{id}"),
                    "Set main",
                    false,
                    move |v, _| v.set_main_agent(&main_id),
                )
                .into_any_element()
            };
            body = body.child(Self::row(vec![
                div()
                    .t_xs(fs)
                    .text_color(rgba(th.text_body))
                    .child(name)
                    .into_any_element(),
                div()
                    .t_xs(fs)
                    .text_color(rgba(th.text_muted))
                    .child(meta)
                    .into_any_element(),
                main_badge,
                Self::chip(
                    this,
                    th,
                    fs,
                    &format!("agent-remove-{id}"),
                    "Remove",
                    false,
                    move |v, _| v.remove_agent(&remove_id),
                )
                .into_any_element(),
            ]));
        }
        let registry_label = if self.registry_open {
            "Registry open"
        } else {
            "Add from registry…"
        };
        body = body.child(Self::row(vec![
            Self::chip(
                this,
                th,
                fs,
                "agent-add-custom",
                "Add custom…",
                self.agent_draft.is_some(),
                |v, _| v.start_agent_draft(),
            )
            .into_any_element(),
            Self::chip(
                this,
                th,
                fs,
                "agent-registry",
                registry_label,
                self.registry_open,
                |v, cx| v.load_registry(cx),
            )
            .into_any_element(),
        ]));
        if let Some(draft) = self.agent_draft.clone() {
            body = body.child(
                div()
                    .t_xs(fs)
                    .text_color(rgba(th.text_muted))
                    .child("New custom agent — click a field, type, Enter advances:")
                    .into_any_element(),
            );
            for field in [
                AgentField::Id,
                AgentField::Name,
                AgentField::Command,
                AgentField::Args,
                AgentField::Env,
            ] {
                let active = self.agent_field == Some(field);
                let key = Self::field_key_agent(field);
                let this_f = this.clone();
                let value = draft.field(field);
                let rendered = self.text_field(this, th, fs, &key, value, active, field.hint());
                // clicking a row focuses that field, exactly like the word field
                let rendered = rendered.on_click(move |_, _, cx| {
                    this_f.update(cx, |v, cx| {
                        v.start_agent_field(field);
                        cx.notify();
                    });
                });
                body = body
                    .child(Self::field_label(th, fs, field.label()))
                    .child(rendered);
            }
            body = body.child(Self::row(vec![
                Self::chip(this, th, fs, "agent-save", "Save agent", false, |v, _| {
                    v.save_agent_draft();
                })
                .into_any_element(),
                Self::chip(this, th, fs, "agent-cancel", "Cancel", false, |v, _| {
                    v.do_cancel();
                })
                .into_any_element(),
            ]));
            body = body.child(
                div()
                    .t_xs(fs)
                    .text_color(rgba(th.text_muted))
                    .child("Args: space-separated. Env: KEY=VALUE;KEY2=VALUE2.")
                    .into_any_element(),
            );
        }
        if self.registry_open {
            body = body.child(
                div()
                    .t_xs(fs)
                    .text_color(rgba(th.text_muted))
                    .child(self.registry_status.clone())
                    .into_any_element(),
            );
            if let Some(registry) = &self.registry {
                let platform = datafactory_backend::current_platform();
                let available: Vec<(String, String, String, String)> = registry
                    .agents
                    .iter()
                    .filter_map(|a| {
                        a.plan(&platform).map(|_| {
                            (
                                a.id.clone(),
                                a.name.clone(),
                                a.version.clone(),
                                a.description.clone(),
                            )
                        })
                    })
                    .collect();
                for (id, name, version, description) in available {
                    let install_id = id.clone();
                    let label = format!("Install {name}");
                    body = body.child(Self::row(vec![
                        div()
                            .t_xs(fs)
                            .text_color(rgba(th.text_body))
                            .child(format!("{name} ({id})"))
                            .into_any_element(),
                        div()
                            .t_xs(fs)
                            .text_color(rgba(th.text_muted))
                            .child(format!("{version} — {description}"))
                            .into_any_element(),
                        Self::chip(
                            this,
                            th,
                            fs,
                            &format!("agent-install-{id}"),
                            &label,
                            false,
                            move |v, cx| v.install_registry(install_id.clone(), cx),
                        )
                        .into_any_element(),
                    ]));
                }
            }
        }

        // updates: app-global config (app data dir, never a sidecar). The titlebar
        // shows an Update button when a newer release was found.
        let upd_label = if self.app_config.check_for_updates_on_startup {
            "Check on start-up: On"
        } else {
            "Check on start-up: Off"
        };
        p = p
            .child(Self::section_label(th, fs, "Updates"))
            .child(Self::row(vec![
                Self::chip(
                    this,
                    th,
                    fs,
                    "set-update-check",
                    upd_label,
                    self.app_config.check_for_updates_on_startup,
                    |v, _| v.do_toggle_update_check(),
                )
                .into_any_element(),
                Self::chip(this, th, fs, "check-now", "Check now", false, |v, cx| {
                    v.do_check_for_updates(cx);
                })
                .into_any_element(),
            ]));
        let channel_chips: Vec<AnyElement> = [updates::UpdateChannel::Release, updates::UpdateChannel::Nightly]
            .iter()
            .map(|ch| {
                let ch = *ch;
                Self::chip(
                    this,
                    th,
                    fs,
                    &format!("set-channel-{:?}", ch).to_lowercase(),
                    ch.label(),
                    self.app_config.update_channel == ch,
                    move |v, _| v.do_set_update_channel(ch),
                )
                .into_any_element()
            })
            .collect();
        p = p.child(Self::row(channel_chips));
        if !self.update_status.is_empty() {
            p = p.child(
                div()
                    .t_xs(fs)
                    .text_color(rgba(th.text_muted))
                    .child(self.update_status.clone()),
            );
        }

        // about
        let ws_txt = format!(
            "{} document(s) open · project: {}",
            self.ws.docs.len(),
            self.ws
                .root
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "none".to_string())
        );
        body = body
            .child(Self::section_label(th, fs, "About"))
            .child(
                div()
                    .t_xs(fs)
                    .text_color(rgba(th.text_body))
                    .child("DataFactory 0.1.0 — GPUI desktop host over the canonical graph format.".to_string()),
            )
            .child(div().t_xs(fs).text_color(rgba(th.text_muted)).child(ws_txt))
            .child(
                div()
                    .t_xs(fs)
                    .text_color(rgba(th.text_muted))
                    .child("docs: docs/UI.md (doctrine) · docs/FORMAT.md (format) · docs/PLAN.md (roadmap)".to_string()),
            )
            .child(
                div()
                    .t_xs(fs)
                    .text_color(rgba(th.text_faint))
                    .child("shortcuts are shown in the menu bar; open it with Alt".to_string()),
            );
        p.child(body)
    }

    /// The app's ONE text field, rendered (issue #39): every editable surface
    /// draws this same box — recessed background, one border, I-beam cursor,
    /// accent border when it holds the keyboard — around the same
    /// `TextFieldElement`. `key` is the field's id in the shared hit map, `active`
    /// says whether it owns the keyboard right now.
    fn text_field(
        &self,
        this: &Entity<Self>,
        th: &Theme,
        fs: f32,
        key: &str,
        field: &TextField,
        active: bool,
        placeholder: &str,
    ) -> Stateful<Div> {
        let (this_down, this_move, this_up, this_up_out) = (
            this.clone(),
            this.clone(),
            this.clone(),
            this.clone(),
        );
        let id = key.to_string();
        div()
            .id(ElementId::Name(format!("field-{key}").into()))
            .w_full()
            .px_1()
            .py_1()
            .rounded(rad(th, 0.125))
            .bg(rgba(th.panel_deep))
            .border_1()
            .border_color(if active {
                rgba(th.accent)
            } else {
                rgba(th.border_strong)
            })
            .hover(|s| s.border_color(rgba(th.accent)))
            .cursor_text()
            .overflow_hidden()
            .t_xs(fs)
            .text_color(rgba(th.text_word))
            .on_mouse_down(MouseButton::Left, move |ev, _window, cx| {
                let (pos, shift) = (ev.position, ev.modifiers.shift);
                let id = id.clone();
                this_down.update(cx, |v, cx| {
                    v.field_press(&id, pos, shift);
                    cx.notify();
                });
            })
            .on_mouse_move(move |ev, _window, cx| {
                this_move.update(cx, |v, cx| {
                    if v.field_drag(ev) {
                        cx.notify();
                    }
                });
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                this_up.update(cx, |v, _| v.field_selecting = None);
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                this_up_out.update(cx, |v, _| v.field_selecting = None);
            })
            .child(TextFieldElement {
                hit: self.field_hit(key),
                text: field.text.clone().into(),
                caret: field.caret,
                selection: field.selection(),
                placeholder: field
                    .is_empty()
                    .then(|| SharedString::from(placeholder.to_string())),
                selection_color: Hsla::from(rgba(th.accent)).opacity(0.4),
                caret_color: rgba(th.accent_bright).into(),
                placeholder_color: rgba(th.text_faint).into(),
            })
    }

    /// Label above a field, so a narrowed panel wraps instead of clipping and
    /// every field reads the same way (docs/UI.md "Panels").
    fn field_label(th: &Theme, fs: f32, text: &str) -> Div {
        div()
            .t_xs(fs)
            .text_color(rgba(th.text_dim))
            .child(text.to_string())
    }

    /// The selected machine's word: the shared field, focused whenever a node is
    /// selected (there is no click-to-focus step to lose).
    fn word_field(&self, this: &Entity<Self>, th: &Theme, fs: f32) -> Stateful<Div> {
        let active = self.capturing_field().as_deref() == Some(Self::WORD_FIELD);
        let empty = TextField::new("");
        let field = self.word_edit.as_ref().map(|(_, f)| f).unwrap_or(&empty);
        self.text_field(
            this,
            th,
            fs,
            Self::WORD_FIELD,
            field,
            active,
            "write what this machine does",
        )
    }

    /// Help → Getting Started (F1): the in-app beginner guide (issue #37).
    ///
    /// A new user reported that they had "no idea what the different stamps are"
    /// and that Help carried no help at all, so this panel sits where the
    /// inspector lives, next to the stage, and answers exactly that: what each
    /// kind does, how to wire and unwire machines, and the gate → compile → run
    /// path. The kind lines come from `kind_help`/`kind_word_hint` in `model.rs`,
    /// so the guide cannot drift from the kinds it describes.
    fn help_panel(&self, this: &Entity<Self>) -> Stateful<Div> {
        let fs = self.model.font_scale;
        let th = themes::theme(self.model.theme);
        let mut panel = div()
            .id(ElementId::Name("help".into()))
            .w(rems(self.model.right_panel_w))
            .h_full()
            .flex()
            .flex_col()
            .p_3()
            .bg(rgba(th.panel_alt))
            .border_l_1()
            .border_color(rgba(th.border_soft))
            .overflow_hidden();
        panel = panel.child(Self::pane_header(
            this,
            th,
            fs,
            "help-close",
            "Getting Started",
            |v, _| v.do_help(),
        ));
        let para = |text: String| -> Div {
            div()
                .t_xs(fs)
                .text_color(rgba(th.text_body))
                .child(text)
        };
        let hint = |text: String| -> Div {
            div()
                .t_xs(fs)
                .text_color(rgba(th.text_muted))
                .child(text)
        };
        let mut body = div()
            .id(ElementId::Name("help-scroll".into()))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .overflow_y_scroll();
        body = body
            .child(Self::section_label(th, fs, "1 · Make a factory"))
            .child(para(
                "File → New gives you an empty grid. File → Open… opens a .dfactory factory, or any source file as text — then Convert to Factory asks your main agent to draw the graph for you.".to_string(),
            ))
            .child(Self::section_label(th, fs, "2 · Stamp machines"))
            .child(para(
                "The stamp group in the top bar places machines: one colored square per kind. Click a kind, then click the grid. Every machine carries a word — its recipe — and the Inspector asks for it: select the machine and type.".to_string(),
            ));
        for kind in [
            NodeKind::Source,
            NodeKind::Filter,
            NodeKind::Transform,
            NodeKind::Ai,
            NodeKind::Sink,
        ] {
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .mt(px(5.0))
                            .w(px(8.0))
                            .h(px(8.0))
                            .rounded(if th.pixel { px(0.0) } else { px(2.0) })
                            .bg(rgba(th.kind_color(&kind))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .t_xs(fs)
                            .text_color(rgba(th.text_body))
                            .child(kind_help(&kind)),
                    ),
            );
            body = body.child(hint(format!("e.g. \"{}\"", kind_word_hint(&kind))));
        }
        body = body
            .child(Self::section_label(th, fs, "3 · Wire them with belts"))
            .child(para(
                "Pick the Connect tool, click a machine's right-hand port, then the next machine's left-hand port. To separate two machines that are already wired, click the pair again — or click the belt itself with Connect, or with the Delete tool. Separating never deletes the machines.".to_string(),
            ))
            .child(Self::section_label(th, fs, "4 · Fulfil an AI node"))
            .child(para(
                "An AI node shows BLOCKED until an agent writes it. Select it and use the Inspector's \"Gate for <target>\" chip (or Factory → Gate Selected Machine): the agent produces code, the node's tests run outside the agent, and only a pass freezes it.".to_string(),
            ))
            .child(Self::section_label(th, fs, "5 · Compile and run"))
            .child(para(
                "Choose a target in the top bar, then Compile: the graph becomes real code in the Output panel. Run executes it (saving first). Copy takes the whole output to the clipboard, Clear empties it.".to_string(),
            ))
            .child(Self::section_label(th, fs, "6 · Files"))
            .child(para(
                "The .dfactory file is the program: machines, words, belts, frozen records. Where you put them on screen is not — that lives in a <file>.view.json sidecar you can delete at any time.".to_string(),
            ))
            .child(Self::section_label(th, fs, "7 · Where things are"))
            .child(hint(
                "Shortcuts are in the menu bar; the status bar reports what just happened. docs/UI.md is the design doctrine, docs/FORMAT.md the file format, docs/PLAN.md the roadmap. Help → Send Feedback opens a pre-filled issue if something is missing.".to_string(),
            ))
            .child(Self::row(vec![
                Self::chip(this, th, fs, "help-done", "Got it", false, |v, _| v.do_help())
                    .into_any_element(),
                Self::chip(this, th, fs, "help-feedback", "Send Feedback", false, |v, _| {
                    v.do_feedback();
                })
                .into_any_element(),
            ]));
        panel.child(body)
    }

    fn inspector_panel(&self, this: &Entity<Self>) -> Stateful<Div> {
        let fs = self.model.font_scale;
        let th = themes::theme(self.model.theme);
        let mut panel = div()
            .id(ElementId::Name("inspector".into()))
            .w(rems(self.model.right_panel_w))
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgba(th.panel_alt))
            .border_l_1()
            .border_color(rgba(th.border_soft))
            .overflow_y_scroll();
        // pane header: title + close `x` (View → Toggle Inspector reopens it)
        panel = panel.child(Self::pane_header(this, th, fs, "inspector-close", "Inspector", |v, _| {
            v.do_toggle_inspector();
        }));
        match &self.model.selected {
            Some(id) => {
                if let Some(node) = self.model.graph.nodes.get(id) {
                    let blocked = matches!(node.kind, NodeKind::Ai)
                        && !node.contract.as_ref().map(|c| c.is_frozen()).unwrap_or(false);
                    let target = self.model.target.clone();
                    let implemented: Vec<String> = node
                        .contract
                        .as_ref()
                        .map(|c| c.implementations.iter().map(|i| i.target.clone()).collect())
                        .unwrap_or_default();
                    let needs_recipe = matches!(
                        node.kind,
                        NodeKind::Filter | NodeKind::Transform | NodeKind::Ai
                    ) && !implemented.iter().any(|t| *t == target);
                    panel = panel
                        .child(
                            div()
                                .t_sm(fs)
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(th.accent))
                                .child(format!("{} ({})", id, kind_label(&node.kind))),
                        )
                        // what this kind does, from the same text the guide uses
                        // (issue #37: "no idea what the different stamps are")
                        .child(
                            div()
                                .t_xs(fs)
                                .text_color(rgba(th.text_dim))
                                .child(kind_help(&node.kind)),
                        )
                        .child(
                            div()
                                .t_xs(fs)
                                .text_color(rgba(th.text_dim))
                                .child("word (what this machine does):"),
                        )
                        .child(self.word_field(this, th, fs))
                        .child(
                            div()
                                .t_xs(fs)
                                .text_color(rgba(th.text_faint))
                                .child(format!("e.g. \"{}\"", kind_word_hint(&node.kind))),
                        )
                        .child(
                            div()
                                .t_xs(fs)
                                .text_color(if blocked { rgba(th.danger_bright) } else { rgba(th.ok) })
                                .child(if blocked {
                                    format!("BLOCKED: unverified AI node — gate it from the CLI (`df gate <file> {id} {target}`), then reopen")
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
                        .child(
                            // Compile needs a recipe per target: say whether this
                            // machine has one, so the error never arrives cold.
                            div()
                                .t_xs(fs)
                                .text_color(rgba(if needs_recipe {
                                    th.danger
                                } else {
                                    th.text_dim
                                }))
                                .child(if needs_recipe {
                                    format!(
                                        "no {target} recipe — gate it, or compile to {}",
                                        if implemented.is_empty() {
                                            "a language it has (none yet)".to_string()
                                        } else {
                                            implemented.join("/")
                                        }
                                    )
                                } else if implemented.iter().any(|t| *t == target) {
                                    format!("{target} recipe: present")
                                } else {
                                    // Sources and sinks are built by the compiler itself.
                                    format!("{} — no {target} recipe needed", kind_label(&node.kind))
                                }),
                        )
                        .child(if needs_recipe {
                            // The fix for the status-bar error, next to the machine it names.
                            Self::chip(
                                this,
                                th,
                                fs,
                                &format!("gate-{id}"),
                                &format!("Gate for {target}"),
                                false,
                                |v, cx| v.do_gate(cx),
                            )
                            .into_any_element()
                        } else {
                            div().into_any_element()
                        })
                        .child(Self::chip(this, th, fs, &format!("del-{id}"), "Delete node", false, {
                            let id = id.clone();
                            move |v, _| v.model.delete_node(&id)
                        }));
                }
            }
            None => {
                panel = panel.child(
                    div()
                        .t_xs(fs)
                        .text_color(rgba(th.text_muted))
                        .child("No machine selected. Stamp machines from the top bar, wire them with belts, Save writes the canonical graph to a `.dfactory` file (positions live in a sidecar)."),
                );
            }
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::{menu_follow_hover, parse_env, split_words, AgentDraft};
    use crate::textfield::TextField;

    /// Every field in the app is the same field (`textfield.rs` owns typing,
    /// carets and selection), so a draft only has to hold its own values.
    fn field(text: &str) -> TextField {
        TextField::new(text)
    }

    /// With no dropdown open, hovering a menu button must not open one.
    #[test]
    fn hover_with_no_menu_open_does_nothing() {
        for hovered in 0..5 {
            assert_eq!(menu_follow_hover(None, hovered), None);
        }
    }

    /// Hovering the menu that is already open is not a change (no repaint, and
    /// an open submenu survives).
    #[test]
    fn hover_on_the_open_menu_is_not_a_switch() {
        for open in 0..5 {
            assert_eq!(menu_follow_hover(Some(open), open), None);
        }
    }

    /// Hovering any other menu button switches the open dropdown to it.
    #[test]
    fn hover_on_another_menu_switches_to_it() {
        assert_eq!(menu_follow_hover(Some(0), 1), Some(1));
        assert_eq!(menu_follow_hover(Some(4), 0), Some(0));
        for open in 0..5 {
            for hovered in 0..5 {
                if hovered != open {
                    assert_eq!(menu_follow_hover(Some(open), hovered), Some(hovered));
                }
            }
        }
    }

    #[test]
    fn split_words_honors_simple_quotes() {
        assert_eq!(split_words("acp --mode fast"), vec!["acp", "--mode", "fast"]);
        assert_eq!(split_words("   "), Vec::<String>::new());
        assert_eq!(split_words("\"a b\" c"), vec!["a b", "c"]);
        assert_eq!(split_words("'x  y'"), vec!["x  y"]);
    }

    #[test]
    fn parse_env_accepts_semicolon_and_comma_lists() {
        let env = parse_env("A=1; B=2,C=3").unwrap();
        assert_eq!(env.get("A").map(String::as_str), Some("1"));
        assert_eq!(env.get("B").map(String::as_str), Some("2"));
        assert_eq!(env.get("C").map(String::as_str), Some("3"));
        assert!(parse_env("").unwrap().is_empty());
        assert!(parse_env("NOEQUALS").is_err());
        assert!(parse_env("=v").is_err());
    }

    #[test]
    fn a_custom_agent_draft_is_a_launch_spec() {
        // "Add custom agent" must produce what the legacy single-agent JSON
        // described: command + args + env (plus an id to key it by).
        let draft = AgentDraft {
            id: field("  mine "),
            name: field(""),
            command: field(" opencode "),
            args: field("acp --log=info"),
            env: field("K=V"),
        };
        let (id, entry) = draft.entry().unwrap();
        assert_eq!(id, "mine");
        assert_eq!(entry.name, "mine", "an empty name falls back to the id");
        assert_eq!(entry.command, "opencode");
        assert_eq!(entry.args, vec!["acp".to_string(), "--log=info".to_string()]);
        assert_eq!(entry.env.get("K").map(String::as_str), Some("V"));
        assert_eq!(entry.to_config().command, "opencode");
        // id and command are required
        assert!(AgentDraft::default().entry().is_err());
        assert!(AgentDraft {
            id: field("x"),
            ..Default::default()
        }
        .entry()
        .is_err());
        // a draft with a broken env line is rejected, not silently dropped
        assert!(AgentDraft {
            id: field("x"),
            command: field("y"),
            env: field("BROKEN"),
            ..Default::default()
        }
        .entry()
        .is_err());
    }
}
