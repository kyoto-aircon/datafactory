# AGENTS.md — DataFactory

Start here in any fresh session. Full design: `docs/PLAN.md`. Format spec: `docs/FORMAT.md`. UI design doc (doctrine for the desktop app): `docs/UI.md`. Prototype (frozen behavioral reference): `prototype/index.html`.

## What this is

A Factorio-like visual environment where data-processing programs are built as
machines (nodes) wired by belts, stored in one canonical graph format. AI fulfills
nodes behind a test gate; compilers turn the graph into real code. The graph is the
source of truth; code and docs are disposable projections.

## Workspace layout (Rust workspace, `cargo test --workspace` — 108 tests)

| Crate | Layer | Role |
|---|---|---|
| `format/` | Format (the language) | Canonical graph v2: nodes, belts, ports, contracts, frozen records, validation |
| `compilers/` | Format | Deterministic `compile(graph, "javascript"\|"python"\|"rust")`; pure function of the graph, no AI. Rust target emits self-contained code that builds with plain `rustc` |
| `backend/` | Backend | `Agent` trait, `MockAgent`, `AcpAgent` (ACP stdio JSON-RPC client, config-driven subprocess), test gate via node/python3/rustc, node freezing |
| `cli/` | Interface | `df` binary: `new/add/connect/validate/compile/gate/run/doc/diagram`; `gate` takes `--agent-config <path.json>` to use a real ACP agent |
| `mcp/` | Interface | `df-mcp`: MCP server over stdio exposing the `df` CLI as one `factory` tool |
| `projections/` | Format | Graph → Markdown docs + Mermaid diagrams |
| `extension-runtime/` | Extensions | In-repo registry (`extensions/registry.json`), local store, sandboxed WASM component runtime (wasmtime); language extensions plug into `compilers::compile` as a fallback target; CLI: `df extension list|search|install|remove` (registry via `$DATAFACTORY_REGISTRY` or `./extensions/registry.json`, store via `$DATAFACTORY_EXTENSION_DIR` or `~/.local/share/datafactory/extensions`) |
| `app/` | Interface | `datafactory` GPUI desktop app (first GUI host; design doctrine in `docs/UI.md`); positions + UI scale + theme live in a `<file>.view.json` sidecar, never in the graph; themes are pure data in `app/src/theme.rs` (Base + Pixel, Pixel default). On Windows the binary is a GUI-subsystem exe (`windows_subsystem = "windows"` in `app/src/main.rs`), so double-clicking it opens no console window; startup and panics are appended to `%LOCALAPPDATA%\DataFactory\datafactory.log` (see `app/src/logging.rs`; `$TMPDIR/datafactory.log` on other OSes) |

## Commands

- `cargo test --workspace` — all tests (93)
- `cargo build` — binaries at `target/debug/df`, `target/debug/df-mcp`, and `target/debug/datafactory` (GUI, needs a display)
- Smoke: `df new /tmp/f.json && df add /tmp/f.json src source "read rows" && df add /tmp/f.json sink sink "write csv" && df connect /tmp/f.json src sink && df validate /tmp/f.json`
- Agent config (never stored in the graph): `{"command": "opencode", "args": ["acp"]}` → `df gate f.json ai-1 rust --agent-config agent.json`
- MCP client config: `{"mcpServers": {"datafactory": {"command": "<abs path>/target/debug/df-mcp"}}}`

## Invariants (do not break)

1. The format layer holds no rendering state, agent identities, or credentials.
2. `contract_hash` covers prompt+tests+examples only (language-neutral); implementations are per-target. Frozen nodes never re-roll.
3. Unverified AI nodes block validation of the whole graph; the gate runs outside the agent.
4. Compilers are deterministic pure functions of the graph — AI is never in the compile path.
5. New interfaces read/write the format; semantics never live in a host.

## Current status / next steps

Done: format v2, CLI, compilers (JS/Python/Rust), gate (node/python3/rustc), real ACP
agent subprocess (`AcpAgent`, config-driven), projections, MCP server, GPUI desktop app
(`app/` crate, first GUI host — menus/settings/UI-scale/themes per `docs/UI.md`; two themes,
Pixel default; gate/ACP wiring inside the GUI
is next). Open PR #1 (`vibe/format-layer-cc565f`, draft, closes #2). Remaining: raw-model
agent tier + gate-failure repair loop,
typed ports + WGSL target, live execution (Phase 4), prose extraction (Phase 6),
self-hosting (Phase 7). See `docs/PLAN.md` roadmap for the phase-by-phase detail.
