# Examples

Each `.braid` file is embedded in the Studio binary. Inputs live in `inputs/`.

| Grammar | Highlights |
|---|---|
| `json.braid` | unambiguous nested values, lists, token-preserving actions |
| `calc.braid` | ambiguous expression grammar, precedence-resolved LALR conflicts |
| `mini.braid` | keywords, comments, strings, blocks, statement sequencing |
| `lists.braid` | nullable base and left-recursive list with flattening |
| `ambiguous.braid` | dangling else: real ambiguity and an unresolved LALR conflict |

Load them in the Studio's example picker or parse them from tests:

```rust
let source = std::fs::read_to_string("examples/json.braid")?;
let input = std::fs::read_to_string("examples/inputs/json.txt")?;
let grammar = braid_grammar::Grammar::parse(&source)?;
```

See [docs/examples.md](../docs/examples.md) for what each example demonstrates.
