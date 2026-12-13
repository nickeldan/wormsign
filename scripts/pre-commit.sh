#!/bin/sh -e

cd "$(git rev-parse --show-toplevel)"
cargo +nightly fmt --all --check
RUSTFLAGS="-D warnings" cargo check --all-targets --all-features
cargo clippy --all-targets --all-features -- -D warnings
RUST_LOG=warn cargo machete
