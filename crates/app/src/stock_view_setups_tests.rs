//! The playback of a program of several setups cuts one field in the frame of
//! the first (`stock_view::setups`). Provenance: our own tests.
//!
//! Gate map: covers app::stock_view::setups, app::stock_play (PlaySeed::gather).

use super::*;

use crate::commands::{AddTool, AlignPartToSetup, CreateOperation, CreateSetup, GenerateOperation, History, ImportModel, SetSetupStockSource, SetStock};
use crate::geometry::{cube, transform_point, Point3};
use crate::operation::{Height, OpParams, SrcRef};
use crate::setup_stock::StockSource;
use crate::stock::StockShape;
use crate::stock_play::{FieldPlay, PlaySeed};
use crate::tools::catalog;

const TOOL: &str = "EM-1000-4FL";
/// The part is a bar of 20 x 20 about the X axis, in a stock 2 mm bigger on each side.
const HALF: f64 = 10.0;

/// One setup for each of `angles` about X, each with one Face down to the part.
fn bar(angles: &[f64]) -> (World, History) {
    let w = crate::world::new_world();
    let mut h = History::default();
    h.execute(&w, ImportModel::from_mesh("bar", cube(Point3::new(0.0, -HALF, -HALF), Point3::new(40.0, HALF, HALF))));
    let at = Location { pos: Point3::new(20.0, 0.0, -HALF - 2.0), ..Location::default() };
    h.execute(&w, SetStock::new(&w, StockShape::Box { dx: 44.0, dy: 24.0, dz: 24.0 }, at).expect("stock"));
    let tool = catalog().into_iter().find(|(n, _)| *n == TOOL).expect("tool").1;
    h.execute(&w, AddTool::new(&w, TOOL, tool).expect("tool"));
    for (i, deg) in angles.iter().enumerate() {
        h.execute(&w, CreateSetup::new(&w, None, (i > 0).then_some("Setup1")).expect("setup"));
        if i > 0 {
            h.execute(&w, AlignPartToSetup::angles(&w, &format!("Setup{}", i + 1), [*deg, 0.0, 0.0]).expect("turn"));
        }
        let face = OpParams::Face {
            floor_stock: 0.0,
            holes: Default::default(),
            blend_turns: false,
            blend_radius: None,
            tilt: None,
            stepover: 6.0,
            clearance_z: Height::fixed(40.0),
            cut_z: Height::fixed(HALF),
            top_z: None,
            stepdown: None,
            feed: 1200.0,
            plunge_feed: 300.0,
            climb: true,
            picks: Default::default(),
        };
        let name = format!("Face{}", i + 1);
        h.execute(&w, CreateOperation::new(&w, &name, TOOL, SrcRef::Stock, face).expect("face"));
        h.execute(&w, GenerateOperation::new(&w, &name).expect("generate"));
    }
    (w, h)
}

/// The metal 1 mm over the part's face that `setup` faces, in the frame of Setup1.
fn over_the_face(w: &World, setup: &str) -> Point3 {
    let l = transform_between(w, setup, "Setup1").expect("turn");
    transform_point(Point3::new(20.0, 0.0, HALF + 1.0), l.pos, l.rot)
}

#[test]
fn each_angle_cuts_its_own_side_of_the_one_bar() {
    let (w, _h) = bar(&[0.0, 90.0, 45.0, 180.0]);
    for judged in [false, true] {
        let seed = PlaySeed::gather(&w, judged, 60_000.0).expect("the picture carries the stock");
        assert_eq!(seed.frame(), Some("Setup1"));
        let index = seed.index();
        let mut play = FieldPlay::from_seed(seed).expect("playback");
        assert_eq!(play.judged(), judged);
        let metal = |play: &FieldPlay, p| play.view().stock.distance(p) < 0.0;
        let sides: Vec<Point3> = ["Setup1", "Setup2", "Setup4"].map(|s| over_the_face(&w, s)).to_vec();
        assert!(sides.iter().all(|p| metal(&play, *p)), "the raw bar");
        for (op, cut) in [("Face1", 1), ("Face2", 2), ("Face3", 2), ("Face4", 3)] {
            let done = crate::stock_play::Progress { op: op.into(), segs_done: usize::MAX, span: usize::MAX, connector: false };
            play.seek(index.index_at(&done).expect("in the plan")).expect("cut");
            for (i, p) in sides.iter().enumerate() {
                assert_eq!(metal(&play, *p), i >= cut, "side {i} after {op}");
            }
        }
        assert!(metal(&play, Point3::new(20.0, 0.0, 0.0)), "the part stands");
        // 45 degrees: the corner is faced to 10 mm from the axis, 14.1 before.
        assert!(!metal(&play, over_the_face(&w, "Setup3")), "the corner is cut");
    }
}

#[test]
fn the_view_turns_the_picture_to_the_setup_it_shows() {
    let (w, _h) = bar(&[0.0, 90.0]);
    assert_eq!(placed_in(&w, "Setup1", Some("Setup1")), None);
    assert_eq!(placed_in(&w, "Setup1", None), None);
    let l = placed_in(&w, "Setup1", Some("Setup2")).expect("turned");
    let p = transform_point(over_the_face(&w, "Setup2"), l.pos, l.rot);
    assert!((p - Point3::new(20.0, 0.0, HALF + 1.0)).dot(Point3::new(1.0, 1.0, 1.0)).abs() < 1e-9 && (p.z - HALF - 1.0).abs() < 1e-9, "the side that Setup2 faces is up: {p:?}");
}

#[test]
fn a_setup_on_its_own_stock_keeps_the_refusal() {
    let (w, mut h) = bar(&[0.0, 90.0]);
    h.execute(&w, SetSetupStockSource::new(&w, "Setup2", StockSource::Own).expect("own"));
    h.execute(&w, GenerateOperation::new(&w, "Face2").expect("generate"));
    let why = PlaySeed::gather(&w, false, 60_000.0).expect_err("another block");
    assert!(why.starts_with(MULTI_SETUP_REFUSAL), "{why}");
}

/// A job of many angles sweeps each setup one time, and a second pass over its
/// operations sweeps nothing: each body of the job is kept.
#[test]
fn a_job_of_eight_angles_computes_its_stock_once() {
    use crate::rest::{carried_body_computes, carried_setups_swept, clear_carried_cache};
    let angles: Vec<f64> = (0..8).map(|i| 45.0 * f64::from(i)).collect();
    let (w, _h) = bar(&angles);
    let pass = || {
        let (bodies, setups) = (carried_body_computes(), carried_setups_swept());
        for (_, e) in crate::setup::operation_order(&w) {
            assert!(crate::operation::status_of(&w, &e) == crate::operation::OpStatus::Ok);
            let _ = crate::operation::first_traverse_entity_warnings(&w, &e);
        }
        for i in 2..=angles.len() {
            crate::rest::entered_body(&w, &format!("Face{i}"), Some(&format!("Setup{i}")), 5.0).expect("the entered stock").expect("carried");
        }
        (carried_body_computes() - bodies, carried_setups_swept() - setups)
    };
    clear_carried_cache();
    let (bodies, setups) = pass();
    assert!(bodies >= 7, "{bodies} bodies");
    assert!(setups <= 2 * 8, "{setups} setups swept for {bodies} bodies: not each chain from the raw block");
    assert_eq!(pass(), (0, 0), "the second pass reads what is kept");
}
