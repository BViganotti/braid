# Braid — Implementation Plan

Status: ready for one-shot implementation.

## Mission

Braid is a local browser parser-generator and grammar workbench: write a grammar,
generate Earley and LALR(1) parsers, visualize parse forests and conflicts, build
ASTs, recover from errors and incrementally reparse. It is a developer tool, not
a CLI.

No database, no CRDT, no crash analysis, no observability.

## Product shape

- `braid-grammar`: grammar DSL, terminals, nonterminals, precedence, actions.
- `braid-earley`: Earley recognizer/parser and parse forest.
- `braid-lalr`: LALR(1) item sets, tables, conflicts.
- `braid-ast`: AST builder, visitors, serialization.
- `braid-incr`: incremental parsing and error recovery.
- `braid-studio`: local loopback HTTP/SSE Studio with embedded assets.
- `examples/`: JSON, expression, mini-language grammars.
- `tests/`, `fuzz/`, `bench/`.

The user-facing product is the Studio and the library. A CLI may exist only for
tests, benchmarks and generated-parser export.

## Scope

### In v1
- Grammar DSL with EBNF-like syntax and semantic actions.
- Earley recognizer/parser with parse forest.
- LALR(1) table generation with conflict reporting.
- Ambiguity detection and witness parse pair.
- AST builder, visitor and JSON export.
- Incremental parsing for editor edits.
- Error recovery with expected-token sets.
- Browser grammar editor, input editor, parse tree, item sets, conflict view.
- Deterministic output and stable IDs.

### Out of v1
- Full compiler backend, code generation to native, IDE integration.
- External parser generators or grammar libraries.
- Databases, CRDTs, crash analysis, observability.

## Architecture

```
braid/
  Cargo.toml
  crates/
    braid-grammar/
      src/lexer.rs
      src/grammar.rs
      src/actions.rs
    braid-earley/
      src/earley.rs
      src/forest.rs
    braid-lalr/
      src/items.rs
      src/tables.rs
      src/conflict.rs
    braid-ast/
      src/ast.rs
      src/visit.rs
    braid-incr/
      src/reparse.rs
      src/recover.rs
    braid-studio/
      src/server.rs
      src/json.rs
      src/assets.rs
  assets/
  examples/
  tests/ fuzz/ bench/
```

Rust std only. Own JSON, HTTP/SSE and UI assets.

## LOC budget (target 14–16k)

| Module | LOC |
|---|---:|
| Grammar DSL | 2,000 |
| Earley/forest | 2,200 |
| LALR/item sets/conflicts | 2,400 |
| AST/actions | 1,400 |
| Incremental/error recovery | 1,600 |
| Studio server/API | 1,200 |
| UI grammar/tree/conflicts | 2,200 |
| Tests/fuzz/bench | 1,600 |

## Milestones and commit ranges

### P0 Scaffold (commits 1–8)
Cargo workspace, test harness, README, LICENSE, Makefile, no CI, no crates.

### P1 Grammar DSL (commits 9–20)
Lexer → grammar model → terminals/nonterminals → precedence → actions → validation.

### P2 Earley (commits 21–34)
Items → chart → recognizer → parser → parse forest → ambiguity → fixtures.

### P3 LALR (commits 35–50)
First/follow → LR(0) items → LALR(1) lookaheads → tables → conflicts → parser.

### P4 AST and incremental (commits 51–64)
AST builder → visitors → JSON → incremental reparse → error recovery → tests.

### P5 Studio (commits 65–78)
HTTP/JSON/SSE → embedded assets → grammar editor → parse tree → item sets →
conflict view → ambiguity witnesses.

### P6 Hardening (commits 79–94)
100 grammars → parser agreement → malformed inputs → determinism → docs →
FINAL_REPORT.

## Testing

- 100 grammars parse fixtures and reject negative cases.
- Generated LALR parsers agree with the internal Earley recognizer.
- AST round-trips for unambiguous fixtures.
- Ambiguous grammars produce a witness parse pair.
- 1,000 malformed inputs fail cleanly.
- Incremental parse equals full parse.
- Studio Playwright: edit grammar, regenerate, parse.

## Acceptance criteria

- Build zero warnings; tests pass.
- Earley/LALR agreement and AST round-trip pass.
- Ambiguity witnesses and error recovery pass.
- Studio runs the full flow.
- No external crates; no external parser generator; no CI; no CLI-only product.

## Risks and fallbacks

- LALR conflict handling: report conflicts with item sets; do not hide them.
- Ambiguity explosion: cap forest size and report truncation.
- Incremental parsing: fall back to full reparse when the edit is outside the
  tracked range; results must remain identical.
