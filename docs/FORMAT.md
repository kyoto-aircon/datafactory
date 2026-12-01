# Canonical graph format v1

This is the language layer of DataFactory (see PLAN.md, "The three layers"). Every
interface reads and writes this format; nothing else is canonical. Rendering state
(positions, cameras, zoom), transport details, and agent identities never appear
here.

Reference implementation: `format/` (`datafactory-format` crate). The JSON below is
what `Graph::to_json` produces.

## Top level

```json
{
  "format_version": 1,
  "nodes": { "<node-id>": { ... } },
  "belts": [ { "from": { "node": "...", "port": "..." }, "to": { "node": "...", "port": "..." } } ]
}
```

- `format_version` — integer, currently `1`. Readers reject any other value.
- `nodes` — map of node id to node. Ids are unique within a graph.
- `belts` — directed edges from an output port to an input port. Fan-in is allowed;
  fan-out is allowed. Duplicate belts are rejected.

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
  "target": "javascript",
  "function": "(x) => String(x).toUpperCase()",
  "tests": [ { "input": 1, "expected": "1" } ],
  "examples": [ { "input": "abc", "output": "ABC" } ],
  "frozen": { "contract_hash": "<sha256>", "node_version": 1 }
}
```

- `prompt`, `function`, `tests`, `examples` — the node contract: prompt, generated
  function, visible tests, visible examples.
- `target` — the language of `function` (e.g. `javascript`, later `python`, `rust`).
  Targets are added by compilers; the format does not restrict the string.
- `frozen` — present only once the node passed its test gate. `contract_hash` is
  SHA-256 over `prompt`, `target`, `function`, `tests`, `examples` (NUL-separated,
  tests/examples as compact JSON). A frozen record whose hash does not match the
  current contract is invalid: nodes freeze once verified and never re-roll.

## Validation rules

`validate()` enforces, in order:

1. `format_version` equals the supported version.
2. Every node has a non-blank `word`.
3. Every belt endpoint references an existing node and a port valid for that
   node's kind; no belt connects a node to itself.
4. The graph is acyclic (pure dataflow; loops are Phase 7).
5. Every `ai` node has a contract with a frozen record whose hash matches.
6. Every frozen record on any node matches its contract hash.

An unverified AI node blocks the whole graph — matching the Phase 0 prototype.

## What is deliberately absent

No positions, cameras, colors, or other rendering state. No agent names, provider
config, or credentials. No compile output. Projections (code, docs, diagrams) are
derived from this format and are disposable; edits to them do not count.
