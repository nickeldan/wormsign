#[cfg(feature = "async")]
use futures::stream;
use serde_json::json;

use super::*;
use crate::state::*;

fn setup_logging() {
    #[cfg(feature = "log")]
    let _ = env_logger::builder().is_test(true).try_init();
}

#[derive(Default)]
struct TestOutput {
    received_states: Vec<WorldState>,
    received_errors: Vec<String>,
}

impl TestOutput {
    fn receive_output(&mut self) -> impl FnMut(Output) {
        |output| match output {
            Output::Ok(state) => self.received_states.push(state),
            Output::Error { message } => self.received_errors.push(message),
        }
    }

    #[cfg(feature = "async")]
    fn receive_output_async(&mut self) -> impl AsyncFnMut(Output) {
        async |output| match output {
            Output::Ok(state) => self.received_states.push(state),
            Output::Error { message } => self.received_errors.push(message),
        }
    }
}

fn init_command() -> String {
    json!({
        "command": "init",
        "parameters": {
            "travel_times": [[0, 4, 7], [4, 0, 3], [7, 3, 0]],
            "vessels": [{"id": "v1", "location": 0}, {"id": "v2", "location": 2}],
            "dock_throughput": [2, 4, 1]
        }
    })
    .to_string()
}

fn get_state_at_command(tick: Tick) -> String {
    json!({
        "command": "get_state_at",
        "parameters": {"tick": tick}
    })
    .to_string()
}

fn set_destination_command(id: &str, destination: Location) -> String {
    json!({
        "command": "set_destination",
        "parameters": {
            "vessel_id": id,
            "destination": destination
        }
    })
    .to_string()
}

fn tick_command() -> String {
    json!({
        "command": "tick",
        "parameters": {}
    })
    .to_string()
}

fn dock_command(id: &str) -> String {
    json!({
        "command": "dock",
        "parameters": {
            "vessel_id": id
        }
    })
    .to_string()
}

fn undock_command(id: &str) -> String {
    json!({
        "command": "undock",
        "parameters": {
            "vessel_id": id
        }
    })
    .to_string()
}

fn load_command(id: &str, destination: Location) -> String {
    json!({
        "command": "load",
        "parameters": {
            "vessel_id": id,
            "destination": destination,
        }
    })
    .to_string()
}

fn unload_command(id: &str) -> String {
    json!({
        "command": "unload",
        "parameters": {
            "vessel_id": id
        }
    })
    .to_string()
}

#[test]
fn transit_end_to_end() {
    setup_logging();

    let input = [
        init_command(),
        set_destination_command("v1", 2),
        set_destination_command("v1", 1),
        tick_command(),
        tick_command(),
        tick_command(),
        tick_command(),
    ];

    let mut output = TestOutput::default();
    process_lines(input.into_iter(), output.receive_output()).expect("Manager should be returned");
    assert!(output.received_errors.is_empty());

    let last_state = output
        .received_states
        .last()
        .expect("Received states should be non-empty");
    assert_eq!(last_state.tick, 4);
    let vessel_data = last_state
        .vessels
        .get("v1")
        .expect("Vessel v1 should be in state");
    assert_eq!(
        *vessel_data,
        VesselData {
            cargo: vec![],
            state: VesselState::Idle { location: 1 }
        }
    );
}

#[cfg(feature = "async")]
#[tokio::test]
async fn transit_end_to_end_async() {
    setup_logging();

    let input = [
        init_command(),
        set_destination_command("v1", 2),
        set_destination_command("v1", 1),
        tick_command(),
        tick_command(),
        tick_command(),
        tick_command(),
    ];

    let mut output = TestOutput::default();
    process_lines_async(stream::iter(input), output.receive_output_async())
        .await
        .expect("Manager should be returned");
    assert!(output.received_errors.is_empty());

    let last_state = output
        .received_states
        .last()
        .expect("Received states should be non-empty");
    assert_eq!(last_state.tick, 4);
    let vessel_data = last_state
        .vessels
        .get("v1")
        .expect("Vessel v1 should be in state");
    assert_eq!(
        *vessel_data,
        VesselData {
            cargo: vec![],
            state: VesselState::Idle { location: 1 }
        }
    );
}

#[test]
fn cargo_end_to_end() {
    setup_logging();

    let init_command = json!({
        "command": "init",
        "parameters": {
            "travel_times": [[0, 4, 7], [4, 0, 3], [7, 3, 0]],
            "vessels": [{"id": "v1", "location": 0}, {"id": "v2", "location": 2}],
            "dock_throughput": [2, 4, 1],
            "cargo_manifest": [
                {"location": 0, "destination": 1, "quantity": 5}
            ]
        }
    })
    .to_string();
    let input = [
        init_command,
        dock_command("v1"),
        tick_command(),
        load_command("v1", 1),
        tick_command(),
        undock_command("v1"),
        tick_command(),
        set_destination_command("v1", 1),
        tick_command(),
        tick_command(),
        tick_command(),
        tick_command(),
        dock_command("v1"),
        tick_command(),
        unload_command("v1"),
        tick_command(),
    ];

    let mut output = TestOutput::default();
    process_lines(input.into_iter(), output.receive_output()).expect("Manager should be returned");
    assert!(output.received_errors.is_empty());
}

#[test]
fn first_command_must_be_init() {
    setup_logging();

    let input = [tick_command()];

    let mut output = TestOutput::default();
    assert!(process_lines(input.into_iter(), output.receive_output()).is_none());
    assert_eq!(output.received_errors.len(), 1);
}

#[test]
fn init_cannot_be_repeated() {
    setup_logging();

    let input = [init_command(), init_command()];

    let mut output = TestOutput::default();
    process_lines(input.into_iter(), output.receive_output()).expect("Manager should be returned");
    assert_eq!(output.received_errors.len(), 1);
    assert_eq!(output.received_states.len(), 1);
}

#[test]
fn init_received_after_initial_invalid_input() {
    setup_logging();

    let input = ["not a real command".to_string(), init_command()];

    let mut output = TestOutput::default();
    process_lines(input.into_iter(), output.receive_output()).expect("Manager should be returned");
    assert_eq!(output.received_errors.len(), 1);
    assert_eq!(output.received_states.len(), 1);
}

#[test]
fn retrieve_past_state() {
    setup_logging();

    let input = [
        init_command(),
        set_destination_command("v1", 1),
        tick_command(),
        get_state_at_command(0),
    ];

    let mut output = TestOutput::default();
    process_lines(input.into_iter(), output.receive_output()).expect("Manager should be returned");
    assert!(output.received_errors.is_empty());

    let state = output.received_states.last().unwrap();
    assert_eq!(state.tick, 0);
}
