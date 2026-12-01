# Studio HTTP API

The API exists for the embedded Studio and for headless testing. It is not a
public network service: the listener binds loopback only and expects the
capability token.

## Authentication

All `/api/*` endpoints except `/api/health` require the token:

```http
X-Braid-Token: <token>
```

or, for `EventSource`:

```text
GET /api/events?token=<token>
```

A missing or wrong token returns `401` with a JSON error body.

## Limits

| Item | Limit |
|---|---:|
| Request body | 2 MiB |
| Grammar source | 1 MiB |
| Input source | 256 KiB |
| Header bytes | 64 KiB |
| Header line | 8 KiB |
| Headers | 100 |
| JSON nesting | 64 |
| Chunked bodies | rejected (`400`) |

All responses are `Connection: close`.

## `GET /api/health`

No token required.

```json
{"ok":true,"name":"Braid","version":"0.1.0"}
```

## `GET /api/examples`

Returns the five embedded examples:

```json
{
  "ok": true,
  "examples": [
    {
      "id": "json",
      "title": "JSON",
      "description": "…",
      "grammar": "grammar Json; …",
      "input": "{…}"
    }
  ]
}
```

## `POST /api/analyze`

Request:

```json
{
  "grammar": "grammar Calc; %token N /[0-9]+/ …",
  "input": "1 + 2",
  "include_recovery": true
}
```

`grammar` and `input` are required strings. `include_recovery` is optional and
defaults to true.

The response is always `200` when the request shape is valid, even if the
grammar is invalid. Inspect `ok` and the phase-specific fields.

Top-level keys:

| Key | Meaning |
|---|---|
| `ok` | Grammar and lexer are error-free |
| `phase` | `grammar` for early grammar failure, else `analysis` |
| `grammar` | Resolved grammar, terminals, productions, diagnostics |
| `input` | Byte length, truncation, tokens, lexical diagnostics |
| `earley` | Acceptance, tree, stats, ambiguity report/witness, error |
| `lalr` | Table build, states, conflicts, parse result, error |
| `ast` | Action-built AST, counts, round-trip status, strategy |
| `recovery` | Bounded edits, diagnostics, recovered tree/AST |
| `timings` | Per-phase wall-clock metadata |
| `summary` | Compact booleans/counters used by the event stream |

Grammar diagnostics carry stable codes and byte spans. Parse errors carry the
furthest token, expected terminals, expected nonterminals and a description.

LALR states export up to 300 states and conflicts export up to 300 entries by
default; `states_truncated` / `conflicts_truncated` mark export truncation.
The table itself is still built and executed in full within its own limits.

### Error responses

- `400` — malformed HTTP body, invalid JSON, missing fields
- `401` — missing/wrong token
- `413` — body, grammar or input over the limit
- `405` — method not allowed

```json
{"ok":false,"error":"missing string field `grammar`"}
```

## `POST /api/incremental`

Request:

```json
{
  "grammar": "…",
  "previous_input": "{\"a\": 1}",
  "input": "{\"a\": 12}"
}
```

Runs incremental tokenization and compares the result with a full scan in the
same request. Response:

```json
{
  "ok": true,
  "matches_full": true,
  "stats": {
    "old_bytes": 8,
    "new_bytes": 9,
    "prefix_bytes": 7,
    "relexed_bytes": 2,
    "reused_prefix_tokens": 3,
    "reused_suffix_tokens": 0,
    "relexed_tokens": 2,
    "full_relex": false,
    "changed": true,
    "truncated": false
  },
  "token_count": 5,
  "lex_error_count": 0
}
```

If the grammar is invalid, the response has `ok:false` and grammar
diagnostics, still with status `200`.

## `GET /api/events`

Server-Sent Events. Requires a token. Events:

```text
event: hello
data: {"ok":true,"type":"hello"}
```

```text
event: log
data: {"type":"analysis","summary":{…}}
```

```text
: ping
```

A final `event: shutdown` is sent when the server drops its event bus. Heartbeats
every 15 seconds keep intermediaries from closing idle streams.

## Other routes

| Route | Response |
|---|---|
| `GET /` / `/index.html` | embedded Studio HTML |
| `GET /app.js` | embedded UI JavaScript |
| `GET /style.css` | embedded UI CSS |
| `GET /favicon.ico` | `204 No Content` |
| other | `404` JSON error |

Static assets are unauthenticated because they contain no data, secrets or
dynamic content. All analysis and examples require the token.
