# Extension registry

This directory is the in-repo extension registry. Extensions are added by PR:
add `extensions/<id>/` with a manifest and source, plus one entry in
`registry.json`. CI builds the WASM component artifact and runs the conformance
suite; merge publishes the extension.

Users download extensions into a local store with the CLI:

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
(else `~/.local/share/datafactory/extensions`).

## Extension layout

```
extensions/<id>/
  extension.toml     # manifest: id, version, kind, target, hosts, capabilities
  src/lib.rs         # guest source, compiled to a wasm32-wasip2 component
  dist/extension.wasm  # built artifact (CI), referenced by registry.json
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

Manifest rules enforced by review/CI:

- `kind = "language"` extensions must set `target` and declare
  `hosts = ["cli", "mcp", "app"]` — every WASM-capable host. Host-specific
  kinds must declare only the hosts they support.
- `capabilities` declares what the *host-side* runner may do (e.g.
  `subprocess = true` for gate/run via `go run`).
- Set `sha256` in `registry.json` once the artifact is published; installs
  verify it.
