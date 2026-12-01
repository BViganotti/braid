# Incremental tokenization and recovery

## Why only tokenization is incremental

An Earley chart is indexed by positions and items. An edit shifts every later
position and can invalidate completions whose spans cross the edit, including
lookahead propagation. A half-updated chart can produce wrong ambiguity or
expected sets. Version 1 therefore reuses tokens, then runs a full parse.

The Studio labels this precisely. It does not claim incremental AST reuse.

## Sound restart boundary

Let `p` be the end of the common byte prefix between old and new input. Braid
chooses `s` as the latest start of any old token or ignored span whose start is
less than `p`. It reuses old tokens whose span ends at or before `s`, then scans
`new[s..]`.

Why this is sound:

- Bytes before `p` are identical.
- A terminal regex can span arbitrary characters, so the token immediately
  before `p` might extend into the changed suffix. Restarting at that token's
  start avoids that.
- Ignored terminals (whitespace and comments) can also span the edit. Restarting
  at the latest ignored-span start avoids assuming we are inside a comment.
- The scanner has no lexical modes and always matches at the current position
  using only forward text. Running it at a token/ignore boundary therefore
  makes the same decisions it made in the full scan.
- If the previous scan hit the lexical error cap (`L004`) or ignored-span
  record cap, Braid cannot trust its own boundary history and does a full scan.

UTF-8 boundaries are respected: the common prefix is backed down to a scalar
boundary, and all spans remain byte-accurate.

## Error merging

Old prefix errors are kept; tail errors are shifted and appended. Because each
scan has its own error budget, the merged list is capped at the configured
maximum and a single `L004` is appended if more errors existed. Tests compare
the count and token stream with a full scan.

## Caching

`IncrementalDocument` caches the last Earley outcome. If the input is unchanged,
it returns the previous tree/ambiguity without reparsing. Any change triggers a
full parse and replaces the cache. A document exposes full-parse and update
counters for tests and diagnostics.

## Recovery

Recovery runs only after an Earley failure. It operates on the token stream:

1. parse and get the furthest failure and expected terminals;
2. generate candidates: delete the token at the failure point, delete the
   previous token, or insert an expected terminal;
3. try candidates in deterministic order;
4. accept the first candidate that parses completely;
5. otherwise advance to the candidate with the greatest furthest position,
   preferring a shorter token stream on ties;
6. stop after four edits, eight candidates per round, or forty parse attempts.

Inserted tokens are marked synthetic and have an empty source span. Regex
terminals use a visible placeholder such as `<NUMBER>`. The original token
vector is never mutated. A failure returns `R020` and no tree.

This is best-effort, not grammar-based recovery with synchronization sets. A
repair that needs a non-monotonic intermediate step can be missed. See
`LIMITATIONS.md`.
