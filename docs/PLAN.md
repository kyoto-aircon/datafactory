# DataFactory — plan

Date: 2026-12-01

## What this is

A Factorio-like visual builder where you construct data-processing programs as factories: machines connected by belts. You never write a language. AI is the compiler and interpreter that turns the factory into real code, and later into other artifacts: documentation, diagrams, explanations.

## The problem it solves

Vibe coding produces programs whose code the owner cannot read or verify. The fix is not learning to read code. It is moving the audit to a layer the owner can read: the graph. You audit the factory — machines, names, wiring, each node's pinned behavior. The generated code underneath is a disposable build artifact, like assembly. Nobody reads compiler output; they trust the source language.

## Core principles

1. The graph is the source of truth. Code, docs, and diagrams are projections of it.
2. Granularity is user-chosen per node. One machine is "uppercase", the next is an entire subsystem. AI absorbs the translation at whatever resolution you pick.
3. Words are the interface, tests are the definition. An any-word machine ("clean") means nothing until pinned: generated function, visible example input to output, tests. A node is the word plus its concretized meaning. Skip the pinning and this is vibe coding with extra steps.
4. Gates must be independent. The AI that writes a node never writes its own tests. Expected values come from the user or from checkable data.
5. Nodes are frozen once verified. Generated functions are cached and versioned; the factory never re-rolls the LLM at run time. Reproducibility, or it is a slot machine.

## Phase 0 — prototype (done, 2026-12-01)

Single self-contained HTML page, prototype/index.html.

- Grid factory: Source, Filter, Transform, AI Node, Sink; belts; fan-in merge.
- Compile: deterministic graph to JavaScript, one function per machine, wiring from the belts. Cycle detection, expression validation, missing source/sink checks.
- Run: executes exactly the displayed code, animates items along belts, sinks show what they collected.
- AI Node: prompt to generated function to visible test gate; unverified nodes block compilation. Intent matching is simulated locally (square, cube, double, halve, negate, abs, round, add N, subtract N, multiply by N, divide by N). A real LLM slots in behind the same contract, nothing else changes.
- The compiler logic is covered by 16 automated tests against the extracted app code: pipeline output, merge, cycle detection, bad expressions, missing pieces, duplicate and reverse belts, gate blocking.

## Roadmap

- Phase 1 — Real AI nodes. LLM behind the prompt. Node contract: prompt, generated function, tests, examples. Rejection loop when the gate fails. Node cache keyed by prompt; frozen once passed.
- Phase 2 — Deterministic compilers. Typed ports (value types on belts). Targets: JavaScript first, Python second. Compile stays deterministic; AI is used only where determinism cannot reach, which is node authoring.
- Phase 3 — Live execution view. Continuous flow instead of a one-shot run. Machines wake when wired, data flows when a loop closes. Throughput mode as an optional layer: belt capacity, machine rates, buffers, backpressure.
- Phase 4 — Projections. Same graph renders to documentation, diagrams, audience-tuned explanations. Docs cannot drift from code because both compile from the same source.
- Phase 5 — Extraction. Prose design docs become factory graphs. The visual is the audit: gaps in a design show up as missing machines and unconnected belts.
- Phase 6 — State and feedback (research-grade). Loops in the graph: memory, accumulation, time. This is the line between a pipeline tool and a real programming environment. Do not attempt before the layers below are solid.

## The fun layer (design pillars)

- Building is intrinsically fun: plan, place, connect, watch it work. The UX must not waste it.
- Juice: instant felt feedback on every interaction, motion with weight, machines that visibly wake when wired.
- Live state: execution is the game view. A broken program shows up as a traffic jam; the debug view and the fun view are the same view.
- Friction is a mode, not a default. Sandbox for building programs, throughput constraints for the game.

## Honest limits

- Pure dataflow covers pipelines, not stateful programs. Phase 6 is the hard part and may stay hard.
- Graphs are weak at sequence, nuance, and rhetorical order. Not everything belongs in a factory.
- AI is the least of the problems. The semantics, the node contracts, and the gates are the product.

## Prior art

Node-RED, n8n, ComfyUI, Nodes.io, LabVIEW: visual dataflow, deterministic codegen, no AI. FlowPy: nodes to typed Python. Scratch: blocks. The unclaimed middle is user-chosen granularity plus AI-authored nodes gated by tests plus universal projections.
