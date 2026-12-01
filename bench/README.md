# Braid benchmarks

`cargo run --release -p braid-bench` runs the measured pipeline benchmarks:

- grammar compilation for the calculator and JSON examples;
- terminal scanning of a 399-token expression and a generated JSON document;
- Earley parsing of a layered expression;
- LALR(1) table construction and parsing;
- AST construction plus JSON serialization;
- incremental tokenization of a small tail edit.

The runner reports iterations, total wall time and nanoseconds per operation on
the current machine. `--quick` uses smaller generated inputs so the suite also
runs in debug tests; it is not presented as the headline benchmark.

No number in documentation is copied from another machine. Record a run's
output with the host and compiler version when citing it. See
`docs/benchmarks.md` for a captured run.
