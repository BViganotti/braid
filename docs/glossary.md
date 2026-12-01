# Glossary

- **Grammar** — a set of terminal declarations, precedence lines and productions
  in the Braid DSL, resolved to dense indices.
- **Terminal** — a token matched by exact text or a bounded regex. Terminals can
  be significant or ignored.
- **Nonterminal** — a rule name with one or more productions.
- **Production** — `lhs : rhs => action`, with a precedence and source span.
- **Nullable** — can derive the empty string.
- **Productive** — can derive some finite terminal string.
- **Reachable** — appears in the derivation graph from the start symbol.
- **FIRST** — terminals that can begin a derivation of a symbol or suffix.
- **FOLLOW** — terminals (and `$`) that can follow a nonterminal.
- **Chart** — Earley state sets indexed by input position.
- **Item** — a production plus a dot position (and lookahead in LR(1)).
- **Kernel** — the dot-nonzero items (plus augmented start) that define an LR
  state. LALR merges states sharing a kernel.
- **Closure** — items added because the dot precedes a nonterminal.
- **LALR(1)** — an LR(1) table obtained by merging canonical LR(1) states with the
  same LR(0) kernel.
- **Conflict** — a table cell with multiple candidates after candidates are
  collected. Precedence may resolve shift/reduce; reduce/reduce is never
  auto-resolved.
- **Derivation** — a concrete production application with children and a token
  span.
- **Forest** — Braid's map from `(nonterminal, start, end)` to the distinct
  derivations found. It is enumerated within bounds, not a shared packed graph.
- **Ambiguity witness** — two concrete parse trees for the same token sequence,
  differing at an ambiguous span.
- **Truncated** — a bound or unit cycle prevented exploring every derivation;
  ambiguity results are partial and labeled as such.
- **AST** — the tree produced by evaluating sandboxed semantic actions over a
  concrete parse tree.
- **Action** — a small data expression (`node`, `empty`, `list`, `text`, `pass`,
  `$n`, strings). It is not executable user code.
- **Round-trip** — concatenating AST token leaves equals the significant token
  stream. Actions can intentionally drop punctuation; the flag is honest.
- **Incremental tokenization** — reuse of an unchanged token prefix from a sound
  restart boundary, then scanning the tail.
- **Full-parse fallback** — the parser runs fully after any input change. The
  cache is reused only when the input is byte-identical.
- **Recovery** — bounded insert/delete repairs accepted only when the repaired
  token stream fully parses.
- **Span** — a half-open UTF-8 byte range `start..end`.
- **Limit** — a fixed resource bound. Exceeding it returns a structured error,
  never a partial success.
- **Capability token** — the random secret required by Studio API routes.
