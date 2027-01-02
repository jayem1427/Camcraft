//! Steel that touches the stock in a turned setup. Nobody clamped the part
//! again, so it is judged where the part was clamped.

use camcraft_app::commands::{EditOperationParams, GenerateOperation, ImportModel, TagFixture};
use camcraft_app::geometry::{Mesh, Point3, Triangle, transform_point};
use camcraft_app::operation::{Height, OpParams, OpType};
use camcraft_app::fixture_carried::carried_fixture_problems;
use camcraft_app::{model, setup_align};

use super::jobs::*;
use super::support::*;

/// Half of the stock of a part with its opening at an odd angle.
const STOCK: f64 = 20.6;

/// A jaw on the end of the bar, its face at X `face`.
fn jaw(face: f64) -> Vec<Triangle> {
    let c = |i: usize| {
        let s = |bit: usize, lo: f64, hi: f64| if i >> bit & 1 == 0 { lo } else { hi };
        Point3::new(s(0, face - 10.0, face), s(1, -8.0, 8.0), s(2, -8.0, 8.0))
    };
    [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]]
        .iter()
        .flat_map(|&[a, b, d, e]| [Triangle::new(c(a), c(b), c(d)), Triangle::new(c(a), c(d), c(e))])
        .collect()
}

/// A job with a hold: a top cut in Setup1 and the hole in Setup2 at
/// `lean`, with a jaw at `first` in Setup1 and its copy at `second`, turned
/// with the part.
fn held_job(lean: f64, first: f64, second: f64) -> flecs_ecs::prelude::World {
    let (world, mut h) = document(Opening::Round, Pose::Turned(Rotary::A, lean));
    let at = setup_align::stored(&world, "Setup2").expect("turned");
    let to = |p: Point3| transform_point(p, at.pos, at.rot);
    let turned = jaw(second).into_iter().map(|t| Triangle::new(to(t.a), to(t.b), to(t.c))).collect();
    for (name, side, tris) in [("jaw", "Setup1", jaw(first)), ("jaw turned", "Setup2", turned)] {
        run(&world, &mut h, ImportModel::from_mesh(name, Mesh::from_facets(tris)));
        run(&world, &mut h, TagFixture::new(&world, name, Some(side)).expect("a fixture"));
    }
    add(&world, &mut h, "Setup1", "Top", OpType::Finish3D).expect("the top");
    add(&world, &mut h, "Setup2", "Hole", OpType::Drill).expect("the hole");
    let hole = model::find_by_name(&world, "Hole").expect("the hole");
    let mut p = model::operation_of(&world, &hole).expect("an operation").params;
    let OpParams::Drill { clearance_z, retract_z, top_z, bottom_z, .. } = &mut p else { panic!("a drill") };
    // The corner of the block stands over the face, and the flutes are short.
    (*clearance_z, *retract_z) = (Height::fixed(50.0), Some(Height::fixed(35.0)));
    (*top_z, *bottom_z) = (Height::fixed(30.0), Some(Height::fixed(14.0)));
    run(&world, &mut h, EditOperationParams::new(&world, "Hole", p).expect("the heights"));
    for op in ["Top", "Hole"] {
        h.execute(&world, GenerateOperation::new(&world, op).unwrap_or_else(|e| panic!("{op}: {e}")));
    }
    world
}

/// What the gate says of the hold of [`held_job`]. `None`: nothing.
fn said(lean: f64, first: f64, second: f64) -> Option<String> {
    let held = carried_fixture_problems(&held_job(lean, first, second));
    (!held.is_empty()).then(|| held.join("\n"))
}

#[test]
fn a_jaw_that_touches_the_bar_holds_it_at_each_angle() {
    for lean in [45.0, -30.0, 90.0] {
        let end = if lean == 90.0 { -HALF } else { -STOCK };
        assert_eq!(said(lean, end, end), None, "contact at {lean}");
    }
}

/// Only a hold that is clear where the part is clamped is taken from there.
#[test]
fn a_jaw_in_the_stock_or_at_another_place_is_not_taken_from_the_clamping() {
    let held = |first: f64, second: f64| said(45.0, first, second).unwrap_or_else(|| panic!("not held with {first} and {second}"));
    let about = "the stock carried from setup 'Setup1'";
    for (first, second) in [(1.0 - STOCK, 1.0 - STOCK), (-STOCK, 1.0 - STOCK), (-STOCK, -STOCK - 0.05)] {
        let why = held(first, second);
        assert!(why.contains("'jaw turned'") && why.contains(about), "{first}, {second}: {why}");
    }
    assert_eq!(said(45.0, -STOCK, -STOCK - 2.0), None, "well clear: the carried stock itself says so");
}

/// Nobody clamped the part again, so a drawn fixture that stands on it as in the clamping setup has no seat of its own
/// to check. One at another place has.
#[test]
fn a_drawn_fixture_is_not_asked_about_again_in_the_same_clamping() {
    let asked = |second: f64| camcraft_app::seat_check::findings(&held_job(45.0, -STOCK, second)).iter().map(|f| f.text()).collect::<Vec<_>>();
    assert_eq!(asked(-STOCK), Vec::<String>::new());
    let moved = asked(-STOCK - 2.0);
    assert!(moved.len() == 1 && moved[0].contains("'jaw turned'") && moved[0].contains("not checked"), "{moved:?}");
}
