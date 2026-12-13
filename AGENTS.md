# AGENTS.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Overview

`wormsign` is a Rust fleet simulator. It reads newline-delimited JSON commands from stdin, maintains the state of a set of vessels moving between locations, docking and carrying cargo, and emits one newline-delimited JSON response per command on stdout.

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
- Full pre-commit gate: `./scripts/pre-commit.sh` — runs `cargo +nightly fmt --all --check`, `RUSTFLAGS="-D warnings" cargo check --all-targets --all-features`, `cargo clippy --all-targets --all-features -- -D warnings`, and `cargo machete` (unused-dependency check). `check` and `clippy` run with `--all-features` so the feature-gated code (`log`/`async`) is covered. Warnings are treated as errors.
- Install the pre-commit hook once: `./scripts/setup_git_hooks.sh`

## Architecture

Two layers, split across `src/state/` (domain logic) and `src/io/` (the JSON protocol); each is a module directory (`mod.rs` + a `#[cfg(test)] mod tests;` sibling `tests.rs`). `src/main.rs` is a thin stdin/stdout adapter; the real entry point is `io::process_lines`.

**`state/mod.rs` — the simulation core.** `Manager` owns all state and is protocol-agnostic (it speaks in Rust types, not JSON):
- A vessel is tracked as `VesselData` = a `VesselState` plus the `Vec<Cargo>` it is carrying. `VesselState` is `Idle { location }`, `Docked { location }`, or `Transit { from, to, arrives_at_tick }`. `VesselState::location()` returns the location for `Idle`/`Docked` and `None` for `Transit`.
- `travel_times[k][j]` is the tick cost from location `k` to `j`. It must be square, with the diagonal exactly 0 and all off-diagonal entries non-zero. `Manager::new` accepts `travel_times` as any iterable of iterables of `Tick` (arrays, `Vec`s, or other iterators of rows), and likewise takes `dock_throughput` and `cargo_manifest` as plain iterables, collecting each internally — this keeps construction ergonomic in tests. `dock_throughput[location]` is the max number of distinct vessels that may run a load/unload operation at that location per tick; its length must equal the number of locations. `Manager::new` validates these invariants (and the cargo manifest, via `validate_and_normalize_cargo_manifest`).
- Cargo is `{ location, destination, quantity }`. Manifests — both the location-held manifest (`State::cargo_manifest`) and each vessel's cargo — are kept sorted by `(location, destination)` and merged by the `AddCargo` trait (`add_cargo` binary-searches and sums `quantity` for a matching key, else inserts), so lookups use `binary_search_by_key(..., Cargo::sort_key)`. The sum uses `checked_add` and panics on overflow of `Inventory` (`u32`) rather than surfacing an error — unwinding a partially-applied tick's load operations was judged not worth it given how large `u32::MAX` is.
- `process_command` dispatches `Tick` / `GetState` / `SetDestination` / `Dock` / `Undock` / `Load` / `Unload` / `Swap`. A `Tick` advances the clock, converts any vessel whose `arrives_at_tick` is reached into `Idle`, applies that tick's pending load operations and injected cargo, then clears the per-tick throughput ledger and commits a snapshot. `SetDestination` is only legal on an idle vessel; a destination equal to the current location keeps it idle. `Dock`/`Undock` are legal on any non-transit vessel. `Load`/`Unload`/`Swap` require the vessel to be `Docked`. `GetState` is intentionally a no-op on state.
- `Swap` combines an unload and a load within a single throughput slot: it takes the vessel's cargo bound for `unload_destination` off at the current location and loads the manifest's cargo bound for `load_destination`. Note the unload semantics differ from `Unload`: a plain `Unload` only removes cargo whose destination *is* the current location (delivery — it leaves the system), whereas `Swap`'s offloaded cargo is re-stamped with the current location and added back to the manifest regardless of its destination.
- **Pending load operations and throughput are planned, not immediate.** `Load`/`Unload` move a `Cargo` entry between a location's manifest and the vessel's cargo *within `planned_state`* and record a per-vessel `LoadOperation` in `planned_load_operations`, but the committed cargo transfer onto the vessel only lands on the next `Tick`. Re-issuing a load/unload/swap for a vessel reverts its previous pending operation first (`undo_load_operation`, which reverses a single `LoadOperation` in isolation); `Undock` cancels a vessel's pending operation entirely and frees its throughput slot. Each load/unload also claims a slot in `planned_throughput[location]` (a set of vessel ids, capped at `dock_throughput[location]`, `ThroughputExceeded` when full); this ledger is cleared every tick. Although the committed snapshot only updates on a tick, `get_world_state` replays the pending `LoadOperation`s onto the `WorldState` it emits (adding loaded cargo onto the vessel, and re-stamping a swap's offloaded cargo back into the manifest) so a staged load/swap is visible on the wire immediately, rather than its cargo appearing in neither the manifest nor the vessel until the next tick.
- Note the distinction between `planned_state` (the live, mutable state) and `past_states` (one committed snapshot per tick; `current_tick` is derived from its length, which is never empty). State-changing commands read the vessel's *committed* data from `past_states.last()` (via `vessel_data`) but write into `planned_state` (via `planned_vessel_data_mut`). One consequence: because the `Load`/`Unload`/`Swap` docked check reads committed data, a load operation issued after an uncommitted same-tick `Undock` is still accepted; `stage_load_operation` then forces the vessel's `planned_state` back to `Docked` at the load location, so the planned view agrees with the committed `Docked` state the check validated against.
- Vessel ids are interned as `Arc<str>`: the canonical handle for each id lives in the `vessel_ids` set, and `State::vessels`, `planned_load_operations`, and the `planned_throughput` sets are all keyed by that shared handle rather than by fresh `String`s. Before inserting a vessel-keyed entry, commands resolve the shared handle via `lookup_vessel_id` (which `expect`s the id to exist — upheld by the invariant that `vessel_ids` holds every referenced id). Only the wire-facing `WorldState::vessels` map is keyed by `String`, so `get_world_state` converts the interned keys back out (and, as noted above, replays pending load operations onto the emitted snapshot). `Arc` rather than `Rc` keeps `Manager` `Send`/`Sync` (exercised by the `manager_implements_send_and_sync` test).

**`io/mod.rs` — the JSON protocol boundary.** `process_lines` takes an iterator of input lines and an output callback:
- It first loops consuming lines until it gets a valid `init` command, emitting an `Output::Error` for every malformed/non-init line before that (so init may follow earlier garbage). Only `init` can construct the `Manager`; a second `init` fails. If stdin ends before a valid init, it returns `None`, and `main` translates that into a non-zero process exit code (`Some` manager → success).
- The `init` payload carries `travel_times`, `vessels` (`{id, location}`), `dock_throughput`, and an optional `cargo_manifest` (absent → empty); `form_manager_from_init` unpacks these into `Manager::new`.
- When the `log` feature is on, `process_lines` transparently wraps the input iterator and output callback to log each inbound line and serialized `Output` at `debug` level; the protocol behavior is identical with the feature off.
- After init, each line is parsed into a `state::Command` and run through the manager; every command produces exactly one `Output` (`Ok` with the full `WorldState`, or `Error` with a message).
- The per-line work is factored into two free functions shared by both drivers: `form_manager_from_init` (parse an `init` line into a `Manager`) and `handle_command_line` (parse and run one post-init command into an `Output`). `Output` also has a blanket `From<D: Display>` impl that turns any error into an `Output::Error`, so these helpers convert failures with `.into()`.
- Under the `async` feature, `process_lines_async` mirrors `process_lines` exactly but is driven by a `Stream<Item = String>` input and an `AsyncFnMut(Output)` output callback. The input stream is pinned locally (`std::pin::pin!`) so it need not be `Unpin`. Keep the two drivers behaviorally identical — they share the helper functions above.

## Serialization conventions (must stay in sync with the external protocol)

The wire format is defined entirely by serde attributes — changing a field name or tag changes the protocol:
- `Command` is internally tagged: `{"command": "...", "parameters": {...}}` (`snake_case` command names). Argument-less commands (`GetState`) are struct variants with empty braces `{}` **on purpose** — the spec requires empty commands to serialize with an empty `parameters` map, which unit variants would not produce. Keep them as `{}` variants. `Tick` carries an optional `cargo_manifest` (new cargo injected into the world on that tick), gated by `skip_serializing_if = "Option::is_none"` so a bare tick still serializes with empty `parameters`.
- `VesselState` is tagged by `"state"` (`lowercase`, so `idle`/`docked`/`transit`), with `from_loc`/`to_loc` renamed to `from`/`to` on the wire. It is `#[serde(flatten)]`ed into `VesselData` alongside the vessel's `cargo` list.
- `Cargo` serializes as `{ "location", "destination", "quantity" }` and appears both per-vessel (in `VesselData`) and as the world-level manifest (`WorldState::cargo`).
- `WorldState` carries `tick`, `vessels` (id → `VesselData`), and `cargo` (the location-held manifest).
- `Output` is tagged by `"status"` with the body under `"payload"` (`lowercase`): `ok` carries a `WorldState`, `error` carries `{ "message": ... }`.

## Conventions

- Rust edition 2024.
- Errors: `InitializationError` is a simple `String` wrapper (constructed via `.into()`); `CommandError` is a `thiserror` enum. Keep user-facing error text in the `thiserror`/`Display` messages.
