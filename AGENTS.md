# AGENTS.md — DataFactory

Start here in any fresh session. Full design: `docs/PLAN.md`. Format spec: `docs/FORMAT.md`. Prototype (frozen behavioral reference): `prototype/index.html`.

## What this is

A Factorio-like visual environment where data-processing programs are built as
machines (nodes) wired by belts, stored in one canonical graph format. AI fulfills
nodes behind a test gate; compilers turn the graph into real code. The graph is the
source of truth; code and docs are disposable projections.

## Workspace layout (Rust workspace, `cargo test --workspace` — 51 tests)

| Crate | Layer | Role |
|---|---|---|
| `format/` | Format (the language) | Canonical graph v2: nodes, belts, ports, contracts, frozen records, validation |
| `compilers/` | Format | Deterministic `compile(graph, "javascript"\|"python")`; pure function of the graph, no AI |
| `backend/` | Backend | `Agent` trait (ACP stdio agent plugs in), `MockAgent`, test gate via node/python3, node freezing |
| `cli/` | Interface | `df` binary: `new/add/connect/validate/compile/gate/run/doc/diagram` |
| `mcp/` | Interface | `df-mcp`: MCP server over stdio exposing the `df` CLI as one `factory` tool |
| `projections/` | Format | Graph → Markdown docs + Mermaid diagrams |

## Commands

- `cargo test --workspace` — all tests (51)
- `cargo build` — binaries at `target/debug/df` and `target/debug/df-mcp`
- Smoke: `df new /tmp/f.json && df add /tmp/f.json src source "read rows" && df add /tmp/f.json sink sink "write csv" && df connect /tmp/f.json src sink && df validate /tmp/f.json`
- MCP client config: `{"mcpServers": {"datafactory": {"command": "<abs path>/target/debug/df-mcp"}}}`

## Invariants (do not break)

1. The format layer holds no rendering state, agent identities, or credentials.
2. `contract_hash` covers prompt+tests+examples only (language-neutral); implementations are per-target. Frozen nodes never re-roll.
3. Unverified AI nodes block validation of the whole graph; the gate runs outside the agent.
4. Compilers are deterministic pure functions of the graph — AI is never in the compile path.
5. New interfaces read/write the format; semantics never live in a host.

## Current status / next steps

Done: format v2, CLI, compilers (JS/Python), gate, projections, MCP server. Open PR #1
(`vibe/format-layer-cc565f`, draft, closes #2). Remaining: GPUI desktop app (`app/` crate,
first GUI host — needs a real display), real ACP agent subprocess in `backend/`, typed
ports + Rust/WGSL targets, live execution (Phase 4), prose extraction (Phase 6),
self-hosting (Phase 7). See `docs/PLAN.md` roadmap for the phase-by-phase detail.
