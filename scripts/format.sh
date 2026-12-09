#!/bin/sh -e

cd "$(git rev-parse --show-toplevel)"
cargo +nightly fmt
