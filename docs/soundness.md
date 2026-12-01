# Soundness and limits

Braid prefers a reported error over a guessed parse.

## Invariants

- No `unsafe` code. The workspace forbids it.
- Malformed grammar text yields diagnostics, never a panic.
- Malformed input yields lexical errors or parse failure, never a panic.
- Parser limits are checked before growing unbounded structures.
- Unresolved LALR conflict cells are errors, not arbitrary shifts or reduces.
- Ambiguity witnesses are real distinct derivations, never synthesized.
- Incremental tokenization is verified against a full retokenization; the
  incremental wrapper falls back when the boundary check disagrees.
- Error recovery only reports a repaired tree when a complete parse exists with
  the recorded edits. It never fabricates a successful parse.

## Bounds

See `docs/architecture.md` for the full table. The important ones:

- 256 KiB input, 16,384 tokens, 32 lexical errors;
- 200,000 Earley states and 20,000 states per set;
- 5,000 canonical LR(1) states before LALR merging;
- 4 recovery edits and 8 repair parses;
- 2 MiB HTTP bodies and JSON nesting depth 64.

A limit violation is a structured error (`L001`, `L002`, `P...`, `R...`). The
Studio displays the limit and the position reached.

## Incremental parsing

Version 1 incrementally reuses the unchanged prefix and suffix of the token
stream. The parser invocation itself is a full parse. This is a deliberate,
sound fallback: a grammar-aware incremental Earley chart is future work, and a
half-invalidated chart would be worse than an honest full parse. The Studio's
"Incremental" panel reports reused tokens, relexed tokens and the edit window.

When a boundary token could have extended across the edit, Braid relexes from
the start of the first affected token. It then compares the rebuilt stream with
a full retokenization in debug and tests. If they differ, it uses the full
result. See `LIMITATIONS.md`.

## Error recovery

Recovery is best-effort and bounded:

1. Run the parser normally.
2. On failure, identify the furthest position and the expected terminal set.
3. Try deleting a token at the failure point or inserting an expected terminal.
4. Reparse. Accept the repair only if the parse now completes.
5. At most four edits and eight repair parses.

Recovered tokens inserted by recovery are marked synthetic, have empty source
spans, and are shown as such in the UI. The original input is never modified.

## What Braid does not do

- It does not execute semantic actions written by users. Actions are a small
  validated data language.
- It does not code-generate native parsers in v1.
- It does not claim incremental AST reuse.
- It does not hide conflicts, truncation or recovery.
