# Diagnostic code catalogue

Diagnostics are stable enough to test and to explain in the Studio. Grammar
codes begin with `G`, lexical with `L`, recovery with `R`. The earley and LALR
table errors are structured Rust enums (`LimitKind`, `TableError`, `LalrError`)
and are rendered in the report rather than assigned string codes.

Span offsets are UTF-8 byte offsets. The Studio converts them to line/column for
display.

## Grammar DSL lexing (`G0xx`)

| Code | Severity | Meaning |
|---|---|---|
| G001 | error | grammar source exceeds 1 MiB |
| G002 | error | expected directive name after `%` |
| G003 | error | expected `=>` after `=` |
| G004 | error | unexpected character |
| G005 | error | block comments nest too deeply |
| G006 | error | unterminated block comment |
| G007 | error | unsupported string escape |
| G008 | error | unterminated string literal |
| G009 | error | raw newline inside a string |
| G010 | error | string literal exceeds 4,096 bytes |
| G011 | error | comment was not skipped before dispatch |
| G012 | error | unterminated `/pattern/` |
| G013 | error | raw newline inside a pattern |
| G014 | error | pattern exceeds 8,192 bytes |

## Actions (`G1xx`)

| Code | Severity | Meaning |
|---|---|---|
| G100 | error | action nesting exceeds 32 |
| G101 | error | `$0` used (children are 1-based) |
| G102 | error | expected a child number after `$` |
| G103 | error | missing `(` after an action builder |
| G104 | error | more than 64 arguments |
| G105 | error | expected `,` or `)` in an action |
| G106 | error | expected an action expression |
| G107 | error | action nesting exceeds the validator limit |
| G108 | error | `$n` outside the production RHS |
| G109 | error | `node`/`empty` missing a kind |
| G110 | error | node kind is not a string literal |
| G111 | error | `empty` takes only a kind |
| G112 | error | `text` takes exactly one child |
| G113 | error | `text($n)` refers to a nonterminal |
| G114 | error | `text` argument is not a token reference |
| G115 | error | `pass` takes exactly one expression |
| G116 | error | unknown action builder |

## Grammar validation (`G2xx`, `G3xx`)

| Code | Severity | Meaning |
|---|---|---|
| G200 | error | grammar has no rules |
| G201 | error | start symbol is not a nonterminal |
| G202 | error | grammar has no productions |
| G203 | error | terminal can match the empty string |
| G204 | error | start symbol cannot derive a finite token string |
| G205 | warning | nonterminal unreachable from start |
| G206 | warning | nonterminal cannot derive a finite token string |
| G207 | error | production consumes an ignored terminal |
| G208 | warning | production references an unreachable nonterminal |
| G209 | warning | nonterminal can only derive the empty string |
| G299 | error | diagnostic budget exhausted; remaining input unchecked |
| G300 | error | undefined RHS symbol |
| G301 | error | grammar contains no rules |
| G302 | error | grammar contains no nonterminal rules |
| G304 | error | name is both terminal and nonterminal |
| G310 | error | empty grammar name |
| G311 | error | expected grammar name |
| G312 | error | expected directive or rule |
| G313 | error | unknown directive |
| G314 | error | expected nonterminal after `%start` |
| G315 | error | duplicate `%start` |
| G316 | error | expected terminal name after `%token`/`%ignore` |
| G317 | error | invalid terminal pattern |
| G318 | error | expected string/pattern for terminal |
| G319 | error | more than 512 terminals |
| G320 | error | precedence directive without terminals |
| G321 | error | expected `:` after rule name |
| G322 | error | more than 512 rules |
| G323 | error | more than 4,096 productions |
| G324 | error | missing `;` after rule |
| G325 | error | expected `|`, `;` or `%` in a rule |
| G326 | error | more than one action on an alternative |
| G327 | error | expected action after `=>` |
| G328 | error | expected terminal after `%prec` |
| G329 | error | unexpected directive in a production |
| G330 | error | unexpected token in a production |
| G331 | error | duplicate terminal name |
| G332 | error | duplicate literal terminal pattern |
| G333 | error | terminal assigned precedence twice |
| G334 | error | precedence references unknown terminal |
| G335 | error | `%prec` terminal has no precedence level |
| G336 | error | `%prec` references unknown terminal |
| G337 | error | `%start` names unknown nonterminal |

## Lexical (`L0xx`)

| Code | Severity | Meaning |
|---|---|---|
| L001 | error | input exceeds the byte limit; scanning stopped |
| L002 | error | token count exceeds the token limit |
| L003 | error | unexpected input character |
| L004 | error | more than the configured lexical errors; reporting capped |

## Recovery (`R0xx`)

| Code | Severity | Meaning |
|---|---|---|
| R001 | warning | a candidate repair could not be evaluated |
| R010 | warning | applied edit (insertion or deletion) |
| R020 | error | could not recover, with the last failure description |
| R021 | info | recovered with one or more edits |

## Parser and table errors

- `EarleyError::NoParse(FailureInfo)` — furthest token, expected terminal and
  nonterminal indices, end-of-input flag.
- `EarleyError::Limit { kind, at, states }` — token, chart-state, per-set,
  alternative, tree-node or tree-depth limit.
- `EarleyError::InvalidToken` — a token references a terminal outside the
  grammar.
- `EarleyError::Materialize` — tree construction exceeded its budget.
- `TableError::TooManyStates`, `TooManyItems`, `TooManyCells` — bounded LALR
  construction failure.
- `LalrError::Unexpected` — furthest token, state, expected terminals.
- `LalrError::Conflict` — the parser refused an unresolved cell.
- `LalrError::Limit` — step or consecutive-reduction budget.
- `LalrError::TableMismatch` — table built for a different grammar shape.

The Studio renders all of these with the same severity and span treatment as
string-coded diagnostics.
