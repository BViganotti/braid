# Contributing

Braid is deliberately small and dependency-free. Contributions should preserve
that character.

## Ground rules

- Rust stable, Cargo workspace, Rust standard library only.
- Do not add external runtime crates, vendored code, build scripts that download
  things, CDNs, remote fonts/assets, or network access.
- Do not add `.github/workflows` or any CI configuration. The local gates are
  the gate.
- Every commit must build and pass tests.
- Do not fake parser, ambiguity, benchmark or coverage results. If something is
  bounded or unavailable, document it in `LIMITATIONS.md` and surface it in the
  Studio.
- Soundness over speed: return a structured error instead of a partial parse.

## Development loop

```sh
make check        # cargo check --all-targets
make test         # debug tests
make release      # release build
cargo test --release
cargo run --release -p braid-fuzz -- --iterations 20000
cargo run --release -p braid-bench
```

For the browser flow:

```sh
cargo build --release -p braid-studio
NODE_PATH="$(npm root -g)" node tests/studio_e2e.mjs
```

Playwright is a development-only tool. It is not a product dependency and must
never be needed at runtime.

## Adding a grammar feature

1. Extend the DSL lexer only if a new token is required.
2. Add raw syntax in `braid-grammar/src/syntax.rs`, then resolution/validation.
3. Keep every bound explicit; add a diagnostic code if a new failure mode
   exists.
4. Add unit tests with the code and span, plus a conformance case if the
   feature changes the accepted language.
5. Update `docs/grammar.md`, `docs/diagnostics.md` and, if needed,
   `LIMITATIONS.md`.

## Adding a parser/table change

- Preserve deterministic ordering (sorted sets, insertion-order vectors).
- Keep the Earley and LALR concrete trees compatible.
- Run the 100-grammar agreement suite; clean tables must agree with Earley.
- Never resolve reduce/reduce conflicts by rule order.
- If you increase a bound, measure memory and update the architecture table.

## Adding a Studio view

- Build DOM nodes with `textContent`; do not assign user strings to
  `innerHTML`.
- Add the tab to `assets/index.html`, styles to `assets/style.css`, rendering to
  `assets/app.js`.
- Add a headless API assertion and extend `tests/studio_e2e.mjs`.
- Do not add external assets or fonts.

## Tests and documentation

- Tests use internal invariants, independent in-repo references, deterministic
  generators and fuzzing. No external parser oracle.
- 1,000 malformed inputs and 1,000 malformed grammar strings must remain
  panic-free.
- New public behavior needs a doc update. New limits need a
  `LIMITATIONS.md`/architecture update.
- Update `CHANGELOG.md` at milestone boundaries.

## Commit style

Use a scope when useful:

```text
feat(grammar): ...
fix(earley): ...
test(conformance): ...
docs(studio): ...
chore: ...
```

Commit a vertical slice, keep the tree green, and push every few commits when a
remote exists.
