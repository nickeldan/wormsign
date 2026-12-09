use serde::{Deserialize, Serialize};
use serde_json::from_str;

use crate::state::{Command, Location, Manager, Tick, WorldState};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", content = "payload", rename_all = "lowercase")]
pub enum Output {
    Ok(WorldState),
    Error { message: String },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(try_from = "String", into = "&'static str")]
struct Init;

impl TryFrom<String> for Init {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value == "init" {
            Ok(Self)
        } else {
            Err(format!(r#"expected "init", got {value:?}"#))
        }
    }
}

impl From<Init> for &'static str {
    fn from(_value: Init) -> Self {
        "init"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InitCommand {
    command: Init,
    parameters: InitParameters,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InitParameters {
    travel_times: Vec<Vec<Tick>>,
    vessels: Vec<InitVesselState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InitVesselState {
    id: String,
    location: Location,
}

pub fn process_lines(
    #[cfg_attr(feature = "log", allow(unused_mut))] mut input: impl Iterator<Item = String>,
    #[cfg_attr(feature = "log", allow(unused_mut))] mut output: impl FnMut(Output),
) -> Option<Manager> {
    #[cfg(feature = "log")]
    let mut input = input.map(|line| {
        log::debug!("Input: {}", line.trim());
        line
    });

    #[cfg(feature = "log")]
    let mut output = move |o| {
        match serde_json::to_string(&o) {
            Ok(message) => log::debug!("Output: {message}"),
            Err(e) => log::error!("Failed to serialize output: {e:#}"),
        };
        output(o);
    };

    let mut manager = loop {
        let line = input.next()?;

        let init_command = match from_str::<InitCommand>(&line) {
            Ok(command) => command,
            Err(e) => {
                output(Output::Error {
                    message: format!("{e:#}"),
                });
                continue;
            }
        };
        let parameters = init_command.parameters;
        let vessels = parameters
            .vessels
            .into_iter()
            .map(|state| (state.id, state.location));
        match Manager::new(vessels, parameters.travel_times) {
            Ok(manager) => break manager,
            Err(e) => {
                output(Output::Error {
                    message: format!("{e:#}"),
                });
            }
        }
    };
    output(Output::Ok(manager.get_world_state()));

    for line in input {
        let command: Command = match from_str(&line) {
            Ok(command) => command,
            Err(e) => {
                let message = format!("{e:#}");
                output(Output::Error { message });
                continue;
            }
        };
        let message = match manager.process_command(command) {
            Ok(()) => Output::Ok(manager.get_world_state()),
            Err(e) => Output::Error {
                message: format!("{e:#}"),
            },
        };
        output(message);
    }

    Some(manager)
}

#[cfg(test)]
mod tests {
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
    }

    fn init_command() -> String {
        json!({
            "command": "init",
            "parameters": {
                "travel_times": [[0, 4, 7], [4, 0, 3], [7, 3, 0]],
                "vessels": [{"id": "v1", "location": 0}, {"id": "v2", "location": 2}]
            }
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
        let vessel_state = last_state
            .vessels
            .get("v1")
            .expect("Vessel v1 should be in state");
        assert_eq!(*vessel_state, VesselState::Idle { location: 1 });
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
}
