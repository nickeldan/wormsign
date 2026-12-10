# Design overview

## Manager

Wormsign's logic managed by a `wormsign::state::Manager`.  Commands are issued to it by its `process_command` message which takes a `wormsign::state::Command`.  This is an enum type which intentionally does *not* contain the "init" command.  The "init" command must be the very first command and must never be issued again.  Furthermore, it provides the details necessary to create the manager (i.e., travel times and initial vessel locations) so there's not even a manager in existence at the time this command is sent.

A manager is created by

```rs
impl Manager {
    pub fn new<V, N>(vessels: V, travel_times: impl Into<Vec<Vec<Tick>>>) -> Result<Self, InitializationError>
    where
        V: IntoIterator<Item = (N, Location)>,
        N: Into<String>,
    {
        // ...
    }
}
```

where `Tick` and `Location` are both type aliases for `usize`.  I chose `usize` for `Tick` since I store past committed states in a vector and so a `usize` is the most natural way to refer to a vector's slots.  I chose `usize` for `Location` for really no other reason than `Manager::new` checks compares each provided location to `travel_times.len()`.  If we ever wanted to cap these (say to `u8`) the code would require very few changes.

`InitializationError` is a simple wrapper around `String` that implements the `Error` trait.  `Manager::new` checks various invariants such as `travel_times[k][j] != 0` when `k != j`.

The polymorphic nature of `Manager::new` is not just for fanciness' sake.  By being agnostic about the way the parameters are passed in, we allow for flexibility during testing.  Vectors, arrays, and hash maps are all valid.  Furthermore, `&'static str` is an acceptable type for the vessel names.

`wormsign::state::Command` is a serde-serializable enum type has variants like `Tick {}` and `SetDestination {vessel_id: String, destination: Location}`.  `Tick` and commands like that are not unit variants because the spec requires that all commands must have a "parameters" dictionary even if it's empty.

`Manager::process_command` takes a command and returns a `Result<(), CommandError>`.  `CommandError` is built using `thiserror` and has variants like `VesselNotFound(String)` and `InvalidLocation(Location)`.  I chose a structured error type over something like `anyhow::Error` or `InitializationError` to allow for programmatic failure diagnose when, say, batch processing commands.

## Line processing 

If the manager is the pipe, then line processing is the porcelain.  The `wormsign::io` module exposes the `process_lines` function and the `Output` type.  While main.rs feeds stdin to `process_lines` and prints the results to stdout, `process_lines` is kept agnostic of both the source of commands and the destination of output.  Its signature is

```rs
pub fn process_lines(
    mut input: impl Iterator<Item = String>,
    mut output: impl FnMut(Output),
) -> Option<Manager> {
    // ...
}
```

`input` provides the lines of input that will get deserialized into commands.  `output` is where the output will be sent.  `Output` looks like

```rs
pub enum Output {
    Ok(wormsign::state::WorldState),
    Error { message: String },
}
```

and it serializes as the spec requires.

When the input iterator is exhausted, `process_lines` returns the manager *if* a successful init message was received.  This allows, if one desires, the state to be examined after all of the commands have been processed.

### Async line processing

If you enable Wormsign's "async" feature, you get access to `wormsign::io::process_lines_async`.  This is, as the name suggersts, an asynchronous version of the regular function.  Instead of an `Iterator` and an `FnMut`, it takes a `futures::Stream` and an `AsyncFnMut`.

### Logging

If you enable the "log" feature, then `process_lines` and `process_lines_async` will log, at the debug level, commands as they come in and outputs as they go out.