.PHONY: build test release fmt check fuzz fuzz-20k bench studio e2e coverage loc verify

build:
	cargo build

check:
	cargo check --all-targets

test:
	cargo test

release:
	cargo build --release

fmt:
	cargo fmt --all

fuzz:
	cargo run --release -p braid-fuzz

fuzz-20k:
	cargo run --release -p braid-fuzz -- --iterations 20000

bench:
	cargo run --release -p braid-bench

studio:
	cargo run --release -p braid-studio

e2e: release
	node tests/studio_e2e.mjs

verify: check test release
	cargo test --release

coverage:
	cargo llvm-cov --summary-only

loc:
	@find crates assets examples docs tests -type f \( -name '*.rs' -o -name '*.html' -o -name '*.css' -o -name '*.js' \) -print0 2>/dev/null | xargs -0 wc -l | tail -1
