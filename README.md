# Braid

Braid is a local browser parser-generator and grammar workbench. Write a
grammar in a small EBNF-like DSL, paste an input, and Braid builds an Earley
parser and an LALR(1) parser from the same grammar. Inspect the token stream,
parse forest, ambiguity witnesses, LALR item sets and conflicts, the generated
AST and bounded error recovery — all in a loopback Studio.

Braid is a developer tool. It is not a database, a CRDT, a crash analyzer, an
observability product, or a CLI.

![Braid Studio](docs/braid-studio.png)

## Status

At the final gate: 335 tests pass in debug and release, line coverage is 89.94%,
the 20,000-iteration fuzz campaign is panic-free, and the Playwright Studio flow
passes with zero external requests. See [docs/verification.md](docs/verification.md)
for commands and recorded output. Repository:
<https://github.com/BViganotti/braid>.

## Quick start

```sh
cargo run --release -p braid-studio
```

The launcher binds a random port on `127.0.0.1`, generates a capability token,
prints the URL and opens your default browser. There is no terminal prompt.

Studio flow:

1. Pick an example (JSON, calculator, mini language, lists, dangling else) or
   write a grammar.
2. Edit the input.
3. Press **Analyze** (`Cmd/Ctrl+Enter`).
4. Inspect tokens, the Earley tree, the LALR tree, AST, item sets, conflicts,
   ambiguity witnesses, recovery edits, incremental stats and diagnostics.

Everything is computed locally by the Rust crates. The UI is original HTML, CSS
and JavaScript compiled into the binary with `include_str!`. No CDN, no web
fonts, no runtime downloads, no external parser library, no external crates.

## Workspace

| Crate | Responsibility |
|---|---|
| `braid-grammar` | Grammar DSL, regex terminals, bounded scanner, resolved model |
| `braid-earley` | Earley recognizer/parser, derivation forest, ambiguity witnesses |
| `braid-lalr` | FIRST/FOLLOW, canonical LR(1), LALR merge, tables, conflicts, parser |
| `braid-ast` | Action evaluation, generic AST, visitors, JSON, text round-trip |
| `braid-incr` | Incremental tokenization, cached full parses, error recovery |
| `braid-studio` | Own JSON/HTTP/SSE, embedded Studio assets, launcher |
| `braid-tests` | 100-grammar conformance, agreement, malformed, determinism |
| `braid-fuzz` | Deterministic standard-library fuzzing |
| `braid-bench` | Real measured pipeline benchmarks |

## Grammar DSL

```braid
grammar Calc;

%start expr

%token NUMBER /[0-9]+/
%token PLUS "+"
%token STAR "*"
%token LPAREN "("
%token RPAREN ")"
%ignore WS /[ \t\r\n]+/

%left PLUS
%left STAR

expr : expr PLUS term    => node("add", $1, text($2), $3)
     | term
     ;
term : term STAR atom    => node("mul", $1, text($2), $3)
     | atom
     ;
atom : NUMBER            => node("num", text($1))
     | LPAREN expr RPAREN
     ;
```

- `grammar Name;` names the grammar (optional).
- `%start name` selects the start symbol (default: first rule).
- `%token NAME "literal"` or `%token NAME /regex/` declares a terminal.
- `%ignore NAME /regex/` declares a skipped terminal.
- `%left`, `%right`, `%nonassoc` declare precedence levels, lowest first.
- A production may end with `%prec TOKEN`.
- Actions are sandboxed data: `$n`, string literals, `node`, `empty`, `list`,
  `text`, `pass`. No user code is executed.
- No action means a node named after the left-hand side; all token children are
  retained.

Terminal regexes support literals, `.`, classes, escapes, grouping, alternation
and `* + ? {m,n}`. Scanning is longest-match with declaration-order ties.
See [docs/grammar.md](docs/grammar.md) for the full reference.

## Library

```rust
use braid_ast::AstBuilder;
use braid_earley::{EarleyLimits, parse};
use braid_grammar::Grammar;

let grammar = Grammar::parse(SRC).expect("valid grammar");
let lexed = grammar.tokenize("1 + 2");
let result = parse(&grammar, &lexed.tokens, EarleyLimits::default()).unwrap();
let ast = AstBuilder::new(&grammar)
    .build_with_tokens(&result.tree, &lexed.tokens)
    .unwrap();
```

The headless pipeline is the same one used by the Studio:

```rust
let report = braid_studio::analyze(grammar_src, input, Default::default());
```

## Testing

```sh
cargo test
cargo test --release
cargo run --release -p braid-fuzz -- --iterations 20000
cargo run --release -p braid-bench
```

The conformance suite generates exactly 100 grammars and checks compilation,
positive/negative acceptance, Earley/LALR agreement on clean tables, identical
ASTs for unambiguous parses, ambiguity witnesses, AST/JSON round-trips,
determinism, incremental equality, recovery truthfulness, resource limits and
1,000 malformed inputs plus 1,000 malformed grammar strings. The full gate is
335 tests; coverage and browser evidence are recorded in
[docs/verification.md](docs/verification.md).

The real browser flow is tested with Playwright:

```sh
cargo build --release -p braid-studio
NODE_PATH="$(npm root -g)" node tests/studio_e2e.mjs
```

See [docs/testing.md](docs/testing.md) for the complete gate.

## Documentation

- [Grammar DSL](docs/grammar.md)
- [Architecture and bounds](docs/architecture.md)
- [Parsing semantics and agreement](docs/parsing.md)
- [Soundness model](docs/soundness.md)
- [Studio](docs/studio.md)
- [HTTP/SSE API](docs/api.md)
- [Testing](docs/testing.md)
- [Measured benchmarks](docs/benchmarks.md)
- [Resource limits](docs/limits.md)
- [Troubleshooting](docs/troubleshooting.md)
- [Glossary](docs/glossary.md)
- [Verification record](docs/verification.md)
- [Limitations](LIMITATIONS.md)
- [Final report](FINAL_REPORT.md)
- [Changelog](CHANGELOG.md)

## Non-negotiables

- Rust stable, Cargo workspace, standard library only.
- No CI configuration, no vendored code, no external runtime crates.
- Soundness over speed: bounded memory, no panics on malformed input, no fake
  parse or ambiguity results.
- If a capability is bounded or falls back, it is documented in
  [LIMITATIONS.md](LIMITATIONS.md) and surfaced in the Studio.

## License

MIT. See [LICENSE](LICENSE).
