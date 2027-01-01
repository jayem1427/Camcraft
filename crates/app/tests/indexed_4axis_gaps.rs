//! Gaps E9 and E10: what an indexed (A-tilted) operation cannot do
//! yet, on the shipped LinuxCNC 4-axis machine and post.
//!
//! - E9 (#5797): a tilted operation refuses picked faces and edges.
//! - E10: Drill, Bore, Thread and the 3D kinds carry no tilt.
//!
//! One method for every kind. A 30 mm cube with one opening in its top is
//! cut upright (the reference). The same cube is then turned so that the
//! opening faces the tool at A90, and the same operation runs with a tilt
//! of A90. In the plane's own coordinates the two cuts must be the same.
//! The stock is a cube centred on the A line, so it is the same in both.
//!
//! The tests that fail today are `#[ignore]`d, so the normal suite stays
//! green. Run them with:
//! `cargo test -p camcraft-app --test indexed_4axis_gaps -- --ignored`
//! Remove the `#[ignore]` of a test when its fix lands.
//!
//! Provenance: our own fixtures and plain rigid-body math; no vendor
//! material consulted.
//!
//! Gate map (M4.4): covers app::operation (job, picks, selection,
//! params_tilt, tilt_basis), app::setup_align, app::posting, linuxcnc.cps.

use camcraft_app::cl::MoveKind;
use camcraft_app::commands::{
    AddTool, AlignPartToSetup, CreateOperation, CreateSetup, EditOperationParams, GenerateOperation, History,
    ImportModel, LoadMachine, SetSetupWcsFromPivot, SetStock,
};
use camcraft_app::geometry::{Mesh, Point3, Triangle, feature};
use camcraft_app::operation::{
    self, AreaControls, ChainSide, FeatureSel, GeoSel, Height, HeightReference, OpParams, OpType, OpenBoundary, SrcRef,
    Tilt, seed_params,
};
use camcraft_app::schema::Location;
use camcraft_app::setup_turn::TurnPivot;
use camcraft_app::stock::StockShape;
use camcraft_app::tools::catalog;
use camcraft_app::{model, posting, world::new_world};
use flecs_ecs::prelude::World;

/// Half the cube's side; the opening runs from the top down to [`FLOOR`].
const HALF: f64 = 15.0;
const FLOOR: f64 = 5.0;
const POCKET: f64 = 9.0;
const HOLE_R: f64 = 3.4;
const MILL: &str = "EM-0400-2FL";
const FOUR_AXIS: &str = "linuxcnc-4axis";
const THREE_AXIS: &str = "linuxcnc-3axis";
const E9_REFUSAL: &str = "a tilted plane cannot yet index a picked selection";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Opening {
    Square,
    Round,
}

/// How the part reaches the tool.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Pose {
    /// Modelled with the opening up, no tilt: the reference cut.
    Upright,
    /// Modelled with the opening on the side, the operation tilted to A90.
    Indexed,
    /// Modelled with the opening on the side, the SETUP turned so it is up.
    TurnedSetup,
}

fn a90() -> Tilt {
    Tilt { basis_version: 1, a_deg: 90.0, b_deg: 0.0, origin: [0.0; 3] }
}

fn to_local(pose: Pose, p: Point3) -> Point3 {
    if pose == Pose::Indexed { a90().frame().expect("A90").to_local(p) } else { p }
}

/// The cube with its opening up.
fn cube_with(opening: Opening) -> Vec<Triangle> {
    const N: usize = 48; // a multiple of 8: a vertex on every corner
    let ang = |i: usize| std::f64::consts::TAU * (i % N) as f64 / N as f64;
    let square = |i: usize, half: f64, z: f64| {
        let (x, y) = (ang(i).cos(), ang(i).sin());
        let s = x.abs().max(y.abs());
        Point3::new(x * half / s, y * half / s, z)
    };
    let inner = |i: usize, z: f64| match opening {
        Opening::Square => square(i, POCKET, z),
        Opening::Round => Point3::new(HOLE_R * ang(i).cos(), HOLE_R * ang(i).sin(), z),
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

fn add_tool(world: &World, h: &mut History, name: &str) {
    if model::find_by_name(world, name).is_none() {
        let t = catalog().into_iter().find(|(n, _)| *n == name).map(|(_, t)| t).expect("catalog tool");
        h.execute(world, AddTool::new(world, name, t).expect("add tool"));
    }
}

/// The shipped machine file; the 3-axis one states no safe Z, so a copy
/// that states it (the 4-axis file's own value) is used.
fn machine_file(machine: &str) -> std::path::PathBuf {
    let shipped = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../assets/machines/{machine}.mch"));
    if machine == FOUR_AXIS {
        return shipped;
    }
    let text = std::fs::read_to_string(&shipped).expect("the shipped machine");
    let z = r#""name": "Z", "type": "linear","#;
    assert!(text.contains(z), "the Z axis of {machine}");
    let out = std::env::temp_dir().join(format!("camcraft_indexed_gaps_{}_{machine}.mch", std::process::id()));
    std::fs::write(&out, text.replace(z, &format!("{z} \"safe_retract\": 0.0,"))).expect("write the copy");
    out
}

fn document(opening: Opening, pose: Pose, machine: &str) -> (World, History) {
    let world = new_world();
    let mut h = History::default();
    h.execute(&world, LoadMachine::from_file(&world, &machine_file(machine)).expect("mount"));
    let mut facets = cube_with(opening);
    if pose != Pose::Upright {
        let f = a90().frame().expect("A90");
        facets = facets.iter().map(|t| Triangle::new(f.to_world(t.a), f.to_world(t.b), f.to_world(t.c))).collect();
    }
    h.execute(&world, ImportModel::from_mesh("part", Mesh::from_facets(facets)));
    h.execute(&world, CreateSetup::new(&world, None, None).expect("setup"));
    if pose == Pose::TurnedSetup {
        // The table turns the part the other way from the tool axis.
        let turn = AlignPartToSetup::turn(&world, "Setup1", [-90.0, 0.0, 0.0], TurnPivot::WcsOrigin);
        h.execute(&world, turn.expect("turn the setup"));
    }
    let at = Location { pos: Point3::new(0.0, 0.0, -HALF), ..Default::default() };
    let side = 2.0 * HALF;
    h.execute(&world, SetStock::new(&world, StockShape::Box { dx: side, dy: side, dz: side }, at).expect("stock"));
    h.execute(&world, SetSetupWcsFromPivot::new(&world, "Setup1", Some([0.0; 3])).expect("zero on the A line"));
    (world, h)
}

/// The height, along the opening's axis, of a vertex as modelled.
fn up(pose: Pose, v: [f64; 3]) -> f64 {
    let p = Point3::new(v[0], v[1], v[2]);
    if pose == Pose::Upright { p.z } else { a90().frame().expect("A90").to_local(p).z }
}

fn face_at(world: &World, pose: Pose, level: f64) -> GeoSel {
    let f = model::features_of(world, &model::find_by_name(world, "part").expect("part")).expect("features");
    let flat = |face: &&feature::Face| {
        let mut verts = face.loops.iter().flat_map(|l| &l.verts).filter_map(|&v| f.verts.get(v as usize)).peekable();
        verts.peek().is_some() && verts.all(|v| (up(pose, *v) - level).abs() < 1e-6)
    };
    let id = f.faces.iter().find(flat).expect("the face").id;
    GeoSel { entity: "part".into(), feature: FeatureSel::Face(id) }
}

/// The closed rim of the opening in the top face.
fn rim(world: &World, pose: Pose) -> Vec<GeoSel> {
    let f = model::features_of(world, &model::find_by_name(world, "part").expect("part")).expect("features");
    let picks: Vec<GeoSel> = feature::chains(&f)
        .into_iter()
        .filter(|c| {
            feature::chain_points(&f, c).iter().all(|p| {
                let q = if pose == Pose::Upright {
                    Point3::new(p[0], p[1], p[2])
                } else {
                    a90().frame().expect("A90").to_local(Point3::new(p[0], p[1], p[2]))
                };
                (q.z - HALF).abs() < 1e-6 && q.x.abs().max(q.y.abs()) < HALF - 1.0
            })
        })
        .map(|c| GeoSel { entity: "part".into(), feature: FeatureSel::Chain(c.id) })
        .collect();
    assert!(!picks.is_empty(), "the opening has a rim");
    picks
}

/// One kind's parameters: absolute heights along the tool, modest cuts.
fn params(kind: OpType) -> (OpParams, &'static str) {
    let mut p = seed_params(kind.ordinal());
    assert_eq!(p.kind(), kind);
    let (clear, back, top, floor) = (Height::fixed(40.0), Height::fixed(25.0), Height::fixed(HALF), Height::fixed(FLOOR));
    let tool = match &mut p {
        OpParams::Face { clearance_z, cut_z, .. } => {
            (*clearance_z, *cut_z) = (clear, Height::of(HeightReference::TopOfSelection, 0.0));
            MILL
        }
        OpParams::Pocket { clearance_z, retract_z, top_z, bottom_z, stepdown, stepover, .. }
        | OpParams::Adaptive2D { clearance_z, retract_z, top_z, bottom_z, stepdown, stepover, .. }
        | OpParams::Offset2D { clearance_z, retract_z, top_z, bottom_z, stepdown, stepover, .. } => {
            (*clearance_z, *retract_z, *top_z, *stepdown, *stepover) = (clear, Some(back), top, 5.0, 1.5);
            *bottom_z = Height::of(HeightReference::BottomOfSelection, 0.0);
            MILL
        }
        OpParams::Contour { clearance_z, retract_z, top_z, bottom_z, stepdown, side, lead, .. } => {
            (*clearance_z, *retract_z, *top_z, *bottom_z, *stepdown) = (clear, back, top, floor, 5.0);
            *side = camcraft_app::machining2d::Side::Inside;
            *lead = camcraft_app::machining2d::Lead::None;
            MILL
        }
        OpParams::Drill { clearance_z, retract_z, top_z, bottom_z, feed, plunge_feed, .. } => {
            (*clearance_z, *retract_z, *top_z, *bottom_z) = (clear, Some(back), top, None);
            (*feed, *plunge_feed) = (115.0, 115.0);
            "DR-0600"
        }
        OpParams::Bore { clearance_z, retract_z, top_z, bottom_z, stepdown, .. } => {
            (*clearance_z, *retract_z, *top_z, *bottom_z, *stepdown) = (clear, Some(back), top, None, 1.0);
            MILL
        }
        OpParams::Thread { clearance_z, retract_z, top_z, bottom_z, pitch, feed, .. } => {
            (*clearance_z, *retract_z, *top_z) = (clear, Some(back), top);
            (*bottom_z, *pitch, *feed) = (Some(Height::fixed(FLOOR + 1.5)), Some(1.25), 400.0);
            "TM-0600-P125"
        }
        OpParams::Pocket3D { clearance_z, retract_z, top_z, bottom_z, stepdown, .. } => {
            (*clearance_z, *retract_z, *top_z, *bottom_z, *stepdown) = (clear, Some(back), top, floor, 5.0);
            MILL
        }
        OpParams::Finish3D { clearance_z, top_z, bottom_z, .. } => {
            (*clearance_z, *top_z, *bottom_z) = (clear, top, floor);
            "BN-0600"
        }
        other => panic!("not a kind of this file: {:?}", other.kind()),
    };
    (p, tool)
}

struct Cut {
    /// Feed ends in the cutting plane's own coordinates.
    feeds: Vec<Point3>,
    nc: String,
}

fn cut(world: &World, pose: Pose, op: &str) -> Result<Cut, String> {
    let cached = model::toolpath_of(world, &model::find_by_name(world, op).expect("op")).ok_or("no path")?;
    if let Some(w) = cached.warnings.iter().find(|w| w.blocks_post()) {
        return Err(format!("unsafe path: {w:?}"));
    }
    let feeds: Vec<Point3> =
        cached.path.moves.iter().filter(|m| m.kind != MoveKind::Rapid).map(|m| to_local(pose, m.to)).collect();
    if feeds.is_empty() {
        return Err("the path cuts nothing".into());
    }
    Ok(Cut { feeds, nc: posting::post_setup_unwritten(world)?.program })
}

fn run(world: &World, h: &mut History, pose: Pose, op: &str, tool: &str, src: SrcRef, p: OpParams) -> Result<(), String> {
    add_tool(world, h, tool);
    let holes = matches!(p, OpParams::Drill { .. } | OpParams::Bore { .. } | OpParams::Thread { .. });
    h.execute(world, CreateOperation::new(world, op, tool, src.clone(), p.clone()).map_err(|e| e.to_string())?);
    if holes {
        let found = operation::detect_holes(world, op, &p, Some("Setup1"), &src)?;
        h.execute(world, EditOperationParams::new(world, op, found.params).map_err(|e| e.to_string())?);
    }
    h.execute(world, GenerateOperation::new(world, op).map_err(|e| format!("{pose:?} {op}: {e}"))?);
    Ok(())
}

/// Put the index on `p`, or say that the kind has no place for one.
fn index(p: &mut OpParams) -> Result<(), String> {
    let kind = p.kind();
    *p.tilt_slot().ok_or_else(|| format!("{kind:?} carries no tilted plane"))? = Some(a90());
    Ok(())
}

fn source(world: &World, pose: Pose, kind: OpType) -> SrcRef {
    match kind {
        OpType::Face => SrcRef::Selection(vec![face_at(world, pose, HALF)]),
        OpType::Contour => SrcRef::Selection(rim(world, pose)),
        OpType::Pocket | OpType::Adaptive2D | OpType::Offset2D => SrcRef::Selection(vec![face_at(world, pose, FLOOR)]),
        _ => SrcRef::Entity("part".into()),
    }
}

fn made(kind: OpType, pose: Pose, machine: &str) -> Result<Cut, String> {
    let holes = matches!(kind, OpType::Drill | OpType::Bore | OpType::Thread);
    let (world, mut h) = document(if holes { Opening::Round } else { Opening::Square }, pose, machine);
    let mut todo = vec![("Cut", kind)];
    if kind == OpType::Thread {
        todo.insert(0, ("Open", OpType::Bore)); // a thread mill does not cut at its centre
    }
    for (name, kind) in todo {
        let (mut p, tool) = params(kind);
        if pose == Pose::Indexed {
            index(&mut p)?;
        }
        let src = source(&world, pose, kind);
        run(&world, &mut h, pose, name, tool, src, p)?;
    }
    cut(&world, pose, "Cut")
}

fn extent(c: &Cut) -> [f64; 6] {
    let mut e = [f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY];
    for p in &c.feeds {
        for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            (e[2 * k], e[2 * k + 1]) = (e[2 * k].min(v), e[2 * k + 1].max(v));
        }
    }
    e
}

/// Both cuts reach the same walls and the same floor. (Arcs become chords
/// under a tilt, so the moves are not compared one by one. The height where
/// the first feed starts is an entry choice, not a cut: it is not compared.)
fn same_cut(kind: OpType, want: &Cut, got: &Cut) {
    let (w, g) = (extent(want), extent(got));
    let (w, g) = (&w[..5], &g[..5]);
    assert!(w.iter().zip(g).all(|(w, g)| (w - g).abs() < 0.05), "{kind:?}: the upright cut spans {w:?}, this one {g:?}");
}

/// A is turned by itself to A90, and no cutting move names A.
fn turns_to_a90(nc: &str) {
    assert!(nc.lines().any(|l| l == "G0 A90"), "the program indexes A:\n{nc}");
    let bad = nc.lines().find(|l| l.starts_with("G1") && l.contains('A'));
    assert!(bad.is_none(), "a cutting move turns A: {bad:?}");
}

fn indexed_cuts_as_upright(kind: OpType) {
    let want = made(kind, Pose::Upright, FOUR_AXIS).unwrap_or_else(|e| panic!("the upright reference: {e}"));
    let got = made(kind, Pose::Indexed, FOUR_AXIS).unwrap_or_else(|e| panic!("{kind:?} at A90: {e}"));
    same_cut(kind, &want, &got);
    turns_to_a90(&got.nc);
}

const PICKED: [OpType; 5] = [OpType::Face, OpType::Contour, OpType::Pocket, OpType::Adaptive2D, OpType::Offset2D];
const NO_TILT: [OpType; 5] = [OpType::Drill, OpType::Bore, OpType::Thread, OpType::Pocket3D, OpType::Finish3D];

// ---- What holds today ----

/// The reference side of every gap test is sound: each kind cuts upright
/// and posts. Without this, a gap test could fail for a wrong reason.
#[test]
fn every_kind_cuts_and_posts_upright() {
    for kind in PICKED.into_iter().chain(NO_TILT) {
        let c = made(kind, Pose::Upright, FOUR_AXIS).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
        assert!(c.nc.contains("G0 A0"), "{kind:?}: an upright cut states A0");
    }
}

/// The state of E9 and E10 today. This test fails when a fix lands: drop
/// the fixed kind here and the `#[ignore]` on its test below.
#[test]
fn today_picks_are_refused_and_hole_and_3d_kinds_have_no_tilt() {
    for kind in PICKED {
        let why = made(kind, Pose::Indexed, FOUR_AXIS).err().unwrap_or_default();
        assert!(why.contains(E9_REFUSAL), "{kind:?}: {why}");
    }
    for kind in NO_TILT {
        assert!(params(kind).0.tilt_slot().is_none(), "{kind:?} carries a tilt now");
    }
}

/// E9 workaround inside one setup: take the stock as the source and pick
/// the pocket floor as the operation's Boundary.
#[test]
fn a_boundary_pick_pockets_an_indexed_face_today() {
    let want = made(OpType::Pocket, Pose::Upright, FOUR_AXIS).expect("the upright reference");
    let (world, mut h) = document(Opening::Square, Pose::Indexed, FOUR_AXIS);
    let (mut p, tool) = params(OpType::Pocket);
    index(&mut p).expect("a pocket tilts");
    if let OpParams::Pocket { bottom_z, .. } = &mut p {
        *bottom_z = Height::fixed(FLOOR); // no source pick to read a height from
    }
    add_tool(&world, &mut h, tool);
    h.execute(&world, CreateOperation::new(&world, "Cut", tool, SrcRef::Stock, p.clone()).expect("create"));
    let floor = face_at(&world, Pose::Indexed, FLOOR);
    let area = AreaControls {
        open: Some(OpenBoundary { picks: vec![floor], side: ChainSide::Inside }),
        ..Default::default()
    };
    h.execute(&world, EditOperationParams::with_area(&world, "Cut", p, area).expect("the boundary"));
    h.execute(&world, GenerateOperation::new(&world, "Cut").expect("generate"));
    let got = cut(&world, Pose::Indexed, "Cut").expect("the pocket is safe and posts");
    same_cut(OpType::Pocket, &want, &got);
    turns_to_a90(&got.nc);
}

/// E9 and E10 workaround with a setup for each face: turn the part in the
/// setup instead of tilting the operation. Every kind then works, picks and
/// holes included. The program names no A, so the operator turns A first.
#[test]
fn a_turned_setup_cuts_every_kind_today_with_the_3_axis_machine_file() {
    for kind in PICKED.into_iter().chain(NO_TILT) {
        let want = made(kind, Pose::Upright, THREE_AXIS).unwrap_or_else(|e| panic!("{kind:?} upright: {e}"));
        let got = made(kind, Pose::TurnedSetup, THREE_AXIS).unwrap_or_else(|e| panic!("{kind:?} turned setup: {e}"));
        same_cut(kind, &want, &got);
        let a = got.nc.lines().find(|l| !l.starts_with('(') && l.contains(" A"));
        assert!(a.is_none(), "{kind:?}: no A word: {a:?}");
    }
}

/// The trap in that workaround: with the 4-axis machine file the turned
/// setup's program turns A to 0, which undoes an A90 set by hand.
#[test]
fn a_turned_setup_on_the_4_axis_machine_file_turns_a_back_to_zero() {
    let c = made(OpType::Drill, Pose::TurnedSetup, FOUR_AXIS).expect("posts");
    assert!(c.nc.lines().any(|l| l == "G0 A0"), "{}", c.nc);
    assert!(!c.nc.contains("A90") && !c.nc.contains("A-90"), "{}", c.nc);
}

// ---- E9: wanted, fails today ----

macro_rules! wanted {
    ($($name:ident: $kind:ident, $row:literal;)*) => {$(
        #[test]
        #[ignore = $row]
        fn $name() {
            indexed_cuts_as_upright(OpType::$kind);
        }
    )*};
}

wanted! {
    e9_face_on_a_picked_face_at_a90: Face, "gap E9 (#5797): picks are refused under a tilt";
    e9_contour_on_picked_edges_at_a90: Contour, "gap E9 (#5797): picks are refused under a tilt";
    e9_pocket_on_a_picked_floor_at_a90: Pocket, "gap E9 (#5797): picks are refused under a tilt";
    e9_adaptive_on_a_picked_floor_at_a90: Adaptive2D, "gap E9 (#5797): picks are refused under a tilt";
    e9_offset_on_a_picked_floor_at_a90: Offset2D, "gap E9 (#5797): picks are refused under a tilt";
    e10_drill_at_a90: Drill, "gap E10: Drill carries no tilt";
    e10_bore_at_a90: Bore, "gap E10: Bore carries no tilt";
    e10_thread_at_a90: Thread, "gap E10: Thread carries no tilt";
    e10_pocket_3d_at_a90: Pocket3D, "gap E10: 3D Pocket carries no tilt";
    e10_finish_3d_at_a90: Finish3D, "gap E10: 3D Finish carries no tilt";
}

/// The A90 pocket on its picked floor, with the plane anchored at `origin`
/// and every height read from the model and the pick, `over` mm too deep.
fn picked_pocket(origin: [f64; 3], over: f64) -> Result<Cut, String> {
    let (world, mut h) = document(Opening::Square, Pose::Indexed, FOUR_AXIS);
    let (mut p, tool) = params(OpType::Pocket);
    *p.tilt_slot().expect("a pocket tilts") = Some(Tilt { origin, ..a90() });
    if let OpParams::Pocket { clearance_z, retract_z, top_z, bottom_z, .. } = &mut p {
        let top = |up: f64| Height::of(HeightReference::TopOfModel, up);
        (*clearance_z, *retract_z, *top_z) = (top(25.0), Some(top(10.0)), top(0.0));
        *bottom_z = Height::of(HeightReference::BottomOfSelection, -over);
    }
    let src = source(&world, Pose::Indexed, OpType::Pocket);
    run(&world, &mut h, Pose::Indexed, "Cut", tool, src, p)?;
    cut(&world, Pose::Indexed, "Cut")
}

/// The plane origin is the user's choice (the guide puts it on the face):
/// it must not move the cut.
#[test]
#[ignore = "gap E9 (#5797): picks are refused under a tilt"]
fn e9_the_plane_origin_does_not_move_a_picked_pocket() {
    let want = made(OpType::Pocket, Pose::Upright, FOUR_AXIS).expect("the upright reference");
    for origin in [[0.0; 3], [4.0, -HALF, 3.0]] {
        let got = picked_pocket(origin, 0.0).unwrap_or_else(|e| panic!("origin {origin:?}: {e}"));
        same_cut(OpType::Pocket, &want, &got);
    }
}

/// The stock simulation does not judge a tilted program, so the operation
/// itself must keep out of the finished part. Upright, a Pocket set under
/// its floor is refused and a Contour stops at the floor; so at A90.
#[test]
#[ignore = "gap E9 (#5797): picks are refused under a tilt"]
fn e9_a_cut_set_under_the_picked_floor_at_a90_stays_out_of_the_part() {
    let why = picked_pocket([0.0; 3], 1.0).err().unwrap_or_default();
    assert!(why.contains("below the selected pocket's floor"), "pocket 1 mm too deep: {why:?}");
    let (world, mut h) = document(Opening::Square, Pose::Indexed, FOUR_AXIS);
    let (mut p, tool) = params(OpType::Contour);
    index(&mut p).expect("a contour tilts");
    if let OpParams::Contour { bottom_z, .. } = &mut p {
        *bottom_z = Height::fixed(FLOOR - 1.0);
    }
    let src = source(&world, Pose::Indexed, OpType::Contour);
    run(&world, &mut h, Pose::Indexed, "Cut", tool, src, p).expect("the contour generates");
    let low = extent(&cut(&world, Pose::Indexed, "Cut").expect("a safe contour"))[4];
    assert!(low >= FLOOR - 1e-6, "the contour cuts {} mm into the floor", FLOOR - low);
}

/// A well-formed tilt in an operation patch: 2D Pocket takes it, and the
/// hole kinds do not know the field.
#[test]
fn a_tilt_patch_is_taken_by_pocket_and_unknown_to_the_hole_kinds() {
    let patch = serde_json::json!({ "tilt": { "a_deg": 90.0, "b_deg": 0.0, "origin": [0.0, 0.0, 0.0] } });
    for (kind, known) in [(OpType::Pocket, true), (OpType::Drill, false), (OpType::Bore, false), (OpType::Thread, false)] {
        let (world, mut h) = document(Opening::Round, Pose::Upright, FOUR_AXIS);
        add_tool(&world, &mut h, MILL);
        let made = CreateOperation::with_params_patch(&world, "Cut", MILL, SrcRef::Stock, seed_params(kind.ordinal()), Some(&patch)).map(|_| ()).map_err(|e| e.to_string());
        println!("{kind:?}: {made:?}");
        match made {
            Err(why) => assert!(!known && why.contains("unknown field tilt"), "{kind:?}: {why}"),
            Ok(()) => assert!(known, "{kind:?} takes a tilt now"),
        }
    }
}
