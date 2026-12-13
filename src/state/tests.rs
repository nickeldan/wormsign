use serde_json::to_string;

use super::*;

trait TestExt {
    fn do_tick(&mut self, cargo_manifest: Option<Vec<Cargo>>);
    fn do_set_destination(&mut self, vessel_id: &str, destination: Location);
    fn do_dock(&mut self, vessel_id: &str);
    fn do_undock(&mut self, vessel_id: &str);
    fn do_load(&mut self, vessel_id: &str, destination: Location);
    fn do_unload(&mut self, vessel_id: &str);
    fn do_swap(&mut self, vessel_id: &str, load_destination: Location, unload_destination: Location);
}

impl TestExt for Manager {
    fn do_tick(&mut self, cargo_manifest: Option<Vec<Cargo>>) {
        self.process_command(Command::Tick { cargo_manifest })
            .expect("Tick should succeed");
    }

    fn do_set_destination(&mut self, vessel_id: &str, destination: Location) {
        self.process_command(Command::SetDestination {
            vessel_id: vessel_id.to_string(),
            destination,
        })
        .expect("SetDestination should succeed");
    }

    fn do_dock(&mut self, vessel_id: &str) {
        self.process_command(Command::Dock {
            vessel_id: vessel_id.to_string(),
        })
        .expect("Dock should succeed");
    }

    fn do_undock(&mut self, vessel_id: &str) {
        self.process_command(Command::Undock {
            vessel_id: vessel_id.to_string(),
        })
        .expect("Undock should succeed");
    }

    fn do_load(&mut self, vessel_id: &str, destination: Location) {
        self.process_command(Command::Load {
            vessel_id: vessel_id.to_string(),
            destination,
        })
        .expect("Load should succeed");
    }

    fn do_unload(&mut self, vessel_id: &str) {
        self.process_command(Command::Unload {
            vessel_id: vessel_id.to_string(),
        })
        .expect("Unload should succeed");
    }

    fn do_swap(&mut self, vessel_id: &str, load_destination: Location, unload_destination: Location) {
        self.process_command(Command::Swap {
            vessel_id: vessel_id.to_string(),
            load_destination,
            unload_destination,
        })
        .expect("Swap should succeed");
    }
}

fn check_send_and_sync<T>(_value: &T)
where
    T: Send + Sync,
{
}

fn no_vessels() -> Vec<(&'static str, Location)> {
    Vec::new()
}

fn setup_manager() -> Manager {
    let vessels = [("v1", 0), ("v2", 2)];
    let travel_times = [[0, 4, 7], [4, 0, 3], [7, 3, 0]];
    let dock_throughput = [1, 2, 3];
    Manager::new(vessels, travel_times, dock_throughput, []).expect("Manager should build")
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
    let command = Command::GetState {};
    let serialized = to_string(&command).expect("Command should serialize");
    assert_eq!(serialized, r#"{"command":"get_state","parameters":{}}"#);
}

#[test]
fn manager_implements_send_and_sync() {
    let manager = setup_manager();
    check_send_and_sync(&manager);
}

#[test]
fn manager_construction_happy_path() {
    setup_manager();
}

#[test]
fn travel_times_cannot_be_empty() {
    let travel_times: Vec<Vec<Tick>> = vec![];
    let manager = Manager::new(no_vessels(), travel_times, [], []);
    assert!(manager.is_err());
}

#[test]
fn travel_time_vector_must_have_proper_length() {
    let travel_times = vec![vec![0], vec![1, 0]];
    let manager = Manager::new(no_vessels(), travel_times, [1, 1], []);
    assert!(manager.is_err());
}

#[test]
fn travel_time_to_same_destination_must_be_zero() {
    let travel_times = vec![vec![1, 1], vec![1, 0]];
    let manager = Manager::new(no_vessels(), travel_times, [1, 1], []);
    assert!(manager.is_err());
}

#[test]
fn travel_time_to_different_destination_must_not_be_zero() {
    let travel_times = vec![vec![0, 0], vec![1, 0]];
    let manager = Manager::new(no_vessels(), travel_times, [1, 1], []);
    assert!(manager.is_err());
}

#[test]
fn vessel_must_have_valid_location() {
    let travel_times = vec![vec![0, 1], vec![1, 0]];
    let manager = Manager::new([("v1", 5)], travel_times, [1, 1], []);
    assert!(manager.is_err());
}

#[test]
fn vessel_names_cannot_be_repeated() {
    let travel_times = vec![vec![0, 1], vec![1, 0]];
    let manager = Manager::new([("v1", 0), ("v1", 1)], travel_times, [1, 1], []);
    assert!(manager.is_err());
}

#[test]
fn dock_throughput_must_match_number_of_locations() {
    let travel_times = vec![vec![0, 1], vec![1, 0]];
    let manager = Manager::new(no_vessels(), travel_times, [1], []);
    assert!(manager.is_err());
}

#[test]
fn cargo_manifest_location_must_be_valid() {
    let travel_times = vec![vec![0, 1], vec![1, 0]];
    let cargo_manifest = [Cargo {
        location: 5,
        destination: 1,
        quantity: 1,
    }];
    let manager = Manager::new(no_vessels(), travel_times, [1, 1], cargo_manifest);
    assert!(manager.is_err());
}

#[test]
fn cargo_manifest_destination_must_be_valid() {
    let travel_times = vec![vec![0, 1], vec![1, 0]];
    let cargo_manifest = [Cargo {
        location: 0,
        destination: 5,
        quantity: 1,
    }];
    let manager = Manager::new(no_vessels(), travel_times, [1, 1], cargo_manifest);
    assert!(manager.is_err());
}

#[test]
fn set_destination() {
    let mut manager = setup_manager();
    manager.do_set_destination("v1", 2);
    for tick in 1..8 {
        manager.do_tick(None);
        let state = &manager.planned_state.vessels.get("v1").unwrap().state;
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
fn set_destination_can_be_issued_twice() {
    let mut manager = setup_manager();
    manager.do_set_destination("v1", 2);
    manager.do_set_destination("v1", 1);
    let state = &manager.planned_state.vessels.get("v1").unwrap().state;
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
    manager.do_set_destination("v1", 0);
    let state = &manager.planned_state.vessels.get("v1").unwrap().state;
    assert_eq!(*state, VesselState::Idle { location: 0 });
}

#[test]
fn cannot_set_destination_on_vessel_already_in_transit() {
    let mut manager = setup_manager();
    manager.do_set_destination("v1", 2);
    manager.do_tick(None);
    let result = manager.process_command(Command::SetDestination {
        vessel_id: "v1".to_string(),
        destination: 1,
    });
    assert!(matches!(result, Err(CommandError::VesselNotIdle(_))));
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

#[test]
fn get_state_at_is_no_op() {
    let mut manager = setup_manager();
    let before_state = manager.get_world_state();
    manager
        .process_command(Command::GetStateAt { tick: 0 })
        .expect("GetState should succeed");
    assert_eq!(manager.get_world_state(), before_state);
}

#[test]
fn retrieve_past_state() {
    let mut manager = setup_manager();
    manager.do_set_destination("v1", 1);
    manager.do_tick(None);
    let state = manager
        .get_world_state_at(0)
        .expect("get_world_state_at should succeed");
    assert_eq!(state.tick, 0);
    let vessel_state = &state.vessels.get("v1").expect("Vessel should be in state").state;
    assert!(matches!(*vessel_state, VesselState::Idle { location: 0 }));
}

#[test]
fn cannot_retrieve_future_state() {
    let manager = setup_manager();
    let result = manager.get_world_state_at(1);
    assert!(matches!(
        result,
        Err(CommandError::InvalidTick {
            tick: 1,
            current_tick: 0
        })
    ));
}

#[test]
fn dock() {
    let mut manager = setup_manager();
    manager.do_dock("v1");
    let state = &manager.planned_state.vessels.get("v1").unwrap().state;
    assert_eq!(*state, VesselState::Docked { location: 0 });
}

#[test]
fn cannot_dock_nonexistent_vessel() {
    let mut manager = setup_manager();
    let result = manager.process_command(Command::Dock {
        vessel_id: "nonexistent".to_string(),
    });
    assert!(matches!(result, Err(CommandError::VesselNotFound(_))));
}

#[test]
fn dock_is_idempotent() {
    let mut manager = setup_manager();
    manager.do_dock("v1");
    manager.do_dock("v1");
}

#[test]
fn cannot_dock_a_vessel_in_transit() {
    let mut manager = setup_manager();
    manager.do_set_destination("v1", 2);
    manager.do_tick(None);
    let result = manager.process_command(Command::Dock {
        vessel_id: "v1".to_string(),
    });
    assert!(matches!(result, Err(CommandError::VesselInTransit(_))));
}

#[test]
fn cannot_set_destination_for_docked_vessel() {
    let mut manager = setup_manager();
    manager.do_dock("v1");
    manager.do_tick(None);
    let result = manager.process_command(Command::SetDestination {
        vessel_id: "v1".to_string(),
        destination: 1,
    });
    assert!(matches!(result, Err(CommandError::VesselNotIdle(_))));
}

#[test]
fn undock() {
    let mut manager = setup_manager();
    manager.do_dock("v1");
    manager.do_tick(None);
    manager.do_undock("v1");
    let state = &manager.planned_state.vessels.get("v1").unwrap().state;
    assert_eq!(*state, VesselState::Idle { location: 0 });
}

#[test]
fn cannot_undock_nonexistent_vessel() {
    let mut manager = setup_manager();
    let result = manager.process_command(Command::Undock {
        vessel_id: "nonexistent".to_string(),
    });
    assert!(matches!(result, Err(CommandError::VesselNotFound(_))));
}

#[test]
fn undock_is_idempotent() {
    let mut manager = setup_manager();
    manager.do_undock("v1");
    let state = &manager.planned_state.vessels.get("v1").unwrap().state;
    assert_eq!(*state, VesselState::Idle { location: 0 });
}

#[test]
fn cannot_undock_a_vessel_in_transit() {
    let mut manager = setup_manager();
    manager.do_set_destination("v1", 2);
    manager.do_tick(None);
    let result = manager.process_command(Command::Undock {
        vessel_id: "v1".to_string(),
    });
    assert!(matches!(result, Err(CommandError::VesselInTransit(_))));
}

#[test]
fn tick_with_cargo_manifest() {
    let mut manager = setup_manager();
    let cargo_manifest = Some(vec![Cargo {
        location: 0,
        destination: 1,
        quantity: 5,
    }]);
    manager.do_tick(cargo_manifest);
}

#[test]
fn cargo_manifest_with_duplicates_is_normalized() {
    let mut manager = setup_manager();
    let cargo_manifest = Some(vec![
        Cargo {
            location: 0,
            destination: 1,
            quantity: 2,
        },
        Cargo {
            location: 0,
            destination: 1,
            quantity: 3,
        },
    ]);
    manager.do_tick(cargo_manifest);
    assert_eq!(
        manager.planned_state.cargo_manifest,
        vec![Cargo {
            location: 0,
            destination: 1,
            quantity: 5
        }]
    );
}

#[test]
fn manifest_in_tick_must_have_valid_cargo() {
    let mut manager = setup_manager();

    let cargo_manifest = Some(vec![Cargo {
        location: 5,
        destination: 1,
        quantity: 5,
    }]);
    let result = manager.process_command(Command::Tick { cargo_manifest });
    assert!(matches!(result, Err(CommandError::InvalidLocation(5))));

    let cargo_manifest = Some(vec![Cargo {
        location: 0,
        destination: 5,
        quantity: 5,
    }]);
    let result = manager.process_command(Command::Tick { cargo_manifest });
    assert!(matches!(result, Err(CommandError::InvalidLocation(5))));
}

#[test]
fn load() {
    let mut manager = setup_manager();

    manager.do_dock("v1");

    let cargo_manifest = Some(vec![Cargo {
        location: 0,
        destination: 1,
        quantity: 5,
    }]);
    manager.do_tick(cargo_manifest);

    manager.do_load("v1", 1);
    manager.do_tick(None);

    assert!(manager.planned_state.cargo_manifest.is_empty());
    assert_eq!(
        manager.planned_state.vessels.get("v1").unwrap().cargo,
        vec![VesselCargo {
            destination: 1,
            quantity: 5
        }]
    );
}

#[test]
fn staged_load_is_visible_before_tick() {
    let mut manager = setup_manager();

    manager.do_dock("v1");

    let cargo = Cargo {
        location: 0,
        destination: 1,
        quantity: 5,
    };
    manager.do_tick(Some(vec![cargo.clone()]));

    manager.do_load("v1", 1);
    let world = manager.get_world_state();

    assert_eq!(world.cargo, Vec::new());
    assert_eq!(
        world.vessels.get("v1").unwrap().cargo,
        vec![VesselCargo {
            destination: cargo.destination,
            quantity: cargo.quantity
        }]
    );
}

#[test]
fn staged_swap_is_visible_before_tick() {
    let mut manager = setup_manager();

    manager.do_dock("v1");
    manager.do_tick(Some(vec![
        Cargo {
            location: 0,
            destination: 2,
            quantity: 1,
        },
        Cargo {
            location: 1,
            destination: 0,
            quantity: 1,
        },
    ]));
    manager.do_load("v1", 2);
    manager.do_tick(None);
    manager.do_undock("v1");
    manager.do_tick(None);
    manager.do_set_destination("v1", 1);
    for _ in 0..4 {
        manager.do_tick(None);
    }
    manager.do_dock("v1");
    manager.do_tick(None);

    manager.do_swap("v1", 0, 2);
    let staged_world = manager.get_world_state();

    assert_eq!(
        staged_world.cargo,
        vec![Cargo {
            location: 1,
            destination: 2,
            quantity: 1
        }]
    );
    assert_eq!(
        staged_world.vessels.get("v1").unwrap().cargo,
        vec![VesselCargo {
            destination: 0,
            quantity: 1
        }]
    );

    manager.do_tick(None);
    let committed_world = manager.get_world_state();
    assert_eq!(staged_world.cargo, committed_world.cargo);
    assert_eq!(staged_world.vessels, committed_world.vessels);
}

#[test]
fn cannot_load_onto_nonexistent_vessel() {
    let mut manager = setup_manager();
    let cargo_manifest = Some(vec![Cargo {
        location: 0,
        destination: 1,
        quantity: 5,
    }]);
    manager.do_tick(cargo_manifest);

    let result = manager.process_command(Command::Load {
        vessel_id: "nonexistent".to_string(),
        destination: 2,
    });
    assert!(matches!(result, Err(CommandError::VesselNotFound(_))));
}

#[test]
fn cannot_load_if_vessel_isnt_docked() {
    let mut manager = setup_manager();
    let cargo_manifest = Some(vec![Cargo {
        location: 0,
        destination: 1,
        quantity: 5,
    }]);
    manager.do_tick(cargo_manifest);

    let result = manager.process_command(Command::Load {
        vessel_id: "v1".to_string(),
        destination: 1,
    });
    assert!(matches!(result, Err(CommandError::VesselNotDocked(_))));
}

#[test]
fn load_after_undock_in_same_tick_redocks_vessel() {
    let mut manager = setup_manager();

    manager.do_dock("v1");
    manager.do_tick(Some(vec![Cargo {
        location: 0,
        destination: 1,
        quantity: 5,
    }]));

    manager.do_undock("v1");
    manager.do_load("v1", 1);

    assert_eq!(
        manager.planned_state.vessels["v1"].state,
        VesselState::Docked { location: 0 }
    );
}

#[test]
fn cannot_load_if_no_cargo() {
    let mut manager = setup_manager();
    manager.do_dock("v1");
    manager.do_tick(None);
    let result = manager.process_command(Command::Load {
        vessel_id: "v1".to_string(),
        destination: 1,
    });
    assert!(matches!(
        result,
        Err(CommandError::NoCargoAtLocation {
            location: 0,
            destination: 1
        })
    ));
}

#[test]
fn cannot_load_cargo_twice() {
    let mut manager = setup_manager();

    manager.do_dock("v1");
    let cargo_manifest = Some(vec![Cargo {
        location: 0,
        destination: 1,
        quantity: 1,
    }]);
    manager.do_tick(cargo_manifest);

    manager.do_load("v1", 1);
    let result = manager.process_command(Command::Load {
        vessel_id: "v1".to_string(),
        destination: 1,
    });
    assert!(matches!(result, Err(CommandError::NoCargoAtLocation { .. })));
}

#[test]
fn dock_after_load_keeps_cargo() {
    let mut manager = setup_manager();

    manager.do_dock("v1");
    let cargo_manifest = Some(vec![Cargo {
        location: 0,
        destination: 1,
        quantity: 1,
    }]);
    manager.do_tick(cargo_manifest);

    manager.do_load("v1", 1);
    manager.do_dock("v1");
    manager.do_tick(None);
    let cargo = &manager.planned_state.vessels.get("v1").unwrap().cargo;
    assert!(!cargo.is_empty());
}

#[test]
fn unload() {
    let mut manager = setup_manager();

    manager.do_dock("v1");
    let cargo_manifest = Some(vec![Cargo {
        location: 0,
        destination: 1,
        quantity: 5,
    }]);
    manager.do_tick(cargo_manifest);

    manager.do_load("v1", 1);
    manager.do_tick(None);

    manager.do_undock("v1");
    manager.do_tick(None);

    manager.do_set_destination("v1", 1);
    for _ in 0..4 {
        manager.do_tick(None);
    }

    manager.do_dock("v1");
    manager.do_tick(None);

    manager.do_unload("v1");
    manager.do_tick(None);

    let data = manager.planned_state.vessels.get("v1").unwrap();
    assert!(data.cargo.is_empty());
    assert!(manager.planned_state.cargo_manifest.is_empty());
}

#[test]
fn cannot_unload_from_nonexistent_vessel() {
    let mut manager = setup_manager();
    let cargo_manifest = Some(vec![Cargo {
        location: 1,
        destination: 2,
        quantity: 5,
    }]);
    manager.do_tick(cargo_manifest);

    let result = manager.process_command(Command::Unload {
        vessel_id: "nonexistent".to_string(),
    });
    assert!(matches!(result, Err(CommandError::VesselNotFound(_))));
}

#[test]
fn cannot_unload_if_vessel_isnt_docked() {
    let mut manager = setup_manager();
    let cargo_manifest = Some(vec![Cargo {
        location: 1,
        destination: 2,
        quantity: 5,
    }]);
    manager.do_tick(cargo_manifest);

    let result = manager.process_command(Command::Unload {
        vessel_id: "v1".to_string(),
    });
    assert!(matches!(result, Err(CommandError::VesselNotDocked(_))));
}

#[test]
fn load_operations_cannot_exceed_throughput() {
    let mut manager = setup_manager();

    let cargo_manifest = Some(vec![
        Cargo {
            location: 0,
            destination: 1,
            quantity: 1,
        },
        Cargo {
            location: 2,
            destination: 0,
            quantity: 1,
        },
    ]);
    manager.do_tick(cargo_manifest);

    manager.do_dock("v1");
    manager.do_dock("v2");
    manager.do_tick(None);
    manager.do_load("v2", 0);
    manager.do_tick(None);
    manager.do_undock("v2");
    manager.do_tick(None);
    manager.do_set_destination("v2", 0);
    for _ in 0..7 {
        manager.do_tick(None);
    }
    manager.do_dock("v2");
    manager.do_tick(None);

    manager.do_load("v1", 1);
    let result = manager.process_command(Command::Unload {
        vessel_id: "v2".to_string(),
    });
    assert!(matches!(
        result,
        Err(CommandError::ThroughputExceeded {
            location: 0,
            capacity: 1
        })
    ));
}

#[test]
fn uncommitted_load_operations_replace_each_other() {
    let mut manager = setup_manager();

    manager.do_dock("v1");
    let cargo_manifest = Some(vec![
        Cargo {
            location: 0,
            destination: 1,
            quantity: 1,
        },
        Cargo {
            location: 1,
            destination: 0,
            quantity: 1,
        },
    ]);
    manager.do_tick(cargo_manifest);
    manager.do_load("v1", 1);
    manager.do_tick(None);
    manager.do_undock("v1");
    manager.do_tick(None);
    manager.do_set_destination("v1", 1);
    for _ in 0..4 {
        manager.do_tick(None);
    }
    manager.do_dock("v1");
    manager.do_tick(None);

    manager.do_load("v1", 0);
    manager.do_unload("v1");
    manager.do_tick(None);

    let cargo = &manager.planned_state.vessels.get("v1").unwrap().cargo;
    assert!(cargo.is_empty());
    assert!(!manager.planned_state.cargo_manifest.is_empty());
}

#[test]
fn failed_command_doesnt_cancel_previous_command() {
    let mut manager = setup_manager();

    manager.do_dock("v1");
    manager.do_tick(None);

    manager.do_undock("v1");
    let result = manager.process_command(Command::Load {
        vessel_id: "v1".to_string(),
        destination: 1,
    });
    assert!(matches!(result, Err(CommandError::NoCargoAtLocation { .. })));

    manager.do_tick(None);
    assert!(matches!(
        manager.planned_state.vessels["v1"].state,
        VesselState::Idle { .. }
    ));
}

#[test]
fn undone_load_operation_restores_throughput() {
    let mut manager = setup_manager();

    manager.do_set_destination("v2", 0);
    for _ in 0..7 {
        manager.do_tick(None);
    }

    manager.do_dock("v1");
    manager.do_dock("v2");
    let cargo_manifest = Some(vec![
        Cargo {
            location: 0,
            destination: 1,
            quantity: 1,
        },
        Cargo {
            location: 0,
            destination: 2,
            quantity: 1,
        },
    ]);
    manager.do_tick(cargo_manifest);

    manager.do_load("v1", 1);
    manager.do_undock("v1");
    manager.do_load("v2", 2);
}

#[test]
fn swap() {
    let mut manager = setup_manager();

    manager.do_dock("v1");
    let cargo_manifest = Some(vec![
        Cargo {
            location: 0,
            destination: 2,
            quantity: 1,
        },
        Cargo {
            location: 1,
            destination: 0,
            quantity: 1,
        },
    ]);
    manager.do_tick(cargo_manifest);
    manager.do_load("v1", 2);
    manager.do_tick(None);
    manager.do_undock("v1");
    manager.do_tick(None);
    manager.do_set_destination("v1", 1);
    for _ in 0..4 {
        manager.do_tick(None);
    }
    manager.do_dock("v1");
    manager.do_tick(None);

    manager.do_swap("v1", 0, 2);
    manager.do_tick(None);
    assert_eq!(
        manager.planned_state.cargo_manifest,
        vec![Cargo {
            location: 1,
            destination: 2,
            quantity: 1
        }]
    );
    assert_eq!(
        manager.planned_state.vessels.get("v1").unwrap().cargo,
        vec![VesselCargo {
            destination: 0,
            quantity: 1
        }]
    );
}

#[test]
fn cannot_swap_with_nonexistent_vessel() {
    let mut manager = setup_manager();
    let result = manager.process_command(Command::Swap {
        vessel_id: "nonexistent".to_string(),
        load_destination: 0,
        unload_destination: 1,
    });
    assert!(matches!(result, Err(CommandError::VesselNotFound(_))));
}

#[test]
fn cannot_swap_if_vessel_isnt_docked() {
    let mut manager = setup_manager();

    manager.do_dock("v1");
    let cargo_manifest = Some(vec![
        Cargo {
            location: 0,
            destination: 2,
            quantity: 1,
        },
        Cargo {
            location: 1,
            destination: 0,
            quantity: 1,
        },
    ]);
    manager.do_tick(cargo_manifest);
    manager.do_load("v1", 2);
    manager.do_tick(None);
    manager.do_undock("v1");
    manager.do_tick(None);
    manager.do_set_destination("v1", 1);
    for _ in 0..4 {
        manager.do_tick(None);
    }

    let result = manager.process_command(Command::Swap {
        vessel_id: "v1".to_string(),
        load_destination: 0,
        unload_destination: 2,
    });
    assert!(matches!(result, Err(CommandError::VesselNotDocked(_))));
}

#[test]
fn cannot_swap_if_no_cargo_at_location() {
    let mut manager = setup_manager();

    manager.do_dock("v1");
    let cargo_manifest = Some(vec![Cargo {
        location: 0,
        destination: 2,
        quantity: 1,
    }]);
    manager.do_tick(cargo_manifest);
    manager.do_load("v1", 2);
    manager.do_tick(None);
    manager.do_undock("v1");
    manager.do_tick(None);
    manager.do_set_destination("v1", 1);
    for _ in 0..4 {
        manager.do_tick(None);
    }
    manager.do_dock("v1");
    manager.do_tick(None);

    let result = manager.process_command(Command::Swap {
        vessel_id: "v1".to_string(),
        load_destination: 0,
        unload_destination: 2,
    });
    assert!(matches!(
        result,
        Err(CommandError::NoCargoAtLocation {
            location: 1,
            destination: 0
        })
    ));
}

#[test]
fn cannot_swap_if_no_cargo_on_vessel() {
    let mut manager = setup_manager();

    manager.do_dock("v1");
    let cargo_manifest = Some(vec![Cargo {
        location: 0,
        destination: 1,
        quantity: 1,
    }]);
    manager.do_tick(cargo_manifest);

    let result = manager.process_command(Command::Swap {
        vessel_id: "v1".to_string(),
        load_destination: 1,
        unload_destination: 2,
    });
    assert!(matches!(
        result,
        Err(CommandError::NoCargoOnVessel { destination: 2, .. })
    ));
}
