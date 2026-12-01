# Braid — One-Shot Agent Prompt

You are the sole engineer for this repository, `braid`. Build it in ONE
continuous run. Do not ask questions. Do not stop after planning, after the first
milestone, or after the first working demo. Continue until the Definition of Done
in `REQUIREMENTS.md` is true.

Before coding, read `PLAN.md` and `REQUIREMENTS.md` completely. Then start
implementing immediately. Do not stop after writing files.

Mission: Braid is a local browser parser-generator and grammar workbench: grammar
DSL, Earley and LALR(1) parsers, parse forests, ambiguity witnesses, ASTs,
incremental parsing and error recovery. It is a developer tool, not a database,
not a CRDT, not crash analysis, not observability, and not a CLI.

Hard rules:
- Rust stable, Cargo workspace. No external crates, no internet at runtime, no
  CDN, no external fonts/assets, no vendored code.
- Rust standard library only.
- No external parser generator or oracle. Use internal Earley/LALR agreement,
  AST round-trip, ambiguity witnesses and deterministic tests.
- UI: embedded local HTTP/SSE server on 127.0.0.1 with original HTML/CSS/JS
  compiled into the binary; auto-open the browser. No terminal interaction.
- Soundness over speed. Bounded memory, no panics on malformed input.
- Target 14–16k LOC. No filler.
- At least 90 commits, target 100+. Every commit builds and passes tests.
- Commit every vertical slice. Push every 3–5 commits if a remote exists. If
  `gh` is authenticated, create PUBLIC `BViganotti/braid` (or
  `braid-parser` if taken) and push; otherwise write PUSH.md.
- NO CI/CD. Do not create `.github/workflows`.
- README, MIT LICENSE, CHANGELOG, examples, tests, fuzz, benchmark, docs.
- If blocked, ship the smallest sound fallback, document it in LIMITATIONS.md,
  and continue. Never fake parse or ambiguity results.

Follow the milestones in `PLAN.md` exactly in order. Every milestone is a set of
vertical slices. Write tests alongside code. Keep the build green. At the end
write FINAL_REPORT.md with LOC, commits, tests, coverage, benchmarks and gaps.

Continue until every item in the Definition of Done is true. Do not stop early.
