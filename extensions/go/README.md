# go — Go language extension (sample)

First language extension for DataFactory: adds `go` as a compile target.

- `df extension install go`
- `df compile factory.json go`
- `df run factory.json go '<input-json>'` (host-side runner: `go run`,
  declared via `capabilities.subprocess`)

The compiler itself is the WASM component built from `src/lib.rs` — a pure
function of the canonical graph JSON, so the result is deterministic and
identical from the CLI, the MCP server, and the desktop app.
