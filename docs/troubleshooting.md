# Troubleshooting

## The Studio says "missing token"

Open the exact URL printed by the launcher:

```text
Braid Studio: http://127.0.0.1:PORT/?token=…
```

The UI removes the token from the address bar after reading it. If you copy the
URL afterwards, it no longer contains the token. Re-run the launcher or append
the token manually. `--token HEX` is available for tests.

## The browser does not open

The OS launcher is best effort. Open the printed URL manually. On a headless
machine use `--no-open` and keep the server running, or use `--check` for a
single health probe that exits.

## "Address already in use"

Another Braid or process owns the fixed port. Use no `--port` (ephemeral) or a
different port.

## The grammar is rejected but I only see a warning

Warnings (unreachable nonterminals, non-productive rules, nullable-only rules)
do not block analysis. The Overview and Diagnostics tabs distinguish severity.
Only errors make `ok:false`.

## Earley and LALR disagree

They can disagree only when the LALR table has unresolved conflicts. Check the
Conflicts tab. Resolved precedence conflicts are fine; unresolved shift/reduce or
reduce/reduce cells make the LALR parser refuse. The agreement tests only assert
equality for clean tables.

## The LALR parser rejects input Earley accepts

Likely a non-associative operator chain or an unresolved conflict. Non-assoc
makes a chained expression an error by design. Add precedence, rewrite the
grammar, or use Earley.

## Earley reports ambiguity but my precedence should fix it

Precedence is an LALR table decision. The grammar itself remains ambiguous.
Inspect the two witness trees; if you want an unambiguous grammar, layer it into
expression/term/atom rules or rewrite the production.

## The ambiguity panel says "forest truncated"

A unit cycle, alternative cap, or depth cap stopped enumeration. Braid marks the
result truncated and does not claim completeness. Simplify the grammar or raise
limits in library code only (the Studio uses defaults). See `LIMITATIONS.md`.

## A huge grammar fails with a table error

Canonical LR(1) construction and table cells are bounded. Reduce the grammar or
split it. The error names the limit; no partial table is used.

## Incremental says "full relex"

The edit crossed a token/comment boundary, started near the beginning, or a
previous scan hit the error cap. This is the sound fallback. The result is
verified against a full scan; correctness does not depend on reuse.

## Recovery inserted `<NUMBER>`

Recovery inserts synthetic tokens for regex terminals. The token is marked
synthetic and has an empty source span. It is a repair hint, not source text.

## Diagnostic line numbers look shifted

Spans are UTF-8 byte offsets. The Studio decodes them for line/column and counts
Unicode scalar values. Combining marks and double-width glyphs are not visually
aligned. The numeric byte span is always shown too.

## Playwright cannot find a browser

The E2E test is development-only. Either run `npx playwright install chromium`
or set `BRAID_CHROMIUM` to an installed Chromium/Chrome for Testing executable.
Set `NODE_PATH` to the directory containing the `playwright` package.

## `cargo test --release` is slow

Conformance and malformed-input suites intentionally do real work. The 100
grammar families, fuzzing and browser tests are the gate; there is no CI cache.
