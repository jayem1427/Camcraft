//! #10286: the first block stands turned 30 degrees about Z, a later setup flips the part and takes
//! that stock over, and a strap of the later setup stands in its metal. With the block square the
//! post is refused; with the block turned nothing says that the strap was not judged.

use camcraft_app::commands::{ActivateSetup, AddTool, AlignPartToSetup, CreateOperation, CreateSetup, GenerateOperation, History, ImportModel, SetStock, TagFixture};
use camcraft_app::drilling::Hole;
use camcraft_app::geo2d::Point2;
use camcraft_app::geometry::{Point3, cube, quat_from_yaw};
use camcraft_app::operation::{self, Height, OpParams, OpType, SrcRef};
use camcraft_app::posting;
use camcraft_app::schema::Location;
use camcraft_app::setup_turn::TurnPivot;
use camcraft_app::stock::StockShape;
use camcraft_app::tools::catalog;
use camcraft_app::world::new_world;
use flecs_ecs::prelude::World;

use super::post;

const STRAP: (Point3, Point3) = (Point3 { x: 5.0, y: 5.0, z: 5.0 }, Point3 { x: 25.0, y: 9.0, z: 8.0 });

fn face() -> OpParams {
    let mut p = operation::seed_params(OpType::Face.ordinal());
    let OpParams::Face { clearance_z, cut_z, stepover, .. } = &mut p else { panic!("face seed") };
    (*clearance_z, *cut_z, *stepover) = (Height::fixed(40.0), Height::fixed(19.0), 4.0);
    p
}

/// One hole over the part, which stands at Z8 to Z12.
fn drill() -> OpParams {
    let mut p = operation::seed_params(OpType::Drill.ordinal());
    let OpParams::Drill { clearance_z, retract_z, top_z, holes, .. } = &mut p else { panic!("drill seed") };
    (*clearance_z, *retract_z, *top_z) = (Height::fixed(40.0), Some(Height::fixed(30.0)), Height::fixed(20.0));
    *holes = vec![Hole { xy: Point2::new(0.0, 0.0), radius: 2.0, entry_z: 20.0, floor_z: 15.0, through: false, stepped: false }];
    p
}

fn job(yaw_deg: f64, faced: bool, strap: Option<(Point3, Point3)>) -> World {
    let w = new_world();
    let mut h = History::default();
    h.execute(&w, ImportModel::from_mesh("part", cube(Point3::new(-2.0, -2.0, 8.0), Point3::new(2.0, 2.0, 12.0))));
    h.execute(&w, CreateSetup::new(&w, Some("S1"), None).expect("s1"));
    let at = Location { rot: quat_from_yaw(yaw_deg.to_radians()), ..Location::default() };
    h.execute(&w, SetStock::new(&w, StockShape::Box { dx: 40.0, dy: 20.0, dz: 20.0 }, at).expect("stock"));
    for name in ["EM-1000-4FL", "DR-0400"] {
        let tool = catalog().into_iter().find(|(n, _)| *n == name).map(|(_, t)| t).expect("catalog");
        h.execute(&w, AddTool::new(&w, name, tool).expect("tool"));
    }
    h.execute(&w, CreateSetup::new(&w, Some("S2"), Some("S1")).expect("s2"));
    h.execute(&w, AlignPartToSetup::turn(&w, "S2", [180.0, 0.0, 0.0], TurnPivot::PartCentre).expect("flip"));
    // Before the first operation: a body that comes in later asks for a review of it.
    if let Some((lo, hi)) = strap {
        h.execute(&w, ImportModel::from_mesh("strap", cube(lo, hi)));
        h.execute(&w, TagFixture::new(&w, "strap", Some("S2")).expect("tag"));
    }
    if faced {
        h.execute(&w, ActivateSetup::new(&w, Some("S1")).expect("to S1"));
        h.execute(&w, CreateOperation::new(&w, "Face", "EM-1000-4FL", SrcRef::Stock, face()).expect("face"));
        h.execute(&w, GenerateOperation::new(&w, "Face").expect("gen face"));
        h.execute(&w, ActivateSetup::new(&w, Some("S2")).expect("to S2"));
    }
    h.execute(&w, CreateOperation::new(&w, "Drill", "DR-0400", SrcRef::Entity("part".into()), drill()).expect("drill"));
    h.execute(&w, GenerateOperation::new(&w, "Drill").expect("gen drill"));
    w
}

/// The gate names the strap, and the post is refused.
fn assert_held_by_name(w: &World, label: &str) {
    let problems = posting::verification_gate(w);
    let posted = post(w);
    assert!(problems.iter().any(|p| p.contains("'strap'")), "{label}: no line names the strap. Problems: {problems:?}, post: {posted:?}");
    assert!(posted.is_err(), "{label}: the program posts");
}

#[test]
#[ignore = "red until upstream #10286 is repaired"]
fn a_strap_in_a_turned_block_is_held_by_name() {
    assert_held_by_name(&job(30.0, true, Some(STRAP)), "block at 30 degrees");
}

#[test]
#[ignore = "red until upstream #10286 is repaired"]
fn a_strap_in_a_turned_block_that_nothing_cut_is_held_by_name() {
    assert_held_by_name(&job(30.0, false, Some(STRAP)), "block at 30 degrees, no Face");
}

/// Control: the same strap in a square block is held today.
#[test]
fn a_strap_in_a_square_block_is_held_by_name() {
    assert_held_by_name(&job(0.0, true, Some(STRAP)), "square block");
}

/// Control: the turned block with no fixture in the later setup must post after a repair too.
#[test]
fn a_turned_block_with_no_fixture_posts() {
    assert_eq!(post(&job(30.0, true, None)), Ok(()));
}
