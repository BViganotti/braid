# Limitations

Braid prefers an explicit failure over a confident guess. This file lists every
known boundary of the v1 implementation, including deliberate fallbacks.

## Incremental parsing is token-incremental

Tokenization reuses a sound token prefix and relexes the tail. The **parser
invocation is a full parse**. A grammar-aware incremental Earley chart or AST
node reuse is not implemented. The full parse is the documented sound fallback:
a half-invalidated chart would risk wrong ambiguity and error positions.

The Studio reports reused/relexed token and byte counts and verifies the
incremental token stream against a full scan on every request. If a previous
scan hit the error-reporting cap, the session falls back to a full scan.

## Earley forest is enumerated, not fully packed

Distinct derivations are enumerated and deduplicated by production, dot, origin
and concrete children. This makes witnesses simple and deterministic, but:

- highly ambiguous grammars can hit the state or alternative limits;
- cyclic unit productions are bounded after the first cycle wrap; the forest is
  marked `truncated` and ambiguity is still reported honestly;
- ambiguity counts are the number of ambiguous spans found within the bound,
  not a mathematical count for infinite ambiguity;
- one witness pair is produced for the first ambiguous span in
  `(start, end, nonterminal)` order, not every ambiguous span;
- if the ambiguous span is not reachable from the selected root, the witness is
  the ambiguous subtree and is labeled as such.

## LALR construction

- Braid builds canonical LR(1) sets and merges states by LR(0) kernel. It does
  not implement IELR, Pager's algorithm or a canonical-LR execution mode.
- Canonical state, item, cell and export limits are fixed. Very large grammars
  return `TableError` rather than consuming unbounded memory.
- Reduce/reduce conflicts are never resolved automatically, even by rule order.
- Non-associative equal precedence produces a refused cell.
- Unresolved conflict cells are parser errors. The table is still displayed with
  all candidates so the developer can fix the grammar.
- The Studio exports at most 300 states and 300 conflicts by default; export
  truncation is labeled. The underlying table was built for the requested
  grammar and used for the parse.

## Ambiguity and precedence

Precedence declarations only affect LALR table construction and the chosen LALR
action. Earley always reports the grammar's real ambiguity. Braid does not
silently filter Earley derivations by precedence to make a grammar look
unambiguous.

## Grammar DSL

- No EBNF repetition/optional sugar, macros, imports or parameterized rules.
  Lists use explicit recursive productions.
- No lexical modes or start conditions; terminals are context-free regexes
  matched at the current position by longest match.
- The regex engine supports literals, `.`, classes, escapes, grouping,
  alternation and `* + ? {m} {m,} {m,n}` with a repeat cap of 255. It does not
  support anchors, backreferences, lookaround or Unicode property classes.
- `.` matches any character, including newline.
- Patterns are prefix-matched; an empty-matching terminal is rejected.
- Equal-length token matches are resolved by declaration order.
- Semantic actions are a sandboxed data language (`node`, `empty`, `list`,
  `text`, `pass`, `$n`, strings). There is no arbitrary user code, no code
  generation to Rust/other languages, and no parser export in v1.
- Actions may intentionally drop punctuation from the AST. The AST round-trip
  indicator reports this; it is not hidden.

## Error recovery

- Recovery is token-level. Lexical errors are diagnosed separately and are not
  repaired by inserting characters.
- At most four edits and eight candidate repairs per round are attempted, with
  a global parse-attempt budget.
- Inserted regex-terminal tokens use a visible placeholder such as `<NUMBER>`;
  they are marked synthetic with empty source spans.
- Recovery stops when no candidate improves the failure position (or shrinks the
  token stream at the same position). It may miss a repair that requires a
  non-monotonic intermediate step.
- A recovered tree is only returned after a complete parse of the repaired token
  stream. Failed recovery returns no tree.

## Input and resource limits

Fixed limits include 1 MiB grammar source, 512 terminals, 512 rules, 4,096
productions, 256 KiB input, 16,384 tokens, 32 lexical errors, 200,000 Earley
states, 20,000 states per set, 20,000 alternatives, 5,000 canonical LR(1)
states and 500,000 table cells. They are intentionally conservative and are not
configurable from the Studio UI. See `docs/architecture.md`.

## Browser and server

- The server is a minimal HTTP/1.1 loopback server: one request per connection,
  no keep-alive, no chunked request bodies, no TLS, no HTTP/2, no multipart.
- SSE is one-way and has no client-to-server events; analysis requests are
  ordinary POSTs.
- Static assets are served without a token because they contain no data. All
  API routes and examples require the token.
- On platforms without `/dev/urandom`, token generation falls back to a
  time/PID-derived value. That fallback is not a cryptographic RNG. Supported
  Unix platforms use `/dev/urandom`; Windows users should supply `--token` or
  `BRAID_TOKEN` if they require a specific secret.
- Browser auto-open is best effort (`open`, `xdg-open`, `cmd /c start`). If it
  fails, the URL is printed and the user opens it manually.
- Line/column display in the Studio decodes UTF-8 spans and counts Unicode
  scalar values. It does not account for double-width glyphs or combining
  characters when aligning diagnostics visually.
- There is no persistence: grammars and inputs live in the page. Reloading
  restores the default example, not the previous edits.

## Testing and delivery

- Playwright is a development-only external tool. It is not linked into the
  product and no browser assets are shipped. If Playwright or a Chromium build
  is unavailable, the Rust HTTP/API tests still cover the headless flow.
- There is no CI by requirement. The local gates are `cargo test`,
  `cargo test --release`, the fuzz runner, the benchmark runner and the
  Playwright script.
- Benchmarks are wall-clock measurements on one machine and are not claims
  about other hardware.
- There is no database, CRDT, crash analysis, observability pipeline, terminal
  UI or standalone command-line parser product.
