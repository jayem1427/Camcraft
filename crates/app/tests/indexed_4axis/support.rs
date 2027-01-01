//! The fixtures: a 30 mm cube with one opening, upright or turned, on the
//! shipped LinuxCNC machines. Our own; no vendor material consulted.

use camcraft_app::commands::{
    AddTool, AlignPartToSetup, CreateSetup, History, ImportModel, LoadMachine, SetSetupWcsFromPivot, SetStock,
};
use camcraft_app::geometry::{Mesh, Point3, Triangle, feature};
use camcraft_app::operation::{FeatureSel, GeoSel, SrcRef, Tilt};
use camcraft_app::schema::Location;
use camcraft_app::setup_turn::TurnPivot;
use camcraft_app::stock::StockShape;
use camcraft_app::tools::catalog;
use camcraft_app::{model, world::new_world};
use flecs_ecs::prelude::World;

/// Half the cube's side; the opening runs from the top down to [`FLOOR`].
pub(crate) const HALF: f64 = 15.0;
pub(crate) const FLOOR: f64 = 5.0;
pub(crate) const POCKET: f64 = 9.0;
/// Half the width of the channel.
pub(crate) const CHANNEL: f64 = 3.0;
pub(crate) const HOLE_R: f64 = 3.4;
pub(crate) const MILL: &str = "EM-0400-2FL";
pub(crate) const FOUR_AXIS: &str = "linuxcnc-4axis";
pub(crate) const THREE_AXIS: &str = "linuxcnc-3axis";

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Opening {
    Square,
    Round,
    /// Open at both ends, along the opening's own Y.
    Channel,
}

/// How the part reaches the tool.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pose {
    /// Modelled with the opening up, no tilt: the reference cut.
    Upright,
    /// Modelled with the opening on the side, the operation tilted to it.
    Indexed(f64, f64),
    /// Modelled with the opening on the side, the SETUP turned so it is up.
    TurnedSetup,
}

pub(crate) fn a90() -> Tilt {
    Tilt { basis_version: 1, a_deg: 90.0, b_deg: 0.0, origin: [0.0; 3] }
}

pub(crate) const A90: Pose = Pose::Indexed(90.0, 0.0);

/// The tilt that the part is modelled at.
pub(crate) fn tilt(pose: Pose) -> Tilt {
    match pose {
        Pose::Upright => Tilt { a_deg: 0.0, ..a90() },
        Pose::Indexed(a_deg, b_deg) => Tilt { a_deg, b_deg, ..a90() },
        Pose::TurnedSetup => a90(),
    }
}

/// A modelled point in the coordinates of the opening: its axis is Z.
pub(crate) fn to_opening(pose: Pose, p: Point3) -> Point3 {
    tilt(pose).frame().expect("a direction").to_local(p)
}

pub(crate) fn to_local(pose: Pose, p: Point3) -> Point3 {
    if matches!(pose, Pose::Indexed(..)) { to_opening(pose, p) } else { p }
}

/// The cube with its opening up.
pub(crate) fn cube_with(opening: Opening) -> Vec<Triangle> {
    if opening == Opening::Channel {
        return channel();
    }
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

/// The cube with a channel right through it.
pub(crate) fn channel() -> Vec<Triangle> {
    let (h, c) = (HALF, CHANNEL);
    // The two walls of the section, and its outline.
    let walls = [[-h, FLOOR, -c, h], [c, FLOOR, h, h]];
    let outline = [(-h, -h), (h, -h), (h, FLOOR), (h, h), (c, h), (c, FLOOR), (-c, FLOOR), (-c, h), (-h, h), (-h, FLOOR)];
    let mut t = Vec::new();
    for (y, back) in [(-h, false), (h, true)] {
        let mut tri = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
            let p = |q: (f64, f64)| Point3::new(q.0, y, q.1);
            t.push(if back { Triangle::new(p(a), p(c), p(b)) } else { Triangle::new(p(a), p(b), p(c)) });
        };
        // The base's top side has the corners of the walls on it.
        let base = [(-h, -h), (h, -h), (h, FLOOR), (c, FLOOR), (-c, FLOOR), (-h, FLOOR)];
        for i in 1..base.len() - 1 {
            tri(base[0], base[i], base[i + 1]);
        }
        for [x0, z0, x1, z1] in &walls {
            tri((*x0, *z0), (*x1, *z0), (*x1, *z1));
            tri((*x0, *z0), (*x1, *z1), (*x0, *z1));
        }
    }
    for (i, a) in outline.iter().enumerate() {
        let b = outline[(i + 1) % outline.len()];
        let p = |q: (f64, f64), y: f64| Point3::new(q.0, y, q.1);
        t.push(Triangle::new(p(*a, -h), p(*a, h), p(b, h)));
        t.push(Triangle::new(p(*a, -h), p(b, h), p(b, -h)));
    }
    t
}

pub(crate) fn add_tool(world: &World, h: &mut History, name: &str) {
    if model::find_by_name(world, name).is_none() {
        let mut t = catalog().into_iter().find(|(n, _)| *n == name).map(|(_, t)| t).expect("catalog tool");
        // A plain shank: a catalog mill's thicker one is held against the box
        // corner of a part turned to an odd angle, picks or none.
        t.shank_d = t.shank_d.min(t.diameter);
        if name == MILL {
            t.flute_len = 25.0;
        }
        h.execute(world, AddTool::new(world, name, t).expect("add tool"));
    }
}

/// The shipped machine file; the 3-axis one states no safe Z, so a copy
/// that states it (the 4-axis file's own value) is used.
pub(crate) fn machine_file(machine: &str) -> std::path::PathBuf {
    let shipped = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../assets/machines/{machine}.mch"));
    if machine == FOUR_AXIS {
        return shipped;
    }
    let text = std::fs::read_to_string(&shipped).expect("the shipped machine");
    let z = r#""name": "Z", "type": "linear","#;
    assert!(text.contains(z), "the Z axis of {machine}");
    // One copy for each thread: the jobs run side by side.
    let name = format!("camcraft_indexed_{}_{:?}_{machine}.mch", std::process::id(), std::thread::current().id());
    let out = std::env::temp_dir().join(name);
    std::fs::write(&out, text.replace(z, &format!("{z} \"safe_retract\": 0.0,"))).expect("write the copy");
    out
}

/// Where a block stands that is turned with the part.
fn turned_block(pose: Pose) -> Location {
    let f = tilt(pose).frame().expect("a direction");
    let w = (1.0 + f.u[0] + f.v[1] + f.axis[2]).sqrt() / 2.0;
    let rot = [(f.v[2] - f.axis[1]) / (4.0 * w), (f.axis[0] - f.u[2]) / (4.0 * w), (f.u[1] - f.v[0]) / (4.0 * w), w];
    Location { pos: f.to_world(Point3::new(0.0, 0.0, -HALF)), rot }
}

pub(crate) fn document(opening: Opening, pose: Pose, machine: &str) -> (World, History) {
    let world = new_world();
    let mut h = History::default();
    h.execute(&world, LoadMachine::from_file(&world, &machine_file(machine)).expect("mount"));
    let mut facets = cube_with(opening);
    if pose != Pose::Upright {
        let f = tilt(pose).frame().expect("a direction");
        facets = facets.iter().map(|t| Triangle::new(f.to_world(t.a), f.to_world(t.b), f.to_world(t.c))).collect();
    }
    h.execute(&world, ImportModel::from_mesh("part", Mesh::from_facets(facets)));
    h.execute(&world, CreateSetup::new(&world, None, None).expect("setup"));
    if pose == Pose::TurnedSetup {
        // The table turns the part the other way from the tool axis.
        let turn = AlignPartToSetup::turn(&world, "Setup1", [-90.0, 0.0, 0.0], TurnPivot::WcsOrigin);
        h.execute(&world, turn.expect("turn the setup"));
    }
    // The stock is the cube's own block, turned with it where the plane is
    // not square to the machine: nothing stands over the opening.
    let side = 2.0 * HALF;
    let square = tilt(pose).a_deg % 90.0 == 0.0 && tilt(pose).b_deg % 90.0 == 0.0;
    let at = if square { Location { pos: Point3::new(0.0, 0.0, -HALF), ..Default::default() } } else { turned_block(pose) };
    h.execute(&world, SetStock::new(&world, StockShape::Box { dx: side, dy: side, dz: side }, at).expect("stock"));
    h.execute(&world, SetSetupWcsFromPivot::new(&world, "Setup1", Some([0.0; 3])).expect("zero on the A line"));
    (world, h)
}

/// The height, along the opening's axis, of a vertex as modelled.
pub(crate) fn up(pose: Pose, v: [f64; 3]) -> f64 {
    to_opening(pose, Point3::new(v[0], v[1], v[2])).z
}

pub(crate) fn face_at(world: &World, pose: Pose, level: f64) -> GeoSel {
    let f = model::features_of(world, &model::find_by_name(world, "part").expect("part")).expect("features");
    let flat = |face: &&feature::Face| {
        let mut verts = face.loops.iter().flat_map(|l| &l.verts).filter_map(|&v| f.verts.get(v as usize)).peekable();
        verts.peek().is_some() && verts.all(|v| (up(pose, *v) - level).abs() < 1e-6)
    };
    let id = f.faces.iter().find(flat).expect("the face").id;
    GeoSel { entity: "part".into(), feature: FeatureSel::Face(id) }
}

/// The edges of the opening in the top face.
pub(crate) fn rim(world: &World, pose: Pose) -> Vec<GeoSel> {
    let f = model::features_of(world, &model::find_by_name(world, "part").expect("part")).expect("features");
    let on_rim = |p: &[f64; 3]| {
        let q = to_opening(pose, Point3::new(p[0], p[1], p[2]));
        (q.z - HALF).abs() < 1e-6 && q.x.abs() < HALF - 1.0
    };
    let picks: Vec<GeoSel> = feature::chains(&f)
        .into_iter()
        .filter(|c| feature::chain_points(&f, c).iter().all(on_rim))
        .map(|c| GeoSel { entity: "part".into(), feature: FeatureSel::Chain(c.id) })
        .collect();
    assert!(!picks.is_empty(), "the opening has a rim");
    picks
}

/// What the user picks on the part.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pick {
    Top,
    Floor,
    Rim,
    /// The round wall of the opening: its two rims are one ring.
    Wall,
    /// The whole part: the kinds that take no pick here.
    Part,
}

pub(crate) fn source(world: &World, pose: Pose, pick: Pick) -> SrcRef {
    match pick {
        Pick::Top => SrcRef::Selection(vec![face_at(world, pose, HALF)]),
        Pick::Floor => SrcRef::Selection(vec![face_at(world, pose, FLOOR)]),
        Pick::Rim => SrcRef::Selection(rim(world, pose)),
        Pick::Wall => {
            let f = model::features_of(world, &model::find_by_name(world, "part").expect("part")).expect("features");
            let wall = model::patches(&f).iter().max_by_key(|p| p.faces.len()).expect("the round wall").id;
            SrcRef::Selection(vec![GeoSel { entity: "part".into(), feature: FeatureSel::Patch(wall) }])
        }
        Pick::Part => SrcRef::Entity("part".into()),
    }
}
