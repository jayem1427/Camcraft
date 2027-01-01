//! #10239 and #10288: a thread mill cuts a cone that is not the wall of its thread, and no finding
//! says so. #10239: a slow cone under the exit, reached by the break-through. #10288: a cone over
//! the entry or under the exit that the mesh draws in one ring of facets.

use crate::common::solid_part::{cap, circle, rect};

use camcraft_app::cl::ThreadHand;
use camcraft_app::commands::{AddTool, CreateOperation, GenerateOperation, History, ImportModel, SetStock};
use camcraft_app::drilling::{CycleChoice, Hole};
use camcraft_app::geo2d::Point2;
use camcraft_app::geometry::{Mesh, Point3, Triangle};
use camcraft_app::model;
use camcraft_app::operation::{Height, OpParams, OpStatus, SrcRef, ThreadInsert, status_of};
use camcraft_app::posting;
use camcraft_app::schema::Location;
use camcraft_app::stock::StockShape;
use camcraft_app::thread_mill::thread_mill;
use camcraft_app::tools::{Tool, catalog};
use camcraft_app::world::new_world;

use super::blocking;

const C: (f64, f64) = (20.0, 20.0);
const SIDES: usize = 96;
const M3_INSERT: ThreadInsert = ThreadInsert { nominal_diameter: 3.0, pitch: 0.5 };

/// A 40 x 40 block with one hole. `profile` is (radius, Z) from the bottom face up; each pair of
/// neighbours is one ring of facets. A level step between two radii is a flat ring.
fn block(profile: &[(f64, f64)]) -> Mesh {
    let outer = rect(0.0, 0.0, 40.0, 40.0);
    let (first, last) = (profile[0], profile[profile.len() - 1]);
    let mut f: Vec<Triangle> = Vec::new();
    crate::common::solid_part::walls(&outer, first.1, last.1, true, &mut f);
    cap(&outer, Some(&circle(C, first.0, SIDES)), first.1, false, &mut f);
    cap(&outer, Some(&circle(C, last.0, SIDES)), last.1, true, &mut f);
    for p in profile.windows(2) {
        let (lo, hi) = (circle(C, p[0].0, SIDES), circle(C, p[1].0, SIDES));
        for i in 0..SIDES {
            let j = (i + 1) % SIDES;
            let at = |q: (f64, f64), z: f64| Point3::new(q.0, q.1, z);
            let (a, b, c, d) = (at(lo[i], p[0].1), at(lo[j], p[0].1), at(hi[j], p[1].1), at(hi[i], p[1].1));
            // Wound as the walls of a hole: the normal looks at the axis.
            f.push(Triangle::new(a, c, b));
            f.push(Triangle::new(a, d, c));
        }
    }
    Mesh::from_facets(f)
}

/// `rings` rings of facets from (`r0`, `z0`) to (`r1`, `z1`), without the first point.
fn cone((r0, z0): (f64, f64), (r1, z1): (f64, f64), rings: usize) -> Vec<(f64, f64)> {
    (1..=rings).map(|k| k as f64 / rings as f64).map(|t| (r0 + (r1 - r0) * t, z0 + (z1 - z0) * t)).collect()
}

struct Job {
    part: Mesh,
    radius: f64,
    /// The Z of the bottom and of the top of the block: it is drilled through.
    bottom: f64,
    top: f64,
    entry: f64,
    floor: f64,
    mill: Tool,
    pitch: f64,
    break_through: Option<f64>,
    insert: Option<ThreadInsert>,
}

/// Drills the hole through, threads it, and gives back all that holds the post.
fn holds(j: Job) -> Vec<String> {
    let w = new_world();
    let mut h = History::default();
    h.execute(&w, ImportModel::from_mesh("part", j.part));
    let loc = Location { pos: Point3::new(C.0, C.1, j.bottom), ..Default::default() };
    h.execute(&w, SetStock::new(&w, StockShape::Box { dx: 44.0, dy: 44.0, dz: j.top - j.bottom }, loc).expect("stock"));
    let mut drill = catalog().into_iter().find(|(n, _)| *n == "DR-0600").map(|(_, t)| t).expect("drill");
    (drill.diameter, drill.shank_d, drill.flute_len, drill.shank_len) = (j.radius * 2.0, j.radius * 2.0, 35.0, 35.0);
    h.execute(&w, AddTool::new(&w, "DRILL", drill).expect("drill"));
    h.execute(&w, AddTool::new(&w, "TM", j.mill).expect("thread mill"));
    let xy = Point2::new(C.0, C.1);
    let drilled = Hole { xy, radius: j.radius, entry_z: j.top, floor_z: j.bottom, through: true, stepped: false };
    let drill_params = OpParams::Drill {
        break_through: Some(1.5),
        break_through_from: Default::default(),
        clearance_z: Height::fixed(j.top + 10.0),
        retract_z: None,
        top_z: Height::fixed(j.top + 2.0),
        bottom_z: None,
        cycle: CycleChoice::Auto,
        peck: 0.0,
        dwell: 0.0,
        feed: 130.0,
        plunge_feed: 100.0,
        holes: vec![drilled],
        cross: Vec::new(),
        picks: Default::default(),
        deep_peck: None,
    };
    h.execute(&w, CreateOperation::new(&w, "Drill1", "DRILL", SrcRef::Entity("part".into()), drill_params).expect("drill op"));
    h.execute(&w, GenerateOperation::new(&w, "Drill1").expect("gen drill"));
    let thread_params = OpParams::Thread {
        clearance_z: Height::fixed(j.top + 10.0),
        retract_z: None,
        top_z: Height::fixed(j.entry),
        bottom_z: None,
        infeed: 0.1,
        feed: 300.0,
        plunge_feed: 120.0,
        climb: true,
        holes: vec![Hole { entry_z: j.entry, floor_z: j.floor, ..drilled }],
        pitch: Some(j.pitch),
        hand: ThreadHand::Right,
        external: false,
        passes: Default::default(),
        break_through: j.break_through,
        insert: j.insert,
        picks: Default::default(),
    };
    h.execute(&w, CreateOperation::new(&w, "Thread1", "TM", SrcRef::Entity("part".into()), thread_params).expect("thread op"));
    if model::find_by_name(&w, "Drill1").is_some_and(|d| status_of(&w, &d) == OpStatus::Stale) {
        h.execute(&w, GenerateOperation::new(&w, "Drill1").expect("regen drill"));
    }
    h.execute(&w, GenerateOperation::new(&w, "Thread1").expect("gen thread"));
    let mut problems = posting::verification_gate(&w);
    problems.extend(blocking(&w, "Thread1"));
    problems
}

/// An M3 x 0.5 job of #10239: Z0 to Z20, the thread from Z20 to Z12 and through.
fn m3(profile: &[(f64, f64)], radius: f64, break_through: Option<f64>, insert: Option<ThreadInsert>) -> Vec<String> {
    let mut mill = thread_mill(1.8, 0.75, 0.4, 0.5);
    (mill.shank_d, mill.shank_len) = (1.0, 35.0);
    holds(Job { part: block(profile), radius, bottom: 0.0, top: 20.0, entry: 20.0, floor: 12.0, mill, pitch: 0.5, break_through, insert })
}

/// The slow cone: radius `r` down to Z12, 0.075 mm wider at Z11.24, that radius to Z0.
fn slow_cone(r: f64) -> Vec<(f64, f64)> {
    vec![(r + 0.075, 0.0), (r + 0.075, 11.24), (r, 12.0), (r, 20.0)]
}

#[test]
#[ignore = "red until upstream #10239 is repaired"]
fn a_break_through_into_a_slow_cone_under_the_exit_is_held() {
    let rows = [
        ("M3, break-through 3", 1.25, Some(3.0), None),
        ("M3, default break-through", 1.25, None, None),
        ("M3 insert, break-through 3", 1.5, Some(3.0), Some(M3_INSERT)),
    ];
    let pass: Vec<&str> = rows.into_iter().filter(|&(_, r, bt, ins)| m3(&slow_cone(r), r, bt, ins).is_empty()).map(|row| row.0).collect();
    assert!(pass.is_empty(), "these post with no finding: {pass:?}");
}

/// Control: one straight hole past the declared floor must post, however the mesh splits it.
#[test]
fn a_break_through_in_a_straight_hole_posts() {
    for rings in [1, 2, 8] {
        let mut profile = vec![(1.25, 0.0)];
        profile.extend(cone((1.25, 0.0), (1.25, 20.0), rings));
        assert_eq!(m3(&profile, 1.25, None, None), Vec::<String>::new(), "{rings} rings");
    }
}

/// The M8 x 1.25 mill of #10288, its flute long enough for the thread and the cone.
fn m8_mill() -> Tool {
    let mut mill = thread_mill(6.0, 1.25, 0.0, 18.75);
    (mill.flute_len, mill.shank_d, mill.shank_len) = (18.75, 4.0, 35.0);
    mill
}

/// The hole of #10288: radius 3.4 from Z0 to Z10 with the thread over all of it, and a cone
/// of `deg` from the axis, `high` mm tall, over the entry or under the exit.
fn m8(over: bool, deg: f64, high: f64, rings: usize) -> Vec<String> {
    let wide = 3.4 + high * deg.to_radians().tan();
    let (profile, bottom, top) = if over {
        let mut p = vec![(3.4, 0.0), (3.4, 10.0)];
        p.extend(cone((3.4, 10.0), (wide, 10.0 + high), rings));
        (p, 0.0, 10.0 + high)
    } else {
        let mut p = vec![(wide, -high)];
        p.extend(cone((wide, -high), (3.4, 0.0), rings));
        p.push((3.4, 10.0));
        (p, -high, 10.0)
    };
    holds(Job { part: block(&profile), radius: 3.4, bottom, top, entry: 10.0, floor: 0.0, mill: m8_mill(), pitch: 1.25, break_through: None, insert: None })
}

#[test]
#[ignore = "red until upstream #10288 is repaired"]
fn a_one_ring_cone_over_the_entry_is_held() {
    let pass: Vec<f64> = [4.0, 6.5, 8.0, 12.0, 20.0].into_iter().filter(|&deg| m8(true, deg, 6.0, 1).is_empty()).collect();
    assert!(pass.is_empty(), "cones (degrees) that post with no finding: {pass:?}");
}

#[test]
#[ignore = "red until upstream #10288 is repaired"]
fn a_one_ring_cone_under_the_exit_is_held() {
    let pass: Vec<f64> = [6.5, 12.0].into_iter().filter(|&deg| m8(false, deg, 6.0, 1).is_empty()).collect();
    assert!(pass.is_empty(), "cones (degrees) that post with no finding: {pass:?}");
}

/// Control: the same metal in four rings is held today.
#[test]
fn a_four_ring_cone_over_the_entry_is_held() {
    for deg in [4.0, 12.0] {
        assert!(!m8(true, deg, 6.0, 4).is_empty(), "{deg} degrees");
    }
}

/// Control: a 45 degree chamfer of 1 mm with the entry at its foot is a right job.
#[test]
fn a_one_ring_chamfer_over_the_entry_posts() {
    assert_eq!(m8(true, 45.0, 1.0, 1), Vec::<String>::new());
}

/// The other side of the same fault: that chamfer in four rings is refused today. The issue asks
/// for one answer for each mesh of one shape.
#[test]
#[ignore = "red until upstream #10288 is repaired (a right job is refused)"]
fn a_four_ring_chamfer_over_the_entry_posts() {
    assert_eq!(m8(true, 45.0, 1.0, 4), Vec::<String>::new());
}
