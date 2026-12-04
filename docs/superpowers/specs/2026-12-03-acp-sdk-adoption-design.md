# Design: Adopt the official ACP Rust SDK for the client side

Date: 2026-12-03. Status: awaiting approval.

## Intent and why

DataFactory's ACP client (`backend/src/acp.rs`) is hand-rolled and currently correct
only for the narrow path it uses (newline-delimited JSON-RPC over stdio,
`initialize` → `session/new` → `session/prompt`, text-only prompts). A spec audit
against ACP v1 found real gaps: agent→client requests such as the baseline
`session/request_permission` are silently dropped (deadlock with tool-using agents),
`session/new` sends a relative `cwd` (spec says MUST be absolute), the negotiated
`protocolVersion` is never checked, `stopReason` is ignored, and there is no
`session/cancel`/timeout.

Rather than growing our own compliance layer forever, adopt the official
`agent-client-protocol` crate (v3.6.0, Apache-2.0, min Rust 1.88; repo
`agentclientprotocol/rust-sdk`) so protocol compliance, version negotiation, and
future spec versions (v2 preview) are maintained upstream. This also future-proofs
the GPUI app: interactive client surfaces (permission prompts, terminals,
elicitation) become available through the SDK's `Client` trait instead of
hand-rolled JSON.

## Goals

- The `Agent` trait in `backend/src/agent.rs` stays synchronous; `cli` and `app`
  hosts keep calling `AcpAgent::new(config).generate(...)` / `.convert(...)` with
  no API change.
- Full ACP v1 client baseline over stdio via the SDK: `initialize` (version +
  capability negotiation), `session/new` (absolute `cwd`), `session/prompt`
  (`ContentBlock[]`), streaming `session/update` collection, `stopReason`
  handling, `session/cancel` on timeout.
- Agent→client requests are answered, never dropped: baseline
  `session/request_permission` gets a deterministic policy (deny with `cancelled`
  outcome — the gate is non-interactive and runs tests outside the agent by
  design). Unadvertised optional methods (fs/*, terminal/*, elicitation) are left
  unimplemented so agents receive a clean JSON-RPC "method not found".
- `clientCapabilities` honestly advertise what we implement.
- Behavior is pinned by tests, including adversarial mock-agent cases
  (permission request mid-turn, wrong protocol version, refusal stop reason,
  non-JSON stdout line).

## Non-goals

- Authentication flows (`authenticate`, terminal auth): local subprocess agents
  only; `auth_required` surfaces as a clear error.
- ACP v2: stay on stable v1; the SDK's v2 support is behind an unstable feature.
- Optional client surfaces (fs/read, fs/write, terminal/*, elicitation/create):
  not advertised, not implemented. GUI permission prompts are future work.
- MCP server attachment in `session/new` beyond `mcpServers: []`.
- Session persistence (`session/load`, `session/resume`, `session/list`,
  `session/close` calls from our side); the SDK connection lifecycle covers teardown.

## Anti-goals

- Do not break the sync `Agent` trait, the CLI contract
  (`df gate ... --agent-config agent.json`), or the app call sites.
- Do not store agent identity or credentials in the graph (existing invariant).
- The gate still runs outside the agent; the SDK must not move testing into the
  agent process.
- No behavior change to the graph format, compilers, or gate semantics.

## Constraints

- `backend/` is std-only and synchronous today (deps: serde, serde_json, thiserror).
  The SDK is async and executor-agnostic but its futures are `!Send`, so the
  official pattern is a tokio runtime + `LocalSet` + `spawn_local`.
- Repo norm: add dependencies only when justified — here justified by the
  compliance/future-proofing goal.
- Rust 1.88+ required by the SDK; toolchain here is 1.100. License Apache-2.0 is
  compatible with the repo's MIT.
- Tests must run in CI without a display or network; mock agents are local
  python3 subprocesses (existing pattern in `backend/tests/acp_tests.rs`).

## Approaches

1. **Adopt `agent-client-protocol` SDK behind a sync façade (chosen).**
   Implement the SDK's `Client` trait in `backend`, spawn the agent via the SDK's
   `process` feature, and drive the async connection from the existing sync
   `Agent` methods using a per-call current-thread tokio runtime + `LocalSet`.
   Compliance is upstream's problem; we own only the policy layer.
2. **Harden the hand-rolled client** (dispatcher answering agent→client requests,
   absolute cwd, version check, cancel/timeout, stopReason). No new deps, but we
   own spec upkeep indefinitely and must re-implement what the SDK already does.
3. **Hand-rolled core + SDK only for tests/conformance.** Rejected: two sources of
   truth for the wire format.

Chosen: 1. It matches the future-proofing intent (GUI permissions/terminals later),
and keeps hosts untouched. Cost: new deps (`agent-client-protocol` with `process`
feature, `tokio` rt, `futures`) and a small runtime bridge.

## Design

### Dependency and naming

- `backend/Cargo.toml`: add `agent-client-protocol = { version = "3", features =
  ["process"] }`, `tokio = { version = "1", features = ["rt", "macros", "io-util",
  "process", "time"] }`, `futures = "0.3"`. Import as `use agent_client_protocol
  as acp;` to avoid collision with our `AcpAgent`.
- Our public names stay: `AgentConfig` (our runtime config file format
  `{"command", "args", "cwd"}` is unchanged — it maps onto the SDK's agent spawn
  config), `AcpAgent`, and the `Agent` trait. `write_message`/`read_message` are
  removed from the public API (SDK owns framing); tests move to SDK-level or
  mock-process-level assertions.

### Sync façade

`AcpAgent::generate` / `convert` (sync) each:

1. Build a tokio current-thread runtime (`tokio::runtime::Builder::new_current_thread`
   with `enable_all`).
2. Inside `runtime.block_on` + `LocalSet::run_until`: spawn the agent subprocess
   via the SDK (`process` feature), open `ClientSideConnection` with our
   `Client` impl, run `initialize` + `session/new` + `session/prompt`, collect
   `session/update` text chunks until the prompt response arrives.
3. Map SDK results/errors onto `AgentError` (`Protocol`, `Failed`, `Spawn`).

The runtime is created per `generate`/`convert` call: sessions are one-shot today
(a fresh session per node fulfillment), so there is nothing to amortize, and this
keeps the sync trait trivially correct. If sessions later become long-lived in the
GUI, the façade can be refactored to hold a runtime on a dedicated thread.

### Client trait policy (`backend/src/acp_client.rs`)

- `request_permission`: deny with outcome `cancelled` (non-interactive gate).
  Configurable later via `AgentConfig` (e.g. `"permission_policy": "deny"`).
- All other optional client methods: SDK defaults (unimplemented → JSON-RPC
  method-not-found), which is spec-compliant because we do not advertise those
  capabilities.
- `clientCapabilities`: advertise only what the impl above provides (empty /
  minimal — omitted means unsupported).

### Correctness fixes carried by the SDK + our mapping

- Version negotiation: SDK checks `initialize` response; mismatch → close with a
  clear `AgentError::Protocol`.
- `cwd`: canonicalized to an absolute path (`std::fs::canonicalize`, fallback to
  the spawn dir) before `session/new`.
- `stopReason`: map `refusal`/`cancelled`/`max_tokens`/`max_turn_requests` to
  `AgentError::Failed` with the reason; `end_turn` is success.
- Timeout: wrap the prompt future in `tokio::time::timeout` (duration from
  `AgentConfig`, default e.g. 120s; on timeout send `session/cancel`, then kill).
- Transport hygiene: SDK owns newline-delimited framing; our mock tests assert the
  wire format at the process boundary.

### Error mapping

`AgentError::Spawn` for spawn failures, `AgentError::Protocol` for wire/version/
stop-reason issues, `AgentError::Failed` for agent-reported errors — preserving the
existing error taxonomy so CLI/app error rendering is unchanged.

### Tests (`backend/tests/acp_tests.rs` rewritten)

- Mock ACP agent stays a python3 subprocess speaking newline-delimited JSON-RPC,
  now extended to: send a `session/request_permission` mid-turn (client must answer
  and the prompt must still complete), respond with a wrong `protocolVersion`,
  return `stopReason: "refusal"`, and emit a non-JSON stdout line (client must
  surface a protocol error, not hang).
- Success path: `initialize` → `session/new` → `session/prompt` →
  `agent_message_chunk` notifications → `end_turn` → extracted implementation
  (existing `extract_implementation` logic unchanged).
- Keep: config parsing, missing-binary error, extract_implementation tests.
- Drop: direct `write_message`/`read_message` unit tests (SDK owns framing).

### Docs

- `docs/PLAN.md` Phase 2 paragraph: "newline-delimited JSON-RPC" description
  updated to "official `agent-client-protocol` SDK (v1)".
- `AGENTS.md` backend row: mention SDK-backed client.

## What's left to the builder

- Exact SDK API names for v3.6 (`ClientSideConnection`, session/prompt request
  builders) — to be confirmed against docs.rs while implementing.
- Whether the SDK's `process` feature covers `cwd` + `args` + env passthrough, or
  we spawn via `tokio::process` ourselves and wire stdio — decide during
  implementation, whichever yields the thinner layer.
- Default timeout value (proposal: 120s, overridable in `AgentConfig`).
