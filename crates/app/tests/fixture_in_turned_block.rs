//! #10286: the first block stands turned 30 degrees about Z, a later setup flips the part and takes
//! that stock over, and a strap of the later setup stands in its metal. With the block square the
//! post is refused; with the block turned the strap must hold the post too, unless it is clear of the block.
//! Gate map: covers app::fixture_carried (turned, gate).
//! Provenance: the job of the issue, rebuilt from its text; no vendor material.

use camcraft_app::commands::{ActivateSetup, AddTool, AlignPartToSetup, CreateOperation, CreateSetup, GenerateOperation, History, ImportModel, SetSetupStockSource, SetStock, TagFixture};
use camcraft_app::drilling::Hole;
use camcraft_app::fixture_carried::FIXTURE_HOLD_NOT_JUDGED;
use camcraft_app::geo2d::Point2;
use camcraft_app::geometry::{Mesh, Point3, cube, quat_from_yaw};
use camcraft_app::operation::{self, Height, OpParams, OpType, SrcRef};
use camcraft_app::posting;
use camcraft_app::schema::Location;
use camcraft_app::setup_stock::StockSource;
use camcraft_app::setup_turn::TurnPivot;
use camcraft_app::stock::StockShape;
use camcraft_app::tools::catalog;
use camcraft_app::world::new_world;
use flecs_ecs::prelude::World;

/// The whole post with nothing written: `Err` is a refusal.
fn post(w: &World) -> Result<(), String> {
    camcraft_app::posting::post_setup_unwritten(w).map(|_| ())
}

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
    job_with(yaw_deg, faced, strap.map(|(lo, hi)| cube(lo, hi)), None)
}

/// `between`: the block of a setup in the hold of S1, which the flip takes over then.
fn job_with(yaw_deg: f64, faced: bool, strap: Option<Mesh>, between: Option<StockShape>) -> World {
    let w = new_world();
    let mut h = History::default();
    h.execute(&w, ImportModel::from_mesh("part", cube(Point3::new(-2.0, -2.0, 8.0), Point3::new(2.0, 2.0, 12.0))));
    h.execute(&w, CreateSetup::new(&w, Some("S1"), None).expect("s1"));
    let at = Location { rot: quat_from_yaw(yaw_deg.to_radians()), ..Location::default() };
    h.execute(&w, SetStock::new(&w, StockShape::Box { dx: 40.0, dy: 20.0, dz: 20.0 }, at).expect("stock"));
    if let Some(shape) = between.clone() {
        h.execute(&w, CreateSetup::new(&w, Some("S1b"), Some("S1")).expect("s1b"));
        h.execute(&w, SetStock::new(&w, shape, at).expect("stock between"));
    }
    for name in ["EM-1000-4FL", "DR-0400"] {
        let tool = catalog().into_iter().find(|(n, _)| *n == name).map(|(_, t)| t).expect("catalog");
        h.execute(&w, AddTool::new(&w, name, tool).expect("tool"));
    }
    h.execute(&w, CreateSetup::new(&w, Some("S2"), Some(if between.is_some() { "S1b" } else { "S1" })).expect("s2"));
    h.execute(&w, AlignPartToSetup::turn(&w, "S2", [180.0, 0.0, 0.0], TurnPivot::PartCentre).expect("flip"));
    // Before the first operation: a body that comes in later asks for a review of it.
    if let Some(mesh) = strap {
        h.execute(&w, ImportModel::from_mesh("strap", mesh));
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
fn a_strap_in_a_turned_block_is_held_by_name() {
    assert_held_by_name(&job(30.0, true, Some(STRAP)), "block at 30 degrees");
}

#[test]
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

fn moved(by: [f64; 3]) -> Option<(Point3, Point3)> {
    let at = |p: Point3| Point3::new(p.x + by[0], p.y + by[1], p.z + by[2]);
    Some((at(STRAP.0), at(STRAP.1)))
}

/// The way out that the line names: clear of the block, the program posts. The strap is inside the box that
/// holds the turned block, so a judge by that box would refuse it.
#[test]
fn a_strap_beside_the_turned_block_posts() {
    let corner = Some((Point3::new(-22.0, -17.0, 5.0), Point3::new(-16.0, -13.0, 8.0)));
    for (label, faced) in [("faced", true), ("not cut", false)] {
        let w = job(30.0, faced, corner);
        assert_eq!(post(&w), Ok(()), "{label}: {:?}", posting::verification_gate(&w));
    }
}

/// Contact is how work is held. The block stands at Z0 to Z20 here, and the flip about the part at Z10 keeps it.
#[test]
fn a_strap_that_touches_the_turned_block_posts_and_one_that_sinks_in_does_not() {
    assert_eq!(post(&job(30.0, false, moved([0.0, 0.0, -8.0]))), Ok(()), "the top of the strap is at Z0");
    assert_held_by_name(&job(30.0, false, moved([0.0, 0.0, -7.9])), "0.1 mm in");
}

/// No surface crosses here, so only the inside test sees it.
#[test]
fn a_fixture_wholly_inside_the_turned_block_is_held_by_name() {
    assert_held_by_name(&job(30.0, false, Some((Point3::new(5.0, 2.0, 5.0), Point3::new(8.0, 4.0, 8.0)))), "inside");
}

/// The other way out of the line: the later setup has a stock of its own.
#[test]
fn a_stock_of_its_own_ends_the_hold() {
    let w = job(30.0, true, Some(STRAP));
    let mut h = History::default();
    h.execute(&w, ActivateSetup::new(&w, Some("S2")).expect("to S2"));
    let at = Location { pos: Point3::new(0.0, 0.0, 8.0), ..Location::default() };
    h.execute(&w, SetStock::new(&w, StockShape::Box { dx: 4.0, dy: 4.0, dz: 12.0 }, at).expect("own stock"));
    h.execute(&w, SetSetupStockSource::new(&w, "S2", StockSource::Own).expect("own"));
    h.execute(&w, GenerateOperation::new(&w, "Drill").expect("gen drill"));
    assert_eq!(post(&w), Ok(()), "{:?}", posting::verification_gate(&w));
}

fn not_judged(w: &World) -> Vec<String> {
    posting::verification_gate(w).into_iter().filter(|p| p.contains(FIXTURE_HOLD_NOT_JUDGED)).collect()
}

/// A mesh with a gap has no inside, so its box is the judge.
#[test]
fn an_open_strap_is_judged_by_its_box() {
    let open = |by: [f64; 3]| {
        let (lo, hi) = moved(by).expect("strap");
        Some(Mesh::from_facets(cube(lo, hi).facets[1..].to_vec()))
    };
    assert_eq!(not_judged(&job_with(30.0, false, open([0.0; 3]), None)).len(), 1, "in the block");
    assert_eq!(not_judged(&job_with(30.0, false, open([40.0, 0.0, 0.0]), None)), Vec::<String>::new(), "beside it");
}

/// S1 cuts, and a setup in the same hold states a smaller block. The strap is clear of that one and stands in the
/// block of S1, where the cuts start.
#[test]
fn the_block_where_the_cuts_start_is_asked_too() {
    let small = StockShape::Box { dx: 8.0, dy: 8.0, dz: 20.0 };
    let w = job_with(30.0, true, Some(cube(Point3::new(10.0, -2.0, 5.0), Point3::new(14.0, 0.0, 8.0))), Some(small));
    let said = not_judged(&w);
    assert!(said.len() == 1 && said[0].contains("uncut block of 'S1',"), "{:?}", posting::verification_gate(&w));
}
