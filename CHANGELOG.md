# Changelog

All notable changes to Braid. The project is built one vertical slice per
commit; this file groups those slices.

## [0.1.0] — initial workbench

### Scaffold
- Cargo workspace with zero external crates; `unsafe` forbidden by workspace
  lints.
- MIT license, README, Makefile, rustfmt configuration, changelog.
- Byte spans, line/column mapping and structured diagnostics with stable codes.

### Grammar DSL
- DSL lexer with byte spans, strings, patterns, directives, nested block
  comments and bounded error recovery.
- Mini regex engine compiled to an epsilon-NFA with longest-prefix matching,
  classes, escapes, alternation, grouping and bounded repeats.
- Grammar resolver: terminals, implicit literals, nonterminals, productions,
  precedence levels, `%prec`, reachability, productivity, nullability and
  duplicate-name validation.
- Sandboxed action expression parser and validator (`node`, `empty`, `list`,
  `text`, `pass`, `$n`, strings).
- Bounded terminal scanner with ignored terminals, UTF-8 spans, token/input/
  error limits and deterministic tie-breaking.
- Five embedded examples: JSON, calculator, mini language, lists, dangling else.

### Earley
- Predictor/scanner/completer chart with nullable-safe completion and concrete
  child deduplication.
- Derivation forest keyed by `(nonterminal, start, end)`.
- Ambiguity scan with full or subtree witness pairs built from two real
  derivations.
- Cycle guards, forest truncation reporting and resource limits.
- Branch spans end at the last token, matching LALR spans.

### LALR(1)
- Nullable, FIRST and FOLLOW fixed points.
- LR(0)/LR(1) items, augmented production helpers, canonical LR(1) BFS and
  LALR kernel merge.
- Precedence-aware ACTION/GOTO construction with every conflict retained.
- Deterministic parser that refuses unresolved cells.
- Classic LALR-not-SLR grammar and dangling-else conflict tests.

### AST and incremental
- Action evaluation with named nodes, lists, text leaves and pass-through.
- Visitors, node/depth/leaf queries, deterministic JSON export and token
  reconstruction.
- Incremental tokenization with sound restart backoff for arbitrary regex
  terminals, full-scan verification and cached parse reuse when unchanged.
- Bounded token-level error recovery that only accepts a repair backed by a
  complete parse.

### Studio
- Own JSON parser/writer with nesting and size bounds.
- Hand-written HTTP/1.1 parser and secure response writer.
- Loopback server with capability-token authentication, static assets, SSE
  event stream, examples API, analysis API and incremental API.
- Original HTML/CSS/JS Studio: grammar and input editors, overview, tokens,
  Earley/LALR trees, AST + raw JSON, item sets, conflicts, ambiguity witnesses,
  recovery edits, incremental stats and diagnostics.
- Browser-opening launcher with `--port`, `--token`, `--no-open`; no terminal
  interaction.

### Conformance and hardening
- Exact 100-grammar suite in five families with positives and negatives.
- Earley/LALR agreement on clean tables and identical ASTs for unambiguous
  grammars.
- AST/JSON/text round-trip checks.
- 1,000 malformed inputs and 1,000 malformed grammar strings.
- Deterministic analysis/table/tree/AST tests.
- Resource-limit tests across grammar, lexer, Earley, LALR, AST and recovery.
- Recovery truthfulness tests.
- Headless Studio protocol, auth, concurrency and SSE tests.
- Deterministic fuzzing over grammars, inputs, recovery and incremental edits.
- Measured release benchmarks.
- Playwright end-to-end Studio test with no external requests allowed.

### Final verification

- Release build: zero warnings.
- Debug and release tests: 335 passed, 0 failed.
- Coverage: 89.96% lines, 90.13% functions, 88.95% regions.
- Fuzz: 20,000 deterministic iterations, no panic.
- Playwright: full Studio flow passed, including report/AST downloads and
  ambiguity, conflict, recovery and incremental views; no external requests.
- Conformance: 100 grammars, 1,000 malformed inputs, 1,000 malformed grammar
  strings.
- Repository: <https://github.com/BViganotti/braid>.

### Fixes found by the gates
- Prevent infinite recursion in FIRST on cyclic grammars.
- Bound unary derivation cycles without hiding ambiguity.
- Mark ambiguity when a skipped derivation proves it exists.
- Match Earley branch spans to LALR byte spans.
- Cap merged incremental lexical errors and fall back when a prior scan
  overflowed its error budget.
- Make accepted loopback sockets blocking before parsing HTTP.
- Compute Studio diagnostic positions from UTF-8 byte spans.
