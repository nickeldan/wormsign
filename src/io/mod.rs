use std::fmt::Display;
#[cfg(feature = "async")]
use std::pin::pin;

#[cfg(feature = "async")]
use futures::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::from_str;
#[cfg(feature = "log")]
use serde_json::to_string;

use crate::state::{Cargo, Command, Inventory, Location, Manager, Tick, WorldState};

#[cfg(test)]
mod tests;

// We're not using a simple `Result` here because we want to control how it's serialized.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", content = "payload", rename_all = "lowercase")]
pub enum Output {
    Ok(WorldState),
    Error { message: String },
}

impl<D: Display> From<D> for Output {
    fn from(value: D) -> Self {
        Self::Error {
            message: format!("{value:#}"),
        }
    }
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
    dock_throughput: Vec<Inventory>,
    cargo_manifest: Option<Vec<Cargo>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InitVesselState {
    id: String,
    location: Location,
}

pub fn process_lines(
    #[cfg_attr(feature = "log", allow(unused_mut))] mut input: impl Iterator<Item = String>,
    mut output: impl FnMut(Output),
) -> Option<Manager> {
    #[cfg(feature = "log")]
    let mut input = input.inspect(|line| {
        log::debug!("Input: {}", line.trim());
    });

    #[cfg(feature = "log")]
    let mut output = move |o| {
        match to_string(&o) {
            Ok(message) => log::debug!("Output: {message}"),
            Err(e) => log::error!("Failed to serialize output: {e:#}"),
        };
        output(o);
    };

    let mut manager = loop {
        let line = input.next()?;
        match form_manager_from_init(&line) {
            Ok(manager) => break manager,
            Err(e) => output(e),
        }
    };
    output(Output::Ok(manager.get_world_state()));

    for line in input {
        output(handle_command_line(&mut manager, &line));
    }

    Some(manager)
}

#[cfg(feature = "async")]
pub async fn process_lines_async(
    input: impl Stream<Item = String>,
    mut output: impl AsyncFnMut(Output),
) -> Option<Manager> {
    #[cfg(feature = "log")]
    let input = input.map(|line| {
        log::debug!("Input: {}", line.trim());
        line
    });
    let mut input = pin!(input);

    #[cfg(feature = "log")]
    let mut output = async move |o| {
        match to_string(&o) {
            Ok(message) => log::debug!("Output: {message}"),
            Err(e) => log::error!("Failed to serialize output: {e:#}"),
        };
        output(o).await;
    };

    let mut manager = loop {
        let line = input.next().await?;
        match form_manager_from_init(&line) {
            Ok(manager) => break manager,
            Err(e) => output(e).await,
        }
    };
    output(Output::Ok(manager.get_world_state())).await;

    while let Some(line) = input.next().await {
        output(handle_command_line(&mut manager, &line)).await;
    }

    Some(manager)
}

fn form_manager_from_init(line: &str) -> Result<Manager, Output> {
    let parameters = from_str::<InitCommand>(line)?.parameters;
    let vessels = parameters
        .vessels
        .into_iter()
        .map(|state| (state.id, state.location));
    let cargo_manifest = parameters.cargo_manifest.unwrap_or_default();
    Manager::new(
        vessels,
        parameters.travel_times,
        parameters.dock_throughput,
        cargo_manifest,
    )
    .map_err(Into::into)
}

fn handle_command_line(manager: &mut Manager, line: &str) -> Output {
    let command: Command = match from_str(line) {
        Ok(command) => command,
        Err(e) => return e.into(),
    };
    if let Command::GetStateAt { tick } = command {
        return match manager.get_world_state_at(tick) {
            Ok(state) => Output::Ok(state),
            Err(e) => e.into(),
        };
    }
    match manager.process_command(command) {
        Ok(()) => Output::Ok(manager.get_world_state()),
        Err(e) => e.into(),
    }
}
