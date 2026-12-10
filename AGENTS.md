# AGENTS.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Overview

`wormsign` is a Rust fleet simulator. It reads newline-delimited JSON commands from stdin, maintains the state of a set of vessels moving between locations, and emits one newline-delimited JSON response per command on stdout.

## Commands

The dev environment is provided via Nix (`flake.nix`) + direnv (`.envrc`). `cargo fmt` requires the **nightly** toolchain because `.rustfmt.toml` enables unstable features.

- Build: `cargo build`
- Run (reads newline-delimited JSON commands from stdin): `cargo run`
- Debug logging (optional): enable the `log` feature (`cargo run --features log`) and set `RUST_LOG=debug` to log each input line and serialized output. Off by default so the crate pulls in no logging dependency.
- Async protocol driver (optional): enable the `async` feature to compile `io::process_lines_async` (pulls in `futures`). Off by default so the crate pulls in no async runtime dependency; the async tests use `tokio` as a dev-dependency.
- All tests: `cargo test --all-features` (several tests are gated behind the `log`/`async` features)
- Single test: `cargo test <test_name>` (e.g. `cargo test transit_end_to_end`)
- Tests in one module: `cargo test io::` or `cargo test state::`
- Format: `./scripts/format.sh` (wraps `cargo +nightly fmt`)
- Full pre-commit gate: `./scripts/pre-commit.sh` — runs `cargo +nightly fmt --all --check`, `RUSTFLAGS="-D warnings" cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`, and `cargo machete` (unused-dependency check). Warnings are treated as errors.
- Install the pre-commit hook once: `./scripts/setup_git_hooks.sh`

## Architecture

Two layers, split across `src/state.rs` (domain logic) and `src/io.rs` (the JSON protocol). `src/main.rs` is a thin stdin/stdout adapter; the real entry point is `io::process_lines`.

**`state.rs` — the simulation core.** `Manager` owns all state and is protocol-agnostic (it speaks in Rust types, not JSON):
- A vessel is either `Idle { location }` or in `Transit { from, to, arrives_at_tick }`.
- `travel_times[k][j]` is the tick cost from location `k` to `j`. It must be square, with the diagonal exactly 0 and all off-diagonal entries non-zero; `Manager::new` validates this invariant.
- `process_command` dispatches `Tick` / `GetState` / `SetDestination`. A `Tick` advances the clock and converts any vessel whose `arrives_at_tick` is reached into `Idle`. `SetDestination` is only legal on an idle vessel; setting a destination equal to the current location is a no-op that keeps the vessel idle. `GetState` is intentionally a no-op on state.
- Note the distinction between `planned_state` (the live, mutable state) and `past_states` (one committed snapshot per tick; `current_tick` is derived from its length). `SetDestination` reads the vessel's *committed* location from `past_states.last()` but writes into `planned_state`.

**`io.rs` — the JSON protocol boundary.** `process_lines` takes an iterator of input lines and an output callback:
- It first loops consuming lines until it gets a valid `init` command, emitting an `Output::Error` for every malformed/non-init line before that (so init may follow earlier garbage). Only `init` can construct the `Manager`; a second `init` fails. If stdin ends before a valid init, it returns `None`, and `main` translates that into a non-zero process exit code (`Some` manager → success).
- When the `log` feature is on, `process_lines` transparently wraps the input iterator and output callback to log each inbound line and serialized `Output` at `debug` level; the protocol behavior is identical with the feature off.
- After init, each line is parsed into a `state::Command` and run through the manager; every command produces exactly one `Output` (`Ok` with the full `WorldState`, or `Error` with a message).
- The per-line work is factored into two free functions shared by both drivers: `form_manager_from_init` (parse an `init` line into a `Manager`) and `handle_command_line` (parse and run one post-init command into an `Output`). `Output` also has a blanket `From<D: Display>` impl that turns any error into an `Output::Error`, so these helpers convert failures with `.into()`.
- Under the `async` feature, `process_lines_async` mirrors `process_lines` exactly but is driven by a `Stream<Item = String>` input and an `AsyncFnMut(Output)` output callback. The input stream is pinned locally (`std::pin::pin!`) so it need not be `Unpin`. Keep the two drivers behaviorally identical — they share the helper functions above.

## Serialization conventions (must stay in sync with the external protocol)

The wire format is defined entirely by serde attributes — changing a field name or tag changes the protocol:
- `Command` is internally tagged: `{"command": "...", "parameters": {...}}` (`snake_case` command names). Argument-less commands (`Tick`, `GetState`) are struct variants with empty braces `{}` **on purpose** — the spec requires empty commands to serialize with an empty `parameters` map, which unit variants would not produce. Keep them as `{}` variants.
- `VesselState` is tagged by `"state"` (`lowercase`), with `from_loc`/`to_loc` renamed to `from`/`to` on the wire.
- `Output` is tagged by `"status"` with the body under `"payload"` (`lowercase`): `ok` carries a `WorldState`, `error` carries `{ "message": ... }`.

## Conventions

- Rust edition 2024.
- Errors: `InitializationError` is a simple `String` wrapper (constructed via `.into()`); `CommandError` is a `thiserror` enum. Keep user-facing error text in the `thiserror`/`Display` messages.
