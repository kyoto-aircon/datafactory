# UI design doc — DataFactory desktop app

Single source of truth for UI/UX consistency. Read before touching UI; update in
the same change (no drift). Visual reference: `prototype/index.html` (frozen).

## Current state

- `prototype/index.html` — browser prototype, frozen behavioral + visual reference.
- `app/` crate — the real GUI host: Rust + gpui `=0.2.2` (crates.io pin, verified to
  build+link on `x86_64-pc-windows-gnu`), binary `datafactory`, cross-platform
  (Windows/Linux/macOS; system deps only on Linux CI). No webview, no
  gpui-component in v1 (it pins gpui 0.3.x via git — deferred until it lands on
  crates.io). Status: Phase 1 GUI scaffolding.
- One window, one screen: the factory editor. No routing, no modals in v1.

## UI architecture

| File | Role |
|---|---|
| `app/src/main.rs` | Entry: `Application::new().run(...)`, one window, optional file arg |
| `app/src/model.rs` | `EditorModel` — pure logic, **no gpui types**, unit-tested headless. All graph mutations via `datafactory-format`; compile via `datafactory-compilers`; run via `datafactory-cli::run_command` |
| `app/src/ui.rs` | `FactoryView` (gpui `Render`): toolbar / stage / inspector / hint / output / status bar |

Screen layout (top to bottom): toolbar → main row (stage flex-1 + inspector 300px)
→ hint bar → output panel (toggle) → status bar.

Stage layers, bottom to top: grid canvas → machine tiles (positioned divs) →
belts+ports canvas. Canvases are pointer-transparent; all hit-testing is done in
`model.rs` pure functions (`hit_machine`, `hit_port`, `screen_to_world`).

Adding a screen later: new `Entity` + `Render` impl in `app/src/`, opened via
`cx.open_window` in `main.rs`. Adding a panel: extend the layout in
`FactoryView::render`.

## Backend connection

- The UI never touches AI, agents, or credentials. Phase 2 wiring (ACP agent in
  the GUI) is out of scope for v1.
- Compile: `datafactory_compilers::compile(&graph, target)` — pure function of
  the graph, target ∈ {javascript, python, rust}.
- Run: saves first, then `datafactory_cli::run_command(&["run", path, target, input])`
  — identical code path to the CLI (shells out to node/python3/rustc).
- Gate: stays in the CLI for v1 (`df gate <file> <id> <target> [--agent-config …]`).
  Unverified AI nodes render BLOCKED and block compile; the inspector says so.
- Validation: `datafactory_format::validate(&graph)` on demand (Validate button,
  status bar).
- Files: factory path from CLI arg or Open (gpui `prompt_for_paths`). Save =
  `graph.to_json()` to the file + positions to sidecar `<file>.view.json`.
  The sidecar is interface-local and disposable — positions NEVER enter the
  canonical graph (format invariant 1).

## Design system

Anchored to the prototype's tokens. Do not invent new ones.

| Token | Value |
|---|---|
| canvas bg | `#17161d` |
| panel bg | `#201f27` (toolbar), `#1b1a21` (inspector/hint), `#14131a` (output) |
| border | `#33313d` / `#2a2833`, 1px |
| text | `#e8e4da`, muted `#8f8a9c`, faint `#6f6a7d` |
| accent (amber) | `#e6a23c`, hover/bright `#ffd27a` |
| ok | `#8fce6f` (out ports), in port `#6fa8ce`, danger `#d05b5b` |
| machine colors | source `#5d8a46`, filter `#a08a2e`, transform `#b06a1a`, ai `#7a4fa0`, sink `#3e6a7a` |
| belt | `#e6a23c`, 6 world units thick, cubic bezier with horizontal handles |
| radius | 8px tiles / 6px chips |
| type | system-ui; machine kind label 9px bold, machine word 8px, UI 11–13px, status/hint 11px |

Geometry (world units, `model.rs` constants): grid cell 120×88, machine 76×52,
port dot r=10 on left/right edge centers, snap-to-grid on drop.

Component inventory (all in `app/src/ui.rs`):

| Component | Definition | Used for |
|---|---|---|
| `chip` | toolbar button, border 1px, radius 6px, active = amber border + `#322a1d` bg | all toolbar actions |
| machine tile | absolute div, kind color bg, kind label + truncated word, BLOCKED badge | one per node |
| port dot | painted circle in belts canvas | out (green) / in (blue) / hot (amber) |
| belt | painted filled bezier polygon in belts canvas | one per graph belt |
| grid | painted lines in grid canvas | background |

## Conventions

Interactions (mirror the prototype):

- Stamp: pick a machine tool in the toolbar, click empty grid.
- Wire: Connect tool → click out-port (or machine) → click in-port.
- Select: click machine. Move: drag machine (snaps on release). Pan: drag empty
  space. Zoom: wheel, anchored at cursor, clamp 30%–250%.
- Delete: Delete tool + click, or Del key with selection. Esc cancels tool/selection.
- Typing: with a node selected, keystrokes edit its `word`; with nothing
  selected, they edit the run input. Backspace edits, Del deletes the node.
- UI scale (chrome only): toolbar `UI −` / `<pct>` (click resets) / `UI +`, or
  Ctrl+= / Ctrl+- / Ctrl+0. Steps of ×1.25, clamped 50%–250%. Applied as the
  gpui window rem size — every gpui shorthand (`px_*`, `p_*`, `gap_*`,
  `text_*`, radius) is rem-based, so the whole chrome scales like zooming a
  web page. The stage is NOT affected: machine tiles, belts, grid stay in
  world px and keep their own wheel zoom. `ui_scale` persists per factory in
  the view sidecar (old sidecars default to 1.0). Toolbar wraps at high scale.
- Ctrl/Cmd+S saves. Errors go to the status bar, never a modal.

Rules:

- No emoji icons in the native app — text labels only (kind names are words).
- Every interactive element: hover state + pointer cursor.
- Machine word truncated to 15 chars + `…` on the tile; full word in inspector.
- Status bar always shows: status message · tool · target · zoom · ui scale · run input.
- Toolbar order: file ops (New/Open/Save) → graph ops (Validate/Compile/Run) →
  tools (Select, 5 machine kinds, Connect, Delete) → targets (JS/PY/RS) → Output →
  UI scale (UI −, pct, UI +). Toolbar wraps instead of clipping.

## Anti-LLM-UI doctrine (do not regress these)

- Flat panels + 1px borders, dark theme tokens above. No gradients, glows, or
  decorative noise.
- No uniform card grids — the canvas is the layout; machines sit where placed.
- No new button/panel styles — reuse `chip`; extend the table if a new component
  is truly needed.
- No hidden state — toolbar/status/inspector always reflect the model.
- No modal dialogs in v1 — status bar carries errors and hints.
- Don't "modernize" the prototype's look; the GUI must feel like the prototype.

## Decision log

- 2026-12-02 — gpui pinned to crates.io `=0.2.2`; probe verified full build+link on
  windows-gnu. gpui-component deferred (requires gpui 0.3.x, not on crates.io).
- 2026-12-02 — machine positions live in sidecar `<file>.view.json`, never in the
  canonical graph (invariant: no rendering state in the format).
- 2026-12-02 — no text inputs in v1 (gpui 0.2.2 ships no simple text field);
  keyboard typing edits word / run input instead. Revisit when an input element lands.
- 2026-12-02 — AI gate stays in the CLI for v1; GUI renders unverified AI nodes as
  BLOCKED placeholders (per plan).
- 2026-12-02 — rendering split: canvases (`paint_path`/`paint_quad`) for grid,
  belts, ports; divs for machine tiles (text needs DOM); machine layer between the
  two canvases.
- 2026-12-02 — single window; Open via native path dialog; cross-platform CI
  (`.github/workflows/ci.yml`) builds + tests on Windows/macOS/Ubuntu.
- 2026-12-03 — UI scaling via `Window::set_rem_size` (gpui's sanctioned knob: "adjusting
  this value allows the UI to scale, just like zooming a web page"). Chrome sizes that
  should scale (inspector width, output panel height) are `rems(...)`; machine tiles stay
  `px(...)` because they are stage content. `ui_scale` lives in the view sidecar; toolbar
  got `flex_wrap` so high scales wrap instead of clipping.
