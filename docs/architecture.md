# Architecture

Braid is a Cargo workspace with no external dependencies.

```
crates/
  braid-grammar  DSL, regex terminals, scanner, resolved model, parse trees
  braid-earley   Earley recognizer/parser and derivation forest
  braid-lalr     FIRST/FOLLOW, LR items, LALR tables, conflicts, parser
  braid-ast      action evaluation, AST, visitors, JSON, reconstruction
  braid-incr     incremental tokenization and error recovery
  braid-studio   JSON, HTTP/SSE server, embedded UI, launcher
  braid-tests    conformance, agreement, determinism and malformed suites
  braid-fuzz     deterministic fuzz driver
  braid-bench    measured benchmarks
```

## Data flow

```
grammar text
   │ lexer + syntax + resolver (braid-grammar)
   ▼
Grammar ────────────────┐
   │ input text          │
   ▼                     │
scanner ──► tokens       │
   │                     │
   ├─► Earley ──► forest ─┴─► ambiguity witnesses
   │        └────► concrete parse tree
   ├─► LALR ─────► table + conflicts + parse tree
   │
   └─► AST builder (braid-ast) ──► AST JSON / text round-trip
```

The Studio calls exactly this pipeline. There is no separate implementation for
the browser and no cached fake result.

## Determinism

- Nonterminal and terminal indices follow declaration order.
- Implicit literal terminals are appended in first-use order.
- Earley chart states are explored in insertion order; items are deduplicated
  by `(production, dot, origin, children)` and alternatives keep insertion
  order.
- LR(0) item sets are built with sorted closures and symbol-order transitions.
- LALR states are created in a deterministic BFS. Canonical LR(1) states are
  merged by kernel; merged lookaheads are sorted terminal sets.
- Conflict reports are sorted by state, terminal and action.
- JSON objects preserve insertion order; no hash-map iteration leaks into API
  output.
- Ambiguity witnesses select the first ambiguous span in `(start, end,
  nonterminal)` order and the first two distinct alternatives.

`braid-tests` analyzes the same fixtures twice and requires byte-identical JSON.

## Bounded resources

| Resource | Bound |
|---|---:|
| Grammar source | 1 MiB |
| Grammar terminals | 512 |
| Grammar rules | 512 |
| Productions | 4096 |
| Action nesting / args | 32 / 64 |
| Input bytes | 256 KiB |
| Tokens | 16,384 |
| Lexical errors | 32 |
| Earley chart states | 200,000 |
| Earley derivations per chart set | 20,000 |
| LALR canonical states | 5,000 |
| Recovery edits | 4 |
| HTTP request body | 2 MiB |
| JSON nesting | 64 |

Limits produce explicit errors. They are never bypassed by allocation tricks.

## Parse trees

Both parsers produce the same concrete `ParseNode` type, so AST construction,
round-trip checks and the Studio tree view are shared. Earley forest nodes use
`Rc<Derivation>` for sharing while the chart is alive; materialization converts
one selected derivation into an owned tree with no reference cycles.

## Studio

The server is a hand-written HTTP/1.1 loopback server (one thread per
connection, `Connection: close`). Static assets are compiled into the binary.
`/api/events` is a Server-Sent Events stream used for analysis logs and
heartbeats. A random 128-bit capability token gates `/api/*`. No request is
served to non-loopback peers because the listener binds `127.0.0.1`.
