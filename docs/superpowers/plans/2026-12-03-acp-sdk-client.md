# ACP SDK client adoption — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the hand-rolled ACP stdio client in `backend/src/acp.rs` with the official `agent-client-protocol` crate (v3.6, `process` feature), keeping the sync `Agent` trait and CLI/app call sites unchanged, and fixing all spec gaps found in the audit.

**Architecture:** `AcpAgent::generate`/`convert` stay synchronous. Each call builds a current-thread tokio runtime + `LocalSet`, connects via `acp::Client.builder().connect_with(acp::AcpAgent, ...)`, runs `build_session(absolute_cwd).start_session()`, `send_prompt`, `read_to_string`, all inside `tokio::time::timeout`. A `session/request_permission` handler answers `Cancelled`. Errors map onto the existing `AgentError` taxonomy.

**Tech Stack:** Rust 2021; `agent-client-protocol = { version = "3.6", features = ["process"] }`, `tokio = { version = "1", features = ["rt", "macros", "io-util", "time"] }`, `futures = "0.3"`; existing serde/serde_json/thiserror. Validated by a spike (`/tmp/acp-spike`) that ran the full flow against a python mock including a mid-turn permission request.

**Spec:** `docs/superpowers/specs/2026-12-03-acp-sdk-adoption-design.md`

## Global Constraints

- `Agent` trait (`backend/src/agent.rs`) unchanged: sync `generate`/`convert`. `cli/` and `app/` call sites unchanged.
- `AgentConfig` file format stays `{"command", "args"?, "cwd"?}`; add optional `"timeout_secs"` (default 120).
- No credentials or agent identity in the graph (existing invariant).
- `write_message`/`read_message` leave the public API (only backend used them); SDK owns framing.
- ACP v1 only (v2 is unstable-gated in the SDK). Optional client surfaces stay unadvertised.
- Tests run headless: mock agent is a python3 subprocess; skip gracefully if python3 missing (existing pattern).

## Review Focus

- Agent→client `session/request_permission` mid-turn must be answered, never deadlock → pinned by `acp_agent_answers_permission_request` test.
- Non-JSON line on agent stdout must surface as a protocol error, not hang → `acp_agent_surfaces_protocol_errors_on_garbage` test.
- Wrong `protocolVersion` in initialize response → clear error → `acp_agent_rejects_wrong_protocol_version` test.
- `stopReason: "refusal"` → `AgentError::Failed`, not a confusing parse error → `acp_agent_surfaces_refusal_stop_reason` test.
- Hung agent → timeout kills the turn and the child process → `acp_agent_times_out` test (mock that never responds, short `timeout_secs`).

---

### Task 1: Dependencies and module skeleton

**Files:**
- Modify: `backend/Cargo.toml`
- Modify: `backend/src/lib.rs`

- [ ] Add to `backend/Cargo.toml` `[dependencies]`: `agent-client-protocol = { version = "3.6", features = ["process"] }`, `tokio = { version = "1", features = ["rt", "macros", "io-util", "time"] }`, `futures = "0.3"`. (`cargo add` already staged `agent-client-protocol@3.6.0 --features process`; keep and add the other two.)
- [ ] In `backend/src/lib.rs`, stop re-exporting `read_message`/`write_message` (keep `extract_implementation`, `extract_json_object`, `AcpAgent`, `AcpSession`?, `AgentConfig`). Decide: keep `AcpSession` name for the SDK-backed session wrapper or drop it from exports — only tests/CLI/app use `AcpAgent`/`AgentConfig`; verify with grep before removing.
- [ ] Run `cargo check -p datafactory-backend` — expected: fails until Task 2 (old acp.rs still references removed exports is fine; exports still exist until edited). Just ensure dependency resolution works: `cargo fetch` succeeds.
- [ ] Commit: `deps(backend): add agent-client-protocol 3.6 (process), tokio rt, futures`

### Task 2: SDK-backed client in `backend/src/acp.rs`

**Files:**
- Modify: `backend/src/acp.rs` (rewrite; keep `AgentConfig`, `build_prompt`, `extract_implementation`, `extract_json_object` unchanged)

**Interfaces:**
- Produces: `pub struct AgentConfig { command, args, cwd: Option<String>, timeout_secs: Option<u64> }` with `from_json`/`load` unchanged in behavior; `pub struct AcpAgent { config: AgentConfig }` with `AcpAgent::new`; `impl Agent for AcpAgent` unchanged signatures.
- Consumes: `crate::agent::{Agent, AgentError}`; `datafactory_format::{Example, Implementation, TestCase}`.

- [ ] Write failing compile first: rewrite `acp.rs` so `AcpSession` is removed and `AcpAgent` uses the SDK; `cargo check -p datafactory-backend` must fail in tests only (tests still import `read_message`).
- [ ] Implement the sync façade exactly as spiked:
  - `fn run_acp<F, T>(config: &AgentConfig, f: F) -> Result<T, AgentError>` building `tokio::runtime::Builder::new_current_thread().enable_all().build()`, then `runtime.block_on(LocalSet::new().run_until(...))`, wrapping the whole `connect_with(...)` future in `tokio::time::timeout(Duration::from_secs(config.timeout_secs.unwrap_or(120)), ...)`; on timeout return `AgentError::Failed("agent timed out after Ns")`.
  - Inside: `acp::AcpAgentConfig::new(&config.command).args(&config.args)` → `acp::AcpAgent::new(...)`; `acp::Client.builder().name("datafactory").on_receive_request(permission handler answering `RequestPermissionResponse::new(RequestPermissionOutcome::Cancelled)`, `acp::on_receive_request!()).connect_with(agent, async |cx| { ... })`.
  - Session: `let cwd = config.cwd canonicalized via std::fs::canonicalize, else std::env::current_dir()`; `let mut session = cx.build_session(cwd).block_task().start_session().await?;` then in `prompt()`: `session.send_prompt(text)?; let reply = session.read_to_string().await?;` Map `stopReason` non-`end_turn`: read via `read_update` loop instead of `read_to_string` if needed to inspect `SessionMessage::StopReason` — simplest: loop `read_update()`, accumulate `AgentMessageChunk` text, on `StopReason` match: `EndTurn` → ok, other → `AgentError::Failed(format!("agent stopped: {stop_reason:?}"))`.
  - Map `acp::Error` → `AgentError::Protocol(err.to_string())`; spawn failures → `AgentError::Spawn`.
- [ ] `impl Agent for AcpAgent`: `generate` = `run_acp(config, |cx| prompt build_prompt(...))` then `extract_implementation(&reply, target)`; `convert` = prompt only. Keep one-shot session per call (as today).
- [ ] Run `cargo check -p datafactory-backend` — expected to compile the lib (tests may still fail to compile; that's Task 3).
- [ ] Commit: `feat(backend): SDK-backed ACP client (v1) with permission-deny, timeout, absolute cwd`

### Task 3: Rewrite `backend/tests/acp_tests.rs`

**Files:**
- Modify: `backend/tests/acp_tests.rs`

- [ ] Mock agent (python3, newline-delimited) with arg modes: default (fulfill), `error` (initialize error), `permission` (send `session/request_permission` id=999 mid-prompt, require a response, then fulfill), `wrong-version` (initialize result protocolVersion 99), `refusal` (prompt result stopReason `refusal`, no text), `garbage` (print a non-JSON line to stdout before initialize result), `hang` (never respond to session/prompt).
- [ ] Tests:
  - `acp_agent_fulfills_node_over_stdio` (default mock; assert implementation function string) — keep from before.
  - `acp_agent_answers_permission_request` (permission mock; assert it still completes — proves no deadlock).
  - `acp_agent_rejects_wrong_protocol_version` (wrong-version mock; expect Err).
  - `acp_agent_surfaces_refusal_stop_reason` (refusal mock; expect Err mentioning refusal).
  - `acp_agent_surfaces_protocol_errors_on_garbage` (garbage mock; expect Err).
  - `acp_agent_surfaces_agent_errors` (error mock; Err contains mock refusal message).
  - `acp_agent_times_out` (hang mock + `timeout_secs: 2`; expect Err mentioning timeout; keep runtime short).
  - `acp_agent_reports_missing_binary` (nonexistent command; Err contains "cannot spawn" or mapped spawn error — match on `AgentError::Spawn` display).
  - Keep unchanged: `extract_implementation_*` (3 tests), `agent_config_parses_from_json` (extend with `timeout_secs`).
  - Drop: `framing_round_trips_multiple_messages` (SDK owns framing).
  - All python3-dependent tests keep the `python3_available()` early-return guard.
- [ ] Run `cargo test -p datafactory-backend --test acp_tests` — all pass.
- [ ] Commit: `test(backend): adversarial ACP mock-agent suite for SDK client`

### Task 4: Docs

**Files:**
- Modify: `docs/PLAN.md` (Phase 2 paragraph: replace "newline-delimited JSON-RPC … per the ACP spec" wording with "official `agent-client-protocol` SDK (v1)"; keep the rest)
- Modify: `AGENTS.md` (backend row: "SDK-backed ACP client (`agent-client-protocol` crate)")

- [ ] Make the two edits; run `cargo test --workspace` is not needed for docs; just `git diff` review.
- [ ] Commit: `docs: ACP client now backed by official agent-client-protocol SDK`

### Task 5: Full verification + delivery

- [ ] Run `cargo test -p datafactory-format -p datafactory-cli -p datafactory-compilers -p datafactory-backend -p datafactory-projections -p datafactory-mcp` — all pass (skip `app`, needs GUI system libs in this sandbox).
- [ ] `cargo build -p datafactory-cli` smoke: `df gate` help text unchanged.
- [ ] Push branch `vibe/acp-sdk-ccfe14`, open draft PR referencing the design doc.
- [ ] Commit: (final) `chore: verification` only if something needed fixing.
