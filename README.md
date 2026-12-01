# Braid

Braid is a local browser parser-generator and grammar workbench. You write a
grammar in a small EBNF-like DSL, paste an input, and Braid builds an Earley
parser and an LALR(1) parser from the same grammar. You can inspect the token
stream, the parse forest, an ambiguity witness, LALR item sets and conflicts,
the generated AST and recovery diagnostics — all in a local Studio served on
`127.0.0.1`.

Braid is a developer tool. It is not a database, a CRDT, a crash analyzer, an
observability product, or a CLI.

## Status

This repository is built as a one-shot implementation of `PLAN.md`. See
`FINAL_REPORT.md` for the measured state, `LIMITATIONS.md` for honest gaps and
`CHANGELOG.md` for the slice-by-slice history.

## Quick start

```sh
cargo run --release -p braid-studio
```

The launcher binds a loopback HTTP server, generates a random capability token,
prints the URL and opens your default browser. There is no terminal prompt.

Studio flow:

1. Pick or edit a grammar in the left editor (examples: JSON, expression
   calculator, mini language, ambiguous list grammar).
2. Edit the input.
3. Press **Analyze** (or `Cmd/Ctrl+Enter`).
4. Inspect tokens, parse tree, AST, LALR item sets, conflicts, ambiguity
   witnesses, incremental stats and error recovery in the tabs.

Everything is computed locally. The UI is original HTML, CSS and JavaScript
compiled into the binary with `include_str!`. No CDN, no web fonts, no runtime
downloads, no external parser library.

## Workspace

| Crate | Responsibility |
|---|---|
| `braid-grammar` | Grammar DSL lexer/parser, symbols, precedence, semantic actions, terminal regex engine, bounded scanner |
| `braid-earley` | Earley recognizer/parser, packed derivation forest, ambiguity witnesses |
| `braid-lalr` | FIRST/FOLLOW, LR(0)/LR(1) item sets, LALR(1) merge, tables, conflict resolution and reporting, parser |
| `braid-ast` | Generic AST, action evaluation, visitors, JSON export, text round-trip |
| `braid-incr` | Incremental tokenization, edit tracking, sound full-parse fallback, error recovery |
| `braid-studio` | Loopback HTTP/SSE server, own JSON, embedded Studio assets, launcher |
| `braid-tests` | Conformance suite: 100 grammars, parser agreement, determinism |
| `braid-fuzz` | Deterministic malformed-input fuzzing, no external fuzzing crate |
| `braid-bench` | Real, measured micro-benchmarks |

## Grammar DSL

```braid
grammar Calc;

%start expr
%token NUMBER /[0-9]+/
%token PLUS "+"
%token MINUS "-"
%token STAR "*"
%token SLASH "/"
%token LPAREN "("
%token RPAREN ")"
%ignore WS /[ \t\r\n]+/

%left PLUS MINUS
%left STAR SLASH

expr : expr PLUS term   => node("add", $1, $3)
     | expr MINUS term  => node("sub", $1, $3)
     | term
     ;
term : term STAR atom   => node("mul", $1, $3)
     | term SLASH atom  => node("div", $1, $3)
     | atom
     ;
atom : NUMBER           => node("num", $1)
     | LPAREN expr RPAREN
     ;
```

Rules:

- `grammar Name;` names the grammar (optional).
- `%start name` selects the start symbol (default: first rule).
- `%token NAME "literal"` or `%token NAME /regex/` declares a terminal.
- `%ignore NAME /regex/` declares a skipped terminal.
- `%left`, `%right`, `%nonassoc` declare precedence levels, lowest first.
- A production may end with `%prec TOKEN` to override its precedence.
- Actions use `$n` (1-based RHS child), string literals and calls:
  `node("kind", ...)`, `list(...)`, `text($n)`. No action means a node named
  after the left-hand side.

Terminal regular expressions support literals, `.`, character classes
(`[a-z]`, `[^"]`, escapes), grouping, alternation and the `* + ? {m,n}`
quantifiers. Matching is longest-match with declaration-order tie breaking.

## Library

```rust
use braid_grammar::Grammar;
use braid_earley::parse;
use braid_ast::AstBuilder;

let grammar = Grammar::parse(SRC).expect("valid grammar");
let tokens = grammar.tokenize("1 + 2");
let result = parse(&grammar, &tokens, Limits::default()).unwrap();
let ast = AstBuilder::new(&grammar).build(&result.tree).unwrap();
```

See `docs/` for the DSL reference, architecture, parsing semantics and
soundness model.

## Testing

```sh
cargo test
cargo test --release
cargo run --release -p braid-fuzz
cargo run --release -p braid-bench
```

The conformance suite generates 100 grammars, checks Earley/LALR agreement on
accepted inputs, rejects negative fixtures, verifies AST token round-trips,
checks ambiguity witnesses, and drives 1,000 malformed inputs. Studio is tested
headlessly through its HTTP API and end-to-end with Playwright.

## Non-negotiables

- Rust stable, Cargo workspace, standard library only.
- No CI configuration, no vendored code, no external crates.
- No fabricated results. If a capability is bounded or falls back, it is in
  `LIMITATIONS.md` and surfaced in the Studio.
