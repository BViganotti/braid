# Terminal patterns

Braid's grammar DSL uses slash-delimited patterns:

```braid
%token NUMBER /[0-9]+(\.[0-9]+)?/
%ignore WS /[ \t\r\n]+/
```

This is a small regular-expression implementation designed for token prefixes,
not a general text-search engine.

## Syntax

| Form | Meaning |
|---|---|
| `abc` | literal characters |
| `.` | any single character, including newline |
| `[a-z]` | character class |
| `[^0-9]` | negated class |
| `[a\-z]` | escaped `-` inside a class |
| `a\|b` | alternation |
| `(...)` | grouping |
| `a*` `a+` `a?` | zero-or-more, one-or-more, optional |
| `a{m}` | exactly `m` |
| `a{m,}` | at least `m` |
| `a{m,n}` | between `m` and `n` |

Escapes: `\n \r \t \f \v \0 \\ \. \* \+ \? \| \( \) \[ \] \{ \} \- \^ \d \w
\s \D \W \S \xHH`.

`\d` is `[0-9]`, `\w` is `[A-Za-z0-9_]`, `\s` is tab through carriage return
plus space.

Repeats are capped at 255. Patterns are capped at 8 KiB and 10,000 AST nodes;
compiled NFAs are capped at 20,000 states. Exceeding a bound is a `G317`
diagnostic.

## Matching semantics

A terminal pattern is matched as a **prefix** at a specific input offset. There
are no anchors and no lookaround. `Regex::match_end(chars, start)` returns the
largest end offset for a match beginning exactly at `start`.

```rust
let re = Regex::compile("[a-z]+").unwrap();
assert_eq!(re.match_end(&['a', 'b', 'c', '1'], 0), Some(3));
assert!(re.matches_full("abc"));
```

- A pattern can match the empty string (for example `a*`), but a declared
  terminal that is nullable is rejected by grammar validation (`G203`) because
  it would loop the scanner.
- `.` includes newline. Whitespace skipping must be explicit through `%ignore`.
- Character offsets are in Unicode scalar values internally; the scanner converts
  them to UTF-8 byte spans for tokens and diagnostics.
- Invalid syntax, reversed ranges, unclosed groups/classes and oversized repeats
  are compile errors, never panics.

## Scanner interaction

At each input position the scanner:

1. repeatedly consumes the longest ignored-terminal match;
2. selects the longest significant-terminal match;
3. breaks equal-length ties by terminal declaration order;
4. records an `L003` lexical error and advances one character if nothing matches.

This means a keyword declared before an identifier pattern wins on a tie:

```braid
%token IF "if"
%token ID /[a-z]+/
```

`if` is `IF`; `iffy` is `ID` because it is longer.

## Implementation

Patterns are parsed to a small AST and compiled to a Thompson epsilon-NFA.
Matching simulates a set of NFA states, so there is no catastrophic
backtracking. Each start-position simulation is `O(input * states)`; the scanner
tries each terminal at each position, bounded by the 256 KiB input cap and
token cap.

The independent reference matcher in
`crates/braid-tests/tests/regex_reference.rs` cross-checks the NFA against a
simple backtracking enumerator over finite alphabets. That reference is test
code, never part of the product.
