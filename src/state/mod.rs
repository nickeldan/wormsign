use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::mem::take;
use std::sync::Arc;

use derive_more::{Display, From};
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

pub type Location = usize;
pub type Tick = usize;
pub type Inventory = u32;

/// Invariants:
///
/// * `travel_times` is a square array with side length equal to the number of locations.
/// * `dock_throughput`'s length is equal to the number of locations.
/// * `planned_throughput[location].len()` is never more than `dock_throughput[location]`.
/// * `past_states` is never empty.
/// * Vessels are never added or removed.
/// * `vessel_ids` contains all vessel names referenced by other fields within the manager.
#[derive(Debug)]
pub struct Manager {
    travel_times: Vec<Vec<Tick>>,
    dock_throughput: Vec<Inventory>,
    planned_state: State,
    planned_throughput: HashMap<Location, HashSet<Arc<str>>>,
    planned_load_operations: HashMap<Arc<str>, LoadOperation>,
    past_states: Vec<State>,
    vessel_ids: HashSet<Arc<str>>,
}

impl Manager {
    /// # Arguments
    ///
    /// * `vessels` - Iterator of vessel names and initial locations.
    /// * `travel_times` - Iterable of lists of travel times so that `travel_times[k][j]` is the number of
    ///   ticks it takes to travel from location `k` to location `j`.  `travel_times[k][j]` must be 0 if and
    ///   only if `k` equals `j`.
    /// * `dock_throughput` - List of cargo throughputs for each location.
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
        let travel_times: Vec<Vec<Tick>> = travel_times
            .into_iter()
            .map(|i| i.into_iter().collect())
            .collect();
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

        let dock_throughput: Vec<_> = dock_throughput.into_iter().collect();
        if dock_throughput.len() != num_locations {
            return Err("Dock throughput length must equal the number of locations"
                .to_string()
                .into());
        }

        let cargo_manifest = match validate_and_normalize_cargo_manifest(cargo_manifest, num_locations) {
            Ok(manifest) => manifest,
            Err(e) => return Err(e.to_string().into()),
        };

        let mut vessel_ids = HashSet::new();
        let mut vessel_data_map = HashMap::new();
        for (vessel_id, location) in vessels.into_iter() {
            let vessel_id: Arc<str> = Arc::from(vessel_id.as_ref());
            if location >= num_locations {
                return Err(format!(r#"Invalid location ({location}) for vessel "{vessel_id}""#).into());
            }

            if vessel_data_map
                .insert(vessel_id.clone(), VesselData::new(location))
                .is_some()
            {
                return Err(format!(r#"Duplicate vessel name ("{vessel_id}") found"#).into());
            }
            vessel_ids.insert(vessel_id.clone());
        }

        let planned_state = State {
            vessels: vessel_data_map,
            cargo_manifest,
        };

        Ok(Self {
            travel_times,
            dock_throughput,
            planned_state: planned_state.clone(),
            planned_throughput: HashMap::new(),
            planned_load_operations: HashMap::new(),
            past_states: vec![planned_state],
            vessel_ids,
        })
    }

    pub fn num_locations(&self) -> Location {
        self.travel_times.len()
    }

    pub fn get_world_state(&self) -> WorldState {
        let mut vessels: HashMap<_, _> = self
            .planned_state
            .vessels
            .iter()
            .map(|(vessel_id, data)| (vessel_id.to_string(), data.clone()))
            .collect();
        let mut cargo = self.planned_state.cargo_manifest.clone();

        for (vessel_id, operation) in &self.planned_load_operations {
            match operation {
                LoadOperation::Load { cargo } => {
                    let data = vessels
                        .get_mut(vessel_id.as_ref())
                        .expect("Cannot have load operation for nonexistent vessel");
                    data.add_cargo(cargo.clone());
                }
                LoadOperation::Unload { .. } => (),
                LoadOperation::Swap {
                    new_unloaded_cargo_location,
                    loaded_cargo,
                    unloaded_cargo,
                } => {
                    let data = vessels
                        .get_mut(vessel_id.as_ref())
                        .expect("Cannot have load operation for nonexistent vessel");
                    data.add_cargo(loaded_cargo.clone());
                    let mut unloaded_cargo = unloaded_cargo.clone();
                    unloaded_cargo.location = *new_unloaded_cargo_location;
                    cargo.add_cargo(unloaded_cargo);
                }
            }
        }

        WorldState {
            tick: self.current_tick(),
            vessels,
            cargo,
        }
    }

    pub fn get_world_state_at(&self, tick: Tick) -> Result<WorldState, CommandError> {
        let Some(state) = self.past_states.get(tick) else {
            return Err(CommandError::InvalidTick {
                tick,
                current_tick: self.current_tick(),
            });
        };
        let vessels: HashMap<_, _> = state
            .vessels
            .iter()
            .map(|(vessel_id, data)| (vessel_id.to_string(), data.clone()))
            .collect();
        Ok(WorldState {
            tick,
            vessels,
            cargo: state.cargo_manifest.clone(),
        })
    }

    pub fn current_tick(&self) -> Tick {
        self.past_states
            .len()
            .checked_sub(1)
            .expect("There must always be a commited state")
    }

    pub fn process_command(&mut self, command: Command) -> Result<(), CommandError> {
        match command {
            Command::Tick { cargo_manifest } => self.process_tick(cargo_manifest),
            Command::GetState {} => Ok(()),
            Command::GetStateAt { tick: _ } => Ok(()),
            Command::SetDestination {
                vessel_id,
                destination,
            } => self.process_set_destination(vessel_id, destination),
            Command::Dock { vessel_id } => self.process_dock(vessel_id),
            Command::Undock { vessel_id } => self.process_undock(vessel_id),
            Command::Load {
                vessel_id,
                destination,
            } => self.process_load(vessel_id, destination),
            Command::Unload { vessel_id } => self.process_unload(vessel_id),
            Command::Swap {
                vessel_id,
                load_destination,
                unload_destination,
            } => self.process_swap(vessel_id, load_destination, unload_destination),
        }
    }

    fn process_tick(&mut self, cargo_manifest: Option<Vec<Cargo>>) -> Result<(), CommandError> {
        let cargo_manifest =
            validate_and_normalize_cargo_manifest(cargo_manifest.unwrap_or_default(), self.num_locations())?;

        let new_tick = self.current_tick() + 1;
        for vessel_data in self.planned_state.vessels.values_mut() {
            if let VesselState::Transit {
                to_loc,
                arrives_at_tick,
                ..
            } = vessel_data.state
                && arrives_at_tick == new_tick
            {
                vessel_data.state = VesselState::Idle { location: to_loc };
            }
        }

        for (vessel_id, operation) in take(&mut self.planned_load_operations) {
            match operation {
                LoadOperation::Load { cargo } => {
                    let data = self
                        .planned_state
                        .vessels
                        .get_mut(&vessel_id)
                        .expect("Cannot have load operation for nonexistent vessel");
                    data.add_cargo(cargo);
                }
                LoadOperation::Unload { .. } => (),
                LoadOperation::Swap {
                    new_unloaded_cargo_location,
                    loaded_cargo,
                    mut unloaded_cargo,
                } => {
                    let data = self
                        .planned_state
                        .vessels
                        .get_mut(&vessel_id)
                        .expect("Cannot have load operation for nonexistent vessel");
                    data.add_cargo(loaded_cargo);
                    unloaded_cargo.location = new_unloaded_cargo_location;
                    self.planned_state.cargo_manifest.add_cargo(unloaded_cargo);
                }
            }
        }
        self.planned_throughput.clear();

        for cargo in cargo_manifest {
            self.planned_state.cargo_manifest.add_cargo(cargo);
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

        let VesselData {
            cargo,
            state: VesselState::Idle { location },
        } = self.vessel_data(&vessel_id)?
        else {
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
        let data = VesselData {
            cargo: cargo.clone(),
            state,
        };
        self.planned_state
            .vessels
            .insert(self.lookup_vessel_id(&vessel_id), data);

        Ok(())
    }

    fn process_dock(&mut self, vessel_id: String) -> Result<(), CommandError> {
        let Some(location) = self.vessel_data(&vessel_id)?.state.location() else {
            return Err(CommandError::VesselInTransit(vessel_id));
        };
        // The success of `vessel_data` guarantees success here.
        let data = self.planned_vessel_data_mut(&vessel_id).unwrap();
        data.state = VesselState::Docked { location };
        Ok(())
    }

    fn process_undock(&mut self, vessel_id: String) -> Result<(), CommandError> {
        let Some(location) = self.vessel_data(&vessel_id)?.state.location() else {
            return Err(CommandError::VesselInTransit(vessel_id));
        };
        // The success of `vessel_data` guarantees success here.
        let data = self.planned_vessel_data_mut(&vessel_id).unwrap();
        data.state = VesselState::Idle { location };

        if let Some(operation) = self.planned_load_operations.remove(vessel_id.as_str()) {
            self.undo_load_operation(&vessel_id, operation);
        }
        for records in self.planned_throughput.values_mut() {
            if records.remove(vessel_id.as_str()) {
                break;
            }
        }

        Ok(())
    }

    fn process_load(&mut self, vessel_id: String, destination: Location) -> Result<(), CommandError> {
        let location = self.get_vessel_location_for_load_operation(&vessel_id)?;
        let reservation = self.get_throughput_reservation(&vessel_id, location)?;

        let Ok(index) = self
            .planned_state
            .cargo_manifest
            .binary_search_by_key(&(location, destination), Cargo::sort_key)
        else {
            self.cancel_throughput_reservation(reservation);
            return Err(CommandError::NoCargoAtLocation {
                location,
                destination,
            });
        };
        let cargo = self.planned_state.cargo_manifest.remove(index);

        self.stage_load_operation(&vessel_id, location, LoadOperation::Load { cargo });
        Ok(())
    }

    fn process_unload(&mut self, vessel_id: String) -> Result<(), CommandError> {
        let location = self.get_vessel_location_for_load_operation(&vessel_id)?;
        let reservation = self.get_throughput_reservation(&vessel_id, location)?;

        // The success of `get_vessel_location_for_load_operation` guarantees success here.
        let data = self.planned_vessel_data_mut(&vessel_id).unwrap();
        let Some(index) = data.cargo.iter().position(|c| c.destination == location) else {
            self.cancel_throughput_reservation(reservation);
            return Err(CommandError::NoCargoOnVessel {
                vessel_id,
                destination: location,
            });
        };
        let cargo = data.cargo.remove(index);

        let cargo = Cargo {
            location,
            destination: cargo.destination,
            quantity: cargo.quantity,
        };
        self.stage_load_operation(&vessel_id, location, LoadOperation::Unload { cargo });
        Ok(())
    }

    fn process_swap(
        &mut self,
        vessel_id: String,
        load_destination: Location,
        unload_destination: Location,
    ) -> Result<(), CommandError> {
        let location = self.get_vessel_location_for_load_operation(&vessel_id)?;
        let reservation = self.get_throughput_reservation(&vessel_id, location)?;

        let Ok(load_index) = self
            .planned_state
            .cargo_manifest
            .binary_search_by_key(&(location, load_destination), Cargo::sort_key)
        else {
            self.cancel_throughput_reservation(reservation);
            return Err(CommandError::NoCargoAtLocation {
                location,
                destination: load_destination,
            });
        };

        // The success of `get_vessel_location_for_load_operation` guarantees success here.
        let data = self.planned_vessel_data_mut(&vessel_id).unwrap();
        let Some(unload_index) = data
            .cargo
            .iter()
            .position(|c| c.destination == unload_destination)
        else {
            self.cancel_throughput_reservation(reservation);
            return Err(CommandError::NoCargoOnVessel {
                vessel_id,
                destination: unload_destination,
            });
        };

        let unloaded_cargo = data.cargo.remove(unload_index);
        let unloaded_cargo = Cargo {
            location,
            destination: unloaded_cargo.destination,
            quantity: unloaded_cargo.quantity,
        };
        let loaded_cargo = self.planned_state.cargo_manifest.remove(load_index);
        self.stage_load_operation(
            &vessel_id,
            location,
            LoadOperation::Swap {
                new_unloaded_cargo_location: location,
                loaded_cargo,
                unloaded_cargo,
            },
        );
        Ok(())
    }

    fn get_vessel_location_for_load_operation(&self, vessel_id: &str) -> Result<Location, CommandError> {
        let data = self.vessel_data(vessel_id)?;
        if let VesselState::Docked { location } = data.state {
            Ok(location)
        } else {
            Err(CommandError::VesselNotDocked(vessel_id.to_string()))
        }
    }

    fn get_throughput_reservation<'a>(
        &mut self,
        vessel_id: &'a str,
        location: Location,
    ) -> Result<ThroughputReservation<'a>, CommandError> {
        let vessel_id_arc = self.lookup_vessel_id(vessel_id);
        let mut throughput_records = match self.planned_throughput.entry(location) {
            Entry::Occupied(entry) => entry,
            Entry::Vacant(entry) => entry.insert_entry(HashSet::default()),
        };
        let throughput_records = throughput_records.get_mut();
        let capacity = self.dock_throughput[location];

        let did_insert_record = if Inventory::try_from(throughput_records.len())
            .expect("Number of planned throughput entries must not overflow")
            == capacity
        {
            if !throughput_records.contains(vessel_id) {
                return Err(CommandError::ThroughputExceeded { location, capacity });
            }
            false
        } else {
            throughput_records.insert(vessel_id_arc)
        };

        Ok(ThroughputReservation {
            vessel_id,
            location,
            did_insert_record,
        })
    }

    fn cancel_throughput_reservation(&mut self, reservation: ThroughputReservation) {
        if !reservation.did_insert_record {
            return;
        }
        let throughput_records = self
            .planned_throughput
            .get_mut(&reservation.location)
            .expect("Cannot cancel throughput for invalid location");
        throughput_records.remove(reservation.vessel_id);
    }

    fn stage_load_operation(&mut self, vessel_id: &str, location: Location, operation: LoadOperation) {
        if let Some(previous_operation) = self
            .planned_load_operations
            .insert(self.lookup_vessel_id(vessel_id), operation)
        {
            self.undo_load_operation(vessel_id, previous_operation);
        }
        // This is to cover the case that we staged an undock but then decided on a load operation.
        self.planned_vessel_data_mut(vessel_id)
            .expect("There cannot be a load operation for a nonexistent vessel")
            .state = VesselState::Docked { location };
    }

    fn undo_load_operation(&mut self, vessel_id: &str, operation: LoadOperation) {
        match operation {
            LoadOperation::Load { cargo } => self.planned_state.cargo_manifest.add_cargo(cargo),
            LoadOperation::Unload { cargo } => {
                let data = self
                    .planned_vessel_data_mut(vessel_id)
                    .expect("There cannot be a load operation for a nonexistent vessel");
                data.add_cargo(cargo);
            }
            LoadOperation::Swap {
                loaded_cargo,
                unloaded_cargo,
                ..
            } => {
                self.planned_state.cargo_manifest.add_cargo(loaded_cargo);
                let data = self
                    .planned_vessel_data_mut(vessel_id)
                    .expect("There cannot be a load operation for a nonexistent vessel");
                data.add_cargo(unloaded_cargo);
            }
        }
    }

    fn vessel_data(&self, vessel_id: &str) -> Result<&VesselData, CommandError> {
        match self
            .past_states
            .last()
            .expect("There must always be a committed state")
            .vessels
            .get(vessel_id)
        {
            Some(state) => Ok(state),
            None => Err(CommandError::VesselNotFound(vessel_id.to_string())),
        }
    }

    fn planned_vessel_data_mut(&mut self, vessel_id: &str) -> Result<&mut VesselData, CommandError> {
        match self.planned_state.vessels.get_mut(vessel_id) {
            Some(state) => Ok(state),
            None => Err(CommandError::VesselNotFound(vessel_id.to_string())),
        }
    }

    fn lookup_vessel_id(&self, vessel_id: &str) -> Arc<str> {
        self.vessel_ids
            .get(vessel_id)
            .expect("vessel_ids must contain all IDs")
            .clone()
    }
}

#[derive(Debug, Clone)]
struct State {
    vessels: HashMap<Arc<str>, VesselData>,
    cargo_manifest: Vec<Cargo>,
}

#[derive(Debug)]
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

struct ThroughputReservation<'a> {
    vessel_id: &'a str,
    location: Location,
    did_insert_record: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldState {
    pub tick: Tick,
    pub vessels: HashMap<String, VesselData>,
    pub cargo: Vec<Cargo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VesselData {
    #[serde(flatten)]
    pub state: VesselState,
    pub cargo: Vec<VesselCargo>,
}

impl VesselData {
    fn new(location: Location) -> Self {
        Self {
            state: VesselState::Idle { location },
            cargo: Vec::new(),
        }
    }
}

impl AddCargo for VesselData {
    fn add_cargo(&mut self, cargo: Cargo) {
        match self
            .cargo
            .binary_search_by_key(&cargo.destination, |c| c.destination)
        {
            Ok(index) => {
                let current_quantity = &mut self.cargo[index].quantity;
                if let Some(new_quantity) = (*current_quantity).checked_add(cargo.quantity) {
                    *current_quantity = new_quantity;
                } else {
                    panic!("Inventory overflow ({} + {})", *current_quantity, cargo.quantity);
                }
            }
            Err(index) => self.cargo.insert(
                index,
                VesselCargo {
                    destination: cargo.destination,
                    quantity: cargo.quantity,
                },
            ),
        }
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

/// # Examples
///
/// ```
/// use wormsign::state::VesselState;
/// let state = VesselState::Idle { location: 0 };
/// assert_eq!(state.location(), Some(0));
/// ```
///
/// ```
/// use wormsign::state::VesselState;
/// let state = VesselState::Docked { location: 0 };
/// assert_eq!(state.location(), Some(0));
/// ```
///
/// ```
/// use wormsign::state::VesselState;
/// let state = VesselState::Transit {
///     from_loc: 0,
///     to_loc: 1,
///     arrives_at_tick: 2,
/// };
/// assert!(state.location().is_none());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum VesselState {
    Idle {
        location: Location,
    },
    Docked {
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

impl VesselState {
    pub fn location(&self) -> Option<Location> {
        match self {
            Self::Idle { location } => Some(*location),
            Self::Docked { location } => Some(*location),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cargo {
    pub location: Location,
    pub destination: Location,
    pub quantity: Inventory,
}

impl Cargo {
    pub fn sort_key(&self) -> (Location, Location) {
        (self.location, self.destination)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VesselCargo {
    pub destination: Location,
    pub quantity: Inventory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", content = "parameters", rename_all = "snake_case")]
pub enum Command {
    Tick {
        #[serde(skip_serializing_if = "Option::is_none")]
        cargo_manifest: Option<Vec<Cargo>>,
    },
    // We're not using unit variants since the spec requires that even commands without arguments be
    // serialized as an empty hash map.
    GetState {},
    GetStateAt {
        tick: Tick,
    },
    SetDestination {
        vessel_id: String,
        destination: Location,
    },
    Dock {
        vessel_id: String,
    },
    Undock {
        vessel_id: String,
    },
    Load {
        vessel_id: String,
        destination: Location,
    },
    Unload {
        vessel_id: String,
    },
    Swap {
        vessel_id: String,
        load_destination: Location,
        unload_destination: Location,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error("vessel {0} not found")]
    VesselNotFound(String),
    #[error("vessel {0} is in transit")]
    VesselInTransit(String),
    #[error("vessel {0} is not idle")]
    VesselNotIdle(String),
    #[error("vessel {0} is not docked")]
    VesselNotDocked(String),
    #[error("location {0} is invalid")]
    InvalidLocation(Location),
    #[error("operation exceeds dock throughput of {capacity} at location {location}")]
    ThroughputExceeded { location: Location, capacity: Inventory },
    #[error("no cargo at location {location} bound for location {destination}")]
    NoCargoAtLocation {
        location: Location,
        destination: Location,
    },
    #[error("no cargo on vessel {vessel_id} bound for location {destination}")]
    NoCargoOnVessel {
        vessel_id: String,
        destination: Location,
    },
    #[error("tick {tick} is in the future (current tick: {current_tick})")]
    InvalidTick { tick: Tick, current_tick: Tick },
}

trait AddCargo {
    fn add_cargo(&mut self, cargo: Cargo);
}

impl AddCargo for Vec<Cargo> {
    fn add_cargo(&mut self, cargo: Cargo) {
        match self.binary_search_by_key(&cargo.sort_key(), Cargo::sort_key) {
            Ok(index) => {
                let current_quantity = &mut self[index].quantity;
                if let Some(new_quantity) = (*current_quantity).checked_add(cargo.quantity) {
                    *current_quantity = new_quantity;
                } else {
                    panic!("Inventory overflow ({} + {})", *current_quantity, cargo.quantity);
                }
            }
            Err(index) => self.insert(index, cargo),
        }
    }
}

fn validate_and_normalize_cargo_manifest(
    manifest: impl IntoIterator<Item = Cargo>,
    num_locations: Location,
) -> Result<Vec<Cargo>, CommandError> {
    let mut new_manifest = Vec::new();
    for cargo in manifest {
        if cargo.location >= num_locations {
            return Err(CommandError::InvalidLocation(cargo.location));
        }
        if cargo.destination >= num_locations {
            return Err(CommandError::InvalidLocation(cargo.destination));
        }
        new_manifest.add_cargo(cargo);
    }
    Ok(new_manifest)
}
