//! #10273: a skin thinner than the grid that a TURNED setup leaves reads as air in the setup after
//! it. Setup2 (turned 0.02 degrees about Z) cuts the slot, Setup3 (turned a little more) hops
//! through the skin in rapid.

use camcraft_app::commands::{AddTool, AlignPartToSetup, CreateOperation, CreateSetup, GenerateOperation, History, ImportModel, SetStock};
use camcraft_app::drilling::Hole;
use camcraft_app::geo2d::Point2;
use camcraft_app::geometry::{Point3, cube};
use camcraft_app::operation::{self, Height, OpParams, OpType, SrcRef};
use camcraft_app::setup_turn::TurnPivot;
use camcraft_app::stock::StockShape;
use camcraft_app::tools::{Tool, catalog};
use camcraft_app::world::new_world;
use flecs_ecs::prelude::World;

use super::{blocking, post};

const SETUP2_DEG: f64 = 0.02;
/// What Setup3 turns past Setup2: the three columns of the table of the issue.
const MORE_DEG: [f64; 3] = [-0.02, 0.06, 0.3];

fn cat_tool(name: &str) -> Tool {
    let base = catalog().into_iter().find(|(n, _)| *n == name).map(|(_, t)| t).expect("catalog");
    Tool { flute_len: 50.0, shank_len: 30.0, holder_d: base.diameter, holder_len: 25.0, ..base }
}

/// A slot from Z20 to Z10 along Y over the whole blank, its right side at X = `40 - skin`.
/// A negative `skin` runs past the side of the blank.
fn clear(skin: f64) -> OpParams {
    let mut p = operation::seed_params(OpType::Slot.ordinal());
    let OpParams::Slot { a, b, width, clearance_z, retract_z, top_z, bottom_z, floor_radius, stepdown, stepover, feed, plunge_feed, .. } = &mut p else {
        panic!("slot seed");
    };
    // Past the left side by 2 mm always, so that only the right side can leave metal.
    let (left, right) = (-42.0, 40.0 - skin);
    (*a, *b, *width) = (Point2::new((left + right) * 0.5, -45.0), Point2::new((left + right) * 0.5, 45.0), right - left);
    (*clearance_z, *retract_z) = (Height::fixed(40.0), Some(Height::fixed(30.0)));
    (*top_z, *bottom_z, *floor_radius) = (Height::fixed(20.0), Height::fixed(10.0), 0.0);
    (*stepdown, *stepover, *feed, *plunge_feed) = (20.0, 3.0, 1200.0, 600.0);
    p
}

/// Two holes beside the blank: the rapid between them runs at Z15 from X-60 to X60.
fn hop(y: f64) -> OpParams {
    let hole = |x: f64| Hole { xy: Point2::new(x, y), radius: 3.0, entry_z: 14.0, floor_z: 12.0, through: false, stepped: false };
    let mut p = operation::seed_params(OpType::Drill.ordinal());
    let OpParams::Drill { clearance_z, retract_z, top_z, holes, .. } = &mut p else {
        panic!("drill seed");
    };
    (*clearance_z, *retract_z, *top_z) = (Height::fixed(50.0), Some(Height::fixed(15.0)), Height::fixed(15.0));
    *holes = vec![hole(-60.0), hole(60.0)];
    p
}

fn job(skin: f64, more: f64) -> World {
    let w = new_world();
    let mut h = History::default();
    h.execute(&w, ImportModel::from_mesh("part", cube(Point3::new(-4.0, -4.0, 0.0), Point3::new(4.0, 4.0, 4.0))));
    h.execute(&w, CreateSetup::new(&w, Some("Setup1"), None).expect("s1"));
    h.execute(&w, SetStock::new(&w, StockShape::Box { dx: 80.0, dy: 80.0, dz: 20.0 }, Default::default()).expect("stock"));
    h.execute(&w, AddTool::new(&w, "Mill12", cat_tool("EM-1200-2FL")).expect("mill"));
    h.execute(&w, AddTool::new(&w, "ThinDrill", cat_tool("DR-0600")).expect("drill"));
    // The turn of a setup is from the part as modelled, so Setup3 gets the sum.
    h.execute(&w, CreateSetup::new(&w, Some("Setup2"), Some("Setup1")).expect("s2"));
    h.execute(&w, AlignPartToSetup::turn(&w, "Setup2", [0.0, 0.0, SETUP2_DEG], TurnPivot::WcsOrigin).expect("turn 2"));
    h.execute(&w, CreateOperation::new(&w, "Clear", "Mill12", SrcRef::Stock, clear(skin)).expect("create"));
    h.execute(&w, GenerateOperation::new(&w, "Clear").expect("gen"));
    h.execute(&w, CreateSetup::new(&w, Some("Setup3"), Some("Setup2")).expect("s3"));
    // Setup3 starts as Setup2 stands. A sum of zero is the part as modelled.
    if more != 0.0 {
        h.execute(&w, AlignPartToSetup::turn(&w, "Setup3", [0.0, 0.0, SETUP2_DEG + more], TurnPivot::WcsOrigin).expect("turn 3"));
    }
    for (i, y) in [-20.0, 0.0, 20.0].into_iter().enumerate() {
        let name = format!("D{i}");
        h.execute(&w, CreateOperation::new(&w, &name, "ThinDrill", SrcRef::Entity("part".into()), hop(y)).expect("create"));
        h.execute(&w, GenerateOperation::new(&w, &name).expect("gen"));
    }
    w
}

/// Each row of `skin` x [`MORE_DEG`] that is not held: a hop with no finding, or a post.
fn rows_that_pass(skin: f64) -> Vec<String> {
    let mut out = Vec::new();
    for more in MORE_DEG {
        let w = job(skin, more);
        let clear: Vec<usize> = (0..3).filter(|i| blocking(&w, &format!("D{i}")).is_empty()).collect();
        let posts = post(&w).is_ok();
        if !clear.is_empty() || posts {
            out.push(format!("skin {skin} mm, {more} degrees more: hops with no finding {clear:?}, posts: {posts}"));
        }
    }
    out
}

#[test]
#[ignore = "red until upstream #10273 is repaired"]
fn a_rapid_through_a_0_02_mm_skin_of_a_turned_setup_is_held() {
    let pass = rows_that_pass(0.02);
    assert!(pass.is_empty(), "{pass:#?}");
}

#[test]
#[ignore = "red until upstream #10273 is repaired"]
fn a_rapid_through_a_0_04_mm_skin_of_a_turned_setup_is_held() {
    let pass = rows_that_pass(0.04);
    assert!(pass.is_empty(), "{pass:#?}");
}

/// Control: a skin that the grid does see is held today.
#[test]
fn a_rapid_through_a_half_millimetre_skin_is_held() {
    let pass = rows_that_pass(0.5);
    assert!(pass.is_empty(), "{pass:#?}");
}

/// A right job that is refused: Setup3 stands as Setup2 does, and no metal is left at Z15. Not in
/// #10273; seen while its job was rebuilt.
#[test]
#[ignore = "red: a false hold with no turn between two setups that are both turned"]
fn the_same_hops_with_no_skin_and_no_turn_between_post() {
    let w = job(-2.0, 0.0);
    assert_eq!(post(&w), Ok(()));
}

/// Control: with the slot past both sides there is no metal at Z15, and the job must post.
#[test]
fn the_same_hops_with_no_skin_post() {
    for more in MORE_DEG {
        let w = job(-2.0, more);
        for i in 0..3 {
            assert_eq!(blocking(&w, &format!("D{i}")), Vec::<String>::new(), "{more} degrees more, hop {i}");
        }
        assert_eq!(post(&w), Ok(()), "{more} degrees more");
    }
}
