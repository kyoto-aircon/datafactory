# Canonical graph format v2

This is the language layer of DataFactory (see PLAN.md, "The three layers"). Every
interface reads and writes this format; nothing else is canonical. Rendering state
(positions, cameras, zoom), transport details, and agent identities never appear
here.

Reference implementation: `format/` (`datafactory-format` crate). The JSON below is
what `Graph::to_json` produces.

## Files on disk

The canonical graph is plain JSON — that is the whole point of the format. The
program's file extension for factory files is **`.dfactory`** (still plain JSON
inside), exposed as `datafactory_format::FILE_EXTENSION = "dfactory"`. Interfaces
use it by default:

- `df new <path>` writes `<path>.dfactory` when `<path>` has no extension; an
  explicit extension is kept as-is. Every other `df` command resolves its factory
  path the same way, so `df new f && df add f …` works without repeating the
  extension.
- The desktop app opens a `.dfactory` file as a factory (parsed as canonical graph
  JSON), keeps the content sniff for `.json` (parses as a graph => factory tab, else
  text doc) for backward compatibility, and treats any other extension as a text
  document. New factories and Save As write `<name>.dfactory` when the chosen path
  has no extension.

The view sidecar is interface-local, not part of the format: `<file>.view.json`
(so `foo.dfactory.view.json`). It never enters the canonical graph.

## Top level

```json
{
  "format_version": 2,
  "nodes": { "<node-id>": { ... } },
  "belts": [ { "from": { "node": "...", "port": "..." }, "to": { "node": "...", "port": "..." } } ]
}
```

- `format_version` — integer, currently `2`. Readers reject any other value.
- `nodes` — map of node id to node. Ids are unique within a graph.
- `belts` — directed edges from an output port to an input port, treated as ordered
  pairs. Fan-in is allowed; fan-out is allowed. Duplicate belts are rejected.

## Node

```json
{
  "id": "ai-1",
  "kind": "ai",
  "word": "uppercase the name",
  "contract": { ... }
}
```

- `id` — unique string.
- `kind` — one of `source`, `filter`, `transform`, `ai`, `sink`.
- `word` — the plain-English description. Required, non-blank. A node is the word
  plus its concretized meaning.
- `contract` — optional; the concretized meaning. See below.

### Ports by kind

| kind       | inputs | outputs |
|------------|--------|---------|
| source     | —      | `out`   |
| filter     | `in`   | `out`   |
| transform  | `in`   | `out`   |
| ai         | `in`   | `out`   |
| sink       | `in`   | —       |

## Node contract

```json
{
  "prompt": "uppercase the name",
  "tests": [ { "input": "abc", "expected": "ABC" } ],
  "examples": [ { "input": "abc", "output": "ABC" } ],
  "implementations": [
    { "target": "javascript", "function": "(x) => String(x).toUpperCase()" }
  ],
  "frozen": { "contract_hash": "<sha256>", "node_version": 1 }
}
```

- `prompt`, `tests`, `examples` — the language-neutral identity of the node: what it
  means, pinned by visible tests and examples.
- `implementations` — one or more `{ target, function }` entries. `target` is the
  language of `function` (`javascript` → arrow function, `python` → lambda,
  `rust` → closure over the generated program's embedded `json::Value`); each
  target appears at most once per node. Every implementation is gated by the
  same `tests`.
- `frozen` — present only once the node passed its test gate. `contract_hash` is
  SHA-256 over `prompt`, `tests`, `examples` only (NUL-separated, tests/examples as
  compact JSON) — deliberately language-neutral, so adding an implementation for a
  new compiler target does not change identity and never re-freezes the node.
  A frozen record whose hash does not match the current prompt/tests/examples is
  invalid. A frozen node must have at least one implementation.
  A node with no `tests` cannot be gated at all: the gate checks a recipe against
  its tests, so with none there is nothing to check and it reports `NoTests`
  instead of a vacuous pass. Author cases with `df test <file> <id> <input-json>
  <expected-json>`; because `tests` are part of the identity above, adding one
  drops the node's frozen record until it is gated again.

## Validation rules

`validate()` enforces, in order:

1. `format_version` equals the supported version.
2. Every node has a non-blank `word`.
3. No duplicate belts (ordered `from`/`to` pairs).
4. Every belt endpoint references an existing node and a port valid for that
   node's kind; no belt connects a node to itself.
5. The graph is acyclic (pure dataflow; loops are Phase 7).
6. Every contract with a frozen record: hash matches prompt/tests/examples, and at
   least one implementation exists. No duplicate implementation targets.
7. Every `ai` node has a contract with a matching frozen record.

An unverified AI node blocks the whole graph — matching the Phase 0 prototype.

## What is deliberately absent

No positions, cameras, colors, or other rendering state. No agent names, provider
config, or credentials. No compile output. Projections (code, docs, diagrams) are
derived from this format and are disposable; edits to them do not count.

## Version history

- v1 — initial: contract identity included `target` + `function`; duplicate belts
  were only rejected by the builder API, not by `validate()`.
- v2 — identity is language-neutral (prompt + tests + examples); implementations are
  a per-target list; duplicate belts are rejected by `validate()` itself.

## Decision log

- 2026-12-03 — `.dfactory` is the program's factory file extension (plain JSON
  inside), `datafactory_format::FILE_EXTENSION = "dfactory"`. `df new` defaults to
  it when no extension is given (explicit extensions kept, and all `df` commands
  resolve extensionless factory paths the same way); the desktop app opens
  `.dfactory` as a factory by extension, `.json` by content sniff (backward
  compat), any other extension as a text doc, and writes New/Save As factories to
  `<name>.dfactory` when the chosen path has no extension. The sidecar stays
  `<file>.view.json` (`foo.dfactory.view.json`). The format itself is unchanged:
  still plain JSON, still `format_version: 2` — the extension is a file-naming
  convention of the interfaces, not a format change.
