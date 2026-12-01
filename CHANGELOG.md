# Changelog

All notable changes to Braid are recorded here. The project is built one
vertical slice per commit; this file groups those slices.

## [Unreleased]

### P0 — Scaffold
- Cargo workspace, licensing, Makefile, formatting rules and README.
- Span/diagnostic foundations.
- Grammar DSL lexer and bounded regular-expression engine.

### P1 — Grammar DSL
- Grammar model, symbols, precedence, actions and validation.
- Terminal scanner with longest-match tokenization and bounded limits.

### P2 — Earley
- Chart recognizer with nullable-safe completion.
- Derivation forest, ambiguity detection and witness pairs.

### P3 — LALR(1)
- FIRST/FOLLOW, LR(0)/LR(1) item sets, LALR merge.
- Precedence-aware tables, conflicts and deterministic parser.

### P4 — AST and incremental
- Action evaluation, visitors, JSON export, text round-trip.
- Incremental tokenization and error recovery.

### P5 — Studio
- Loopback HTTP/SSE server with capability token.
- Embedded grammar editor, parse tree, item sets, conflicts, ambiguity views.

### P6 — Hardening
- 100-grammar conformance, parser agreement, fuzz, determinism.
- Documentation, measured benchmarks and final report.
