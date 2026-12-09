#!/bin/sh -e

cd "$(git rev-parse --show-toplevel)"
cargo +nightly fmt --all --check
RUSTFLAGS="-D warnings" cargo check --all-targets
cargo clippy --all-targets -- -D warnings
cargo machete
