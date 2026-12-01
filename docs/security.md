# Security model

Braid is a local developer tool that parses untrusted grammar and input text.
It has no network client, no database, no filesystem API exposed to the browser,
and no external dependencies.

## Trust boundaries

- **The browser page** is compiled into the binary and served by the same
  process. It is trusted code.
- **Grammar and input text** are untrusted. They are parsed by bounded code and
  never executed.
- **HTTP requests** are untrusted even on loopback. They are bounded and
  authenticated.
- **The operating system's browser launcher** is invoked with a URL constructed
  from `127.0.0.1`, an assigned port and a hex token. No user text is passed to
  the command.

## Authentication

- A 128-bit token is generated from `/dev/urandom` on Unix.
- Every `/api/*` endpoint except `/api/health` requires `X-Braid-Token` or the
  `token` query parameter.
- The comparison is length-checked and byte-wise constant-time.
- Static assets and the health endpoint are public because they contain no data
  and no secrets.
- The UI removes the token from the address bar with `history.replaceState`.
- The token is never included in analysis reports, diagnostics, logs or error
  responses. Tests assert this for unauthorized responses and oversized bodies.

The fallback token generator for platforms without `/dev/urandom` is
time/PID-based and is not cryptographic. Use `--token`/`BRAID_TOKEN` there. See
`LIMITATIONS.md`.

## Browser security

- Listener is `127.0.0.1` only; the OS refuses non-loopback connections.
- Responses send `X-Content-Type-Options: nosniff`, `Referrer-Policy:
  no-referrer`, `Cache-Control: no-store` and a same-origin CSP:
  `default-src 'self'; img-src 'self' data:; style-src 'self'; script-src
  'self'`.
- The UI has no inline scripts or styles, no remote fonts/images, no CDN and no
  eval.
- Dynamic content is built with DOM nodes and `textContent`. User-controlled
  strings are never assigned to `innerHTML`.
- AST JSON is rendered in `<pre>` text, not parsed as HTML.
- The E2E test fails if the page makes an external request or logs a page or
  console error.
- CSRF is mitigated by the custom token header/query, same-origin policy and
  loopback binding; the token is not stored in a cookie.

## Denial-of-service bounds

| Layer | Bound |
|---|---|
| HTTP header bytes / line / count | 64 KiB / 8 KiB / 100 |
| HTTP body | 2 MiB |
| JSON depth / string | 64 / 1 MiB |
| Grammar source | 1 MiB |
| Grammar terminals / rules / productions | 512 / 512 / 4,096 |
| Input | 256 KiB |
| Tokens / lexical errors | 16,384 / 32 |
| Earley states / per set / alternatives | 200,000 / 20,000 / 20,000 |
| Parse tree nodes / depth | 400,000 / 1,024 |
| Canonical LR(1) states / table cells | 5,000 / 500,000 |
| Recovery edits / attempts | 4 / 40 |
| SSE subscribers | 32 |

Chunked request bodies are rejected. A request that ends before the blank
header line is rejected. Oversized bodies are rejected from the header before
the body is read into memory. Analysis responses are built from bounded models;
state/conflict exports are additionally capped for the browser.

## Parser safety

- No `unsafe` code (workspace lint `unsafe_code = "forbid"`).
- No external crates or vendored code.
- Malformed grammar and input tests, deterministic fuzzing, and 1,000 malformed
  corpus cases run in the test gate.
- Parser limits return structured errors; they never return a partial parse as
  complete.
- Recovery only reports a tree after a genuine parse of the repaired token
  stream.
- Cyclic unit derivations are bounded and reported as truncated ambiguity.
- LALR conflict cells are refused, not guessed.
- Deep nesting is capped before recursive materialization can exhaust the stack.

## Reporting a problem

This is a local tool, not a hosted service. If you find a security issue, open
an issue in the public repository with a minimal grammar/input and the observed
behavior. Do not include secrets from your environment. There is no bug bounty
or private security team.
