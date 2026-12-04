# Extension registry

This directory is the in-repo extension registry. Extensions are added by PR:
add `extensions/<id>/` with a manifest, a guest crate and its built artifact,
plus one entry in `registry.json`. The committed artifact is what
`df extension install` copies into the local store, so installing works offline
from a checkout — no download, no network.

Users install extensions into a local store with the CLI:

```
df extension list                 # installed + available
df extension search go
df extension install go           # copies the artifact into the local store
df extension remove go
df compile factory.json go        # the new target resolves via the extension
```

Registry resolution order: `$DATAFACTORY_REGISTRY` (path to a `registry.json`),
then `extensions/registry.json` under the current directory. The local store
is `$DATAFACTORY_EXTENSION_DIR`, else `$XDG_DATA_HOME/datafactory/extensions`
(else `~/.local/share/datafactory/extensions`). Installs verify `sha256` when
the registry entry sets one, and always for the entries shipped here.

## Extension layout

```
extensions/<id>/
  extension.toml       # manifest: id, version, kind, target, hosts, capabilities
  Cargo.toml           # guest crate (not a workspace member, builds for wasm32-wasip2)
  Cargo.lock           # pinned guest dependencies, for reproducible artifacts
  src/lib.rs           # guest source: the compiler itself
  dist/extension.wasm  # built artifact, referenced by registry.json (committed)
  README.md
```

## Writing a language extension

The artifact must be a WebAssembly component (WIT `datafactory:extensions@0.1.0`)
exporting the `language` interface:

```wit
interface language {
    target: func() -> string;
    compile: func(graph-json: string) -> result<string, string>;
}
```

`compile` receives the canonical graph as JSON and must be a pure function of
it (no AI, no I/O, no randomness) — the host runs the component sandboxed with
no preopened directories and no network. See `go/src/lib.rs` for a reference
guest.

### Building the artifact

`wasm32-wasip2` is a component-model target: plain `rustc` emits a component,
so `cargo component` is not needed. From the extension directory:

```
rustup target add wasm32-wasip2        # once; the only prerequisite
cargo build --release --target wasm32-wasip2 --locked
cp target/wasm32-wasip2/release/datafactory_extension_<id>.wasm dist/extension.wasm
sha256sum dist/extension.wasm          # put this digest in registry.json
```

Keep `extensions/<id>/target/` out of git (the repo `.gitignore` covers it).

Rebuilding is not byte-identical across rustc versions, so `registry.json`
pins the digest of the committed artifact, not of "whatever a rebuild
produces". The conformance job (`.github/workflows/extensions-conformance.yml`)
checks both: that the committed artifact matches its pinned `sha256`, and that
the current guest source still builds into a component that compiles a factory.

## Conformance

- `cargo test -p datafactory-extensions` exercises the committed
  `go/dist/extension.wasm` end to end (exact output for a two-node graph, the
  same graph twice for determinism, and the shipped registry → install →
  compile path over `examples/demo-factory.json`).
- `cargo test -p datafactory-cli` covers `df extension list|search|install|remove`
  and the `compilers::compile` fallback.
- The conformance workflow builds the guest from source, installs it through
  `df extension install`, compiles `examples/demo-factory.json` to Go and runs
  the result with the Go toolchain.

Manifest rules enforced by review/CI:

- `kind = "language"` extensions must set `target` and declare only the hosts
  that can actually use them. Today that is `hosts = ["cli", "mcp"]`: the CLI
  resolves unknown targets through the extension store, and the MCP server
  exposes the CLI as one tool, so both inherit it. The desktop app's target
  picker is built-in-only (`app/src/ui.rs`), so it is not listed.
- `capabilities` declares what the *host-side* runner may do. A language
  extension whose compiler only transforms the graph (today: all of them)
  needs none of them and declares everything `false`.
- Set `sha256` in `registry.json` and keep it in step with `dist/extension.wasm`.

## Host-side run and gate: follow-up, not implemented

Language extensions are compile-only today. `df compile <file> <target>` works
for an installed extension; execution does not:

- `df run <file> <target> <input>` → `backend error: no runner for target '<target>'`
- `df gate <file> <node> <target>` → stops earlier still: `MockAgent` has no
  implementation for the target (`agent failed: mock agent has no target '<target>'`),
  and if a real ACP agent does return one, `run_gate` answers
  `gate does not support target '<target>'`.

This is not a missing switch, it is a missing contract. The host-side runners
in `cli/src/lib.rs` (`run_code`) and `backend/src/gate.rs` (`run_gate`) are not
plain interpreter invocations: for each built-in target the host *generates a
harness* that knows how to call that target's entry point and how to encode
results —

- javascript: `node -e "const m = require(<file>); console.log(JSON.stringify(m.run(<input>)))"`
- python: `python3 -c "... m.run(json.loads(<input>)) ..."`
- rust: a `rustc`-compiled binary with an appended `fn main` that reads test
  cases on stdin and prints `[{passed, failure}]`

For the gate, cases arrive on stdin and results must come back as
`[{passed, failure}]` JSON. A manifest field holding a runner command line
(`go run {file}`) cannot express any of that: it does not say what the entry
point is called, what the input encoding is, how to emit the result, or how to
report per-case failures. Emitting it for `go` would mean the host knowing Go
conventions, which is precisely what the extension system exists to avoid.

Landing run/gate properly needs one design decision first — either

1. extend the WIT interface with a `run` (or `check`) export so the *component*
   owns input/output encoding and the host only supplies bytes, or
2. define a manifest `[runner]` record (command, args, stdin/stdout encoding
   per case) and let the host be a dumb pipe.

(1) keeps semantics in the extension, (2) keeps semantics in the graph/manifest;
both are a spec change, with new tests and a versioning story for the WIT
package, so it belongs in its own PR. Until then `capabilities.subprocess`
stays `false` for the sample extension: nothing is spawned on its behalf.
