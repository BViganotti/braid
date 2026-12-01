# Resource limits

Every limit is a hard bound with a structured failure. Exceeding one is never
silently ignored.

## Grammar

| Resource | Limit | Failure |
|---|---:|---|
| Source bytes | 1 MiB | `G001` |
| DSL line/lexeme scratch | comment depth 16 | `G005` |
| String literal | 4,096 bytes | `G010` |
| Pattern source | 8,192 bytes | `G014` |
| Regex AST nodes | 10,000 | `G317` |
| Regex repeat | 255 | `G317` |
| Compiled NFA states | 20,000 | `G317` |
| Terminals | 512 | `G319` |
| Rules | 512 | `G322` |
| Productions | 4,096 | `G323` |
| Action nesting | 32 | `G100` / `G107` |
| Action arguments | 64 | `G104` |
| Diagnostic messages | 100 | `G299` |

## Input and scanning

| Resource | Default | Failure |
|---|---:|---|
| Input bytes | 256 KiB | `L001` |
| Tokens | 16,384 | `L002` |
| Lexical errors recorded | 32 | `L003` then `L004` cap marker |
| Ignored-span record | 65,536 | incremental session falls back to a full scan |
| Token text | derived from terminal match; input-bounded | — |
| Unicode | valid UTF-8 input required by Rust `&str`; spans are byte offsets | — |

## Earley

| Resource | Default | Failure |
|---|---:|---|
| Tokens accepted by parser | 16,384 | `EarleyError::Limit { kind: Tokens }` |
| Chart states | 200,000 | `Limit { kind: States }` |
| States per set | 20,000 | `Limit { kind: SetStates }` |
| Alternatives per forest node | 20,000 | truncation/limit reporting |
| Materialized tree nodes | 400,000 | `Materialize` error |
| Tree/derivation depth | 1,024 | `Limit { kind: TreeDepth }` |
| Ambiguity witness materialization | same node/depth limits | witness omitted with a note |

Cyclic unit productions stop after one cycle wrap and mark the forest
`truncated`; ambiguity is still reported because a skipped derivation proves it.

## LALR(1)

| Resource | Default | Failure |
|---|---:|---|
| Canonical LR(1) states | 5,000 | `TableError::TooManyStates` |
| Items per closure | 20,000 | `TableError::TooManyItems` |
| Table cells | 500,000 | `TableError::TooManyCells` |
| Parser steps | 1,000,000 | `LalrError::Limit` |
| Consecutive reductions | 50,000 | `LalrError::Limit` |
| Browser state export | 300 | `states_truncated` (table still full) |
| Browser conflict export | 300 | `conflicts_truncated` (table still full) |

## AST

| Resource | Default | Failure |
|---|---:|---|
| Values/nodes | 400,000 | `AstError::Limit` |
| Nesting | 2,048 | `AstError::Limit` |
| JSON depth guard | 4,096 | `<error>` node in JSON output |
| JSON string | 1 MiB when parsing | `JsonError` |

## Incremental and recovery

| Resource | Default | Failure |
|---|---:|---|
| Incremental tokens | same scanner defaults | truncation flag + `L002` |
| Recovery edits | 4 | `R020`, no tree |
| Candidates per round | 8 | stop and report |
| Parse attempts | 40 | `R020`, no tree |

## HTTP/SSE

| Resource | Limit | Failure |
|---|---:|---|
| Header bytes | 64 KiB | `413` |
| Header line | 8 KiB | `413` |
| Header count | 100 | `413` |
| Request body | 2 MiB | `413` |
| JSON nesting | 64 | `400` |
| JSON string | 1 MiB | `400` |
| SSE subscribers | 32 | oldest subscriber dropped |
| SSE heartbeat | 15 s | connection close on write error |
| Read/write timeout | 8 s | connection closed with an error response where possible |

## CLI/tooling

- Fuzz iterations are caller-selected; the default binary runs 2,000, the
  documented campaign uses 20,000.
- Bench iterations are fixed per workload and can be reduced with `--quick`.
- There is no unbounded loop that accepts more work after a bound is hit.
