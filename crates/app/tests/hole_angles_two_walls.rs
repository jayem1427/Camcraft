//! Two holes in line, one in each wall of a hollow part: which angle of the
//! rotary drills which one.
//!
//! Gate map (M4.4): covers app::hole_angles, app::commands, app::operation.
//! Provenance: our own part and numbers; no vendor material consulted.

#[path = "setup_index/support.rs"]
#[allow(dead_code)]
mod support;

use camcraft_app::commands::{
    AddTool, CommandError, CreateOperation, CreateSetup, DrillAngles, EditOperationParams, GenerateOperation, History, ImportModel, LoadMachine,
    SetSetupWcsFromPivot, SetStock,
};
use camcraft_app::geometry::{Mesh, Point3, Triangle};
use camcraft_app::operation::{self, Height, OpParams, OpType, SrcRef, seed_params};
use camcraft_app::schema::Location;
use camcraft_app::stock::StockShape;
use camcraft_app::tools::catalog;
use camcraft_app::{hole_angles, model, posting, setup, world::new_world};
use flecs_ecs::prelude::World;

use support::{Rotary, run};

const DRILL: &str = "DR-0300";
/// Half the part along X and across, and half its hollow.
const X: f64 = 20.0;
const OUT: f64 = 15.0;
const IN: f64 = 7.0;

/// The hole in one wall, from the outside in.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Wall {
    Solid,
    Hole(f64),
    /// A 3 mm hole with a flat pocket, or a countersink, for a screw head.
    Pocket,
    Cone,
}

/// A square tube along X with a hole in its top and in its bottom wall.
fn tube(top: Wall, bottom: Wall) -> Mesh {
    const N: usize = 48;
    let mut t = Vec::new();
    // `s` 1 is the top wall and -1 the bottom one, turned half round X.
    for (s, wall) in [(1.0, top), (-1.0, bottom)] {
        let mut push = |a: Point3, b: Point3, c: Point3| t.push(Triangle::new(a, b, c));
        let at = |x: f64, y: f64, z: f64| Point3::new(x, s * y, s * z);
        let ring = |r: f64, i: usize, z: f64| {
            let a = std::f64::consts::TAU * (i % N) as f64 / N as f64;
            at(r * a.cos(), r * a.sin(), z)
        };
        // (radius, depth) down the hole, a pair for each ring of corners.
        let rings: &[(f64, f64)] = &match wall {
            Wall::Solid => vec![],
            Wall::Hole(r) => vec![(r, OUT), (r, IN)],
            Wall::Pocket => vec![(3.0, OUT), (3.0, OUT - 3.0), (1.5, OUT - 3.0), (1.5, IN)],
            Wall::Cone => vec![(3.0, OUT), (1.5, OUT - 1.5), (1.5, IN)],
        };
        // The two flat faces of the wall: the outer one looks out.
        for (z, half, up) in [(OUT, OUT, true), (IN, IN, false)] {
            let corner = |q: usize| match q % 4 {
                0 => at(X, half, z),
                1 => at(-X, half, z),
                2 => at(-X, -half, z),
                _ => at(X, -half, z),
            };
            let mut face = |a, b, c| if up { push(a, b, c) } else { push(a, c, b) };
            let Some((r, _)) = (if up { rings.first() } else { rings.last() }) else {
                face(corner(0), corner(1), corner(2));
                face(corner(0), corner(2), corner(3));
                continue;
            };
            for i in 0..N {
                face(ring(*r, i, z), corner(i * 4 / N), ring(*r, i + 1, z));
            }
            for q in 0..4 {
                face(ring(*r, (q + 1) * N / 4, z), corner(q), corner(q + 1));
            }
        }
        for pair in rings.windows(2) {
            let [(r0, z0), (r1, z1)] = *pair else { continue };
            for i in 0..N {
                push(ring(r0, i, z0), ring(r0, i + 1, z0), ring(r1, i + 1, z1));
                push(ring(r0, i, z0), ring(r1, i + 1, z1), ring(r1, i, z1));
            }
        }
        // One side wall, outside and inside.
        let mut quad = |a, b, c, d| {
            push(a, b, c);
            push(a, c, d);
        };
        quad(at(X, OUT, -OUT), at(-X, OUT, -OUT), at(-X, OUT, OUT), at(X, OUT, OUT));
        quad(at(X, IN, IN), at(-X, IN, IN), at(-X, IN, -IN), at(X, IN, -IN));
        // Half of each end: over the hollow, and the side of it.
        for (x, front) in [(X, true), (-X, false)] {
            let mut end = |a, b, c, d| if front { quad(a, b, c, d) } else { quad(d, c, b, a) };
            end(at(x, -OUT, OUT), at(x, -IN, IN), at(x, IN, IN), at(x, OUT, OUT));
            end(at(x, OUT, OUT), at(x, IN, IN), at(x, IN, -IN), at(x, OUT, -OUT));
        }
    }
    Mesh::from_facets(t)
}

/// The tube on a machine, and the operation "Drill" with the holes that
/// Detect holes finds from the top.
fn job(top: Wall, bottom: Wall) -> (World, History) {
    let world = new_world();
    let mut h = History::default();
    let file = Rotary::A.machine(3600.0);
    run(&world, &mut h, LoadMachine::from_file(&world, &file).expect("mount"));
    std::fs::remove_file(file).expect("the copy goes");
    run(&world, &mut h, ImportModel::from_mesh("part", tube(top, bottom)));
    run(&world, &mut h, CreateSetup::new(&world, None, None).expect("setup"));
    let at = Location { pos: Point3::new(0.0, 0.0, -OUT), ..Default::default() };
    run(&world, &mut h, SetStock::new(&world, StockShape::Box { dx: 2.0 * X, dy: 2.0 * OUT, dz: 2.0 * OUT }, at).expect("stock"));
    run(&world, &mut h, SetSetupWcsFromPivot::new(&world, "Setup1", Some([0.0; 3])).expect("zero on the line"));
    let tool = catalog().into_iter().find(|(n, _)| *n == DRILL).map(|(_, t)| t).expect("catalog tool");
    run(&world, &mut h, AddTool::new(&world, DRILL, tool).expect("add tool"));
    let mut p = seed_params(OpType::Drill.ordinal());
    let OpParams::Drill { clearance_z, retract_z, top_z, bottom_z, .. } = &mut p else { panic!("a drill") };
    (*clearance_z, *retract_z, *top_z, *bottom_z) = (Height::fixed(45.0), Some(Height::fixed(20.0)), Height::fixed(OUT), None);
    let src = SrcRef::Entity("part".into());
    run(&world, &mut h, CreateOperation::new(&world, "Drill", DRILL, src.clone(), p.clone()).expect("the operation"));
    let found = operation::detect_holes(&world, "Drill", &p, Some("Setup1"), &src).expect("holes");
    run(&world, &mut h, EditOperationParams::new(&world, "Drill", found.params).expect("the holes"));
    (world, h)
}

/// The entry of each hole of each operation, by angle.
fn entries(world: &World) -> Vec<(f64, Vec<f64>)> {
    setup::operation_order(world)
        .into_iter()
        .map(|(name, _)| {
            let op = model::operation_of(world, &model::find_by_name(world, &name).expect("op")).expect("an operation");
            let deg = camcraft_app::setup_index::of(world, op.setup.as_deref()).map_or(0.0, |t| t.angle_deg);
            let mut z: Vec<f64> = hole_angles::holes(&op.params).expect("holes").iter().map(|h| (h.entry_z * 1e3).round() / 1e3).collect();
            z.sort_by(|a, b| b.total_cmp(a));
            (deg, z)
        })
        .collect()
}

fn why(r: Result<DrillAngles, CommandError>) -> String {
    r.err().map(|e| e.to_string()).expect("refused")
}

/// A screw hole in each wall with its head pocket outside: a drill from the
/// top is right for the near one only.
#[test]
fn a_hole_with_its_head_pocket_on_the_other_side_goes_there() {
    for wall in [Wall::Pocket, Wall::Cone] {
        let (world, mut h) = job(wall, wall);
        let before = entries(&world);
        assert_eq!(before.iter().map(|e| (e.0, e.1.len())).collect::<Vec<_>>(), [(0.0, 2)], "{wall:?}: Detect holes lists the two walls");
        let (near, far) = (before[0].1[0], before[0].1[1]);
        assert!(near > IN && far < 0.0, "{before:?}");
        let c = DrillAngles::new(&world, "Drill").unwrap_or_else(|e| panic!("{wall:?}: {e}"));
        assert!(c.plan().is_some_and(|p| p.said().contains("left 'Drill': it opens on the side of A180")), "{:?}", c.plan());
        run(&world, &mut h, c);
        // Each hole starts at the same height under its own side.
        assert_eq!(entries(&world), [(0.0, vec![near]), (180.0, vec![near])], "{wall:?}");
        assert!(why(DrillAngles::new(&world, "Drill")).contains("already drills each angle"));
        for (name, _) in setup::operation_order(&world) {
            run(&world, &mut h, GenerateOperation::new(&world, &name).unwrap_or_else(|e| panic!("{name}: {e}")));
        }
        let nc = posting::post_setup_unwritten(&world).expect("the program").program;
        assert_eq!((nc.matches("G0 A0").count(), nc.matches("G0 A180").count(), nc.matches("G73 X0 Y0 Z7 ").count()), (1, 1, 2), "{nc}");
        for _ in 0..3 {
            h.undo(&world);
        }
        assert_eq!(entries(&world), before, "{wall:?}: one undo step gives the hole back");
    }
}

/// Two plain holes: one pass through the two walls can be right, so the
/// operation keeps the hole that it lists, and a word says what else is open.
#[test]
fn a_plain_hole_stays_until_it_leaves_the_list() {
    let (world, mut h) = job(Wall::Hole(1.5), Wall::Hole(1.5));
    assert_eq!(entries(&world), [(0.0, vec![OUT, -IN])]);
    let said = why(DrillAngles::new(&world, "Drill"));
    assert!(said.contains("from inside the part") && said.contains("A180") && said.contains("take it out of the hole list"), "{said}");
    let mut p = model::operation_of(&world, &model::find_by_name(&world, "Drill").expect("op")).expect("an operation").params;
    let OpParams::Drill { holes, .. } = &mut p else { panic!("a drill") };
    holes.retain(|h| h.entry_z > 0.0);
    run(&world, &mut h, EditOperationParams::new(&world, "Drill", p).expect("one hole out"));
    run(&world, &mut h, DrillAngles::new(&world, "Drill").expect("the other side"));
    assert_eq!(entries(&world), [(0.0, vec![OUT]), (180.0, vec![OUT])]);
}

/// A wide hole in the near wall is the way in to the far one: nothing to say.
#[test]
fn a_hole_behind_a_wide_one_is_open_from_this_side() {
    let (world, _h) = job(Wall::Hole(4.0), Wall::Hole(1.5));
    let mut p = model::operation_of(&world, &model::find_by_name(&world, "Drill").expect("op")).expect("an operation").params;
    let OpParams::Drill { holes, .. } = &mut p else { panic!("a drill") };
    holes.retain(|h| h.radius < 2.0);
    run(&world, &mut History::default(), EditOperationParams::new(&world, "Drill", p).expect("the small one"));
    let said = why(DrillAngles::new(&world, "Drill"));
    assert!(said.contains("no other angle") && !said.contains("inside"), "{said}");
}

/// The near wall has no hole: the operation is on the wrong side.
#[test]
fn a_hole_under_material_is_named_with_the_side_it_opens_on() {
    let (world, _h) = job(Wall::Solid, Wall::Hole(1.5));
    let said = why(DrillAngles::new(&world, "Drill"));
    assert!(said.contains("'Drill' cannot reach") && said.contains("material stands over it") && said.contains("A180"), "{said}");
}
