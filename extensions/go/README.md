# go — Go language extension (sample)

First language extension for DataFactory: adds `go` as a compile target.

- `df extension install go`
- `df compile factory.json go` — emits Go source produced by the WASM component

The compiler itself is the WASM component built from `src/lib.rs` — a pure
function of the canonical graph JSON, so the result is deterministic and
identical from the CLI, the MCP server, and the desktop app.

## What it emits

One `_ = fmt.Sprint("<word>")` line per machine, in the graph's node order,
inside `func run(input any) any` plus an empty `func main()`. It is a skeleton
in the same spirit as the other targets' generated code: it builds and runs
(`go run`), it does not implement the machines' work yet.

## Build

```
rustup target add wasm32-wasip2      # once; rustc emits a component for this target
cargo build --release --target wasm32-wasip2 --locked
cp target/wasm32-wasip2/release/datafactory_extension_go.wasm dist/extension.wasm
sha256sum dist/extension.wasm        # update `sha256` in ../registry.json
```

`cargo component` is not required. Built and verified with rustc 1.100.1,
wit-bindgen 0.64 and the wasm32-wasip2 standard library; `dist/extension.wasm`
is committed so `df extension install go` works from a checkout, and
`registry.json` pins its digest.

## Not implemented: host-side run and gate

`df run factory.json go <input-json>` and `df gate factory.json <node> go` are
not wired up: this extension compiles, it does not execute. `capabilities.subprocess`
is `false` for that reason. See "Host-side run and gate: follow-up" in
[../README.md](../README.md) for why that needs a contract change rather than a
runner command in the manifest.
