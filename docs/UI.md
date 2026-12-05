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
- One window, one workspace: open documents (factory graphs and plain text
  files) as closable tabs, optionally inside a project folder with a tree
  sidebar. No routing, no modals in v1.

## UI architecture

| File | Role |
|---|---|
| `app/src/main.rs` | Entry: `Application::new().run(...)`, registers menus + keymap, one window, optional file-or-folder CLI arg |
| `app/src/actions.rs` | `actions!` + one `MenuSpec` list shared by both menu front-ends, plus the keymap. Unit-tested (structure, unique actions, keystroke strings parse, no plain-letter bindings) |
| `app/src/model.rs` | `EditorModel` (factory doc) + `Workspace`/`Doc`/`TextDoc`/`scan_tree` — pure logic, **no gpui types**, unit-tested headless. All graph mutations via `datafactory-format`; compile via `datafactory-compilers`; run via `datafactory-cli::run_command`; agent calls via `datafactory-backend` |
| `app/src/theme.rs` | Themes as **pure data** (color tokens + style flags, no gpui types), unit-tested headless. `theme(id) -> &'static Theme`; `ThemeId` is serde-serializable for the app-global `config.json` |
| `app/src/textfield.rs` | **The app's one text field** (see "Text field"): pure `TextField` state (text + caret + selection anchor, byte-safe), `FieldKey`/`typed_char` keystroke translation, and the gpui `TextFieldElement` renderer with `FieldHit` click-to-caret. The state half has no gpui types and is unit-tested headless |
| `app/src/ui.rs` | `FactoryView` (gpui `Render`): custom titlebar (topmost row) / single top bar (menus + chips) / main row (tree \| stage \| right panel, with drag splitters) / output panel / status bar. Every pane has a header with an `x` close control and is resizable by its splitter (see "Panels"). Every color comes from `theme.rs` — no hardcoded `rgb(0x…)` |
| `app/src/titlebar.rs` | Custom titlebar (see "Titlebar"): app name + active doc left, minimize/maximize/close right, per-OS drag. Colors from `theme.rs` only; glyphs drawn in code on a canvas (no emoji, no new assets) |
| `app/src/feedback.rs` | Send Feedback (see "Menus & settings"): pure, unit-tested GitHub "new issue" URL builder (percent-encoding, length caps, label) plus the browser shell-out (`cmd /C start` / `open` / `xdg-open`). No auth, nothing stored |

Screen layout (top to bottom): **custom titlebar** (window chrome, see "Titlebar") →
**one top bar** (menus + action chips, see below) →
main row (project tree | drag splitter | stage flex-1 | drag splitter | right panel) →
drag splitter → output panel (toggle) → status bar. Pane sizes, clamps and the
close/reopen rules live in "Panels".
No hint bar — keybinds live in the menus, mouse hints live in the status bar.

## Titlebar (custom window chrome)

The system titlebar is replaced by an in-app bar rendered as the topmost row of
`FactoryView` (`app/src/titlebar.rs`); window setup lives in `app/src/main.rs`:

- **macOS** — `TitlebarOptions { appears_transparent: true, traffic_light_position:
  Some(point(px(9.0), px(9.0))) }`: full-size content view + transparent, title-hidden
  titlebar; the native traffic lights stay visible at 9px/9px (the bar pads its left
  edge ~5rem on macOS so the title text clears them). Traffic lights remain native
  close/min/zoom.
- **Windows** — `appears_transparent: true` sets gpui's `hide_title_bar`: the caption
  is not drawn and the client area extends over the frame (resize border kept).
- **Linux** — `window_decorations: Some(WindowDecorations::Client)` requests
  client-side decorations (Wayland xdg-decoration mode / X11 `_MOTIF_WM_HINTS`).
  On an X11 session without a compositing WM it falls back to server-side
  decorations — known limit: the system bar then remains above ours.

Bar layout (height 2rem, so it scales with UI scale): left = app name `DataFactory` +
active doc name (muted, `*` when dirty); right = **minimize, maximize/restore, close
in Windows/Linux order**, each ~2.75rem wide, flush to the top-right corner. Glyphs
(minus bar, square / overlapping squares, X) are painted in code on a `canvas`;
all colors come from `theme.rs` (`panel` bg, `border` hairline under the bar,
`text_muted` glyphs, `hover` button hover, `danger` bg on close hover). When an update
is available (see "Updates" under Menus & settings), a labeled **Update {version}**
button in the accent color appears immediately LEFT of the minimize button (plain
client area, no `window_control_area`); clicking it dispatches the `Update` action,
which prompts to save unsaved files first — if the user doesn't save, the update cancels.

Behavior per OS (gpui 0.2.2 surface, verified against the crate source; on Windows
also measured on the live window, where `WM_NCHITTEST` answers `HTCAPTION` over the
strip and `HTMINBUTTON`/`HTMAXBUTTON`/`HTCLOSE` over the buttons — the native
hit-test path **is** applied, gpui just consumes the resulting `WM_NCLBUTTONDOWN`,
so the client handlers below are what drive the window, through Win32):

- **Drag**: the left/middle strip carries a `WindowControlArea::Drag` hitbox
  (`window_control_area`; on Windows that is `HTCAPTION` in gpui's `WM_NCHITTEST`
  handler) **and** its own mouse-down handler. On Windows that handler starts a
  native caption drag itself — `ReleaseCapture()`, `GetCursorPos()`, then
  `SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, MAKELPARAM(cursor))`, with the
  `HWND` taken from `raw_window_handle::HasWindowHandle` — because gpui consumes
  the `HTCAPTION` press in its input dispatch and `Window::start_window_move()` is
  a **no-op** there (default trait impl outside Linux). The press point goes into
  `lParam` the way the OS sends it: it is the anchor the move loop drags,
  snaps and restores against. A gesture that ends with the window maximized is
  then fitted to the work area of the monitor the window is on, at the window's own
  DPI (from a spawned task, because a resize inside the mouse-down dispatch is
  dropped by gpui) — see the 2026-12-04 decision-log entry. On Linux, mouse-down
  on the strip calls `Window::start_window_move()`
  (implemented for Wayland and X11). On macOS gpui 0.2.2 exposes **no
  programmatic window-move API** (`start_window_move` is a no-op outside Linux),
  so the documented fallback is **double-click the titlebar to toggle maximize**
  (`click_count >= 2`), which works on all three OSes. Right-click on the strip
  calls `Window::show_window_menu` (Wayland system menu; no-op elsewhere).
- **Buttons** (work on all three OSes): each button carries its own
  `WindowControlArea` hitbox (`Min` / `Max` / `Close`; on Windows
  `HTMINBUTTON` / `HTMAXBUTTON` / `HTCLOSE` in gpui's hit test) **and** an
  `on_click` handler, which is what runs: gpui dispatches the non-client press to
  the client handlers first, and its own `HTMINBUTTON`/`HTMAXBUTTON`/`HTCLOSE`
  shortcut on button-up only fires when no handler took the press. Windows
  handlers: `Window::minimize_window()`; a Win32
  maximize-**toggle** — `IsZoomed(hwnd)` → `ShowWindowAsync(hwnd, SW_RESTORE)`
  else `ShowWindowAsync(hwnd, SW_MAXIMIZE)`, then `Window::refresh()` to repaint
  (gpui 0.2.2's `zoom()` on Windows is `SW_MAXIMIZE`-only and **never restores**,
  which is why a second click did nothing before); and `Window::remove_window()`.
  On macOS and Linux the hit-test callback is a no-op, the buttons stay client
  area, and the `on_click` handlers run instead: `Window::minimize_window()` /
  `Window::zoom_window()` (both toggle on macOS/Linux) / `Window::remove_window()`.
  The glyph switches between maximize and restore on `Window::is_maximized()`.

Stage layers, bottom to top: grid canvas → machine tiles (positioned divs) →
belts+ports canvas. Canvases are pointer-transparent; all hit-testing is done in
`model.rs` pure functions (`hit_machine`, `hit_port`, `screen_to_world`).

Adding a screen later: new `Entity` + `Render` impl in `app/src/`, opened via
`cx.open_window` in `main.rs`. Adding a panel: extend the layout in
`FactoryView::render`.

## Backend connection

- The UI never writes agent identities or credentials into documents. Settings ->
  Agents manages the app-global agent set; Convert to Factory and Gate run the
  main agent in the background.
- Compile: `datafactory_compilers::compile(&graph, target)` — pure function of
  the graph, target ∈ {javascript, python, rust}.
- Run: saves first, then `datafactory_cli::run_command(&["run", path, target, input])`
  — identical code path to the CLI (shells out to node/python3/rustc).
- Gate: **in the app** since 2026-12-04 — Factory → Gate Selected Machine, the
  inspector's "Gate for <target>" chip, or `df gate` (identical backend call
  `datafactory_backend::fulfill_and_gate`). Uses the **main** named agent from
  Settings → Agents, runs the node's tests outside the agent, and applies the
  frozen contract in memory (`EditorModel::apply_gated_contract`) — the doc goes
  dirty and **Save** writes it; gate never writes the file itself. Runs on the
  background executor, and a result for a machine whose word changed meanwhile is
  refused rather than applied. Sources/sinks need no recipe; compile stays AI-free.
- Validation: `datafactory_format::validate(&graph)` on demand (Validate button,
  status bar) — graph-level only (self-consistency). Because Compile also asks
  whether each machine has a recipe for the **current target**, Validate reports
  that too (`EditorModel::unimplemented_for_target`), so a "valid" answer never
  disagrees with the next Compile. A failed Compile selects the machine that
  blocked it and names the CLI command that gives it a recipe.
- Files: CLI arg or File → Open… accepts any **file** (see "What opens as what"
  below for the classification: `.dfactory` by extension, `.json` by content
  sniff, anything else as text); File → Open Folder…
  (gpui `prompt_for_paths`, directories) opens a **project**. Save = factory:
  `graph.to_json()` to the file + view state to sidecar `<file>.view.json`;
  text doc: write the buffer back. Untitled docs (New, converted) get **File →
  Save As…** (`secondary-shift-s`), which uses the native *save* panel
  (`App::prompt_for_new_path`, seeded with the document's folder and file name) —
  never `prompt_for_paths`, which is an *open* panel and would demand an existing
  file. Save on an untitled doc routes to the same panel, and Run on an untitled
  doc picks a path first (then runs what was just saved). A factory saved to a
  path with no extension
  is written as `<name>.dfactory` (an explicit extension is kept). The sidecar
  is interface-local and disposable — positions/prefs NEVER enter the canonical
  graph (invariant 1).
- Convert to Factory (text docs): runs the **main** named agent from the
  app-global agent set (Settings → Agents; identity never enters graph or
  sidecar) and opens the resulting graph as an **unsaved** factory tab; nothing
  is written to the source file. Backend: `datafactory_backend::convert_source`,
  configured by `AgentStore` (`agents.json`, or `DATAFACTORY_AGENTS` /
  legacy `DATAFACTORY_AGENT_CONFIG`).

## Menus & settings

Research basis (2026-12): the menu bar is a desktop app's primary discovery
surface — Apple HIG requires every Mac app to have one (App/File/Edit/View/
Window/Help), keep ≤ ~10 top-level menus, use standard shortcut assignments,
and put "…" only on commands that open a dialog (Open…, Settings…). Settings
belong in a dedicated surface, not a modal (macOS 26 moves settings to a
sidebar-style window; modals are for focused interruptions). A command palette
is the right power-user layer once menus exist, but needs a text input, which
gpui 0.2.2 lacks — deferred.

What we ship:

- **One action spec, two front-ends.** `actions.rs` defines each command once
  (`actions!(factory, …)`) in `menu_specs()` with its label, keymap string, and
  action. macOS renders a real native menu bar via `cx.set_menus` (gpui 0.2.2
  only builds one there; keystrokes shown automatically from the keymap).
  Windows/Linux get an **in-app menu bar** drawn from the same spec (gpui 0.2.2
  stores but never renders native menus there); its items dispatch the same
  actions via `window.dispatch_action`, and show the keystroke label
  right-aligned (Ctrl on Win/Linux, Cmd on macOS). Top-bar chips call the same
  `do_*` handlers — menu, key, and chip can never drift apart.
- **One top bar, not two.** The menu row and the chip row are a single bar
  (menus left, then a separator, then chips) — two stacked bars with overlapping
  commands read as messy. The bar keeps only chips that earn their place: the bar
  does NOT duplicate File-menu commands (New/Open…/Save live in the File menu with
  their keystrokes shown); it carries Validate/Compile/Run, the tool chips (they
  have no keybinds), target chips (language marks), Output, and Settings. UI size and font size live
  ONLY in the Settings panel (never as top-bar chips); the View menu keeps the
  UI Zoom In/Out/Reset entries + keybinds.
  On macOS the native menu bar plays the menu role and the top bar is chips-only.
  The bar wraps (flex-wrap) at high UI scale instead of clipping.
- **The top bar is grouped, not a flat strip.** Chips sit in labeled clusters
  separated by hairline dividers with a tiny uppercase label: `TOOLS` (Select /
  Connect / Delete — modes), `STAMP` (Source / Filter / Transform / AI Node /
  Sink — the machine kinds), `PROJECT` (Validate / Compile / Run),
  `TARGET` (one language mark per compile target), `VIEW` (Output, Settings).
  Factory-only groups hide
  on text docs. So "which chips are tools vs buildings vs settings" is answered
  by position and label, not by reading every chip.
- **Icons, not emoji, and not text-only.** Frequent tools/actions carry a small
  inline vector icon (Heroicons v2 solid, MIT, embedded as SVG path data in
  `app/src/icons.rs` — no binary assets, identical rendering on every platform,
  gpui fills the path with the current text color). Visual convention: an icon
  marks a tool/action; a kind-color swatch marks a machine kind (the same color
  as the tile it stamps on the stage). Language-neutral: no words needed to
  recognize Select/Connect/Delete/Run. On narrow windows (< 1500 px) the bar
  goes compact — group labels and chip text drop, icons/swatches remain — so it
  stays ONE row instead of wrapping into a second bar.
- **Compile targets carry their language's own mark, not a "JS"/"PY"/"RS"
  initialism.** The marks are the official logos from Simple Icons v16.39.0
  (CC0 1.0, https://simpleicons.org), one monochrome path on a 24×24 grid, served
  through the same `EmbeddedAssets` (`lang-*.svg`) and tinted with the chip's text
  color like every other icon — gpui paints SVGs as an alpha mask, so the
  single-path monochrome form is what the renderer wants anyway (brand colors
  would be flattened). `icons::lang_icon(target)` is the only mapping, driven by
  `datafactory_compilers::SUPPORTED_TARGETS`, so a new target without artwork
  falls back to text instead of a blank chip. The words that used to sit in the
  bar live where they belong: Factory ▸ Compile Target, the Settings "Compile
  target" list (mark + full name), and the status message on switch.
- **Menus** (left end of the single top bar on Windows/Linux): File (New/Open…/
  Open Folder…/Save/Save As…), Edit (Delete Selected Node, Cancel, Settings…), View
  (UI Zoom In/Out/Reset, Toggle Output Panel, Toggle Inspector, Reset Stage View,
  Project Tree, Tab Bar, Theme ▸, Snap to Grid ▸),
  Factory (Convert to Factory, Gate Selected Machine, Validate/Compile/Run, Compile Target ▸, Tool ▸),
  Help (Send Feedback, About DataFactory). Top-level buttons are fixed-width
  so dropdowns can be positioned without measuring. A dropdown is an absolute
  child of the root, so its **Y**
  (top-level panel and its submenu alike) is
  `(titlebar BAR_H + 2.25) * rem + 1px` — custom titlebar + top-bar `py_1`
  padding + 1.75rem button + 1px border — which makes it hang below the menu
  row; leaving the titlebar out lands it on top of its own button. **X** stays
  `px_2 (0.5rem) + i * (5rem button + 0.25rem gap)`, the submenu one panel
  width (14rem) further right. When the bar wraps at high UI scale, the menu row
  is still the first row and the panel overlays the wrapped chip rows (normal
  menu behavior). Dropdowns are painted last (gpui 0.2.2 has no z-index — paint
  order is tree order). **Dismissal:** clicking away closes the dropdown — while a
  menu is open an absolute `.inset_0()` backdrop sits over everything BELOW the top
  bar (tab strip, confirm strip, stage/panels, output, status bar) and its mouse-down
  clears `menu_open`/`sub_open`. Menu buttons stay clickable (they are outside that
  column): another menu switches, the open one closes. The backdrop swallows the
  click, so dismissing never also stamps/selects/activates; Esc and any menu
  item/action/chip close it as before.
- **Keymap:** `cx.bind_keys` with `secondary-…` (Cmd on macOS, Ctrl elsewhere).
  Never bind plain letters — those keys type into the selected node's word
  (enforced by a unit test).
- **Settings:** an in-window panel that replaces the inspector (not a modal),
  opened from Edit → Settings… (secondary-,), the Settings chip in the top bar, or Help →
  About. Holds: theme, UI scale stepper, font-size stepper, font pickers +
  "Theme fonts" switch, compile target,
  snap-to-grid, tab bar / project tree toggles,
  the **Agents** list (set-main / remove / add custom / install from the ACP
  registry; app-global `agents.json`, never the graph or sidecar), About block. **No panel section** — pane
  visibility and Reset Stage View are View-menu commands, not preferences (see
  "Panels"). Persisted per factory in
  the sidecar (`theme_fonts`, `ui_font`, `machine_font`, `mono_font`,
  `snap_to_grid`, `show_output`, `show_inspector`, `right_panel_w`, `output_h`);
  the theme, `ui_scale` and `font_scale` are app-global instead (`config.json`,
  see "Themes" and "Conventions"); whether the panel is open, the
  tab bar/tree toggles, the tree width, and the font-editing buffer are session
  state. The **agent set is app-global** (`agents.json` in the app data dir), not
  per-factory and not in the sidecar. The `Settings` + Close header is pinned;
  every section below it lives in one scrolling column (`flex_1` + `min_h_0` +
  `overflow_y_scroll`) so the panel stays usable at UI scales above 100% instead
  of clipping the last rows. Wheel-scrolled like the project tree and the text
  pane (gpui 0.2.2 paints no scrollbar of its own, and a scroll div needs an
  `ElementId` to keep its offset).
- **Updates:** in-app update checking lives in `app/src/updates.rs` (std-only: `curl`
  fetches the GitHub releases API, serde_json parses it — no new deps).
  Settings has an **Updates** section with a "Check on start-up" toggle, a
  "Check now" chip, the update CHANNEL ("Releases only (default)" vs
  "Per commit (nightly)"), and the last check result. The toggle and channel are
  APP-GLOBAL config
  (`config.json` in the app data dir — `%LOCALAPPDATA%\DataFactory` on Windows,
  `~/Library/Application Support/DataFactory` on macOS, `$XDG_CONFIG_HOME/DataFactory`
  on Linux), never in a sidecar or the graph. The channel picks the upstream:
  `release` queries `releases/latest` (numbered releases published by
  `.github/workflows/release.yml` on `v*` tags, compared semver-ish against
  `CARGO_PKG_VERSION`);
  `nightly` queries the rolling `nightly` release built per commit on main by
  `.github/workflows/nightly.yml` and
  compares its name (set by CI to the short commit SHA) against the build's
  embedded commit (`DATAFACTORY_GIT_SHA` from app/build.rs). When the check (on
  start-up if the toggle is on, or via "Check now") finds something newer, the
  titlebar shows the Update button. Clicking it: if any open document is dirty, an inline confirm strip
  (same pattern as the tab close confirm — never a modal) asks "save N unsaved files
  first?" with **Save & Update** / **Cancel** — Cancel (or an unsaved untitled doc
  that can't be auto-saved) cancels the update. Applying an update depends on the
  installation method, detected from the running exe path: under a `scoop` directory
  → `scoop update datafactory` on the releases-only channel, `scoop update
  datafactory-nightly` (install fallback) on the nightly channel (restart required);
  otherwise the GitHub release asset
  matching OS/arch is downloaded and swapped in (Windows: a detached helper script
  renames the running exe aside after quit, then relaunches; Unix: rename-over +
  relaunch immediately), and the app quits.
- **Feedback:** Help → Send Feedback opens GitHub's own "new issue" form for
  `kyoto-aircon/datafactory` in the user's browser, pre-filled
  (`…/issues/new?title=…&body=…&labels=desktop-app-feedback`) — the user reviews
  it there and submits it. The app posts nothing and stores no credentials: no
  auth, no OAuth, no token, no HTTP client. Opening the page reuses the Updates
  shell-out pattern (`app/src/feedback.rs`: `cmd /C start` on Windows, `open` on
  macOS, `xdg-open` elsewhere), so no new dependency. The message is collected in
  an inline strip (the tab-close / update-confirm pattern, never a modal) whose
  message is the app's one text field (`text_field` under the `feedback` id, see
  "Text field"): a real caret, selection and click-to-place, Enter opens the form,
  Esc cancels, the strip's chips do the same. The body carries the typed
  message plus the context a maintainer asks for anyway: app version (+ short
  commit), OS/arch, and the capped tail of the app log (the log file NAME only,
  never the absolute path with the account name). Every value is percent-encoded
  and length-capped (pure functions, unit-tested: spaces, newlines, `#`/`&`/`?`,
  unicode, the label, the truncation cap). With no typed message the body is a
  two-line scaffold to fill in on GitHub. **The `desktop-app-feedback` label must
  exist on the repository** or GitHub silently drops it from the form — the app
  reports that, it does not create labels.
- **No bottom hint bar.** The status bar carries a short contextual mouse hint
  for the active tool; all keybinds are visible in the menus.
- **Theme** is an **app-global** preference, not per file: chosen in Settings (Theme
  chips) or View → Theme ▸, persisted in `config.json` as `theme` beside the update
  settings (app data dir), default **pixel**, and applied to every open document; it
  never enters a sidecar or the canonical graph file. Themes: Base, Pixel (default),
  Blueprint.
- **UI scale / font size live only in Settings** (never as top-bar chips): the UI
  scale stepper drives `ui_scale` (window rem size — scales all chrome), and the
  font-size stepper drives `font_scale` (×1.25 steps clamped 50%–250%), which
  multiplies the rem-based text sizes at every text site in `ui.rs`. Both are
  **app-global** (`config.json`, beside `theme`) instead of per-document sidecar
  keys — a support case (issue #42) had a user set 150% on one tab and then
  restart into 100% on the next file, because scale is the user's eyesight, not a
  property of a graph. Absent keys load at 1.0 and a hand-edited absurd value is
  clamped on load. `FactoryView::sync_globals` mirrors them from the config into
  the model on start and after every change. The View menu keeps UI Zoom
  In/Out/Reset + the keybinds.
- **Fonts:** themes declare per-slot font families (`ui` / `machine` / `mono`,
  see "Themes"). Settings has one text field per slot (click, type the family
  name, Enter applies, Esc cancels — the same `text_field` as every other field in
  the app, see "Text field") plus a **Theme fonts**
  ON/OFF switch (sidecar `theme_fonts`, default ON). ON = theme-declared fonts are
  used; OFF = the user-chosen fonts take precedence for all slots (theme font as
  fallback). Applied via `.font_family()` on the root (ui), machine label/word
  (machine), and the output panel / text pane (mono).

- **The stage wheel means one thing: up = zoom in** (issue #41). There is no
  "natural scrolling" setting any more. A stage has no scrollable content, so
  inverting the wheel bought nothing and cost predictability: a setting three
  levels deep changed what the most-used gesture in the app did, in the opposite
  direction from every map, canvas, and CAD tool. `model::wheel_zoom(zoom,
  delta_y)` is now the one place the direction is decided (negative `delta_y` =
  wheel up = zoom in), anchored at the cursor and clamped 30%–250%. Removed with
  it: the `NaturalScrollOn/Off/System` actions and their menu/status entries, the
  Settings chips, the sidecar `natural_scroll` key, and the macOS
  `defaults read -g com.apple.swipescrolldirection` probe (the app no longer
  shells out at startup).
- **The output panel copies and clears, and does not pretend to be selectable**
  (issue #44). gpui 0.2.2 has no selectable text — no `selectable()`, no selection
  range on `StyledText` — and the only clipboard write is
  `write_to_clipboard(ClipboardItem::new_string(..))` of a whole string. So the
  pane header carries **Copy** (the whole output to the clipboard: the actual use
  case is reading one compile error and pasting it somewhere) and **Clear**
  (empties the buffer), and the empty state says what will appear there, so a
  cleared panel is not a dead panel. Drag-selecting part of the output is not
  offered rather than faked; that is a documented v1 limitation, lifted when gpui
  grows selectable text.
- **Help actually helps** (issue #37). Help → Getting Started (F1, plus a
  "Getting Started" chip on the welcome screen) toggles `help_open`, which puts a
  scrolling guide in the right panel — same slot as the inspector, priority
  settings > help > inspector: what File → New gives you, what each of the five
  stamp kinds does (with an example word, from `kind_help`/`kind_word_hint` in
  `model.rs`, so the guide cannot drift from the kinds), how to wire and unwire
  belts, how an AI node is gated, compile/run, and where the docs live. The
  inspector shows the same kind help plus a word hint for the selected machine,
  so the answer to "what is this thing?" is always one click away from the thing.

## Panels (resize, close, reopen)

Workspace panes are user-sized and individually closable. Layout is a **view**
concern, so pane visibility lives in the View menu, never in Settings (Settings
holds preferences only).

| Pane | Splitter (drag) | Size field | Default | Clamp | Persisted |
|---|---|---|---|---|---|
| Project tree (left) | its right edge, left/right | `Workspace.tree_w` | 13.0 rem | 8–30 rem | session only |
| Right panel (settings / help / inspector) | its left edge, left/right | `EditorModel.right_panel_w` | 18.75 rem | 12–40 rem | sidecar |
| Output panel (bottom) | its top edge, up/down | `EditorModel.output_h` | 11.25 rem | 4–30 rem | sidecar |

- **Splitters** are 5px `rems(0.3125)` bands on the pane edge — invisible at
  rest, accent on hover, `CursorStyle::ResizeLeftRight` /
  `ResizeUpDown`. Only the mouse-DOWN runs on the splitter; the resize itself
  runs in the ROOT-level mouse-move / mouse-up handlers (`on_pane_resize_move` /
  `end_resize` in `ui.rs`), so the stage's own pan / move / zoom handlers are
  untouched. Sizes are stored in rem and the drag delta is converted px → rem
  per move, so `ui_scale` keeps working. Every move is clamped by the pure
  `clamp_panel_w` / `clamp_output_h` / `clamp_tree_w` in `model.rs`, and the same
  clamps run when a sidecar loads — a stale or hand-edited sidecar can never
  leave a pane unusable.
- **Pane headers**: one small header row per pane — title left, `x` right. The
  `x` calls the same `do_settings` / `do_toggle_inspector` / `do_toggle_output` /
  `do_toggle_tree` handler the View menu and the top-bar chips use, so every
  entry point stays in sync (menu, chip, and pane `x` cannot drift). Panes come back from the View menu (Toggle Output
  Panel / Toggle Inspector / Project Tree / Tab Bar); the settings pane comes
  back from Edit → Settings… or the Settings chip.
- **One right panel, three tenants, one priority order:** settings > help >
  inspector. Opening Settings or Help replaces what is in the slot instead of
  stacking a fourth column, and closing it falls back to the inspector rather than
  to an empty box, so the panel's `x` always has somewhere to go back to.
- **Content autosizes to the pane** instead of clipping: settings rows
  `flex_wrap`, inspector and output text wrap inside the pane width and scroll
  vertically, tree rows ellipsize (`.truncate()`). No fixed inner `rem` widths
  that would clip; every size stays rem-based.
- Sidecar keys are additive: sidecars written before these fields existed load
  the defaults (18.75 / 11.25 rem).

## Themes

Themes are **pure data** in `app/src/theme.rs` (`ThemeId` + `Theme`: color tokens as
`u32` RGBA + style flags — no gpui types, unit-tested headless). `ui.rs` resolves
`theme(model.theme)` once per render and reads every color from it; hardcoded
`rgb(0x…)` in `ui.rs` is a bug. Adding a theme = adding one `Theme` constant + one
`ThemeId` variant; nothing else changes.

- **Base** — the bare minimum: the prototype-anchored palette below, zero
  decoration, rounded tiles, line grid, round ports, smooth bezier belts. This is
  the reference implementation of every component in its simplest form.
- **Pixel** — the **default** theme, inspired by rebased.gitlab.com (GitLab Rebased
  2026): near-black page (`#050408`), tiles with 1px hairline edges
  (`rgba(247,247,245,0.14)`), square corners everywhere, monospace-feel microcopy.
  The stage grid is **one uniform colour everywhere, in every theme**: hairline
  lines plus the SAME single dot colour (the theme's `dot` token) at every cell
  corner — clearly visible but subtle at any zoom (adaptive line step, see
  "Geometry"). No colour ramp across the stage and no larger square per N×N cells:
  the pixel theme is uniform here too. In pixel theme: ports are squares, belts
  are stepped (bezier quantized to an 8-unit grid, drawn as right-angle segments),
  machine silhouettes get a hard offset pixel shadow, and machine kinds use vivid
  data-viz colors (green/amber/orange/purple/aqua). Chrome (top bar, panels, chips)
  stays flat tiles + hairlines even in the pixel theme — the pixel art lives on the
  stage canvas only.
- **Blueprint** — classic blueprint look: deep blue page (`#0b3d91` family),
  white/cyan hairline grid and dots, white machine outlines over pale per-kind
  fills with deep-blue label text, round ports and smooth bezier belts (not
  pixel-styled). Pure data in `theme.rs` like Base/Pixel; selectable in the
  Settings theme chips and View → Theme ▸.

- Selection: Settings panel → Theme chips, or View → Theme ▸ (menu only, no keybind —
  plain keys type into words). App-global: persisted in `config.json` as `theme`
  (`"base"`/`"pixel"`/`"blueprint"`) next to the update settings and applied to every
  open document, so a factory file carries no theme. A missing key (fresh install, or
  a config written before the move) means **pixel**; sidecars written before the move
  still deserialize their old per-file `theme`, which seeds the global setting once
  (see the decision log, 2026-12-04).

## Design system (base theme tokens)

The base theme's tokens, anchored to the prototype. Do not invent new ones; the pixel
theme re-skins the same token list in `app/src/theme.rs`.

| Token | Value |
|---|---|
| canvas bg | `#17161d` |
| panel bg | `#201f27` (top bar), `#1b1a21` (inspector/hint), `#14131a` (output) |
| border | `#33313d` / `#2a2833`, 1px |
| text | `#e8e4da`, muted `#8f8a9c`, faint `#6f6a7d` |
| accent (amber) | `#e6a23c`, hover/bright `#ffd27a` |
| ok | `#8fce6f` (out ports), in port `#6fa8ce`, danger `#d05b5b` |
| machine colors | source `#5d8a46`, filter `#a08a2e`, transform `#b06a1a`, ai `#7a4fa0`, sink `#3e6a7a` |
| belt | `#e6a23c`, 6 world units thick, constant width; centerline = cubic bezier with horizontal handles |
| radius | 8px tiles / 6px chips |
| type | system-ui; machine kind label 9px bold × stage zoom, machine word 8px × zoom — tile text scales exactly with the tile, unclamped in both directions, so the letters a word needs at one zoom are the letters it gets at every zoom (issue #38); UI 11–13px × `font_scale` (Settings) |

Geometry (world units, `model.rs` constants): grid cell **120×120** — square, so
one cell is one tile however the window is shaped (issue #40) — machine 76×52,
port dot r=10 on left/right edge centers. The grid is drawn at cell **corners**
(lines + uniform dots in every theme — all at the same intersections, so
what you see is exactly what snap uses). Line spacing is adaptive: when a cell
would be narrower than ~44px on screen, lines step to 2×/4×/… cells so the grid
never turns to mush at low zoom (`grid_step`). In the pixel theme a faint
hairline grid is drawn under the dots, so the grid structure stays visible.
**Snapping is optional and OFF by default** (`snap_to_grid` in the sidecar):
with it off, machines drop exactly where released (stamping centers on the
cursor); with it on, a machine's CENTRE snaps to the CENTRE of a cell — live
while dragging, not just on release — because the grid's promise is "it sits in
that cell", and a machine pinned to a cell corner straddles four of them at once
(issue #40). The hovered target cell is outlined in accent color.

Component inventory (all in `app/src/ui.rs`):

| Component | Definition | Used for |
|---|---|---|
| `chip` | top-bar chip, border 1px, radius 6px (base) / square (pixel), active = accent border + tinted bg | top-bar actions + settings panel |
| machine tile | per-kind **silhouette** (Source = disc, Filter = right-pointing triangle, Transform = hexagon, AI = diamond, Sink = square) painted on the shapes canvas from one pure outline (`kind_outline` in model.rs) that also drives hit-testing; the tile div on top carries only centered kind label + truncated word + BLOCKED badge; border = outer outline in border color + inset outline in kind color; pixel theme adds a hard offset shadow silhouette | one per node |
| port dot | painted circle (base) / square (pixel) in belts canvas | out (green) / in (blue) / hot (amber) |
| belt | painted in belts canvas as **constant-width segment quads + joint caps** (round caps in base, square caps in pixel) over a bezier (base) / 8-unit-stepped (pixel) centerline — never a miter offset polygon, which pinches at joints | one per graph belt |
| grid | painted lines at cell corners with adaptive step + one uniform `dot` square per corner, same colour everywhere in EVERY theme (`grid`/`dot` tokens — clearly visible, subtle); no per-cell or per-block colour variation | stage background |
| cell highlight | stroked accent quad over the hovered cell, only when snap is on | stage overlay |
| pane header | one row: pane title left (muted bold, truncates), `x` `chip` right; hairline `border_soft` under it | tree, settings, inspector, output panes |
| splitter | 5px `rems(0.3125)` pane-edge band, `th.bg` at rest / `th.accent` on hover, resize cursor; mouse-down starts the root-level resize drag | tree \| stage, stage \| right panel, main row \| output |
| text field | ONE component (`app/src/textfield.rs`): 1px border, radius 6px (base) / square (pixel), muted placeholder when empty, caret + selection band in accent, click-to-caret via `FieldHit` | every editable string: node word, run input, feedback message, the three font-family pickers, agent draft |

## Conventions

Interactions (mirror the prototype):

- Stamp: pick a machine tool in the top bar, click empty grid (centers on the
  cursor; with snap on it centers in the clicked cell, not on that cell's top-left
  corner). **One-shot:** the tool returns to
  Select after stamping, so you can immediately select/move/type. Clicking an
  existing machine while stamping selects it and also returns to Select.
- Wire: Connect tool → click out-port (or machine) → click in-port. **One-shot:**
  returns to Select after a successful wire (stays in Connect if the wire fails).
- **Unwire (issue #43):** a belt is a graph edge, and every edge has a way back.
  Three of them, all on the stage, none needing a hidden menu: (1) Connect tool,
  click the same out-port then the same in-port again — a wire that already
  exists separates instead of reporting "already connected"; (2) Connect tool,
  click the painted belt itself; (3) Delete tool, click the painted belt. The
  click tolerance is `belt_slack(zoom)` — half the belt plus a ~6px screen
  distance — so a thin belt stays clickable when zoomed out and does not become a
  hair-trigger when zoomed in. Cutting a belt never deletes either machine, and
  the format layer owns the operation (`Graph::disconnect`), not the view.
- Select: click machine. Move: drag machine (snaps live while dragging when snap
  is on, free placement when off — the default). Pan: drag empty space.
- Delete is a **mode**: it stays active for deleting several machines; Esc or the
  Select chip exits it.
- Zoom: wheel **up = zoom in, always** (issue #41: no direction setting, no
  per-OS detection), anchored at the cursor, clamp 30%–250%.
- Delete: Delete tool + click (on a belt, it cuts the belt instead — issue #43),
  or Del key with selection. Esc cancels tool/selection.
- Typing: every editable string is the same field (`app/src/textfield.rs`, see
  "Text field") — caret, click/drag selection, arrows/Home/End, Shift extends,
  Ctrl/Cmd+A selects all — so text is inserted at the caret instead of only
  appended, and Backspace deletes the selection or the char before it. In a
  factory doc, with a node selected, the inspector's **word field** takes the
  keystrokes; with no node selected, the run input does. In a text doc, keystrokes
  append to the buffer and Backspace deletes the last char (still no cursor model
  there — it is a document view, not a field). Del deletes the selected node.
- UI scale (chrome only): **Settings panel only** (`UI −` / `<pct>` / `UI +`), or
  Ctrl+= / Ctrl+- / Ctrl+0 (the View menu shows the same entries). Steps of ×1.25, clamped 50%–250%. Applied as the
  gpui window rem size — every gpui shorthand (`px_*`, `p_*`, `gap_*`,
  `text_*`, radius) is rem-based, so the whole chrome scales like zooming a
  web page. The stage is NOT affected: machine tiles, belts, grid stay in
  world px and keep their own wheel zoom. `ui_scale` is **app-global**
  (`config.json`), so it survives a restart and applies to every document
  (issue #42); a stale sidecar key is ignored. Top bar wraps at high scale.
- Font size (all text): **Settings panel only** (`font_scale`, ×1.25 steps
  clamped 50%–250%, **app-global** in `config.json` beside `ui_scale` — the same
  restart bug as issue #42 — default 1.0). Applied by
  multiplying the rem-based text sizes at every text site in `ui.rs`
  (`text_xs` → 0.75rem×fs, `text_sm` → 0.875rem×fs, px text sizes ×fs) — the window
  rem stays `REM_BASE × ui_scale`, so `font_scale` scales text WITHOUT scaling
  chrome layout. Machine label/word scale with stage zoom AND `font_scale`.

- Ctrl/Cmd+S saves (and New/Open/Settings, zoom, targets have menu keybinds —
  see the menu bar; no keybind list at the bottom of the window).
- Errors go to the status bar, never a modal. Settings live in the right-side
  panel (Edit → Settings…), never a modal dialog.

Rules:

- No emoji icons in the native app — text labels only (kind names are words;
  submenu arrows are ASCII ">"; "…" appears only on dialog-opening menu items).
- Every interactive element: hover state + pointer cursor.
- Machine word truncated to 15 chars + `…` on the tile; full word in inspector.
- Status bar shows only what has no other home: the status message (errors go
  here — no modals in v1) · the active tool's contextual mouse hint (factory
  docs; text docs get an editing hint) · zoom · run input. It does NOT repeat
  what is already visible elsewhere: doc name/`*` lives on the tab, target and
  UI scale are the active chips in the top bar, snap is in View/Settings (and
  shows as the hovered-cell outline). No keybinds at the bottom — they are in
  the menu bar only.
- One top bar, below the custom titlebar (in-app menus on Windows/Linux, native
  menu bar on macOS). Left to
  right: File · Edit · View · Factory · Help | Validate · Compile · Run → tools
  (Select, Source, Filter, Transform, AI Node, Sink, Connect, Delete) → targets
  (one brand mark per language: JavaScript, Python, Rust) → Output → Settings. New/Open…/Save are
  NOT duplicated as chips — they live in the File menu with their keystrokes shown
  right-aligned. UI size and font size are NOT top-bar chips — they live in the
  Settings panel (the View menu keeps UI Zoom). The bar wraps instead of
  clipping at high UI scale.
  Dropdown items show their keystroke right-aligned. Factory-only chips
  (Validate…Delete, targets, Output) hide while a text document is active.

## Text field (one field, everywhere)

Issue #39: "every text field looks and behaves differently". It did — four
hand-rolled keystroke buffers (node word, feedback strip, three font pickers and
the agent draft), each with its own caret, its own selection rules, and its own
idea of what Enter meant. There is now one, `app/src/textfield.rs`, and every
editable string in the app uses it:

- **`TextField`** — the pure state: `text`, `caret`, `anchor`. Byte-safe caret
  movement over UTF-8 (`clamp_boundary`, never splits a multi-byte char),
  `insert`/`backspace`/`replace_selection`, `move_to`/`move_step` (arrows,
  Home/End, Shift-extend), `select_all`, `selection`. No gpui types, so it is
  unit-tested headless.
- **`FieldKey` + `typed_char`** — the one keystroke translation:
  `Edited` / `Submit` / `Cancel` / `Ignored`. `ui.rs` has exactly one `on_key`
  path (`capturing_field()` → `field_mut(key)` → `TextField::on_key`), so a field
  that is capturing keystrokes always wins over the document and no call site
  re-derives "was that Enter?".
- **`TextFieldElement` + `FieldHit`** — the one renderer: shapes the line,
  paints the selection band and caret, keeps the caret in view on a long value,
  and parks its bounds + shaped line so `FieldHit::index_at(position)` maps a
  click back to a byte offset (click-to-place-caret, drag-to-select).
- **One builder** — `ui.rs::text_field(...)` draws every field and
  `field_label(...)` labels every one, with stable ids (`word`, `feedback`,
  `font-<slot>`, `agent-<label>`) so caret state survives a repaint.
- **Policy stays with the host.** Enter's meaning belongs to the screen (commit
  the word, advance to the next agent field, send feedback, apply a font), not to
  the field.

## Workspace (files, folders, tabs)

Model (all pure, in `model.rs`): `Workspace { root, docs, kinds, active,
show_tree, show_tabs, tree_w, expanded }`; `Doc::Factory(EditorModel) |
Doc::Text(TextDoc) | Doc::Active` — the active tab's live state is checked out
into the view (`FactoryView.model` / `.text`) so all existing editor code keeps
working; parked tabs hold their full state in `docs`. `scan_tree` builds the
sidebar.

- **What opens as what:** a `.dfactory` file is a **factory** (parsed as a
  canonical graph JSON — `datafactory_format::FILE_EXTENSION`); a `.json` file
  keeps the content sniff for backward compatibility (parses via
  `Graph::from_json` => factory tab, else text doc); **any other extension (or
  none) is a text document**. CLI arg, File → Open… (any file), and tree clicks
  all go through `Workspace::open_file`, which classifies via the pure
  `classify_file(path, text)` in `model.rs`. Factory files save back to their own
  path; New / Save As write `<name>.dfactory` when the chosen path has no
  extension (explicit extensions kept — same rule as `df new`), via the pure
  `factory_save_path` in `model.rs`. The view sidecar stays `<file>.view.json`
  (`foo.dfactory.view.json`). File →
  Open Folder… (or a directory CLI arg) opens a **project**: `root` is set and
  the tree sidebar appears.
- **Project tree** (left sidebar, Zed-style): recursive listing of the folder,
  skipping hidden entries, `.git`, `target`, `node_modules`. Dirs sort first,
  then files, alphabetically; click a dir to expand/collapse (state in
  `expanded`, session-only), click a file to open it as a tab. Zed look: each row
  carries a **folder icon** (dirs) or **document icon** (files) — Heroicons v2
  solid, new `folder.svg` / `document.svg` assets served through the existing
  `EmbeddedAssets`, no emoji — and **vertical indent guide lines**: one hairline
  guide per ancestor depth (left-border segment divs in `border_soft`), so
  parent→child connections read as a tree. The expand/collapse chevron stays the
  ASCII `v` / `>`. Toggle: View → Project Tree or Settings; only shown when a
  project is open. Width is session-only (`Workspace.tree_w`, drag the splitter
  on its right edge — see "Panels").

- **Unsaved changes (copied from Zed):** switching tabs NEVER prompts — a dirty
  document stays open with its `*`. Closing a dirty tab asks via a **non-modal
  inline strip** under the tab bar ("unsaved changes in <name> — Save / Don't
  save / Cancel"): Zed shows a dialog, we adapt to the no-modals doctrine with
  an in-flow strip. Quitting with dirty tabs is a documented v1 limit (no
  prompt on window close).
- **Text documents** are editable-lite: type appends, Backspace deletes the last
  char; Save (secondary-s) writes the file back; untitled text gets Save As.
  The text pane header carries a **Convert to Factory** chip (also Factory →
  Convert to Factory): runs the configured ACP agent over the file and opens
  the resulting graph as an unsaved factory tab - nothing is written to the
  source file. The **main** agent comes from the app-global agent set managed in
  Settings → Agents (custom agents, registry installs, set-main/remove), also
  overridable with `DATAFACTORY_AGENTS` / legacy `DATAFACTORY_AGENT_CONFIG` for
  one session. Agent identity never enters the graph or the sidecar (format
  invariant: no agent identity in the format).
- Dirty tracking: factories set `dirty` on any mutation (stamp/connect/delete/
  move/word edit), cleared on open/save; text docs set `dirty` on edit, cleared
  on save.

## Anti-LLM-UI doctrine (do not regress these)

- Flat panels + 1px borders, dark theme tokens above. No gradients, glows, or
  decorative noise.
- No uniform card grids — the canvas is the layout; machines sit where placed.
- No new button/panel styles — reuse `chip`; extend the table if a new component
  is truly needed.
- No hidden state — top bar/status/inspector always reflect the model.
- No modal dialogs in v1 — status bar carries errors and hints.
- Base theme: don't "modernize" the prototype's look; the GUI must feel like the prototype.
- Pixel theme: pixel art is drawn in code on the stage canvas only, and it is
  **deterministic** (a pure function of the graph and the view — no RNG, no
  animation loop in v1). Chrome stays flat tiles + hairlines; no gradients, glows,
  or rounded corners in pixel theme; the grid is flat single-colour — no dithering,
  no ramps, no larger blocks.

## Decision log

- 2026-12-04 — **Send Feedback** (issue #33): Help → Send Feedback opens GitHub's
  own "new issue" form pre-filled for this repo
  (`…/issues/new?title=…&body=…&labels=desktop-app-feedback`) in the user's
  browser; the user reviews and submits it, so the app stores **no credentials**
  (no auth, no OAuth, no token, no HTTP client). Surface: the **Help menu**, not
  the titlebar — Help already holds About and is the conventional home for
  report-an-issue (Apple HIG), it is one `menu_specs()` item on both menu
  front-ends, and the titlebar is window chrome whose one conditional button
  exists because an update is urgent and version-specific (feedback is neither)
  and would need a new button/glyph squeezed next to minimize/maximize/close.
  Typing: gpui 0.2.2 has no text input and v1 has no text fields (2026-12-02), so
  the message is collected in the inline-strip pattern (tab close / update
  confirm) using the Settings font-field keystroke editing — Enter opens the
  form, Esc cancels, nothing pretends to be a text field. Pre-filled context: app
  version + short commit, OS/arch, and the capped tail of `datafactory.log` (file
  name only, never the absolute path). `app/src/feedback.rs` builds the URL in
  pure unit-tested functions (percent-encoding, caps, label) and shells out to
  the platform opener — on Windows `cmd /C start "" <url>` with the URL passed
  through `raw_arg` **quoted**, because `cmd` splits an unquoted URL on the `&`
  between query parameters (verified: `arg` cannot fix this, it only quotes on
  spaces and escapes inner quotes as `\"`). **The `desktop-app-feedback` label
  must exist on the repository** or GitHub drops it from the pre-filled form; the
  app reports that, it does not create labels.

- 2026-12-04 — Windows: dragging the custom titlebar to the top of the screen (Aero
  snap to fullscreen) left the window at a quarter size in the top-left corner
  instead of filling the screen (issue #30; Alt-Tab then "fixed" it). Two defects,
  both in the app's own Win32 caption drag. (1) The synthetic press sent
  `SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, 0)` — `lParam = 0` tells the OS
  the press happened at the top-left corner of the desktop, not at the pointer, and
  that is the anchor the modal move loop drags, snaps and restores against; it now
  carries `MAKELPARAM(GetCursorPos())`, the way Windows sends a real caption press.
  (2) Nothing re-asserted the maximized rectangle once the gesture ended, and the
  `WM_SIZE` that comes with the OS's own maximize arrives **inside** the mouse-down
  dispatch, where gpui drops it (its resize callback re-enters the window already
  being updated) — so a window can stay logically maximized (`IsZoomed`) while still
  sized as its old windowed rectangle at the work-area origin, or fill the screen
  while drawing its old, smaller layout. Windows itself re-applies the maximized
  rectangle when such a window is next activated, which is why Alt-Tab repaired it.
  Fix: after a gesture that ends maximized, a spawned task — the foreground
  executor runs outside the input dispatch, so its resize is honoured — puts the
  window on the work area of `MonitorFromWindow(MONITOR_DEFAULTTONEAREST)` outdented
  by `SM_CXSIZEFRAME`/`SM_CYSIZEFRAME` + `SM_CXPADDEDBORDER` at
  `GetDpiForWindow(hwnd)` (all physical pixels, so any monitor at any scaling gets
  its own work area), and when the rectangle is already right but gpui's viewport
  lags the client area it resizes one pixel out and back to force the re-measure.
  `WM_NCHITTEST` was also measured on the live window while investigating — the
  `WindowControlArea` hitboxes **are** applied (`HTCAPTION` over the strip,
  `HTMINBUTTON`/`HTMAXBUTTON`/`HTCLOSE` over the buttons), gpui only swallows the
  resulting caption press, so "Titlebar" above was corrected. Windows-gated: macOS
  and Linux paths are unchanged.
- 2026-12-03 — custom titlebar replaces the system titlebar (see "Titlebar"): gpui
  0.2.2 API verified from the crate source — `appears_transparent` hides the caption
  on Windows and makes the macOS titlebar transparent (traffic lights kept at
  (9px, 9px)); `window_decorations: Client` requests CSD on Linux only (ignored on
  mac/win). Drag: Windows via a `WindowControlArea::Drag` hitbox (HTCAPTION, native
  drag + double-click maximize), Linux via `Window::start_window_move()`, macOS has
  no programmatic move API in 0.2.2 (`start_window_move` is a Linux-only no-op
  elsewhere) → documented fallback: double-click the titlebar toggles maximize via
  `zoom_window()` (and natively through HTCAPTION on Windows). Right side:
  minimize / maximize-restore / close in Windows order, each with its own
  `WindowControlArea` hitbox — native HTMINBUTTON/HTMAXBUTTON/HTCLOSE on Windows
  (gpui's Windows `zoom()` is SW_MAXIMIZE-only, so the OS must own the
  maximize/restore toggle there), `minimize_window()` / `zoom_window()` /
  `remove_window()` via `on_click` on macOS/Linux.
  Glyphs painted on a canvas from theme tokens — no emoji, no new icon assets; the
  bar is 2rem tall so it scales with UI scale; macOS left padding clears the traffic
  lights. `app/src/titlebar.rs` renders it as the topmost row of `FactoryView`.
- 2026-12-02 — gpui pinned to crates.io `=0.2.2`; probe verified full build+link on
  windows-gnu. gpui-component deferred (requires gpui 0.3.x, not on crates.io).
- 2026-12-02 — machine positions live in sidecar `<file>.view.json`, never in the
  canonical graph (invariant: no rendering state in the format).
- 2026-12-02 — no text inputs in v1 (gpui 0.2.2 ships no simple text field);
  keyboard typing edits word / run input instead. Revisit when an input element lands.
  **Partly superseded 2026-12-04**: the selected node's word is now a real one-line
  field (caret, selection, click/drag) built from a custom element — see the
  2026-12-04 entry at the bottom. The run input, text docs and the Settings agent /
  font fields stay lite (append + Backspace).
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
  `px(...)` because they are stage content. `ui_scale` lives in the view sidecar; the top bar
  got `flex_wrap` so high scales wrap instead of clipping.
- 2026-12-03 — menus & settings (see "Menus & settings"): gpui 0.2.2 renders a native menu
  bar only on macOS, so Windows/Linux get an in-app menu bar drawn from the same action spec
  (`app/src/actions.rs`); keymap via `cx.bind_keys` with `secondary-…` works on all platforms.
  Bottom hint bar removed — keybinds in menus, mouse hints in the status bar. Settings are an
  in-window panel replacing the inspector (never a modal). No plain-letter keybindings (they
  would eat word typing) — enforced by test. Dropdowns paint last because gpui 0.2.2 has no
  z-index.
- 2026-12-03 — one-shot tools: Stamp and Connect return to Select after completing
  their action (stamp placed / wire connected), so you never have to click Select
  just to select a building. Clicking an existing machine while in Stamp selects it
  and returns to Select too. Delete stays active as a mode (Esc/Select exits).
- 2026-12-03 — grid feel: snapping is now optional and OFF by default (sidecar
  `snap_to_grid`); when on it snaps live during drag and outlines the hovered cell.
  Pixel dots moved from cell centers to cell corners so dots, lines, and snap all
  share one grid math; lines use an adaptive step (>= ~44px on screen) so the grid
  stays readable at low zoom; pixel theme draws a faint hairline grid under the dots.
- 2026-12-03 — single top bar: the in-app menu row and the chip toolbar were merged
  into one bar (menus left, separator, then chips). File ops (New/Open…/Save) are no
  longer duplicated as chips — they live in the File menu with keystroke labels. The bar
  keeps Validate/Compile/Run, tools (no keybinds), targets, Output, UI scale, Settings;
  wraps at high UI scale; dropdown x positions unchanged (menus stay first, fixed width).
- 2026-12-03 — natural scrolling: tri-state `natural_scroll` in the sidecar
  (`null` = system, the default; macOS reads `com.apple.swipescrolldirection`, other
  OSes fall back to traditional/off). It flips the sign of the wheel delta in the
  stage zoom handler. Settings chips only — a View → Natural Scrolling ▸ submenu
  shipped at first but was dropped (see the last entry in this log).
- 2026-12-03 — themes (see "Themes"): all UI colors moved from hardcoded `rgb(0x…)` in `ui.rs`
  into `app/src/theme.rs` as pure data (`ThemeId` + `Theme`). **Base** = the prototype-anchored
  palette, zero decoration; **Pixel** = rebased.gitlab.com-inspired and is the **default** —
  near-black bg, hairline-edged square tiles, dot-grid stage with deterministic Bayer-dithered
  diagonal color beams drawn on canvas (**beams superseded 2026-12-04**: the grid is now one
  uniform colour, see the last entry), square ports, stepped belts, pixel-shadowed machine tiles,
  vivid per-kind colors. Theme is chosen in Settings / View → Theme and persisted in the sidecar
  (`theme` field; old sidecars default to pixel). Pixel art is drawn in code (no assets), is static
  in v1 (hash-deterministic, no RAF), and lives on the stage canvas only — chrome stays flat.
- 2026-12-03 — top bar regrouped into labeled clusters (tools / stamp / project / view)
  with hairline dividers; Heroicons v2 solid (MIT) path data embedded in app/src/icons.rs
  gives the common tools inline icons; stamp chips show the machine kind-color swatch.
- 2026-12-03 — status bar slimmed to status message + contextual tool hint +
  zoom + run input; doc name/dirty moved to the tab itself, target/UI%/snap
  readouts removed (already shown as top-bar chips / View menu / cell outline).
  Keybinds were never at the bottom — menu bar only.
- 2026-12-03 — belts render as constant-width segment quads + joint caps
  (`belt_polygons` in model.rs) instead of a miter offset polygon: the old
  `thick_polyline` spiked at the last point (wrap-around normal) and pinched at
  curve joints, so belt thickness varied along the cable. Now every segment is
  exactly BELT_W wide and caps fill the joints; caps are round discs in base,
  squares in pixel theme.
- 2026-12-03 — workspace (see "Workspace"): the app opens any file (`.dfactory` = factory;
  `.json` content-sniffed; anything else text — see the extension entry below) or a folder as a project (Zed-style tree sidebar +
  closable tab bar, tab bar on by default, both toggleable in View/Settings). Dirty-change rules
  copied from Zed: switching tabs never prompts; closing a dirty tab asks via a non-modal inline
  strip. Text docs are editable-lite; "Convert to Factory" runs the ACP agent (config path from
  Settings, session-only) and opens the graph as an unsaved tab without writing anything.
- 2026-12-03 — dialog-opening menu items (File → Open… / Open Folder…, Save As on untitled,
  agent-config pick, Convert to Factory) actually open things again: the root view's action
  handlers call `App::prompt_for_paths` and hand the oneshot receiver to a task that applies the
  picked path. Root cause of the regression: the spawned `Task` was dropped (`let _ = cx.spawn(…)`),
  and gpui's `Task` cancels on drop (async-task semantics), so the dialog result was never
  processed — the native dialog opened but the file never loaded. Fix: `.detach()` every spawned
  dialog-result task. The CLI-arg path never went through a spawned task, which is why it kept
  working. Same rule for any future async action handler: spawn + `detach()`, never drop.
- 2026-12-03 — `.dfactory` factory extension (decision logged in docs/FORMAT.md): open
  classification is by extension first — `.dfactory` => factory (parsed as graph JSON), `.json`
  => content sniff (backward compat), any other extension (or none) => text — in the pure
  `classify_file(path, text)`; New / Save As factories are written to `<name>.dfactory` when the
  chosen path has no extension (`factory_save_path`; explicit extensions kept, same rule as
  `df new`). Sidecar unchanged: `<file>.view.json` (`foo.dfactory.view.json`). Both functions
  live in `model.rs` and are unit-tested headless.
- 2026-12-03 — app icon (branding): gpui 0.2.2 has **no runtime window-icon API** — checked
  `WindowOptions` (`src/platform.rs:1089`) and the whole crate: no `window_icon` field, no
  `WindowIcon` type. On Windows gpui instead loads the window-class icon from the exe's own
  resource ID 1 (`LoadImageW(GetModuleHandleW(None), 1, IMAGE_ICON, …)` in
  `platform/windows/platform.rs::load_icon`), so the icon is embedded into the .exe by a
  Windows-only `app/build.rs` via `embed-resource` (`1 ICON "assets/icon.ico"`); embed-resource
  is already in the dep tree through gpui's default `windows-manifest` feature, and the build-dep
  is `[target.'cfg(target_os = "windows")'.build-dependencies]`, so macOS/Linux builds are
  untouched. The artwork is hand-drawn pixel art (python3+PIL, 32x32 grid scaled up): a belt
  carrying source → transform → sink machine tiles on the Pixel theme's `#050408` background,
  kind colors taken from `theme.rs`, `#ffd27a` highlights — drawn pixels, no emoji, matching the
  "pixel art / vivid on near-black" doctrine. Shipped as `app/assets/icon.png` (256x256) +
  `app/assets/icon.ico` (256/48/32/16) and embedded in the binary via `app/src/icon.rs`
  (`include_bytes!`), also served through `EmbeddedAssets` as `icon.png` so the UI can
  `img("icon.png")` later. macOS .icns bundle icon and Linux .desktop icon are NOT set in v1
  (no app bundle for the CLI-built binary) — documented limit.
- 2026-12-03 — UI polish batch (seven decisions, one per item):
  1. **Node text scales with the tile.** In `machine_div` the kind label and word
     now scale with stage zoom (9px/8px × zoom) with legibility clamps — label
     clamped to 6–15px, word to 5–13px, BLOCKED badge to 4.5–11px — instead of
     fixed px sizes. Chosen over constant screen-size text so the tile reads as
     one unit at any zoom; the clamps keep text readable at the 30% zoom floor
     and prevent blow-up at 250%. Word truncation became width-aware (per-shape
     text span × word px). The `font_scale` pref (item 4) multiplies these too.
  2. **Per-kind silhouettes.** Source = disc, Filter = right-pointing triangle,
     Transform = hexagon, AI = diamond, Sink = square. One pure `kind_outline(kind)`
     in `model.rs` (local tile coords, closed polygon; disc = 24-gon) is the single
     source for BOTH the shapes-canvas paint in `ui.rs` and the new shape-aware
     `hit_machine` (`point_in_poly`), so clicks hit the actual silhouette, not the
     old bounding rect. Ports stay at the bounding-box edge midpoints, which lie on
     every silhouette's boundary (triangle apex, diamond/hexagon side vertices,
     disc extremes), so `in_port`/`out_port`/`hit_port`/belts are unchanged. Paint:
     outer outline polygon in the border color + inset outline in the kind color
     (two-layer fill — gpui 0.2.2 `paint_path` fills, there is no stroke primitive);
     the pixel theme additionally paints the offset shadow silhouette. Sharp
     corners in all themes (the silhouettes replace the rounded rect). Machine divs
     become transparent text carriers; the shapes canvas sits between the grid and
     belt canvases.
  3. **Tab close `x` inside the tab.** The tab strip renders one div per tab,
     `[name … x]`, with the x at the tab's right end inside its bounds (Zed-style,
     always-visible variant: faint on inactive tabs, accent on the active tab,
     danger on hover). Clicking the x closes that tab and calls
     `cx.stop_propagation()` so the click does not also activate the tab; clicking
     anywhere else in the tab activates it.
  4. **UI size and font size only in Settings.** The top-bar VIEW group lost the
     UI − / pct / UI + chips (the View menu keeps UI Zoom In/Out/Reset + keybinds);
     the Settings panel keeps the UI scale stepper and gains a font-size stepper.
     New sidecar pref `font_scale` (serde default 1.0 so old sidecars still load;
     ×1.25 steps clamped 50%–250%) implemented by multiplying the rem-based text
     sizes at every text site in `ui.rs` via small `FsExt` helpers (`text_xs` →
     0.75rem×fs, `text_sm` → 0.875rem×fs, px text sizes ×fs). The window rem stays
     `REM_BASE × ui_scale`, so `font_scale` scales text WITHOUT scaling chrome
     layout — gpui 0.2.2 has no window-level text-scale knob (`with_text_style`
     refinements are overridden by every child that sets its own `text_size`), so
     per-site multiplication is the simplest mechanism that visibly works.
  5. **Uniform grid in every theme + Blueprint theme.** The pixel theme's grid dots
     no longer take the beam ramp colors (they varied into near-black and blended
     into the `#050408` page): `grid_marks` now paints one uniform `dot`-colored
     square per cell corner in every theme, plus the hairline lines (`grid` token).
     (The 4×-cell beam backdrop this left under the grid was removed on
     2026-12-04 — see the last entry.) Dot/grid alphas were raised so the grid is clearly visible
     but subtle everywhere. New `ThemeId::Blueprint`: deep blue `#0b3d91`-family
     page, white/cyan hairline grid, white machine outlines over pale per-kind
     fills with deep-blue labels, round ports / smooth belts — pure data in
     `theme.rs`, added to `ALL_THEMES`, the Settings chips and View → Theme ▸;
     Pixel stays the default.
  6. **Theme fonts + user font pickers.** `Theme` gains three font slots (`ui` /
     `machine` / `mono`, `&'static str`; the pixel theme uses a platform mono stack
     for chrome). The sidecar gains `theme_fonts` (default ON) and optional user
     font names per slot (`ui_font` / `machine_font` / `mono_font`, serde default
     None). Settings gets one click-to-edit text field per slot — gpui 0.2.2 ships
     no input widget, so the field uses the v1 lite keystroke editing (type
     appends, Backspace deletes, Enter applies, Esc cancels) — and a "Theme fonts"
     ON/OFF switch. ON = theme-declared fonts win; OFF = user fonts take
     precedence for all slots (theme font as fallback). Applied with
     `.font_family()` on the root (ui), machine label/word (machine), output panel
     + text pane (mono).
  7. **Project tree, Zed-style.** `tree_panel` rows now render a Heroicons v2
     solid **folder icon** for directories and a **document icon** for files (new
     `folder.svg` / `document.svg` under `app/assets/icons/`, served through the
     existing `EmbeddedAssets` in `icons.rs` — no emoji, identical on every
     platform) plus **vertical indent guide lines**: one hairline guide per ancestor
     depth (left-border segment divs in the theme's `border_soft`), so parent→child
     connections read as a tree. The expand/collapse chevron stays the ASCII
     `v` / `>`. All colors come from theme tokens, so it works in Base / Pixel /
     Blueprint unchanged.
- 2026-12-03 — compile-target marks, sourced instead of lettered: the target chips read
  `JS` / `PY` / `RS`, three abbreviations the user had to decode and the only lettering left
  in a bar of icons. They now render each language's own brand mark — JavaScript, Python,
  Rust — from **Simple Icons v16.39.0** (CC0 1.0, https://simpleicons.org), i.e. a maintained
  icon database like the one Zed's file icons come from, instead of hand-drawn artwork. The
  three files are vendored as `app/assets/icons/lang-*.svg` with `<title>` stripped, one path
  on the 24×24 grid, and source URL + license + trademark note kept in an XML comment inside
  each file; they are embedded through the same `EmbeddedAssets` as the heroicons, so there is
  still no asset file on disk at runtime. gpui paints an SVG as an alpha mask filled with
  `text_color`, so a monochrome single-path mark is exactly the form the renderer consumes
  (multi-color brand SVGs would be flattened to one color, a rasterized logo would need
  `img()`); checked by rendering the vendored files through usvg at chip size before wiring
  them up. Marks render at 14px (`LANG_ICON`) against the heroicons' 11px (`CHIP_ICON`): a heroicon
  keeps its padding inside the 24×24 box, a language mark is drawn to the edge of it, and at 11px
  the Python and Rust detail dissolved into a blob at 1x DPI (both sizes rendered and compared
  before choosing). Targets gained their own `TARGET` group so the bar still answers "what are those three?"
  now that the words left; the words live in Factory ▸ Compile Target, the Settings list (mark
  + `JavaScript` / `Python` / `Rust`), and the status message on switch. `icons::lang_icon` /
  `icons::lang_name` are the only mapping and are driven by
  `datafactory_compilers::SUPPORTED_TARGETS`, so a fourth target degrades to a text chip rather
  than a blank one; tests pin every icon const to a served asset (a missing match arm renders
  blank at runtime, never fails to compile) and assert each mark is a single-path 24-grid SVG.
- 2026-12-03 — natural scrolling left the View menu: the `Natural Scrolling ▸`
  submenu is gone from `menu_specs()`, so the Settings panel chips are the only
  place to change it. The preference is stage input behaviour, not a view command,
  and the View menu only grew a second settings submenu for Theme; the
  `NaturalScrollSystem/On/Off` actions and their Settings chips are unchanged
  (still no keybind).
- 2026-12-03 — titlebar drag and maximize-restore fixed on Windows (see
  "Titlebar"): both reported symptoms ("press-drag on the strip does nothing",
  "maximize works once then a second click does nothing") had **one root cause** —
  the `WM_NCHITTEST` mapping of `WindowControlArea` to
  HTCAPTION/HTMAXBUTTON is not applied in this app (measured later: it *is* applied,
  see 2026-12-04), so the client handlers run,
  and both gpui fallbacks are useless on Windows (`start_window_move()` is the
  default no-op outside Linux; `zoom()` is `ShowWindowAsync(SW_MAXIMIZE)`-only
  and never restores). The titlebar now drives the window itself, **Windows
  only**, through four hand-declared user32 calls (`#[link(name = "user32")]`, no
  `windows-sys` dependency): drag = `ReleaseCapture()` +
  `SendMessageW(WM_NCLBUTTONDOWN, HTCAPTION)`; maximize/restore = `IsZoomed` →
  `ShowWindowAsync(SW_RESTORE | SW_MAXIMIZE)` plus `Window::refresh()` so the
  glyph follows `Window::is_maximized()` (`&mut App` has no `notify()`). The
  `HWND` comes from `raw_window_handle::HasWindowHandle` — new Windows-only
  `raw-window-handle = "0.6"` dependency in `app/Cargo.toml` (the same release
  gpui 0.2.2 already uses, so `Cargo.lock` gains one line). The
  `window_control_area` hitboxes stay (harmless if the native path ever starts
  working, and required on Linux/macOS), and macOS/Linux behavior is unchanged.
- 2026-12-03 — **Settings panel scrolls.** Above 100% UI scale the theme /
  fonts / agent / about rows were taller than the window and were clipped with
  no way to reach them. The panel now pins its `Settings` + Close header and puts
  the sections in one inner column: `.id(ElementId::Name("settings-scroll"))`,
  `flex_1`, `min_h_0`, `overflow_y_scroll`; the outer panel keeps
  `h_full`/`overflow_hidden`/border. Verified in the gpui 0.2.2 source:
  `overflow_y_scroll` only produces an offset when the div has an `ElementId`
  (the offset is stored in `InteractiveElementState.scroll_offset`, keyed by the
  global element id — without an id the state is `None` and the scroll listener
  is never painted), and a flex child needs `min_h_0` to shrink below its content
  height (taffy's automatic minimum size). Same pattern as `tree_panel` and the
  text pane; wheel-scrolled, since gpui 0.2.2 paints no scrollbar itself. Content
  list unchanged.
- 2026-12-03 — click-away menu dismissal: everything below the top bar (tab strip,
  confirm strip, main row, output, status bar) is now ONE `.relative()` column, and
  while `menu_open` is set that column gets a last-child `absolute .inset_0()`
  backdrop whose mouse-down clears `menu_open`/`sub_open`. The top bar stays outside
  the column, so its buttons keep toggling (switch / close); the dropdown panels stay
  root children appended after it, so they paint above the backdrop. Both the backdrop
  and each dropdown panel are `occlude()`d: gpui hit-tests *all* overlapping hitboxes
  (not just the topmost), so without the panel's occlusion the backdrop would also see
  an item click and drop that item's pending click, and without the backdrop's
  occlusion the click would leak to the stage/tab/panel under it. No root-level
  `on_mouse_down` — it would race the menu-button toggle.
- 2026-12-03 — resizable, closable panes (see "Panels"): every workspace pane got a
  drag **splitter** (tree | stage, stage | right panel, main row | output) and a
  **pane header** with an `x` close control. The Settings "Panels" section (Output /
  Inspector chips + Reset stage view) was **deleted**: pane visibility is a view
  command, not a preference, so the View menu (Toggle Output Panel / Toggle
  Inspector / Project Tree / Tab Bar) is the single place panes come back, and the
  `x` dispatches the same `do_*` toggle. Sizes stay rem-based so `ui_scale` keeps
  working: right panel width and output height are new sidecar fields
  (`right_panel_w` default 18.75 clamped 12–40, `output_h` default 11.25 clamped
  4–30, both clamped on load too), the tree width is session-only
  (`Workspace.tree_w`, 13.0, clamped 8–30). Only the mouse-down runs on the
  splitter — the resize runs in ROOT-level move/up handlers, so the stage's own
  pan / move / zoom handlers are untouched. Pane content now autosizes instead of
  clipping: settings rows `flex_wrap`, inspector/output text wraps + scrolls, tree
  rows ellipsize, inner fixed `rem` widths removed.
- 2026-12-04 - **Agents: Zed-style named set + ACP registry (issue #26).** The single
  session-only `agent_config` path is gone. `backend/src/agents.rs` owns an
  `AgentStore` (`agents.json`: named entries + exactly one `main`), deterministic
  fallback (alphabetically first remaining id) and the ACP registry client (cached
  with a 24h TTL, offline fallback, platform pick, `sha256`-verified binary installs
  — an entry the registry ships without a digest is refused, never installed blind).
  Settings -> Agents lists the set with `MAIN` / Set main / Remove, an inline
  "Add custom" form (lite keystroke editing: click a field, type, Enter advances,
  Esc cancels), and "Add from registry" (only distributions that resolve for the
  current platform). `df gate` uses the main agent, `--agent <id|mock>` overrides,
  and `--agent-config` still accepts the legacy single-agent JSON, a named store,
  or Zed `agent_servers`. Nothing about agents is written to the graph or the
  `.view.json` sidecar.

- 2026-12-04 — **stage grid is one uniform colour in every theme** (see "Themes"):
  the pixel theme painted, for every 4×4 grid cells, a large square of side
  `CELL_W * zoom * 4` clamped to 240px, coloured by a dithered diagonal ramp
  (`pixel_cell_color` over `ramp_cool`/`ramp_warm`, plus rare `dot_bright`
  sparkles). At any real zoom those were huge anomalous blocks and a colour ramp
  across the stage, so `grid_marks` now paints ONLY the uniform `th.dot` square
  per grid corner — the same mark the other themes always had. The machinery that
  existed only for the beams is deleted rather than left dormant:
  `pixel_cell_color`, `beam_coord`, `ramp_color`, `bayer4` and `hash01` in
  `theme.rs`, the `dot_bright` / `ramp_cool` / `ramp_warm` theme fields, and their
  unit tests. Every other pixel-theme flourish stays: square ports, stepped
  belts, the hard offset machine shadow and the vivid per-kind colours.

- 2026-12-04 — an open top-bar dropdown follows the mouse (native menu-bar
  behaviour). Menu buttons reacted to clicks only, so switching menus meant two
  clicks. Each button now also has an `on_mouse_move` gated on `menu_open`: with a
  dropdown open, moving onto another menu button switches `menu_open` to it and
  clears `sub_open`; with nothing open, hover does nothing (only a click opens),
  and hovering the already-open menu is a no-op, so an open submenu survives the
  mouse crossing its own top-level button. The decision is a pure helper
  (`menu_follow_hover`, unit-tested) so `cx.notify()` runs on a real switch only,
  never on every mouse move. The panel cannot swallow the move: it is painted
  after the bar but its top is `(BAR_H + 2.25) * rem + 1px`, below the menu row,
  and gpui hit-tests `occlude()` only for hitboxes that actually contain the
  pointer. Hover highlight styling unchanged.

- 2026-12-04 — **the theme is app-global, not per file.** It used to live in each
  factory's `<file>.view.json` sidecar (`theme`), so the app re-skinned itself whenever
  you switched tabs. It now sits in the app-global `config.json`
  (`updates::AppConfig::theme`, serde-defaulted to **pixel**) next to the update
  settings and applies to every open document; both entry points — the Settings theme
  chips and View → Theme ▸ (`SetThemeBase` / `SetThemePixel` / `SetThemeBlueprint`) —
  go through one `do_set_theme` that saves the config immediately, like the update
  toggles. `EditorModel::theme` keeps its name (every render reads `model.theme`) but
  is a **mirror** of the global setting from now on, re-synced on load, on theme
  change and on every document switch (`FactoryView::sync_theme`). Sidecar
  serialisation no longer emits `theme` (the field stays on `ViewState` with
  `skip_serializing`, so a sidecar that still contains it deserializes); positions, UI
  scale, font scale, theme fonts, user fonts, natural scrolling, snap, pane sizes and
  pane visibility stay per file. Migration: while `config.json` pins no theme yet, the
  first sidecar that still carries one seeds the global setting and is persisted once
  (`updates::theme_after_seed`), so an existing factory comes back in the theme it was
  drawn in; after that a stale sidecar theme never overrides the user's choice.

- 2026-12-04 — **the word field is a real text field, and space types.** Two bugs,
  one cause each. (1) *Space did nothing*: gpui 0.2.2 on Windows maps the space bar
  to the immutable key `"space"` and short-circuits before `generate_key_char`
  (`platform/windows/events.rs::parse_immutable`), so the keystroke arrives with
  `key_char: None`; every in-app field typed from `key_char` alone, which silently
  dropped spaces. `ui::typed_char` now rebuilds `' '` from `key == "space"` and all
  fields (node word, run input, text docs, agent draft, feedback, font picker) go
  through it. (2) *No caret, no selection, no affordance*: the node word was plain
  text — typing appended, Backspace popped, and nothing marked it as editable. The
  inspector now draws it in a `WordEdit` buffer (text + caret + anchor as byte
  offsets) inside a bordered, recessed box with an I-beam cursor and an accent
  border on hover; the text run, selection highlight and caret are a custom
  `WordElement` (gpui 0.2.2 ships no input element) that shapes one line, keeps the
  caret in view on a long word, and parks its shaped line + bounds + scroll on the
  view so `word_caret_at` can map a click or drag back to a caret offset. Keys:
  arrows/Home/End move, Shift extends, Ctrl/Cmd+A selects all, Backspace deletes the
  selection or the char before the caret; Delete stays bound to DeleteSelected. The
  graph remains the source of truth — every edit is written back through
  `set_word` and the buffer is rebuilt when the selection or the word changes
  (`sync_word_edit`), so a caret never becomes a second copy of the document. The
  run input, text docs and the Settings agent/font fields keep lite editing.
- 2026-12-04 — **Save As is a real command, and saving uses a save panel.** Two bugs
  reported together: the File menu had no Save As (only Save, which for an untitled
  doc said "use Save As" — a dead end), and the panel it opened was `prompt_for_paths`,
  the *open* panel, so an untitled factory could only be saved by picking an existing
  file. Fixed by adding `SaveAs` to the action set (File → Save As…, `secondary-shift-s`,
  macOS menu + in-app menu share one `menu_specs` entry) and switching `save_as_dialog`
  to `App::prompt_for_new_path(dir, Some(name))` via a pure `save_as_seed` (document's
  own folder/name, else the working directory, `untitled.dfactory` / `untitled.md`).
  Run no longer stops at "save the factory first": an untitled doc gets the save panel,
  and `run_after_save` runs the file it just wrote. The menu-ellipsis test allowlist
  gained "Save As…" — it is a dialog-opening item, which is what that test checks.

- 2026-12-04 — **Gate moves into the app** (reverses the 2026-12-02 "gate stays in
  the CLI for v1" decision). The user-facing reason: the app could *show* the failure
  ("no implementation for target 'rust'") but offered no way to act on it, so every new
  machine meant a terminal round-trip. `Gate` is a Factory-menu command
  (`Gate Selected Machine`) and an inspector chip on any filter/transform/AI machine
  without a recipe for the current target; it refuses sources/sinks (the compiler builds
  those) and never re-gates a machine that already has the recipe. The work runs on the
  background executor through `datafactory_backend::fulfill_and_gate` — the exact call
  `df gate` makes — with the **main** agent from Settings → Agents; if no agent is
  configured it says so and does nothing (no mock fallback in the GUI: a fake frozen
  implementation is worse than an error). Compile stays a pure function of the graph
  (invariant 4): the agent authors, the gate tests, the graph records. Applying the
  result is `EditorModel::apply_gated_contract` — pure, unit-tested, dirty-on-success,
  and it refuses a result whose machine was renamed or deleted while the agent ran. The
  gate writes nothing to disk; Save does, which keeps "the file is what you approved".

- 2026-12-04 — **Validate must not disagree with Compile.** Validate answered a
  graph-level question ("self-consistent?") while Compile answers a target-level one
  ("does each machine have a recipe for this target?"), so a factory with an ungated
  filter read "valid" and then failed with a message that named no remedy and had no
  in-app fix. `EditorModel::unimplemented_for_target(target)` now names those machines
  (filter/transform/AI without an `implementations` entry for the target); Validate
  reports them next to "valid", Compile selects the first blocker, and the inspector
  shows "no <target> recipe" plus the "Gate for <target>" chip. Compile stays a pure
  function of the graph — the split is unchanged, only the reporting is. Bringing gate
  into the GUI is a separate decision (logged above).

- 2026-12-05 — **Output: Copy, Clear, and an honest limit** (issue #44: "the text
  in the output box can't be selected, copied, or cleared"). Half of that is a
  toolkit limit, not an oversight: gpui 0.2.2 has no selectable text — no
  `selectable()`, no selection range on `StyledText` — and the only clipboard
  write it exposes is `write_to_clipboard(ClipboardItem::new_string(..))` of a
  whole string. Partial-selection copy therefore cannot be implemented in this
  version at all, so it is not faked: the output header gained **Copy** (whole
  output → clipboard, which is what the real task is — read one compile error,
  paste it somewhere) and **Clear** (empties the buffer), and the empty state now
  says where output comes from, so a cleared panel is not a dead panel. Recorded
  as a v1 limitation here and in the PR; selectable text lands when gpui ships it.

- 2026-12-05 — **Belts can be cut** (issue #43: "I cannot disconnect nodes once
  connected"). Once two machines were wired there was no gesture that separated
  them — Connect refused with "already connected", Delete only hit machines — and
  the format layer had no edge-removal entry point either, so the fix could not
  live in a click handler. `Graph::disconnect(from, to)` and
  `Graph::remove_node(id)` are now format operations (unit-tested: the belt goes,
  the machines stay), `df disconnect <file> <from> <to>` exposes the former in the
  CLI, and `EditorModel::{disconnect, delete_belt_at}` over the pure
  `hit_belt`/`point_seg_dist` in `model.rs` give the stage three always-available
  gestures: Connect on an already-wired pair (the same click that would have
  re-connected it separates it), Connect on the painted belt, and Delete on the
  painted belt. Tolerance is `belt_slack(zoom)` — half the belt plus ~6px of screen
  distance — so a thin belt stays clickable zoomed out without becoming a
  hair-trigger zoomed in.

- 2026-12-05 — **UI scale and font size are app-global** (issue #42: "UI scale is
  per tab and resets when I restart"). Both lived in the per-document
  `<file>.view.json` sidecar, so every tab had its own zoom and a new document
  snapped back to 100%. How large the interface is has nothing to do with which
  graph is open — it is one pair of eyes — so `updates::AppConfig` (`config.json`)
  now owns `ui_scale` and `font_scale` beside `theme`: serde defaults of 1.0 (an
  older config loads clean), clamped on load against `MIN_UI_SCALE`/`MAX_UI_SCALE`
  so a hand-edited 99.0 cannot brick the window, and mirrored into the view by
  `FactoryView::sync_globals()` on start and after every change. The sidecar keys
  are dropped; nothing else in the sidecar moved.

- 2026-12-05 — **The stage wheel has one direction** (issue #41: "remove the
  natural scrolling setting; wheel up should mean zoom in"). Deleted rather than
  re-defaulted: the tri-state `system`/`on`/`off` sidecar key, the
  `NaturalScroll*` actions and their menu entries, the Settings chips, and the
  macOS `defaults read -g com.apple.swipescrolldirection` probe. A stage has no
  scrollable content, so inverting its wheel bought nothing and cost the most-used
  gesture in the app its predictability. `model::wheel_zoom(zoom, delta_y)` is the
  single decision point (up = zoom in), still cursor-anchored, still clamped
  30%–250%, still unit-tested in both directions.

- 2026-12-05 — **Square cells, centre snapping** (issue #40: "grid cells must be
  1:1 squares; a snapped stamp lands on the cell's top-left corner instead of the
  centre"). Two defects behind one complaint: `CELL_H` was 88 while `CELL_W` was
  120, so a "cell" was a rectangle and a square tile drawn from it could never fill
  one; both are 120 now. And `snap()` rounded to cell *boundaries* while the tile
  is drawn from its centre, so a snapped machine sat on a corner and straddled four
  cells — it snaps to the cell's centre, which is what "this machine is in that
  cell" means, and the hover highlight outlines the cell it will land in. Grid
  rendering, `cell_of` and `grid_step` all follow the same two constants.

- 2026-12-05 — **One text field** (issue #39: "every text field looks and behaves
  differently"). There were four hand-rolled keystroke buffers — the node word (real
  caret and selection), the feedback message (append + fake `_` caret), the three
  font-family pickers (same), and the custom-agent form (a third variant), each
  with its own idea of Enter. New module `app/src/textfield.rs` owns the single
  implementation, split so the mechanics are testable: pure `TextField` (byte-safe
  caret/selection/insert/delete/select-all, no gpui types, unit-tested),
  `FieldKey::{Edited,Submit,Cancel,Ignored}` + `typed_char` as the one keystroke
  translation, `TextFieldElement` as the one renderer (caret, selection band,
  caret kept in view) and `FieldHit::index_at` for click-to-caret. `ui.rs` routes
  every keystroke through one `on_key` → `field_mut(key)` path and draws every field
  with one `text_field(...)` builder under stable ids (`word`, `feedback`,
  `font-<slot>`, `agent-<label>`); hosts keep policy only (what Enter means). A new
  field now cannot invent its own look, caret rules, or key handling.

- 2026-12-05 — **Tile text scales with the tile** (issue #38: "zooming out shows
  more letters in a smaller font, zooming in gives a bigger font with less text").
  The label and word sizes were clamped (6–15px and 5–13px) while the tile was not,
  so away from ~100% the text stopped tracking the machine: it outgrew the tile
  zoomed out and shrank inside it zoomed in, which is exactly the reported
  inversion. Both clamps are gone — label = 9px × zoom, word = 8px × zoom, precisely
  the tile — and the character budget follows, since `word_max_chars(span,
  tile_px, word_px)` now takes the *on-screen* tile width, so the letters that fit
  at one zoom fit at every zoom.

- 2026-12-05 — **Getting Started, and kind help in the inspector** (issue #37: "I
  have no idea what the different stamps are and the Help menu has no help"). Help
  had two items, Send Feedback and About, and neither explains what a Filter is. New
  `GettingStarted` action (F1, Help menu, and a "Getting Started" chip on the
  welcome screen) toggles `help_open`, which renders a scrolling guide in the right
  panel: the New → stamp → wire → gate → compile → run path, one line per machine
  kind plus an example word for it, the three ways to cut a belt, and where the docs
  live. The per-kind text is `model::kind_help`/`kind_word_hint`, which the
  inspector also shows for the selected machine, so guide, inspector, and kinds
  cannot drift. Panel priority is settings > help > inspector, logged under
  "Panels".
