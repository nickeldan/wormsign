use std::collections::HashMap;

use derive_more::{Display, From};
use serde::{Deserialize, Serialize};

pub type Location = usize;
pub type Tick = usize;
pub type State = HashMap<String, VesselState>;

#[derive(Debug)]
pub struct Manager {
    travel_times: Vec<Vec<Tick>>,
    planned_state: State,
    past_states: Vec<State>,
}

impl Manager {
    /// # Arguments
    ///
    /// * `vessels` - Iterator of vessel names and initial locations.
    /// * `travel_times` - List of list of travel times so that `travel_times[k][j]` is the number of ticks it
    ///   takes to travel from location `k` to location `j`.  `travel_times[k][j]` must be 0 if and only if
    ///   `k` equals `j`.
    pub fn new<V, N>(vessels: V, travel_times: impl Into<Vec<Vec<Tick>>>) -> Result<Self, InitializationError>
    where
        V: IntoIterator<Item = (N, Location)>,
        N: Into<String>,
    {
        let travel_times = travel_times.into();
        let num_locations = travel_times.len();
        if num_locations == 0 {
            return Err("Travel times cannot be empty".to_string().into());
        }

        for (from_location, times_to_destination) in travel_times.iter().enumerate() {
            if times_to_destination.len() != num_locations {
                return Err(format!(
                    "Travel time vector to location {from_location} doesn't have the proper length"
                )
                .into());
            }
            if times_to_destination[from_location] != 0 {
                return Err(format!("Travel time from {from_location} to itself must be 0").into());
            }
            for (to_location, location) in times_to_destination.iter().enumerate() {
                if to_location != from_location && *location == 0 {
                    return Err(format!(
                        "Travel time from {from_location} to {to_location} must be not be 0"
                    )
                    .into());
                }
            }
        }

        let mut initial_state = HashMap::new();
        for (name, location) in vessels.into_iter() {
            let name: String = name.into();
            if location >= num_locations {
                return Err(format!(r#"Invalid location ({location}) for vessel "{name}""#).into());
            }
            let vessel_state = VesselState::Idle { location };
            if initial_state.insert(name.clone(), vessel_state).is_some() {
                return Err(format!(r#"Duplicate vessel name ("{name}") found"#).into());
            }
        }

        Ok(Self {
            travel_times,
            planned_state: initial_state.clone(),
            past_states: vec![initial_state],
        })
    }

    pub fn get_world_state(&self) -> WorldState {
        WorldState {
            tick: self.current_tick(),
            vessels: self.planned_state.clone(),
        }
    }

    pub fn process_command(&mut self, command: Command) -> Result<(), CommandError> {
        match command {
            Command::Tick {} => self.process_tick(),
            Command::GetState {} => Ok(()),
            Command::SetDestination {
                vessel_id,
                destination,
            } => self.process_set_destination(vessel_id, destination),
        }
    }

    fn process_tick(&mut self) -> Result<(), CommandError> {
        let new_tick = self.current_tick() + 1;
        for vessel_state in self.planned_state.values_mut() {
            if let VesselState::Transit {
                from_loc: _,
                to_loc,
                arrives_at_tick,
            } = vessel_state
                && *arrives_at_tick == new_tick
            {
                *vessel_state = VesselState::Idle { location: *to_loc };
            }
        }

        self.past_states.push(self.planned_state.clone());
        Ok(())
    }

    fn process_set_destination(
        &mut self,
        vessel_id: String,
        destination: Location,
    ) -> Result<(), CommandError> {
        let current_tick = self.current_tick();

        let Some(state) = self
            .past_states
            .last()
            .expect("There must always be a committed state")
            .get(&vessel_id)
        else {
            return Err(CommandError::VesselNotFound(vessel_id));
        };
        let VesselState::Idle { location } = state else {
            return Err(CommandError::VesselNotIdle(vessel_id));
        };
        let location = *location;

        let Some(travel_time) = self.travel_times[location].get(destination) else {
            return Err(CommandError::InvalidLocation(destination));
        };
        let travel_time = *travel_time;
        let state = if travel_time > 0 {
            VesselState::Transit {
                from_loc: location,
                to_loc: destination,
                arrives_at_tick: current_tick + travel_time,
            }
        } else {
            VesselState::Idle { location }
        };
        self.planned_state.insert(vessel_id, state);

        Ok(())
    }

    fn current_tick(&self) -> Tick {
        self.past_states
            .len()
            .checked_sub(1)
            .expect("There must always be a commited state")
    }
}

#[derive(Debug, Display, From)]
pub struct InitializationError(String);

impl std::error::Error for InitializationError {}

impl AsRef<str> for InitializationError {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error("vessel {0} not found")]
    VesselNotFound(String),
    #[error("vessel {0} is not idle")]
    VesselNotIdle(String),
    #[error("location {0} is invalid")]
    InvalidLocation(Location),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldState {
    pub tick: Tick,
    pub vessels: State,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum VesselState {
    Idle {
        location: Location,
    },
    Transit {
        #[serde(rename = "from")]
        from_loc: Location,
        #[serde(rename = "to")]
        to_loc: Location,
        arrives_at_tick: Tick,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", content = "parameters", rename_all = "snake_case")]
pub enum Command {
    // We're not using unit variants since the spec requires that even commands without arguments be
    // serialized as an empty hash map.
    Tick {},
    GetState {},
    SetDestination {
        vessel_id: String,
        destination: Location,
    },
}

#[cfg(test)]
mod tests {
    use serde_json::to_string;

    use super::*;

    fn no_vessels() -> Vec<(&'static str, Location)> {
        Vec::new()
    }

    fn setup_manager() -> Manager {
        let vessels = [("v1", 0), ("v2", 2)];
        let travel_times = vec![vec![0, 4, 7], vec![4, 0, 3], vec![7, 3, 0]];
        Manager::new(vessels, travel_times).expect("Manager should build")
    }

    #[test]
    fn serialize_idle_vessel() {
        let vessel_state = VesselState::Idle { location: 2 };
        let serialized = to_string(&vessel_state).expect("State should serialize");
        assert_eq!(serialized, r#"{"state":"idle","location":2}"#)
    }

    #[test]
    fn serialize_vessel_in_transit() {
        let vessel_state = VesselState::Transit {
            from_loc: 0,
            to_loc: 2,
            arrives_at_tick: 7,
        };
        let serialized = to_string(&vessel_state).expect("State should serialize");
        assert_eq!(
            serialized,
            r#"{"state":"transit","from":0,"to":2,"arrives_at_tick":7}"#
        );
    }

    #[test]
    fn serialize_command_without_parameters() {
        let command = Command::Tick {};
        let serialized = to_string(&command).expect("Command should serialize");
        assert_eq!(serialized, r#"{"command":"tick","parameters":{}}"#);
    }

    #[test]
    fn manager_construction_happy_path() {
        setup_manager();
    }

    #[test]
    fn travel_times_cannot_be_empty() {
        let travel_times = vec![];
        let manager = Manager::new(no_vessels(), travel_times);
        assert!(manager.is_err());
    }

    #[test]
    fn travel_time_vector_must_have_proper_length() {
        let travel_times = vec![vec![0], vec![1, 0]];
        let manager = Manager::new(no_vessels(), travel_times);
        assert!(manager.is_err());
    }

    #[test]
    fn travel_time_to_same_destination_must_be_zero() {
        let travel_times = vec![vec![1, 1], vec![1, 0]];
        let manager = Manager::new(no_vessels(), travel_times);
        assert!(manager.is_err());
    }

    #[test]
    fn travel_time_to_different_destination_must_not_be_zero() {
        let travel_times = vec![vec![0, 0], vec![1, 0]];
        let manager = Manager::new(no_vessels(), travel_times);
        assert!(manager.is_err());
    }

    #[test]
    fn vessel_must_have_valid_location() {
        let travel_times = vec![vec![0, 1], vec![1, 0]];
        let manager = Manager::new([("v1", 5)], travel_times);
        assert!(manager.is_err());
    }

    #[test]
    fn vessel_names_cannot_be_repeated() {
        let travel_times = vec![vec![0, 1], vec![1, 0]];
        let manager = Manager::new([("v1", 0), ("v1", 1)], travel_times);
        assert!(manager.is_err());
    }

    #[test]
    fn set_destination() {
        let mut manager = setup_manager();
        manager
            .process_command(Command::SetDestination {
                vessel_id: "v1".to_string(),
                destination: 2,
            })
            .expect("SetDestination should succeed");
        let state = manager.planned_state.get("v1").unwrap();
        assert_eq!(
            *state,
            VesselState::Transit {
                from_loc: 0,
                to_loc: 2,
                arrives_at_tick: 7
            }
        );
    }

    #[test]
    fn set_destination_can_be_issued_twice() {
        let mut manager = setup_manager();
        manager
            .process_command(Command::SetDestination {
                vessel_id: "v1".to_string(),
                destination: 2,
            })
            .expect("SetDestination should succeed");
        manager
            .process_command(Command::SetDestination {
                vessel_id: "v1".to_string(),
                destination: 1,
            })
            .expect("Second SetDestination should succeed");
        let state = manager.planned_state.get("v1").unwrap();
        assert_eq!(
            *state,
            VesselState::Transit {
                from_loc: 0,
                to_loc: 1,
                arrives_at_tick: 4
            }
        );
    }

    #[test]
    fn set_destination_to_same_location_makes_vessel_idle() {
        let mut manager = setup_manager();
        manager
            .process_command(Command::SetDestination {
                vessel_id: "v1".to_string(),
                destination: 0,
            })
            .expect("SetDestination should succeed");
        let state = manager.planned_state.get("v1").unwrap();
        assert_eq!(*state, VesselState::Idle { location: 0 });
    }

    #[test]
    fn cannot_set_destination_on_vehicle_already_in_transit() {
        let mut manager = setup_manager();
        manager
            .process_command(Command::SetDestination {
                vessel_id: "v1".to_string(),
                destination: 2,
            })
            .expect("SetDestination should succeed");
        manager
            .process_command(Command::Tick {})
            .expect("Tick should succeed");
        let result = manager.process_command(Command::SetDestination {
            vessel_id: "v1".to_string(),
            destination: 1,
        });
        assert!(matches!(result, Err(CommandError::VesselNotIdle(_))));
    }

    #[test]
    fn vessel_reaches_destination() {
        let mut manager = setup_manager();
        manager
            .process_command(Command::SetDestination {
                vessel_id: "v1".to_string(),
                destination: 2,
            })
            .expect("SetDestination should succeed");
        for tick in 1..8 {
            manager
                .process_command(Command::Tick {})
                .expect("Tick should succeed");
            let state = manager.planned_state.get("v1").unwrap();
            if tick < 7 {
                assert_eq!(
                    *state,
                    VesselState::Transit {
                        from_loc: 0,
                        to_loc: 2,
                        arrives_at_tick: 7
                    }
                );
            } else {
                assert_eq!(*state, VesselState::Idle { location: 2 });
            }
        }
    }

    #[test]
    fn cannot_set_destination_for_nonexistent_vessel() {
        let mut manager = setup_manager();
        let result = manager.process_command(Command::SetDestination {
            vessel_id: "not_real".to_string(),
            destination: 1,
        });
        assert!(matches!(result, Err(CommandError::VesselNotFound(_))));
    }

    #[test]
    fn cannot_set_destination_to_invalid_location() {
        let mut manager = setup_manager();
        let result = manager.process_command(Command::SetDestination {
            vessel_id: "v1".to_string(),
            destination: 10,
        });
        assert!(matches!(result, Err(CommandError::InvalidLocation(_))));
    }

    #[test]
    fn get_state_is_no_op() {
        let mut manager = setup_manager();
        let before_state = manager.get_world_state();
        manager
            .process_command(Command::GetState {})
            .expect("GetState should succeed");
        assert_eq!(manager.get_world_state(), before_state);
    }
}
