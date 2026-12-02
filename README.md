# DataFactory

Build programs the way you build factories. A Factorio-like visual environment where machines process data on belts, you never write a language, and AI is the compiler.

Status: prototype plus a working Rust core. The CLI (`df`), canonical format v2, deterministic JavaScript/Python compilers, test gate, and doc/diagram projections are tested crates in this workspace (`cargo test --workspace`, 43 tests). The full plan is in docs/PLAN.md. The prototype is one self-contained HTML file, prototype/index.html — open it in any browser, works on a phone.

## How it works

- You stamp machines (Source, Filter, Transform, AI Node, Sink) on a grid and wire them with belts.
- Compile turns the factory into a real program. The format is target-agnostic: the prototype demonstrates a JavaScript target, and the roadmap adds Python, Rust, and other deterministic compilers over the same graphs.
- Run executes exactly the code shown in the compile panel, then animates items flowing along the belts.
- An AI Node is a machine you describe in plain English. It only enters the factory after passing a visible test gate. An unverified AI node blocks compilation.

The core bet: the graph is the source of truth you can audit, AI is a compile step you never have to read, and generated code is a disposable build artifact — like assembly.

Interfaces: the `df` CLI (cli/) and an MCP server (`df-mcp`, mcp/) exposing the CLI as a `factory` tool over stdio JSON-RPC. builds, wires, validates, compiles, gates, runs, and documents factories entirely through the canonical format (docs/FORMAT.md). In active development: a GPUI (Rust) desktop app as the first GUI host, with the AI backend provided by any ACP agent (opencode, Vibe CLI, others) selected in runtime config \u2014 the backend crate defines the Agent trait the ACP stdio client plugs into. See docs/PLAN.md for the layering, roadmap, and end-state.
