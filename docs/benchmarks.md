# Measured benchmarks

Captured from the final implementation on:

- Apple M1 Max, macOS (aarch64)
- `rustc 1.99.1 (58cf8f9c3 2026-10-13)`
- release profile (`lto = "thin"`, `codegen-units = 1`)

Reproduce:

```sh
cargo run --release -p braid-bench
```

Output:

```text
Braid benchmarks (wall clock, this machine)
benchmark                                   iters          ns/op  detail
--------------------------------------------------------------------------------------------
grammar/compile-calc                          500          19934  753 bytes
grammar/compile-json                          500          34813  1175 bytes
scan/layered-expression                      2000         216428  399 tokens
scan/json                                    2000        3141647  6605 tokens, 16291 bytes
earley/parse-layered-expression               500         630483  399 tokens
lalr/build-layered                            500          48491  12 states
lalr/parse-layered-expression                1000          26170  399 tokens
ast/build+json                                500        3250986  6605 tokens
incremental/small-tail-edit                  2000         196269  16291 bytes
Host: macos aarch64
```

These numbers are wall-clock observations on this machine, not portable claims.
They include whatever allocation and cache behavior the workload actually had.
The harness warms up once before timing and reports the mean over the listed
iterations.

## What each workload is

- `grammar/compile-*`: full DSL lex, parse, resolve and validate.
- `scan/layered-expression`: 399-token arithmetic expression.
- `scan/json`: generated JSON with 300 records, 6,605 tokens, 16,291 bytes.
- `earley/parse-layered-expression`: unambiguous layered grammar, 399 tokens.
- `lalr/build-layered`: canonical LR(1) plus LALR merge for the 12-state
  layered grammar.
- `lalr/parse-layered-expression`: same 399 tokens with the generated table.
- `ast/build+json`: build the JSON AST and serialize it.
- `incremental/small-tail-edit`: re-tokenize after toggling one trailing byte;
  the parser is not invoked by this workload.

`--quick` uses smaller generated inputs so the debug test suite runs without a
large stack; it is not the headline measurement.

## Fuzz campaign

```sh
cargo run --release -p braid-fuzz -- --iterations 20000
```

```json
{"iterations":20000,"grammars_compiled":10163,"tables_built":10163,
 "earley_accepted":1065,"earley_rejected":9098,"lalr_accepted":922,
 "recovered":1494,"incremental_checks":12000}
```

The campaign completed in roughly 1.4 seconds wall clock. "recovered" here
counts repair results that were individually re-parsed; it is not an error
count. A panic would abort the run; none occurred.
