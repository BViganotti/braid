# Testing Braid

All tests use the standard library, the repository's own implementations and
deterministic generators. There is no external parser oracle and no network
dependency at test time.

## Commands

```sh
cargo test                     # debug tests
cargo test --release           # release tests
cargo run --release -p braid-fuzz -- --iterations 20000
cargo run --release -p braid-bench
```

The Playwright end-to-end test needs a release binary and Playwright available
to Node:

```sh
cargo build --release -p braid-studio
NODE_PATH="$(npm root -g)" node tests/studio_e2e.mjs
# or point NODE_PATH at an npx cache that contains playwright
```

`tests/studio_e2e.mjs` starts the real binary on loopback, drives Chromium,
selects examples, edits inputs, checks conflicts, ambiguity witnesses, recovery
and incremental views, verifies that no external requests were made, and writes
`target/e2e/studio.png`.

## Layers

### Unit tests

Each crate tests its own invariants:

- grammar lexer: spans, escapes, comments, unterminated constructs, limits;
- regex: classes, alternation, quantifiers, longest prefix, invalid patterns;
- DSL resolution: duplicate names, precedence, implicit literals, actions,
  nullable/productive analysis;
- scanner: longest match, declaration-order ties, ignores, UTF-8 spans, limits;
- Earley: left recursion, nullable completion, cycles, ambiguity, depth limits;
- LALR: FIRST/FOLLOW, augmented items, canonical sets, LALR merge, the classic
  LALR-not-SLR grammar, precedence resolution, conflicts, parser limits;
- AST: actions, lists, text leaves, JSON escaping, visitors, malformed trees;
- incremental: prefix reuse, comment/string boundaries, cached parses, recovery;
- Studio: JSON parser/writer, HTTP parser/writer, auth, SSE, analysis pipeline,
  embedded assets, concurrency.

### 100-grammar conformance

`braid-tests/tests/common` generates exactly 100 deterministic grammars:

| Family | Count | What it exercises |
|---|---:|---|
| layered expressions | 40 | left recursion, precedence layers, parentheses, 20 operators |
| precedence expressions | 20 | ambiguous-to-Earley grammars with LALR precedence |
| lists | 20 | nullable bases, separators, alternate brackets |
| records | 10 | nested values, fields, commas |
| statements | 10 | keywords, assignment, sequencing |

Every grammar must compile, accept its positive fixtures, reject its negative
fixtures, and preserve token order in the parse tree.

### Agreement

For every clean LALR table, acceptance must match Earley on positives and
negatives. Unambiguous grammars must produce an identical AST from the Earley
tree and the LALR tree. Conflicted tables must refuse the conflicted cell; the
test suite includes a dangling-else grammar for exactly that.

### AST and JSON

Token-preserving grammars must reconstruct the exact significant token stream.
AST JSON must parse, reserialize identically and remain deterministic. Actions
that intentionally drop punctuation are tested to document the honest
reconstruction behavior rather than hiding it.

### Ambiguity

Every precedence-family compound expression must produce a real witness pair:
two different trees, identical token sequences, byte-accurate spans. Cyclic
unit productions must terminate, report ambiguity and mark the forest
truncated.

### Malformed input and grammar fuzzing

- 1,000 generated malformed token streams must be rejected by both Earley and
  LALR, and must not panic.
- 1,000 random grammar strings must not panic grammar parsing, tokenization,
  table construction, parsing or recovery.
- Recovery is accepted only if the repaired stream actually parses.
- Oversized and deeply nested inputs must hit explicit limits.

The deterministic `braid-fuzz` runner performs deeper mutation campaigns over
grammars, inputs, recovery and incremental tokenization. A panic is a failure.

### Determinism

Analysis JSON (without timing metadata), LALR tables, item ordering, conflict
ordering, Earley trees/stats, AST JSON and tokenization are rebuilt and
compared.

### Studio

HTTP/API tests are headless and run in `cargo test`. Playwright drives the real
browser UI end to end. The E2E script also fails if the page makes any external
request or logs a console/page error.

## Current gate snapshot

At final verification: 335 tests pass in debug and release; line coverage is
89.96%, function coverage 90.13%, region coverage 88.95% (`cargo llvm-cov
--summary-only`). The fuzz campaign completes 20,000 iterations without a panic.
See `docs/verification.md` for the recorded commands and outputs.

## No CI

The repository intentionally has no `.github/workflows`. The commands above are
the complete local gate. `make build`, `make test`, `make release`, `make fuzz`,
`make bench` and `make coverage` are convenience aliases.
