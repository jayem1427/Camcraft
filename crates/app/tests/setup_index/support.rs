//! The fixture: a 30 mm cube with one opening on a side, clamped once on a
//! machine whose rotary carries it. Our own; no vendor material consulted.

use camcraft_app::commands::{
    AddTool, CreateSetup, History, ImportModel, LoadMachine, SetSetupIndex, SetSetupWcsFromPivot, SetStock,
};
use camcraft_app::geometry::{Mesh, Point3, Triangle};
use camcraft_app::operation::Tilt;
use camcraft_app::schema::Location;
use camcraft_app::stock::StockShape;
use camcraft_app::tools::catalog;
use camcraft_app::{model, world::new_world};
use flecs_ecs::prelude::World;

/// Half the cube's side; the opening runs from its side down to [`FLOOR`].
pub(crate) const HALF: f64 = 15.0;
pub(crate) const FLOOR: f64 = 5.0;
pub(crate) const POCKET: f64 = 9.0;
pub(crate) const HOLE_R: f64 = 3.4;
pub(crate) const MILL: &str = "EM-0400-2FL";

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Opening {
    Square,
    Round,
}

/// A way a machine file states its one rotary table.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Rotary {
    /// A about +X, as the shipped 4-axis file states it.
    A,
    /// A about -X: the same table, mounted the other way round.
    AReversed,
    /// A about +X whose word is the part's own angle.
    ATableSense,
    /// B about +Y.
    B,
}

impl Rotary {
    pub(crate) const ALL: [Rotary; 4] = [Rotary::A, Rotary::AReversed, Rotary::ATableSense, Rotary::B];

    pub(crate) fn letter(self) -> &'static str {
        if self == Rotary::B { "B" } else { "A" }
    }

    /// The word that stands the tool on the face it leans to at `lean`
    /// degrees about the axis of the letter, worked out by hand.
    pub(crate) fn word(self, lean: f64) -> f64 {
        match self {
            Rotary::A | Rotary::B => lean,
            Rotary::AReversed | Rotary::ATableSense => -lean,
        }
    }

    /// The direction the opening looks in, as a tool that leans by `lean`.
    fn pose(self, lean: f64) -> Tilt {
        let (a_deg, b_deg) = if self == Rotary::B { (0.0, lean) } else { (lean, 0.0) };
        Tilt { basis_version: 1, a_deg, b_deg, origin: [0.0; 3] }
    }

    /// The shipped 4-axis file with its rotary stated this way.
    pub(crate) fn machine(self, travel: f64) -> std::path::PathBuf {
        let shipped = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/machines/linuxcnc-4axis.mch");
        let mut text = std::fs::read_to_string(shipped).expect("the shipped machine");
        let mut put = |from: &str, to: &str| {
            assert!(text.contains(from), "{from}");
            text = text.replace(from, to);
        };
        put("\"min\": -3600.0, \"max\": 3600.0", &format!("\"min\": {}, \"max\": {travel}", -travel));
        let axis = "\"name\": \"A\", \"type\": \"rotary\", \"axis\": [1.0, 0.0, 0.0],";
        match self {
            Rotary::A => {}
            Rotary::AReversed => put("[1.0, 0.0, 0.0]", "[-1.0, 0.0, 0.0]"),
            Rotary::ATableSense => put(axis, &format!("{axis} \"sign_convention\": \"table_rh\",")),
            Rotary::B => {
                put(axis, "\"name\": \"B\", \"type\": \"rotary\", \"axis\": [0.0, 1.0, 0.0],");
                put("\"A\": { \"coordinate\": 3", "\"B\": { \"coordinate\": 3");
            }
        }
        // One file for each document: the jobs run side by side.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let out = std::env::temp_dir().join(format!("camcraft_setup_index_{}_{n}.mch", std::process::id()));
        std::fs::write(&out, text).expect("write the machine");
        out
    }
}

/// Where the opening looks, and how it comes under the tool.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pose {
    /// Modelled with the opening up, one setup: the reference cut.
    Upright,
    /// Modelled with the opening `lean` degrees round the rotary; Setup2
    /// turns it up, in the clamping of Setup1.
    Turned(Rotary, f64),
}

pub(crate) fn run(world: &World, h: &mut History, c: impl camcraft_app::commands::Command + 'static) {
    h.execute(world, c);
}

/// The cube with its opening up.
pub(crate) fn cube_with(opening: Opening) -> Vec<Triangle> {
    const N: usize = 48; // a multiple of 8: a vertex on every corner
    let ang = |i: usize| std::f64::consts::TAU * (i % N) as f64 / N as f64;
    let square = |i: usize, half: f64, z: f64| {
        let (x, y) = (ang(i).cos(), ang(i).sin());
        let s = x.abs().max(y.abs());
        Point3::new(x * half / s, y * half / s, z)
    };
    let inner = |i: usize, z: f64| match opening {
        Opening::Square => square(i, POCKET, z),
        _ => Point3::new(HOLE_R * ang(i).cos(), HOLE_R * ang(i).sin(), z),
    };
    let mut t = Vec::new();
    for i in 0..N {
        let j = i + 1;
        let (a, b, c, d) = (inner(i, HALF), inner(j, HALF), square(i, HALF, HALF), square(j, HALF, HALF));
        t.extend([Triangle::new(a, c, d), Triangle::new(a, d, b)]); // the land
        let (e, f) = (inner(i, FLOOR), inner(j, FLOOR));
        t.extend([Triangle::new(a, b, f), Triangle::new(a, f, e)]); // the wall
        t.push(Triangle::new(Point3::new(0.0, 0.0, FLOOR), e, f)); // the floor
        let (g, h) = (square(i, HALF, -HALF), square(j, HALF, -HALF));
        t.extend([Triangle::new(c, g, h), Triangle::new(c, h, d)]); // the sides
        t.push(Triangle::new(Point3::new(0.0, 0.0, -HALF), h, g)); // the bottom
    }
    t
}

pub(crate) fn add_tool(world: &World, h: &mut History, name: &str) {
    if model::find_by_name(world, name).is_none() {
        let mut t = catalog().into_iter().find(|(n, _)| *n == name).map(|(_, t)| t).expect("catalog tool");
        // A plain shank: the opening is deeper than some flutes are long.
        t.shank_d = t.shank_d.min(t.diameter);
        if name == MILL {
            t.flute_len = 25.0;
        }
        h.execute(world, AddTool::new(world, name, t).expect("add tool"));
    }
}

/// The part, its stock, its machine and its setups. The WCS origin is the
/// centre of the cube, on the rotary's line.
pub(crate) fn document(opening: Opening, pose: Pose) -> (World, History) {
    let world = new_world();
    let mut h = History::default();
    let rotary = if let Pose::Turned(r, _) = pose { r } else { Rotary::A };
    let file = rotary.machine(3600.0);
    run(&world, &mut h, LoadMachine::from_file(&world, &file).expect("mount"));
    std::fs::remove_file(file).expect("the copy goes");
    let mut facets = cube_with(opening);
    if let Pose::Turned(r, lean) = pose {
        let f = r.pose(lean).frame().expect("a direction");
        // A model file states decimals, not the last bits of a cosine.
        let at = |p: Point3| {
            let w = f.to_world(p);
            Point3::new((w.x * 1e9).round() / 1e9, (w.y * 1e9).round() / 1e9, (w.z * 1e9).round() / 1e9)
        };
        facets = facets.iter().map(|t| Triangle::new(at(t.a), at(t.b), at(t.c))).collect();
    }
    run(&world, &mut h, ImportModel::from_mesh("part", Mesh::from_facets(facets)));
    run(&world, &mut h, CreateSetup::new(&world, None, None).expect("setup"));
    // The box holds the cube at an odd angle too.
    let side = match pose {
        Pose::Turned(_, lean) if lean % 90.0 != 0.0 => 41.2,
        _ => 2.0 * HALF,
    };
    let at = Location { pos: Point3::new(0.0, 0.0, -0.5 * side), ..Default::default() };
    run(&world, &mut h, SetStock::new(&world, StockShape::Box { dx: side, dy: side, dz: side }, at).expect("stock"));
    run(&world, &mut h, SetSetupWcsFromPivot::new(&world, "Setup1", Some([0.0; 3])).expect("zero on the line"));
    if let Pose::Turned(r, lean) = pose {
        run(&world, &mut h, CreateSetup::new(&world, None, Some("Setup1")).expect("the second setup"));
        let turn = SetSetupIndex::new(&world, "Setup2", "Setup1", r.letter(), r.word(lean));
        run(&world, &mut h, turn.expect("the angle"));
    }
    (world, h)
}

/// The setup that cuts the opening.
pub(crate) fn cuts_in(pose: Pose) -> &'static str {
    if pose == Pose::Upright { "Setup1" } else { "Setup2" }
}
