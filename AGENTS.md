# AGENTS.md — DataFactory

Start here in any fresh session. Full design: `docs/PLAN.md`. Format spec: `docs/FORMAT.md`. UI design doc (doctrine for the desktop app): `docs/UI.md`. Versioning doctrine (what version to set, how releases/nightlies automate): `docs/VERSIONING.md`. Prototype (frozen behavioral reference): `prototype/index.html`.

## What this is

A Factorio-like visual environment where data-processing programs are built as
machines (nodes) wired by belts, stored in one canonical graph format. AI fulfills
nodes behind a test gate; compilers turn the graph into real code. The graph is the
source of truth; code and docs are disposable projections.

## Workspace layout (Rust workspace, `cargo test --workspace` — 219 tests)

| Crate | Layer | Role |
|---|---|---|
| `format/` | Format (the language) | Canonical graph v2: nodes, belts, ports, contracts, frozen records, validation |
| `compilers/` | Format | Deterministic `compile(graph, "javascript"\|"python"\|"rust")`; pure function of the graph, no AI. Rust target emits self-contained code that builds with plain `rustc` |
| `backend/` | Backend | `Agent` trait, `MockAgent`, `AcpAgent` (ACP v1 client backed by the official `agent-client-protocol` SDK, config-driven subprocess), named agent store + ACP registry (`agents.rs`), test gate via node/python3/rustc, node freezing |
| `cli/` | Interface | `df` binary: `new/add/connect/disconnect/test/validate/compile/gate/run/doc/diagram/extension`; `test` attaches a `{input, expected}` case (the gate refuses a node with none); `gate` uses the main named agent (or `--agent <id|mock>` / `--agent-config <path.json>` to override); `extension list|search|install|remove` manage language extensions |
| `mcp/` | Interface | `df-mcp`: MCP server over stdio exposing the `df` CLI as one `factory` tool |
| `projections/` | Format | Graph → Markdown docs + Mermaid diagrams |
| `extension-runtime/` | Extensions | In-repo registry (`extensions/registry.json`, artifacts committed with a pinned `sha256`), local store, sandboxed WASM component runtime (wasmtime) for the `datafactory:extensions@0.1.0` WIT `language` interface; language extensions plug into `compilers::compile` as a fallback target, so `df compile <file> <extension target>` works while `df run`/`df gate` stay built-in-only (see `extensions/README.md`); registry via `$DATAFACTORY_REGISTRY` or `./extensions/registry.json`, store via `$DATAFACTORY_EXTENSION_DIR` or `~/.local/share/datafactory/extensions` |
| `app/` | Interface | `datafactory` GPUI desktop app (first GUI host; design doctrine in `docs/UI.md`); positions + pane sizes live in a `<file>.view.json` sidecar, never in the graph, while the theme, UI scale and font size are app-global preferences in `config.json`; every editable string uses the one text field in `app/src/textfield.rs` (see `docs/UI.md` "Text field"); themes are pure data in `app/src/theme.rs` (Base + Pixel, Pixel default). On Windows the binary is a GUI-subsystem exe (`windows_subsystem = "windows"` in `app/src/main.rs`), so double-clicking it opens no console window; startup and panics are appended to `%LOCALAPPDATA%\DataFactory\datafactory.log` (see `app/src/logging.rs`; `$TMPDIR/datafactory.log` on other OSes); in-app update checking lives in `app/src/updates.rs` (Settings "check on start-up" toggle in app-global `config.json`, titlebar Update button, Scoop vs GitHub-release installs) |

## Commands

- `cargo test --workspace` — all tests (219)
- `cargo build` — binaries at `target/debug/df`, `target/debug/df-mcp`, and `target/debug/datafactory` (GUI, needs a display)
- Smoke: `df new /tmp/f.json && df add /tmp/f.json src source "read rows" && df add /tmp/f.json sink sink "write csv" && df connect /tmp/f.json src sink && df validate /tmp/f.json`
- Extensions (from the repo root, so `./extensions/registry.json` resolves): `df extension list && df extension install go && df compile examples/demo-factory.json go`; rebuild the sample guest with `cd extensions/go && cargo build --release --target wasm32-wasip2 --locked` (needs `rustup target add wasm32-wasip2`; see `extensions/README.md`)
- Agent config (never stored in the graph): app-global `agents.json` in the data dir holds named agents and one `main`; Settings manages them (custom add / registry install / set-main / remove). `df gate` uses the main agent, `--agent <id|mock>` picks one, and `--agent-config <path>` still accepts the legacy single-agent JSON `{"command": "opencode", "args": ["acp"], "cwd": "/abs/path", "timeout_secs": 120}` (`cwd`/`timeout_secs` optional; `cwd` must resolve to an absolute path), a named store, or Zed `agent_servers`. Registry binary installs are sha256-verified; an entry the registry ships without a digest is refused rather than installed unverified.
- MCP client config: `{"mcpServers": {"datafactory": {"command": "<abs path>/target/debug/df-mcp"}}}`

## Invariants (do not break)

1. The format layer holds no rendering state, agent identities, or credentials.
2. `contract_hash` covers prompt+tests+examples only (language-neutral); implementations are per-target. Frozen nodes never re-roll.
3. Unverified AI nodes block validation of the whole graph; the gate runs outside the agent.
4. Compilers are deterministic pure functions of the graph — AI is never in the compile path.
5. New interfaces read/write the format; semantics never live in a host.

## Current status / next steps

Done: format v2, CLI, compilers (JS/Python/Rust), gate (node/python3/rustc), real ACP
Done: format v2, CLI, compilers (JS/Python/Rust), gate (node/python3/rustc), real ACP
agent subprocess (`AcpAgent`, config-driven), named agent store + ACP registry (issue #26),
WASM language extensions (`extension-runtime/` + `extensions/`: registry, local store,
sandboxed component runtime, `df extension` commands, `go` target as a compile-only
extension), projections, MCP server, GPUI desktop app
(`app/` crate, first GUI host — menus/settings/UI-scale/themes per `docs/UI.md`; two themes,
Pixel default; Settings Agents list with set-main/remove, custom add and registry install;
File → Save As… through a real save panel; Factory → Gate Selected Machine / the inspector's
"Gate for <target>" chip fulfill a machine with the main agent and freeze it in place;
Getting Started help panel, belt disconnect, square grid cells, and output Copy/Clear from
the desktop-app feedback batch, issues #37–#44).
Remaining: raw-model agent tier + gate-failure repair loop, host-side `run`/`gate` for
extension targets (a WIT/manifest contract decision, see `extensions/README.md`),
typed ports + WGSL target, live execution (Phase 4), prose extraction (Phase 6),
self-hosting (Phase 7). See `docs/PLAN.md` roadmap for the phase-by-phase detail.
