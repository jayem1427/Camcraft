//! The project file steps v119 to v122 in one file: the setup angle, a linked
//! sketch, the floor stock of a 2D Adaptive and the slope range of a 3D
//! Finish. Each has its own version, a file writes the highest one that it
//! needs, and a file of each lower version opens. Our own parts.

use camcraft_app::commands::{CreateOperation, EditOperationParams, ImportModel, LinkSketches, SetSetupIndex};
use camcraft_app::operation::{OpParams, OpType, SrcRef, seed_params};
use camcraft_app::schema::Sketch;
use camcraft_app::{model, project, setup, world::new_world};
use flecs_ecs::prelude::World;
use serde_json::{Value, json};

use super::{jobs::*, support::*};

const PLATE: &[u8] = include_bytes!("../../../../testdata/models/linked_sketches.sc");

/// A file with the steps that `has` asks for: angle, sketch, floor, slope.
fn saved([angle, sketch, floor, slope]: [bool; 4]) -> String {
    let (world, mut h) = document(Opening::Square, Pose::Turned(Rotary::A, 90.0));
    if !angle {
        run(&world, &mut h, SetSetupIndex::clear(&world, "Setup2").expect("clear"));
    }
    if sketch {
        let plate = ImportModel::from_bytes("plate.sc", PLATE, None).expect("the design");
        let design = plate.design_sketches().expect("sketches").clone();
        run(&world, &mut h, plate);
        let link = LinkSketches::new(&world, "plate", Some("Setup1"), &design, &[design.sketches[0].feature]);
        run(&world, &mut h, link.expect("link"));
    }
    add_tool(&world, &mut h, MILL);
    let seed = seed_params(OpType::Adaptive2D.ordinal());
    let z = |z: f64| json!({ "reference": "fixed", "offset": z });
    let stock = if floor { 0.5 } else { 0.0 };
    let patch = json!({ "clearance_z": z(40.0), "retract_z": z(25.0), "top_z": z(HALF), "bottom_z": z(FLOOR), "floor_stock": stock });
    run(&world, &mut h, CreateOperation::with_params_patch(&world, "Rough", MILL, SrcRef::Stock, seed, Some(&patch)).expect("rough"));
    add(&world, &mut h, "Setup1", "Fine", OpType::Finish3D).expect("finish");
    if slope {
        run(&world, &mut h, EditOperationParams::with_params_patch(&world, "Fine", &json!({ "slope_from": 40.0 })).expect("range"));
    }
    project::save_text(&world).expect("save")
}

/// What an opened file holds of the four.
fn held(world: &World) -> [bool; 4] {
    let params = |name: &str| {
        let e = model::find_by_name(world, name).expect("the operation");
        model::operation_of(world, &e).expect("an operation").params
    };
    let linked = camcraft_app::part_sketch::of_model(world, "plate");
    [
        !setup::def_of(world, "Setup2").expect("the setup").index.is_empty(),
        linked.iter().any(|(_, s): &(String, Sketch)| s.part.is_some()),
        matches!(params("Rough"), OpParams::Adaptive2D { floor_stock, .. } if floor_stock == 0.5),
        matches!(params("Fine"), OpParams::Finish3D { slope_from, .. } if slope_from == 40.0),
    ]
}

fn opened(text: &str) -> World {
    let world = new_world();
    project::open(&world, text).expect("open");
    world
}

fn version(text: &str) -> u64 {
    serde_json::from_str::<Value>(text).expect("json")["version"].as_u64().expect("a version")
}

#[test]
fn the_four_steps_have_one_sequence_and_each_mix_opens_as_it_was_saved() {
    let steps = [
        project::SETUP_INDEX_PROJECT_VERSION,
        project::PART_SKETCH_PROJECT_VERSION,
        project::ADAPTIVE_FLOOR_PROJECT_VERSION,
        project::FINISH_SLOPE_PROJECT_VERSION,
    ];
    assert_eq!(steps, [119, 120, 121, 122]);
    for mix in 0..16_u8 {
        let has = [0, 1, 2, 3].map(|i| mix & (1 << i) != 0);
        let text = saved(has);
        let newest = (0..4).rev().find(|&i| has[i]).map(|i| u64::from(steps[i]));
        match newest {
            Some(v) => assert_eq!(version(&text), v, "{has:?}"),
            None => assert!(version(&text) < u64::from(steps[0]), "no step: {}", version(&text)),
        }
        let back = opened(&text);
        assert_eq!(held(&back), has);
        assert_eq!(project::save_text(&back).expect("save again"), text, "{has:?}");
    }
}

/// A file of each fix's own branch: there the floor stock and the slope range
/// both had version 120. Both open here whole, and the next save gives them
/// the version of this sequence.
#[test]
fn a_file_of_a_single_fix_branch_opens_whole() {
    for (has, step) in [
        ([false, false, true, false], project::ADAPTIVE_FLOOR_PROJECT_VERSION),
        ([false, false, false, true], project::FINISH_SLOPE_PROJECT_VERSION),
    ] {
        let mut file: Value = serde_json::from_str(&saved(has)).expect("json");
        file["version"] = json!(120);
        let back = opened(&file.to_string());
        assert_eq!(held(&back), has);
        assert_eq!(version(&project::save_text(&back).expect("save")), u64::from(step));
    }
}

/// A file with none of the four opens under each version from v88 on that an
/// older build can have written, and one newer than this build is refused.
#[test]
fn files_of_the_older_versions_open_and_a_newer_one_does_not() {
    let mut file: Value = serde_json::from_str(&saved([false; 4])).expect("json");
    for v in [88, 101, 102, 103, 104, 108, 109, 110, 112, 116, 118, 119, 120, 121, 122, 123, 124, 125, 900] {
        file["version"] = json!(v);
        let world = new_world();
        if let Err(why) = project::open(&world, &file.to_string()) {
            panic!("v{v}: {why}");
        }
        assert_eq!(held(&world), [false; 4], "v{v}");
    }
    file["version"] = json!(project::NEWEST_PROJECT_VERSION + 1);
    assert!(project::open(&new_world(), &file.to_string()).is_err());
}

/// The entry ramp's own rpm steps the file above the other four. An earlier
/// local build wrote that step as v900: its file opens whole, and the next
/// save gives it the number of this sequence.
#[test]
fn a_ramp_rpm_steps_the_file_and_the_file_of_the_first_build_opens() {
    let world = opened(&saved([true; 4]));
    let mut h = camcraft_app::commands::History::default();
    let patch = json!({ "links": { "approach": { "ramp_rpm": 12_000.0 } } });
    run(&world, &mut h, EditOperationParams::with_params_patch(&world, "Rough", &patch).expect("rpm"));
    let text = project::save_text(&world).expect("save");
    assert_eq!((version(&text), project::RAMP_RPM_PROJECT_VERSION), (125, 125));
    let mut first: Value = serde_json::from_str(&text).expect("json");
    first["version"] = json!(900);
    for file in [text.clone(), first.to_string()] {
        let back = opened(&file);
        assert_eq!(held(&back), [true; 4]);
        assert_eq!(project::save_text(&back).expect("save"), text);
    }
}
