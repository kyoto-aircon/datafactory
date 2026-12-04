# AGENTS.md — DataFactory

Start here in any fresh session. Full design: `docs/PLAN.md`. Format spec: `docs/FORMAT.md`. UI design doc (doctrine for the desktop app): `docs/UI.md`. Versioning doctrine (what version to set, how releases/nightlies automate): `docs/VERSIONING.md`. Prototype (frozen behavioral reference): `prototype/index.html`.

## What this is

A Factorio-like visual environment where data-processing programs are built as
machines (nodes) wired by belts, stored in one canonical graph format. AI fulfills
nodes behind a test gate; compilers turn the graph into real code. The graph is the
source of truth; code and docs are disposable projections.

## Workspace layout (Rust workspace, `cargo test --workspace` — 165 tests)

| Crate | Layer | Role |
|---|---|---|
| `format/` | Format (the language) | Canonical graph v2: nodes, belts, ports, contracts, frozen records, validation |
| `compilers/` | Format | Deterministic `compile(graph, "javascript"\|"python"\|"rust")`; pure function of the graph, no AI. Rust target emits self-contained code that builds with plain `rustc` |
| `backend/` | Backend | `Agent` trait, `MockAgent`, `AcpAgent` (ACP v1 client backed by the official `agent-client-protocol` SDK, config-driven subprocess), named agent store + ACP registry (`agents.rs`), test gate via node/python3/rustc, node freezing |
| `cli/` | Interface | `df` binary: `new/add/connect/validate/compile/gate/run/doc/diagram`; `gate` uses the main named agent (or `--agent <id|mock>` / `--agent-config <path.json>` to override) |
| `mcp/` | Interface | `df-mcp`: MCP server over stdio exposing the `df` CLI as one `factory` tool |
| `projections/` | Format | Graph → Markdown docs + Mermaid diagrams |
| `app/` | Interface | `datafactory` GPUI desktop app (first GUI host; design doctrine in `docs/UI.md`); positions + UI scale + theme live in a `<file>.view.json` sidecar, never in the graph; themes are pure data in `app/src/theme.rs` (Base + Pixel, Pixel default). On Windows the binary is a GUI-subsystem exe (`windows_subsystem = "windows"` in `app/src/main.rs`), so double-clicking it opens no console window; startup and panics are appended to `%LOCALAPPDATA%\DataFactory\datafactory.log` (see `app/src/logging.rs`; `$TMPDIR/datafactory.log` on other OSes); in-app update checking lives in `app/src/updates.rs` (Settings "check on start-up" toggle in app-global `config.json`, titlebar Update button, Scoop vs GitHub-release installs) |

## Commands

- `cargo test --workspace` — all tests (165)
- `cargo build` — binaries at `target/debug/df`, `target/debug/df-mcp`, and `target/debug/datafactory` (GUI, needs a display)
- Smoke: `df new /tmp/f.json && df add /tmp/f.json src source "read rows" && df add /tmp/f.json sink sink "write csv" && df connect /tmp/f.json src sink && df validate /tmp/f.json`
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
agent subprocess (`AcpAgent`, config-driven), named agent store + ACP registry (issue #26),
projections, MCP server, GPUI desktop app
(`app/` crate, first GUI host — menus/settings/UI-scale/themes per `docs/UI.md`; two themes,
Pixel default; Settings Agents list with set-main/remove, custom add and registry install;
gate wiring inside the GUI is next). Open PR #12 (`vibe/acp-sdk-ccfe14`).
Remaining: raw-model agent tier + gate-failure repair loop,
typed ports + WGSL target, live execution (Phase 4), prose extraction (Phase 6),
self-hosting (Phase 7). See `docs/PLAN.md` roadmap for the phase-by-phase detail.
