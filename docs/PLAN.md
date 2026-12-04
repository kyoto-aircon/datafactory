# DataFactory — plan

Started: 2026-12-01. Last revised: 2026-12-02. Added machine interfaces (MCP) section; Phase 2 ACP agent + Phase 3 rust target landed.

## What this is

A Factorio-like visual environment where you construct data-processing programs as factories: machines connected by belts. You never write a language. AI is the compiler and interpreter: it fulfills nodes and turns the factory into real artifacts — code in any target language, documentation, diagrams, explanations.

## The problem it solves

Vibe coding produces programs whose code the owner cannot read or verify. The fix is not learning to read code; it is moving the audit to a layer the owner can read: the graph. You audit the factory — machines, names, wiring, each node's pinned behavior. Generated code is a disposable build artifact, like assembly: nobody reads compiler output, they trust the source language.

## Core principles

1. The graph is the source of truth. Code, docs, and diagrams are projections of it.
2. Granularity is user-chosen per node. One machine is "uppercase", the next is an entire subsystem; AI absorbs the translation at any resolution you pick.
3. Words are the interface, tests are the definition. An any-word node means nothing until pinned: generated function, visible example input and output, tests. A node is the word plus its concretized meaning.
4. Gates are independent. The AI that writes a node never writes its own tests. The gate runs in the app, never inside an agent. Expected values come from the user or from checkable data.
5. Nodes freeze once verified. Generated functions are cached and versioned; the factory never re-rolls the LLM at run time.
6. The interface is a projection too. Every host is a view over the canonical graph format. Interfaces come and go; the format survives. Semantics live in the format layer, never in a host.

## The three layers

- Format: the canonical graph serialization and node semantics. The language. Not swappable. Rendering, cameras, transport details, and agent identities never appear in it.
- Interface: hosts that read and write graphs — the GPUI desktop app first, web, CLI, and the Factorio target later. Swappable; semantics must not drift between hosts.
- Backend: what fulfills nodes — ACP agent sessions, raw model calls, the gate runner. Swappable by runtime config; the only layer that holds credentials. Config lives beside the app, never inside the graph.

A layer is something that can betray the language: change semantics, drift between hosts, lie about fulfillment. Components that cannot betray anything — bridges, pipes, spawn hosts — belong to a layer, they are not layers. The backend is a subsystem: bridge, agent, provider.

## Phase 0 — prototype (done, 2026-12-01)

Single self-contained HTML page, prototype/index.html, kept as the frozen behavioral reference. Grid factory: Source, Filter, Transform, AI Node, Sink; belts; fan-in merge. Deterministic compile to a JavaScript demo target with cycle detection and expression validation. Run executes exactly the displayed code with belt animation. AI nodes use a simulated intent matcher behind a visible test gate; unverified nodes block compilation. The JavaScript output is one demonstrated target, not the product's target. 16 automated tests cover the extracted compiler logic.

## Roadmap

- Phase 1 — Format and first interface. DONE (headless): canonical graph serialization v2 in `format/` (docs/FORMAT.md) and the `df` CLI in `cli/` build, wire, validate, and save factories entirely through the format. DONE (GUI): the GPUI desktop app in `app/` (crates.io gpui 0.2.2, cross-platform CI on Windows/macOS/Linux) is the first GUI host over the same format — machines, belts, pan/zoom, inspector, save/open; design doctrine in `docs/UI.md`; machine positions live in a `<file>.view.json` sidecar, never in the canonical graph. REMAINING: ACP/gate wiring inside the GUI, richer widgets (gpui-component once gpui 0.3.x lands on crates.io). Originally: write and version the canonical graph serialization: nodes, belts, ports, node contracts, frozen node records. First interface: GPUI desktop app in Rust (pin a Zed commit or a community fork; gpui-component for widgets). It reads and writes the format, places machines, wires belts, renders the canvas GPU-side at 60fps. No AI yet; AI nodes render as blocked placeholders. Deliverable: build, wire, and save a factory entirely through the format.
- Phase 2 — AI nodes over ACP. DONE (headless): `backend/` defines the Agent trait, `MockAgent`, the `AcpAgent` ACP client (spawns a configured agent subprocess over stdio via the official `agent-client-protocol` SDK, ACP v1: initialize with version negotiation / session/new with absolute cwd / session/prompt as ContentBlock[] / session/update streaming; agent→client permission requests are answered `cancelled` since the gate is non-interactive), and the test gate (runs node/python3/rustc against node tests in the app, never in the agent; nodes freeze on pass). Agent selected by runtime config — a named agent set with one `main` (app-global `agents.json`; `df gate` uses the main agent, `--agent <id|mock>` / `--agent-config agent.json` override, and the legacy single-agent `{"command": ..., "args": [...]}` file still loads), agent-agnostic: opencode, Vibe CLI, any registry agent; the graph never records which; credentials live only in the agent subprocess. REMAINING: raw-model tier for simple generation, gate-failure repair loop, tool-using nodes via per-session MCP servers. Node contract unchanged: prompt, function, tests, examples; the gate runs in the app; nodes freeze and cache on pass.
- Phase 3 — Multi-target compilers. PARTIAL: `compilers/` deterministically compiles the format to JavaScript, Python, and Rust (pure functions of the graph). The Rust target emits a self-contained program that builds with plain `rustc` — no cargo project, no external crates (embedded `json` module); the gate harness for rust is generated the same way. REMAINING: typed ports on belts, WGSL target. Originally: Typed ports on belts. Deterministic compilers from the format to several targets: JavaScript, Python, Rust, WGSL, as needed. Each compiler is a pure function of the graph; AI is never in the compilation path, only in node authoring. Code output is disposable; edits to projections do not count.
- Phase 4 — Live execution and throughput. Continuous flow instead of one-shot runs: machines wake when wired, items stream when a loop closes, item transport simulated on GPU compute. Throughput mode optional and off by default: belt capacity, machine rates, buffers, backpressure. The debug view and the fun view are the same view: bugs appear as jams, starvation, and pile-ups.
- Phase 5 — Projections. PARTIAL: `projections/` renders the graph to Markdown docs and Mermaid diagrams. REMAINING: audience-tuned explanations. Originally: The same graph renders to documentation, diagrams, and audience-tuned explanations. Docs cannot drift from code because both compile from one source.
- Phase 6 — Extraction. Prose design docs become graphs. The visual is the audit: design gaps show up as missing machines and unconnected belts.
- Phase 7 — State, time, feedback (research-grade). Loops in the graph: memory, accumulation, time. The line between a pipeline tool and a real programming environment. Design first, code last; this phase is done when self-hosting works.

## Machine interfaces (MCP)

ACP is how DataFactory drives agents; MCP is how agents drive DataFactory. Both directions standardized, no bespoke glue.

- MCP server (authoring interface, machine-facing): expose the core graph operations — the same verbs the CLI already implements (new/add/connect/validate/compile/gate/doc/diagram) — as MCP tools, over the format crate. Any external agent can then author, audit, and run factories programmatically. Same layer rules as human interfaces: it reads and writes the canonical format, adds no semantics, and the gate still runs in the app — agent-driven authoring never bypasses verification. Cheap to build once the CLI core exists; it is a projection over the same operations.
- MCP client (backend, tool-using nodes): tier-2 AI nodes pass tool servers to the agent session for their fulfillment (opencode acp already accepts MCP servers per session). Tools are a backend concern: the graph records only the frozen contract, never the tool list.

Symmetry payoff: prose-to-graph extraction (Phase 6) becomes an agent with MCP tools writing the graph, and self-hosting gets a machine path to build DataFactory inside DataFactory.

## Deployment shapes

- Desktop and CLI authoring: backend embedded, agent spawned locally, zero setup. First ship.
- Browser authoring: a bridge component on a machine that can spawn the agent, since browsers cannot do stdio. Pairing code, no secrets in the bridge. Deferred until a web interface exists.
- Consumption hosts (Factorio target, viewers, projectors): no backend at all. Nodes arrive frozen and deterministic compile is embedded. Generation is an authoring-side privilege; viewing and running never need AI.

## The fun layer

- Building is intrinsically fun: plan, place, connect, watch it work. The UX must not waste it.
- Juice: instant felt feedback on every interaction, motion with weight, machines that visibly wake when wired.
- Live state: execution is the game view.
- Friction is a mode, not a default: sandbox for building programs, throughput constraints for the game.

## Honest limits

- Pure dataflow covers pipelines, not stateful programs. Phase 7 may stay hard.
- Graphs are weak at sequence, nuance, and rhetorical order. Not everything belongs in a factory.
- AI is the least of the problems. The semantics, the node contracts, and the gates are the product.

## End-state: the program eats itself

- Self-hosting: DataFactory built in DataFactory. The compiler is itself a dataflow pipeline, so from Phase 3 it can be rebuilt as its own graph: compile pipeline first, then the AI gate pipeline, then projections, interactive shell last. Done means the shell runs inside its own graph and the original codebase is a thin boot layer.
- Factorio as a compile target, not a fork: graph in, blueprint out (documented, mod-generatable format), one-way compile first, round-trip editing later. Identical node semantics required; a host that drifts is a fork, which principle 6 forbids.

## Prior art

Node-RED, n8n, ComfyUI, Nodes.io, LabVIEW: visual dataflow, deterministic codegen, no AI. FlowPy: nodes to typed Python. Scratch: blocks. The unclaimed middle: user-chosen granularity plus AI-authored nodes gated by tests plus universal projections plus a format that outlives every interface and agent.
