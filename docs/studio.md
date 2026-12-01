# The Braid Studio

Braid ships one user-facing surface: a local browser workbench served on
`127.0.0.1`. There is no TUI and no command prompt.

![Braid Studio](braid-studio.png)

## Launch

```sh
cargo run --release -p braid-studio
```

The launcher:

1. binds an ephemeral port on `127.0.0.1` (or `--port N`);
2. generates a 128-bit capability token from `/dev/urandom`;
3. prints `http://127.0.0.1:PORT/?token=…` and opens the default browser;
4. serves until the process exits.

Flags:

```text
--port N       fixed port instead of an ephemeral one
--no-open      do not launch a browser
--token HEX    dev/test token (at least 8 hex characters)
--help
```

Environment equivalents: `BRAID_PORT`, `BRAID_TOKEN`, `BRAID_NO_OPEN=1`.

## Security model

- The listener binds `127.0.0.1`, never `0.0.0.0`.
- Every `/api/*` route except `/api/health` requires the capability token in
  `X-Braid-Token` or the `token` query parameter (SSE uses the query because
  EventSource cannot set headers).
- Responses set `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`,
  `Referrer-Policy: no-referrer` and a same-origin Content Security Policy.
- There are no third-party scripts, fonts, images or styles. The HTML, CSS and
  JavaScript are compiled into the binary with `include_str!`.
- Request headers, lines, counts, bodies and JSON nesting are bounded.
- The UI strips the token from the address bar after reading it.

## Layout

- **Grammar** editor, with an example picker and byte/line counters.
- **Input** editor.
- **Analyze** (`Ctrl/Cmd+Enter`) runs the complete pipeline.
- Ten result tabs:
  - **Overview** — grammar summary, productions, terminals, timings and
    pipeline status.
  - **Tokens** — the exact token stream with byte spans and lexical errors.
  - **Parse tree** — Earley's first derivation and the LALR tree, with spans.
  - **AST** — action-evaluated tree, node/depth/leaf counts, token
    round-trip status and raw JSON.
  - **LALR items** — canonical LR(1) count, merged LALR states, kernels,
    items with lookaheads, transitions and ACTION summaries.
  - **Conflicts** — every shift/reduce or reduce/reduce cell, including
    precedence-resolved cells. Unresolved cells are marked.
  - **Ambiguity** — Earley ambiguity count, truncation status and two concrete
    witness trees for one ambiguous span.
  - **Recovery** — bounded edits, synthetic tokens, diagnostics and the
    recovered tree, only when a complete repaired parse exists.
  - **Incremental** — reused/relexed token and byte counts, verified against a
    full scan on every request.
  - **Diagnostics** — grammar, lexer, parser, LALR and recovery messages with
    line/column positions.

The toolbar can **Export** the last full analysis as `braid-analysis.json`. The
AST tab can download the current AST as `braid-ast.json`. Both use a local Blob
and never contact a network. The bottom event bar is a real Server-Sent Events
stream. Every analysis
broadcasts a compact summary; the stream also sends heartbeats and a shutdown
event when the server exits.

## What is computed where

Everything is computed on the local server by `braid-grammar`,
`braid-earley`, `braid-lalr`, `braid-ast` and `braid-incr`. The JavaScript
only renders the report. There are no demo fixtures or precomputed parse
results in the browser code.

The Studio's timing panel is per-request wall-clock metadata. It is excluded
from determinism tests and is not a benchmark. Use `braid-bench` for measured
benchmarks.

## Keyboard and accessibility

- `Ctrl+Enter` / `Cmd+Enter`: analyze.
- Tabs are real buttons with `aria-selected`; panels use `aria-live`.
- All dynamic content is created with `textContent`/DOM nodes, never injected
  as HTML.
- The layout is responsive down to narrow windows; the event log stays at the
  bottom.

## Failure behavior

A malformed grammar still returns partial grammar information and diagnostics,
so the developer can see how far resolution got. A parse failure shows the
furthest token and expected terminals. A failed recovery is never rendered as
a tree. If the server stops, the event stream reports the disconnect and the
UI shows an explicit analysis error.
