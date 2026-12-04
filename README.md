<p align="center">
  <img src="app/assets/icon.png" width="96" alt="DataFactory app icon — pixel-art belt carrying machine tiles">
</p>

# DataFactory

Build programs the way you build factories. A Factorio-like visual environment where machines process data on belts, you never write a language, and AI is the compiler.

Status: prototype plus a working Rust core. The CLI (`df`), canonical format v2, deterministic JavaScript/Python compilers, test gate, and doc/diagram projections are tested crates in this workspace (`cargo test --workspace`, 151 tests). The full plan is in docs/PLAN.md. The prototype is one self-contained HTML file, prototype/index.html — open it in any browser, works on a phone.

## Preview

The desktop app (Pixel theme) running the demo factory committed at
[examples/demo-factory.json](examples/demo-factory.json) — a small "import a project"
pipeline: two sources (`src/index.ts`, `package.json`) feed a parse → filter → join chain
plus a frozen AI node, then smoke tests and two sinks (`dist/report.md`, `logs/build.log`).
Ten machines, nine belts, all validated and runnable. Open it yourself with
`target/debug/datafactory examples/demo-factory.json` (machine positions live in the
committed [examples/demo-factory.json.view.json](examples/demo-factory.json.view.json)
sidecar — never in the canonical graph).

![Overview of the demo factory on the Pixel theme](docs/screenshots/preview-overview.png)

![Inspector with the selected frozen AI node](docs/screenshots/preview-inspector.png)

![Output panel after Run](docs/screenshots/preview-output.png)

## How it works

- You stamp machines (Source, Filter, Transform, AI Node, Sink) on a grid and wire them with belts.
- Compile turns the factory into a real program. The format is target-agnostic: the prototype demonstrates a JavaScript target, and the roadmap adds Python, Rust, and other deterministic compilers over the same graphs. Further targets come from language extensions — sandboxed WASM components in `extensions/` that plug into the compiler (`df extension install go` adds a compile-only `go` target; see extensions/README.md).
- Run executes exactly the code shown in the compile panel, then animates items flowing along the belts.
- An AI Node is a machine you describe in plain English. It only enters the factory after passing a visible test gate. An unverified AI node blocks compilation.

The core bet: the graph is the source of truth you can audit, AI is a compile step you never have to read, and generated code is a disposable build artifact — like assembly.

Interfaces: the `df` CLI (cli/) and an MCP server (`df-mcp`, mcp/) exposing the CLI as a `factory` tool over stdio JSON-RPC. builds, wires, validates, compiles, gates, runs, and documents factories entirely through the canonical format (docs/FORMAT.md), and installs language extensions with `df extension list|search|install|remove`. In active development: a GPUI (Rust) desktop app as the first GUI host, with the AI backend provided by any ACP agent (opencode, Vibe CLI, others) selected in runtime config \u2014 the backend crate defines the Agent trait the ACP stdio client plugs into. See docs/PLAN.md for the layering, roadmap, and end-state.

## License

MIT — see [LICENSE](LICENSE). Bundled third-party assets keep their own licenses (Heroicons: MIT; vendored xattr patch: MIT/Apache-2.0, see vendor/xattr/).
