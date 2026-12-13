# Design overview

## Manager

Wormsign's logic managed by a `wormsign::state::Manager`.  Commands are issued to it by its `process_command` message which takes a `wormsign::state::Command`.  This is an enum type which intentionally does *not* contain the "init" command.  The "init" command must be the very first command and must never be issued again.  Furthermore, it provides the details necessary to create the manager (e.g., travel times and initial vessel locations) so there's not even a manager in existence at the time this command is sent.

A manager is created by

```rs
impl Manager {
    pub fn new<V, N, I>(
        vessels: V,
        travel_times: impl IntoIterator<Item = I>,
        dock_throughput: impl IntoIterator<Item = Inventory>,
        cargo_manifest: impl IntoIterator<Item = Cargo>,
    ) -> Result<Self, InitializationError>
    where
        V: IntoIterator<Item = (N, Location)>,
        N: AsRef<str>,
        I: IntoIterator<Item = Tick>,
    {
        // ...
    }
}
```

where `Tick` and `Location` are both type aliases for `usize` and `Inventory` is a type alias for `u32`.  I chose `usize` for `Tick` since I store past committed states in a vector and so a `usize` is the most natural way to refer to a vector's slots.  I chose `usize` for `Location` for really no other reason than `Manager::new` checks compares each provided location to `travel_times.len()`.  If we ever wanted to cap these (say to `u8`) the code would require very few changes.

`InitializationError` is a simple wrapper around `String` that implements the `Error` trait.  `Manager::new` checks various invariants such as `travel_times[k][j] != 0` when `k != j`.

The polymorphic nature of `Manager::new` is not just for fanciness' sake.  By being agnostic about the way the parameters are passed in, we allow for flexibility during testing.  Vectors, arrays, and hash maps are all valid.  Furthermore, `&'static str` is an acceptable type for the vessel names.

`wormsign::state::Command` is a serde-serializable enum type has variants like `GetState {}` and `SetDestination {vessel_id: String, destination: Location}`.  Commands like `GetState` are not unit variants because the spec requires that all commands must have a "parameters" dictionary even if it's empty.

`Manager::process_command` takes a command and returns a `Result<(), CommandError>`.  `CommandError` is built using `thiserror` and has variants like `VesselNotFound(String)` and `InvalidLocation(Location)`.  I chose a structured error type over something like `anyhow::Error` or `InitializationError` to allow for programmatic failure diagnose when, say, batch processing commands.

Since `get_state` and `get_state_at` commands don't affect the manager's state, `process_command` performs a no-op for them.  The appropriate state is retrieved by `process_lines` (see [Line processing](#line-processing)).

### Invariants

`Manager` looks like

```rs
pub struct Manager {
    travel_times: Vec<Vec<Tick>>,
    dock_throughput: Vec<Inventory>,
    planned_state: State,
    planned_throughput: HashMap<Location, HashSet<Arc<str>>>,
    planned_load_operations: HashMap<Arc<str>, LoadOperation>,
    past_states: Vec<State>,
    vessel_ids: HashSet<Arc<str>>,
}
```

I've chosen to store vessel IDs as `Arc<str>`s instead of `String`s since the same ID is repeated throughout the structure.  This allows me to save on the time and memory overhead of string copying.  Using `Arc` instead of `Rc` preserves the `Send` and `Sync` traits (in case they matter to our user).  `vessel_ids` allows us to look up the `Arc<str>` corresponding to a `String`  provided in a command.  This works because `Arc<str>` implements `Borrow<str>` and `String` implements `AsRef<str>` (so, we can convert a `String` to a `&str` and use that to look up the `Arc<str>` in the hash set).

`State` holds, for a given tick, the state and cargo of each vessel as well as the cargo stored at each location.

The manager maintains these invariants (which justify the use of methods like `unwrap` and `expect`):

* `travel_times` is a square array with side length equal to the number of locations.
* `dock_throughput`'s length is equal to the number of locations.
* `planned_throughput[location].len()` is never more than `dock_throughput[location]`.
* `past_states` is never empty.
* Vessels are never added or removed.
* `vessel_ids` contains all vessel names referenced by other fields within the manager.

### Load operations

The tricky thing about load operations is that we need to be able to undo them if they're replaced by another command before a tick is issued.  A tentative load operation is stored as

```rs
enum LoadOperation {
    Load {
        cargo: Cargo,
    },
    Unload {
        cargo: Cargo,
    },
    Swap {
        new_unloaded_cargo_location: Location,
        loaded_cargo: Cargo,
        unloaded_cargo: Cargo,
    },
}
```

When a command is issued to move cargo (either from a ship, a dock, or both), the cargo is removed and placed in a `LoadOperation` and stored in `manager.planned_load_operations`.  It's not moved to its destination until the next tick.  If we have to undo an operation, we simply remove the `LoadOperation` from `planned_load_operations` and place the cargo back where it was.

Throughput is tracked via `manager.planned_throughput`.  It stores, for each location, the set of vessels which have load operations scheduled for the next tick. Thus it is easy to track when a new load operation is going to exceed the throughput (we compute `manager.planned_throughput[location].len()`).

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

## Integer overflow

When I need to add two `Inventory` values (which, remember, are just `u32`s) there is technically the possibility of an integer overflow.  I thought about adding a new error variant which handles this.  However, handing such an error would be very tricky.  If I were in the middle of processing the load operations for a tick and an overflow occurred, I'd have to unprocess all of those operations.  I decided that, given how big `u32::MAX` is, panicking was acceptable.

## Command implementation decisions

There are several issues which the spec leaves as implementation decisions.  These are resolved by two decisions I made.

First, whenever one unstaged command is followed by another which would conflict, the first command is completely overwritten.  So, if an undock command is issued to a docked vessel and then a load command is issued, when the next tick occurs the vessel will still be docked with the cargo on board.

There are two exceptions to this rule.  If two unload commands are issued in a row, then the second one will fail.  The same will happen for two load commands with the same destination.  The reasoning stems from how I stage [load operations](#load-operations).  When a load command is issued, for example, the cargo is moved from the manifest to `planned_load_operations`.  When the command is repeated, the code searches the manifest and finds no cargo.

The second rule is simply that dock and undock commands are idempotent within a single tick.  That is, a dock command will succeed even if the vessel has already been staged to dock.