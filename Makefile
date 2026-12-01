.PHONY: build test release fmt check fuzz bench studio coverage loc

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

bench:
	cargo run --release -p braid-bench

studio:
	cargo run --release -p braid-studio

coverage:
	cargo llvm-cov --summary-only

loc:
	@find crates assets examples docs tests -type f \( -name '*.rs' -o -name '*.html' -o -name '*.css' -o -name '*.js' \) -print0 2>/dev/null | xargs -0 wc -l | tail -1
