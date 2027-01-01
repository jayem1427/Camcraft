//! One drilling operation for the holes of every angle that a rotary
//! reaches: which holes, one set of settings, one program.
//!
//! Gate map (M4.4): covers app::hole_angles, app::commands, app::model, app::setup_index, app::posting, app::project.
//! Provenance: our own part and numbers; no vendor material consulted.

#[path = "setup_index/support.rs"]
#[allow(dead_code)]
mod support;

use camcraft_app::commands::{
    ActivateSetup, AddTool, ChangeOperationKind, Command, CreateOperation, CreateSetup, DeleteOperation, DrillAngles, EditOperationLinks, EditOperationParams,
    GenerateOperation, History, ImportModel, LoadMachine, SetOperationSetup, SetSetupIndex, SetSetupWcsFromPivot, SetStock,
};
use camcraft_app::geometry::{Mesh, Point3, Triangle};
use camcraft_app::operation::{self, Height, OpParams, OpType, SrcRef, seed_params};
use camcraft_app::schema::{Location, Operation};
use camcraft_app::stock::StockShape;
use camcraft_app::tools::catalog;
use camcraft_app::{hole_angles, model, posting, project, setup, world::new_world};
use flecs_ecs::prelude::World;

use support::{Rotary, run};

const DRILL: &str = "DR-0600";
const R: f64 = 3.0;
/// The bar: eight flats, this far from its axis.
const FLAT: f64 = 18.0;
const LONG: f64 = 30.0;
const DEEP: f64 = 8.0;

/// A hole in one flat.
#[derive(Clone, Copy, PartialEq)]
enum Hole {
    None,
    Blind(f64),
    Through(f64),
}

/// Flats 0, 45, 90, ... degrees round the bar. The one at 135 has a wider
/// hole, and the one at 90 a hole that comes out at 270.
const HOLES: [Hole; 8] =
    [Hole::Blind(R), Hole::Blind(R), Hole::Through(R), Hole::Blind(R + 1.0), Hole::None, Hole::Blind(R), Hole::Through(R), Hole::None];

/// The bar along the line of `r`, as flats with their holes.
fn bar(r: Rotary) -> Mesh {
    const N: usize = 48;
    let half = FLAT * (std::f64::consts::PI / 8.0).tan();
    let mut t = Vec::new();
    for (k, hole) in HOLES.into_iter().enumerate() {
        let lean = (45.0 * k as f64).to_radians();
        // `x` along the bar, `w` across the flat, `z` out of it: a tool on
        // this flat leans to it.
        let at = |x: f64, w: f64, z: f64| {
            let (s, c) = lean.sin_cos();
            let p = if r == Rotary::B { [w * c + z * s, x, z * c - w * s] } else { [x, w * c - z * s, w * s + z * c] };
            Point3::new((p[0] * 1e9).round() / 1e9, (p[1] * 1e9).round() / 1e9, (p[2] * 1e9).round() / 1e9)
        };
        let corner = |q: usize| match q % 4 {
            0 => (LONG, half),
            1 => (-LONG, half),
            2 => (-LONG, -half),
            _ => (LONG, -half),
        };
        let mut push = |a: Point3, b: Point3, c: Point3| t.push(if r == Rotary::B { Triangle::new(a, c, b) } else { Triangle::new(a, b, c) });
        // The ends of the bar.
        for (x, out) in [(LONG, true), (-LONG, false)] {
            let (a, b, c) = (at(x, 0.0, 0.0), at(x, half, FLAT), at(x, -half, FLAT));
            if out { push(a, c, b) } else { push(a, b, c) }
        }
        let (radius, floor) = match hole {
            Hole::None => {
                let p = |q| { let (x, w) = corner(q); at(x, w, FLAT) };
                push(p(0), p(1), p(2));
                push(p(0), p(2), p(3));
                continue;
            }
            Hole::Blind(radius) => (radius, FLAT - DEEP),
            Hole::Through(radius) => (radius, 0.0),
        };
        let ring = |i: usize, z: f64| {
            let a = std::f64::consts::TAU * (i % N) as f64 / N as f64;
            at(radius * a.cos(), radius * a.sin(), z)
        };
        for i in 0..N {
            let j = i + 1;
            let (x, w) = corner(i * 4 / N);
            push(ring(i, FLAT), at(x, w, FLAT), ring(j, FLAT));
            push(ring(i, FLAT), ring(j, FLAT), ring(j, floor));
            push(ring(i, FLAT), ring(j, floor), ring(i, floor));
            if matches!(hole, Hole::Blind(_)) {
                push(at(0.0, 0.0, floor), ring(i, floor), ring(j, floor));
            }
        }
        for q in 0..4 {
            let ((x0, w0), (x1, w1)) = (corner(q), corner(q + 1));
            push(ring((q + 1) * N / 4, FLAT), at(x0, w0, FLAT), at(x1, w1, FLAT));
        }
    }
    Mesh::from_facets(t)
}

/// The bar on a machine, and the operation "Cross" on the hole that is up.
fn job(r: Rotary, travel: f64) -> (World, History) {
    let world = new_world();
    let mut h = History::default();
    let file = r.machine(travel);
    run(&world, &mut h, LoadMachine::from_file(&world, &file).expect("mount"));
    std::fs::remove_file(file).expect("the copy goes");
    run(&world, &mut h, ImportModel::from_mesh("part", bar(r)));
    run(&world, &mut h, CreateSetup::new(&world, None, None).expect("setup"));
    let side = 2.0 * 19.6;
    let (dx, dy) = if r == Rotary::B { (side, 2.0 * LONG) } else { (2.0 * LONG, side) };
    let at = Location { pos: Point3::new(0.0, 0.0, -0.5 * side), ..Default::default() };
    run(&world, &mut h, SetStock::new(&world, StockShape::Box { dx, dy, dz: side }, at).expect("stock"));
    run(&world, &mut h, SetSetupWcsFromPivot::new(&world, "Setup1", Some([0.0; 3])).expect("zero on the line"));
    for name in [DRILL, "DR-0500"] {
        // A long drill: the bar is 36 mm through, and its block is wider.
        let mut t = catalog().into_iter().find(|(n, _)| *n == name).map(|(_, t)| t).expect("catalog tool");
        t.flute_len = 50.0;
        run(&world, &mut h, AddTool::new(&world, name, t).expect("add tool"));
    }
    let mut p = seed_params(OpType::Drill.ordinal());
    let OpParams::Drill { clearance_z, retract_z, top_z, bottom_z, feed, plunge_feed, .. } = &mut p else { panic!("a drill") };
    (*clearance_z, *retract_z, *top_z, *bottom_z) = (Height::fixed(45.0), Some(Height::fixed(35.0)), Height::fixed(28.5), None);
    (*feed, *plunge_feed) = (115.0, 115.0);
    let src = SrcRef::Entity("part".into());
    run(&world, &mut h, CreateOperation::new(&world, "Cross", DRILL, src.clone(), p.clone()).expect("the operation"));
    let found = operation::detect_holes(&world, "Cross", &p, Some("Setup1"), &src).expect("holes");
    run(&world, &mut h, EditOperationParams::new(&world, "Cross", found.params).expect("the holes"));
    (world, h)
}

fn op(world: &World, name: &str) -> Operation {
    model::operation_of(world, &model::find_by_name(world, name).expect("op")).expect("an operation")
}

/// Each line as (angle, holes), in program order of the setups.
fn lines(world: &World) -> Vec<(f64, usize)> {
    let mut out: Vec<(f64, usize)> = hole_angles::lines_of(world, "Cross")
        .into_iter()
        .map(|(name, _)| {
            let o = op(world, &name);
            let deg = camcraft_app::setup_index::of(world, o.setup.as_deref()).map_or(0.0, |t| t.angle_deg);
            (deg, hole_angles::holes(&o.params).map_or(0, Vec::len))
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn why<T>(r: Result<T, camcraft_app::commands::CommandError>) -> String {
    r.err().map(|e| e.to_string()).expect("refused")
}

fn program(world: &World, h: &mut History) -> String {
    for (name, _) in setup::operation_order(world) {
        run(world, h, GenerateOperation::new(world, &name).unwrap_or_else(|e| panic!("{name}: {e}")));
    }
    posting::post_setup_unwritten(world).expect("the program").program
}

/// The same four holes on each way to state a rotary: the wider one is not
/// of this size, and the through hole is drilled from one side.
#[test]
fn each_angle_with_the_same_hole_gets_a_line() {
    for r in Rotary::ALL {
        let (world, mut h) = job(r, 3600.0);
        run(&world, &mut h, DrillAngles::new(&world, "Cross").unwrap_or_else(|e| panic!("{r:?}: {e}")));
        let mut want = [(r.word(45.0), 1), (r.word(90.0), 1), (r.word(-135.0), 1)];
        // At 90 and at -90 alike: the first of the two is the positive word.
        want[1].0 = 90.0;
        want.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(lines(&world), want, "{r:?}");
        assert_eq!(setup::active(&world).as_deref(), Some("Setup1"), "the user stays in the setup");
    }
}

#[test]
fn one_program_turns_to_each_hole_with_one_tool_and_no_stop() {
    let (world, mut h) = job(Rotary::A, 3600.0);
    run(&world, &mut h, DrillAngles::new(&world, "Cross").expect("the angles"));
    let nc = program(&world, &mut h);
    let of = |w: &str| nc.lines().filter(|l| l.starts_with(w)).map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(of("G0 A"), ["G0 A0", "G0 A45", "G0 A90", "G0 A-135"], "{nc}");
    assert_eq!((of("T1 M6").len(), of("M0").len()), (1, 0), "{nc}");
    // A blind hole ends 8 mm under its flat at each angle; the through one
    // goes on past the far flat.
    let cycles: Vec<String> = nc.lines().filter(|l| ["G81", "G82", "G83", "G73"].iter().any(|c| l.starts_with(c))).map(str::to_owned).collect();
    assert_eq!(cycles.len(), 4, "{nc}");
    for (i, c) in cycles.iter().enumerate() {
        let z: f64 = c.split_whitespace().find_map(|w| w.strip_prefix('Z')).and_then(|z| z.parse().ok()).expect("Z");
        assert!(c.contains("X0 Y0"), "{c}");
        if i == 2 { assert!(z < -FLAT, "{c}") } else { assert!((z - (FLAT - DEEP)).abs() < 1e-3, "{c}") }
    }
    let judged = posting::sim_clause(&world);
    assert_eq!(judged.problem, None, "the simulation finds no gouge at any angle");
}

/// One set of settings: an edit of the operation is an edit of each angle.
#[test]
fn an_edit_of_the_operation_reaches_each_angle() {
    let (world, mut h) = job(Rotary::A, 3600.0);
    run(&world, &mut h, DrillAngles::new(&world, "Cross").expect("the angles"));
    program(&world, &mut h);
    let line = hole_angles::lines_of(&world, "Cross")[0].0.clone();
    let holes = hole_angles::holes(&op(&world, &line).params).cloned();
    let faster = |mut p: OpParams| {
        if let OpParams::Drill { feed, plunge_feed, .. } = &mut p {
            (*feed, *plunge_feed) = (80.0, 80.0);
        }
        p
    };
    run(&world, &mut h, EditOperationParams::new(&world, "Cross", faster(op(&world, "Cross").params)).expect("edit"));
    let OpParams::Drill { plunge_feed, .. } = op(&world, &line).params else { panic!("a drill") };
    assert_eq!(plunge_feed.to_bits(), 80.0_f64.to_bits());
    assert_eq!(hole_angles::holes(&op(&world, &line).params).cloned(), holes, "its own holes stay");
    assert!(posting::post_setup_unwritten(&world).is_err(), "each path is stale until it is generated again");
    assert_eq!(program(&world, &mut h).matches("F80").count(), 4);

    run(&world, &mut h, EditOperationLinks::new(&world, "Cross", Some("DR-0500"), None).expect("the other drill"));
    assert_eq!(op(&world, &line).tool, "DR-0500");

    // A line has no settings of its own, and the two stay together.
    let says = "drills another angle of 'Cross'";
    assert!(why(EditOperationParams::new(&world, &line, faster(seed_params(OpType::Drill.ordinal())))).contains(says));
    assert!(why(EditOperationParams::with_coolant(&world, &line, operation::CoolantMode::Off)).contains(says));
    assert!(why(EditOperationLinks::new(&world, &line, Some(DRILL), None)).contains(says));
    assert!(why(SetOperationSetup::new(&world, &line, Some("Setup1"))).contains(says));
    assert!(why(DrillAngles::new(&world, &line)).contains("start from 'Cross'"));
    for refused in [
        why(DeleteOperation::new(&world, "Cross")),
        why(ChangeOperationKind::new(&world, "Cross", OpType::Bore.ordinal())),
        why(SetOperationSetup::new(&world, "Cross", Some("Setup2"))),
    ] {
        assert!(refused.contains("3 other angle(s)"), "{refused}");
    }
}

#[test]
fn the_angles_are_one_undo_step_and_a_second_run_changes_nothing() {
    let (world, mut h) = job(Rotary::A, 3600.0);
    run(&world, &mut h, DrillAngles::new(&world, "Cross").expect("the angles"));
    assert_eq!(setup::names(&world).len(), 4);
    assert!(why(DrillAngles::new(&world, "Cross")).contains("already drills each angle"));
    // One line taken out by hand comes back alone, in its setup.
    let (gone, _) = hole_angles::lines_of(&world, "Cross")[1].clone();
    run(&world, &mut h, DeleteOperation::new(&world, &gone).expect("delete"));
    run(&world, &mut h, DrillAngles::new(&world, "Cross").expect("again"));
    assert_eq!((lines(&world).len(), setup::names(&world).len()), (3, 4));
    h.undo(&world);
    h.undo(&world);
    h.undo(&world);
    assert_eq!((lines(&world).len(), setup::names(&world).len()), (0, 1));
    h.redo(&world);
    let clear = DrillAngles::clear(&world, "Cross").expect("take out");
    clear.apply(&world);
    assert!(lines(&world).is_empty());
    clear.invert(&world);
    assert_eq!(lines(&world).len(), 3);
}

#[test]
fn an_angle_outside_the_travel_is_named() {
    let (world, _) = job(Rotary::A, 100.0);
    let plan = hole_angles::plan(&world, "Cross").expect("a plan");
    assert_eq!(plan.turns.iter().map(|t| t.at.angle_deg).collect::<Vec<_>>(), [45.0, 90.0]);
    assert!(plan.skipped.iter().any(|s| s.contains("A -135 is outside the travel")), "{:?}", plan.skipped);
}

#[test]
fn a_project_file_keeps_the_lines_together() {
    let (world, mut h) = job(Rotary::A, 3600.0);
    run(&world, &mut h, DrillAngles::new(&world, "Cross").expect("the angles"));
    let path = std::env::temp_dir().join(format!("camcraft_hole_angles_{}.camcraft", std::process::id()));
    project::save(&world, &path).expect("save");
    let back = new_world();
    project::load(&back, &path).expect("load");
    std::fs::remove_file(path).expect("clean up");
    assert_eq!(lines(&back), lines(&world));
    let line = hole_angles::lines_of(&back, "Cross")[0].0.clone();
    assert!(why(EditOperationLinks::new(&back, &line, Some(DRILL), None)).contains("another angle"));
}

/// A Bore and a Thread take the other angles as a Drill does. After the
/// drill, they use its turned setups, and each thread finds its drilled hole.
#[test]
fn a_bore_and_a_thread_take_the_same_angles() {
    for (kind, tool) in [(OpType::Bore, support::MILL), (OpType::Thread, "TM-0600-P125")] {
        let (world, mut h) = job(Rotary::A, 3600.0);
        run(&world, &mut h, DrillAngles::new(&world, "Cross").expect("the drilled angles"));
        program(&world, &mut h);
        let drilled = hole_angles::holes(&op(&world, "Cross").params).cloned().expect("a drill");
        let mut mill = catalog().into_iter().find(|(n, _)| *n == tool).map(|(_, t)| t).expect("catalog tool");
        (mill.diameter, mill.flute_len) = (4.0, 50.0);
        run(&world, &mut h, AddTool::new(&world, tool, mill).expect("add tool"));
        let mut p = hole_angles::with_holes(seed_params(kind.ordinal()), drilled);
        if let OpParams::Bore { clearance_z, top_z, bottom_z, .. } | OpParams::Thread { clearance_z, top_z, bottom_z, .. } = &mut p {
            (*clearance_z, *top_z, *bottom_z) = (Height::fixed(45.0), Height::fixed(28.5), Height::fixed(FLAT - DEEP + 3.0).into());
        }
        run(&world, &mut h, CreateOperation::new(&world, "Next", tool, SrcRef::Entity("part".into()), p).expect("the operation"));
        run(&world, &mut h, DrillAngles::new(&world, "Next").unwrap_or_else(|e| panic!("{kind:?}: {e}")));
        assert_eq!(setup::names(&world).len(), 4, "{kind:?} uses the turned setups of the drill");
        let mut names = vec!["Next".to_owned()];
        names.extend(hole_angles::lines_of(&world, "Next").into_iter().map(|l| l.0));
        assert_eq!(names.len(), 4, "{kind:?}");
        for name in &names {
            assert_eq!((op(&world, name).params.kind(), op(&world, name).tool.as_str()), (op(&world, "Next").params.kind(), tool));
            run(&world, &mut h, GenerateOperation::new(&world, name).unwrap_or_else(|e| panic!("{kind:?} {name}: {e}")));
        }
    }
}

/// A setup at A225 holds the part as A-135 does: it is used, and no second
/// setup is made. One that the rotary cannot reach is not.
#[test]
fn a_standing_setup_one_turn_away_is_used() {
    let (world, mut h) = job(Rotary::A, 3600.0);
    for (setup, deg) in [("Setup2", 225.0), ("Setup3", 405.0)] {
        run(&world, &mut h, CreateSetup::new(&world, None, Some("Setup1")).expect("a setup"));
        run(&world, &mut h, SetSetupIndex::new(&world, setup, "Setup1", "A", deg).expect("the angle"));
    }
    run(&world, &mut h, ActivateSetup::new(&world, Some("Setup1")).expect("back"));
    run(&world, &mut h, DrillAngles::new(&world, "Cross").expect("the angles"));
    assert_eq!(lines(&world), [(90.0, 1), (225.0, 1), (405.0, 1)]);
    assert_eq!(setup::names(&world).len(), 4, "only A90 is new");
    assert!(why(DrillAngles::new(&world, "Cross")).contains("already drills each angle"));
    let nc = program(&world, &mut h);
    assert!(nc.contains("G0 A225") && nc.contains("G0 A405"), "{nc}");

    let (world, mut h) = job(Rotary::A, 3600.0);
    run(&world, &mut h, CreateSetup::new(&world, None, Some("Setup1")).expect("a setup"));
    run(&world, &mut h, SetSetupIndex::new(&world, "Setup2", "Setup1", "A", 225.0).expect("the angle"));
    let file = Rotary::A.machine(200.0);
    run(&world, &mut h, LoadMachine::from_file(&world, &file).expect("less travel"));
    std::fs::remove_file(file).expect("the copy goes");
    run(&world, &mut h, DrillAngles::new(&world, "Cross").expect("the angles"));
    assert_eq!(lines(&world), [(-135.0, 1), (45.0, 1), (90.0, 1)]);
}
