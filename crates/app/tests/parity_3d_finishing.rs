//! Three gaps (named A7, B16 and B3 here), each as two kinds of test:
//!
//! - `today_*` tests pass now. They pin what the program does about the gap:
//!   the refusal, the fixed rule or the workaround.
//! - `want_*` tests are `#[ignore]`d and fail now. They state what the fix
//!   must do, measured on the path, and need no edit when the fix lands
//!   under the field names below. Run them with
//!   `cargo test -p camcraft-app --test parity_3d_finishing -- --ignored`.
//!
//! A7 (upstream #9751): 3D Finish takes a flat or bull-nose end mill in the
//! Waterline pattern only. B16: 3D Finish has no slope range; the want tests
//! name the fields `slope_from` and `slope_to`, degrees from horizontal.
//! B3: 2D Adaptive has no `floor_stock`, the field that Face, 2D Contour and
//! 2D Pocket have.
//!
//! Every operation is made and edited by JSON patch, so the file compiles
//! with and without the new fields.
//!
//! Provenance: our own prism of planes at known slopes; the drop-cutter
//! measure is textbook geometry. No vendor material consulted.
//!
//! Gate map: covers app::operation (finish3d_tool, floor_stock, generate's
//! Finish3D and Adaptive2D arms), app::commands::operation::params_patch.

use flecs_ecs::prelude::World;
use serde_json::{Value, json};

use camcraft_app::cl::{MoveKind, Toolpath};
use camcraft_app::commands::{AddTool, CreateOperation, CreateSetup, EditOperationParams, GenerateOperation, History, ImportModel, SetStock};
use camcraft_app::geometry::{Mesh, Point3, Triangle};
use camcraft_app::operation::{FeatureSel, GeoSel, OpType, SrcRef, seed_params};
use camcraft_app::stock::StockShape;
use camcraft_app::tools::catalog;
use camcraft_app::verify::Warning;
use camcraft_app::world::new_world;
use camcraft_app::{model, posting, project};

const BALL: &str = "BN-0600";
const FLAT: &str = "EM-0600-4FL";
const BULL: &str = "BB-0600-R1";
/// The radius of all three cutters.
const R: f64 = 3.0;
const TOL: f64 = 0.02;
const OP: &str = "Op";

// ---- the parts: one plane for each slope, extruded along Y ----

/// Half a part's length along Y.
const HALF_Y: f64 = 10.0;
/// The stock over the part's top.
const OVER: f64 = 1.0;
/// The Z of a part's lowest plane edge.
const FOOT: f64 = 3.0;

/// The planes of a part from left to right: (slope in degrees, run along X).
/// The section falls from left to right, centred on X 0, down to `FOOT`.
struct Part(&'static [(f64, f64)]);

/// Folds that turn down only, so that each cutter can form the whole part.
const CONVEX: Part = Part(&[(0.0, 10.0), (15.0, 12.0), (40.0, 8.0)]);
/// Two planes on each side of a 30 degree limit, one of them past 45 degrees,
/// and a floor.
const SLOPES: Part = Part(&[(0.0, 10.0), (15.0, 10.0), (40.0, 6.0), (55.0, 4.0), (0.0, 12.0)]);

impl Part {
    fn length(&self) -> f64 {
        self.0.iter().map(|p| p.1).sum()
    }

    /// The top line of the section as (x, z).
    fn profile(&self) -> Vec<(f64, f64)> {
        let drop: f64 = self.0.iter().map(|p| p.1 * p.0.to_radians().tan()).sum();
        let (mut x, mut z) = (-self.length() / 2.0, FOOT + drop);
        let mut out = vec![(x, z)];
        for (deg, dx) in self.0 {
            x += dx;
            z -= dx * deg.to_radians().tan();
            out.push((x, z));
        }
        out
    }

    fn top(&self) -> f64 {
        self.profile()[0].1
    }

    fn mesh(&self) -> Mesh {
        let p = |x: f64, y: f64, z: f64| Point3::new(x, y, z);
        let mut t = Vec::new();
        let mut quad = |a: Point3, b: Point3, c: Point3, d: Point3| t.extend([Triangle::new(a, b, c), Triangle::new(a, c, d)]);
        let line = self.profile();
        for w in line.windows(2) {
            let ((xa, za), (xb, zb)) = (w[0], w[1]);
            quad(p(xa, -HALF_Y, za), p(xb, -HALF_Y, zb), p(xb, HALF_Y, zb), p(xa, HALF_Y, za));
            quad(p(xa, -HALF_Y, 0.0), p(xa, HALF_Y, 0.0), p(xb, HALF_Y, 0.0), p(xb, -HALF_Y, 0.0));
            quad(p(xa, -HALF_Y, 0.0), p(xb, -HALF_Y, 0.0), p(xb, -HALF_Y, zb), p(xa, -HALF_Y, za));
            quad(p(xa, HALF_Y, 0.0), p(xa, HALF_Y, za), p(xb, HALF_Y, zb), p(xb, HALF_Y, 0.0));
        }
        let ((x0, z0), (x1, z1)) = (line[0], line[line.len() - 1]);
        quad(p(x0, -HALF_Y, 0.0), p(x0, -HALF_Y, z0), p(x0, HALF_Y, z0), p(x0, HALF_Y, 0.0));
        quad(p(x1, -HALF_Y, 0.0), p(x1, HALF_Y, 0.0), p(x1, HALF_Y, z1), p(x1, -HALF_Y, z1));
        Mesh::from_facets(t)
    }
}

/// The height of the section `line` at `x`; `None` off the part.
fn height(line: &[(f64, f64)], x: f64) -> Option<f64> {
    line.windows(2).find(|w| (w[0].0..=w[1].0).contains(&x)).map(|w| w[0].1 + (x - w[0].0) / (w[1].0 - w[0].0) * (w[1].1 - w[0].1))
}

// ---- the measures, independent of the planner ----

/// How far the cutter's underside stands over its tip, `rho` off its axis.
fn underside(tool: &str, rho: f64) -> Option<f64> {
    let corner = match tool {
        BALL => R,
        BULL => 1.0,
        _ => 0.0,
    };
    let out = (rho - (R - corner)).max(0.0);
    (rho <= R).then(|| corner - (corner * corner - out * out).max(0.0).sqrt())
}

/// Tip positions along every cutting move, at most 0.1 mm apart.
fn tips(path: &Toolpath) -> Vec<Point3> {
    let mut out = Vec::new();
    for (a, b) in path.moves.iter().filter(|m| m.kind != MoveKind::Rapid).flat_map(|m| m.segments3(0.002)) {
        let n = (((b.x - a.x).powi(2) + (b.y - a.y).powi(2) + (b.z - a.z).powi(2)).sqrt() / 0.1).ceil().max(1.0) as usize;
        out.extend((0..=n).map(|i| i as f64 / n as f64).map(|u| Point3::new(a.x + u * (b.x - a.x), a.y + u * (b.y - a.y), a.z + u * (b.z - a.z))));
    }
    out
}

/// The deepest cut into the part, mm straight down, by the cutter read `TOL`
/// narrower: a side that stands within the tolerance of a wall is no cut.
fn deepest_gouge(part: &Part, tool: &str, tips: &[Point3]) -> f64 {
    let line = part.profile();
    let mut worst: f64 = 0.0;
    for t in tips {
        let dy = (t.y.abs() - HALF_Y).max(0.0);
        for k in -30..=30 {
            let dx = f64::from(k) * R / 30.0;
            if let (Some(up), Some(h)) = (underside(tool, dx.hypot(dy) + TOL), height(&line, t.x + dx)) {
                worst = worst.max(h - (t.z + up));
            }
        }
    }
    worst
}

/// The least and the most stock left on the middle of plane `i`, mm straight
/// up: clear of the plane's edges by the cutter radius where it is long
/// enough. Ground that no cut passes over keeps its stock.
fn left_on(part: &Part, tool: &str, tips: &[Point3], i: usize) -> (f64, f64) {
    let line = part.profile();
    let (x0, x1) = (line[i].0, line[i + 1].0);
    let inset = R.min((x1 - x0) * 0.5 - 0.5);
    let (mut least, mut most) = (f64::INFINITY, 0.0_f64);
    for a in 0..=8 {
        let x = x0 + inset + (x1 - x0 - 2.0 * inset) * f64::from(a) / 8.0;
        let h = height(&line, x).expect("on the part");
        for b in -6..=6 {
            let y = f64::from(b) * 0.25;
            let low = tips.iter().filter_map(|t| underside(tool, (t.x - x).hypot(t.y - y)).map(|up| t.z + up)).fold(part.top() + OVER, f64::min);
            (least, most) = (least.min(low - h), most.max(low - h));
        }
    }
    (least, most)
}

/// The stock an ideal pass leaves between two lines along X that are `step`
/// apart, mm straight up on a plane of slope `deg`: half a step off the line
/// the cutter's own shape stands this far over the plane that it touches.
fn cusp(tool: &str, deg: f64, step: f64) -> f64 {
    let over = |y: f64| (-300..=300).map(|k| f64::from(k) * R / 300.0).filter_map(|x| underside(tool, x.hypot(y)).map(|up| up - x * deg.to_radians().tan())).fold(f64::INFINITY, f64::min);
    over(step * 0.5) - over(0.0)
}

// ---- the jobs ----

fn fixed(z: f64) -> Value {
    json!({ "reference": "fixed", "offset": z })
}

fn world_with(tool: &str) -> (World, History) {
    let (world, mut h) = (new_world(), History::default());
    let def = catalog().into_iter().find(|(n, _)| *n == tool).expect("catalog tool").1;
    h.execute(&world, AddTool::new(&world, tool, def).expect("tool"));
    (world, h)
}

fn finish_world(part: &Part, tool: &str) -> (World, History) {
    let (world, mut h) = world_with(tool);
    h.execute(&world, ImportModel::from_mesh("part", part.mesh()));
    let stock = StockShape::Box { dx: part.length(), dy: 2.0 * HALF_Y, dz: part.top() + OVER };
    h.execute(&world, SetStock::new(&world, stock, Default::default()).expect("stock"));
    h.execute(&world, CreateSetup::new(&world, None, None).expect("setup"));
    (world, h)
}

/// A new operation from the kind's seed and `patch`; the refusal as text.
fn create(world: &World, h: &mut History, kind: OpType, tool: &str, src: SrcRef, patch: &Value) -> Result<(), String> {
    let cmd = CreateOperation::with_params_patch(world, OP, tool, src, seed_params(kind.ordinal()), Some(patch)).map_err(|e| e.to_string())?;
    h.execute(world, cmd);
    Ok(())
}

fn edit(world: &World, h: &mut History, patch: &Value) -> Result<(), String> {
    let cmd = EditOperationParams::with_params_patch(world, OP, patch).map_err(|e| e.to_string())?;
    h.execute(world, cmd);
    Ok(())
}

fn generate(world: &World, h: &mut History) -> (Toolpath, Vec<Warning>) {
    h.execute(world, GenerateOperation::new(world, OP).unwrap_or_else(|e| panic!("generate: {e}")));
    let made = model::find_by_name(world, OP).and_then(|e| model::toolpath_of(world, &e)).expect("a path");
    (made.path, made.warnings)
}

/// 3D Finish fields: lines along X over the whole part, no rings.
fn lines(part: &Part, stepover: f64) -> Value {
    json!({
        "pattern": "parallel", "direction_angle": 0.0, "stepover": stepover, "tolerance": TOL, "waterlines": false,
        "clearance_z": fixed(part.top() + 15.0), "retract_z": fixed(part.top() + 5.0), "top_z": fixed(part.top()), "bottom_z": fixed(FOOT),
    })
}

/// The Waterline pattern at a 1 mm stepdown.
fn waterline(part: &Part) -> Value {
    let mut patch = lines(part, SHAPED_STEP);
    (patch["pattern"], patch["waterlines"], patch["stepdown"]) = (json!("waterline"), json!(true), json!(1.0));
    patch
}

fn model_src() -> SrcRef {
    SrcRef::Entity("part".into())
}

fn blocking(warns: &[Warning]) -> Vec<String> {
    warns.iter().filter(|w| w.blocks_post()).map(ToString::to_string).collect()
}

/// Nothing holds the program: no blocking finding, and the post writes it.
fn assert_posts(world: &World, warns: &[Warning], what: &str) {
    assert!(blocking(warns).is_empty(), "{what}: {:?}", blocking(warns));
    if let Err(why) = posting::post_setup_unwritten(world) {
        panic!("{what}: {why}");
    }
}

// ---- A7: flat and bull-nose cutters in 3D Finish ----

const SHAPED_STEP: f64 = 2.0;

/// Parallel lines up and down the slopes leave each plane within the
/// cutter's own cusp, cut nothing into the part, and post.
fn assert_shaped_parallel(tool: &str, world: &World, h: &mut History) {
    let (path, warns) = generate(world, h);
    let tips = tips(&path);
    let gouge = deepest_gouge(&CONVEX, tool, &tips);
    assert!(gouge <= TOL, "{tool}: cuts {gouge:.4} mm into the part");
    for (i, (deg, _)) in CONVEX.0.iter().enumerate() {
        let (left, ideal) = (left_on(&CONVEX, tool, &tips, i).1, cusp(tool, *deg, SHAPED_STEP));
        assert!(left <= ideal + 3.0 * TOL, "{tool}: {left:.4} mm left on the {deg} degree plane, its cusp is {ideal:.4}");
    }
    assert_posts(world, &warns, tool);
}

#[test]
#[ignore = "known-fail #9751 | parity_3d_finishing | want_a7_parallel_with_a_flat_end_mill | A7 flat end mill, Parallel: "]
fn want_a7_parallel_with_a_flat_end_mill() {
    let (world, mut h) = finish_world(&CONVEX, FLAT);
    let made = create(&world, &mut h, OpType::Finish3D, FLAT, model_src(), &lines(&CONVEX, SHAPED_STEP));
    // known-fail-assert
    assert!(made.is_ok(), "A7 flat end mill, Parallel: {made:?}");
    assert_shaped_parallel(FLAT, &world, &mut h);
}

#[test]
#[ignore = "known-fail #9751 | parity_3d_finishing | want_a7_parallel_with_a_bull_nose | A7 bull-nose, Parallel: "]
fn want_a7_parallel_with_a_bull_nose() {
    let (world, mut h) = finish_world(&CONVEX, BULL);
    let made = create(&world, &mut h, OpType::Finish3D, BULL, model_src(), &lines(&CONVEX, SHAPED_STEP));
    // known-fail-assert
    assert!(made.is_ok(), "A7 bull-nose, Parallel: {made:?}");
    assert_shaped_parallel(BULL, &world, &mut h);
}

/// The refusal names the tool and the pattern, at create and at edit.
#[test]
fn today_a7_every_pattern_but_waterline_refuses_a_flat_and_a_bull_nose() {
    for tool in [FLAT, BULL] {
        let (world, mut h) = finish_world(&CONVEX, tool);
        let why = create(&world, &mut h, OpType::Finish3D, tool, model_src(), &lines(&CONVEX, SHAPED_STEP)).expect_err("refused today");
        assert!(why.contains(tool) && why.contains("cuts with a ball-nose"), "{why}");
        create(&world, &mut h, OpType::Finish3D, tool, model_src(), &waterline(&CONVEX)).expect("Waterline takes the tool");
        for pattern in ["parallel", "parallel_multi", "scallop", "radial", "spiral", "contour", "flat", "steep_shallow", "flow"] {
            let why = edit(&world, &mut h, &json!({ "pattern": pattern })).expect_err(pattern);
            assert!(why.contains("cuts with a ball-nose"), "{pattern}: {why}");
        }
    }
}

/// What the gap costs: the one pattern open to these tools leaves steps on a
/// shallow plane, many times the cusp that Parallel would leave. The program
/// posts, so the part and its stock do not stand in the way of the want tests.
#[test]
fn today_a7_waterline_leaves_steps_on_a_shallow_plane() {
    for tool in [FLAT, BULL] {
        let (world, mut h) = finish_world(&CONVEX, tool);
        create(&world, &mut h, OpType::Finish3D, tool, model_src(), &waterline(&CONVEX)).expect("Waterline takes the tool");
        let (path, warns) = generate(&world, &mut h);
        let tips = tips(&path);
        assert!(deepest_gouge(&CONVEX, tool, &tips) <= TOL);
        let (left, ideal) = (left_on(&CONVEX, tool, &tips, 1).1, cusp(tool, 15.0, SHAPED_STEP));
        println!("15 degree plane, {tool}: Waterline at 1 mm leaves {left:.3} mm, Parallel at {SHAPED_STEP} mm would leave {ideal:.3} mm");
        assert!(left > 5.0 * ideal, "{tool}: {left} against {ideal}");
        assert_posts(&world, &warns, tool);
    }
}

// ---- B16: a slope range on 3D Finish ----

const BALL_STEP: f64 = 0.5;
/// At most this much (mm) stands on a plane that was cut, and at least
/// `UNCUT` everywhere on one that no pass rode.
const FINISHED: f64 = 0.1;
const UNCUT: f64 = 0.25;

/// The planes of `SLOPES` in `cut` are finished and the others untouched.
fn assert_cut_only(path: &Toolpath, cut: &[usize], what: &str) {
    let tips = tips(path);
    let gouge = deepest_gouge(&SLOPES, BALL, &tips);
    assert!(gouge <= TOL, "{what}: cuts {gouge:.4} mm into the part");
    for (i, (deg, _)) in SLOPES.0.iter().enumerate() {
        let (least, most) = left_on(&SLOPES, BALL, &tips, i);
        if cut.contains(&i) {
            assert!(most <= FINISHED, "{what}: plane {i} at {deg} degrees must be cut, {most:.3} mm is left");
        } else {
            assert!(least >= UNCUT, "{what}: plane {i} at {deg} degrees must not be cut, only {least:.3} mm is left");
        }
    }
}

/// A ball-nose Parallel with the rings on, limited to `from`..`to` degrees.
fn ranged(from: f64, to: f64) -> Value {
    let mut patch = lines(&SLOPES, BALL_STEP);
    (patch["waterlines"], patch["slope_from"], patch["slope_to"]) = (json!(true), json!(from), json!(to));
    patch
}

#[test]
#[ignore = "gap B16: 3D Finish has no slope range"]
fn want_b16_a_shallow_range_cuts_the_shallow_planes_only() {
    let (world, mut h) = finish_world(&SLOPES, BALL);
    let made = create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &ranged(0.0, 30.0));
    assert!(made.is_ok(), "B16 slope range 0 to 30: {made:?}");
    let (path, warns) = generate(&world, &mut h);
    assert_cut_only(&path, &[0, 1, 4], "0 to 30 degrees");
    // The planes outside the range are not this pass's rest.
    assert_posts(&world, &warns, "0 to 30 degrees");
}

/// The range crosses 45 degrees: lines cut the 40 degree plane and rings the
/// 55 degree one, in one operation.
#[test]
#[ignore = "gap B16: 3D Finish has no slope range"]
fn want_b16_a_steep_range_cuts_the_steep_planes_only() {
    let (world, mut h) = finish_world(&SLOPES, BALL);
    let made = create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &ranged(30.0, 90.0));
    assert!(made.is_ok(), "B16 slope range 30 to 90: {made:?}");
    let (path, warns) = generate(&world, &mut h);
    assert_cut_only(&path, &[2, 3], "30 to 90 degrees");
    assert_posts(&world, &warns, "30 to 90 degrees");
}

#[test]
#[ignore = "gap B16: 3D Finish has no slope range"]
fn want_b16_a_range_that_is_not_one_is_refused_by_name() {
    let (world, mut h) = finish_world(&SLOPES, BALL);
    let whole = create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &ranged(0.0, 90.0));
    assert!(whole.is_ok(), "B16 slope range 0 to 90: {whole:?}");
    for (from, to) in [(50.0, 20.0), (30.0, 30.0), (-1.0, 45.0), (0.0, 91.0)] {
        let why = edit(&world, &mut h, &json!({ "slope_from": from, "slope_to": to })).expect_err("not a range");
        assert!(why.to_lowercase().contains("slope"), "{from} to {to}: {why}");
    }
}

/// The only slope rule today: lines stop at 45 degrees and rings start there.
/// Both programs post, so the want tests ask for nothing that the part or its
/// stock rules out.
#[test]
fn today_b16_the_only_split_is_at_45_degrees() {
    let (world, mut h) = finish_world(&SLOPES, BALL);
    create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &lines(&SLOPES, BALL_STEP)).expect("a ball-nose");
    let (path, warns) = generate(&world, &mut h);
    assert_cut_only(&path, &[0, 1, 2, 4], "waterlines off");
    assert_posts(&world, &warns, "waterlines off");
    edit(&world, &mut h, &json!({ "waterlines": true })).expect("rings on");
    let (path, warns) = generate(&world, &mut h);
    assert_cut_only(&path, &[0, 1, 2, 3, 4], "waterlines on");
    assert_posts(&world, &warns, "waterlines on");
    for key in ["slope_from", "slope_to"] {
        let why = edit(&world, &mut h, &json!({ key: 30.0 })).expect_err("no such field today");
        assert!(why.contains(&format!("unknown field {key}")), "{why}");
    }
}

/// The picks of the faces that hold planes `of`.
fn faces(world: &World, of: &[usize]) -> SrcRef {
    let e = model::find_by_name(world, "part").expect("part");
    let features = model::features_of(world, &e).expect("features");
    // `Part::mesh` writes eight facets for each plane, its top two first.
    let id = |plane: usize| features.faces.iter().find(|f| f.facets.contains(&(8 * plane as u32))).expect("a face").id;
    SrcRef::Selection(of.iter().map(|&i| GeoSel { entity: "part".into(), feature: FeatureSel::Face(id(i)) }).collect())
}

/// The workaround is to pick the faces by hand. For shallow ground with the
/// rings off it gives what the 0 to 30 degree range must give, so that want
/// test can be met on this part. With the rings on, or for steep ground, it
/// spills: picks hold the tool's centre within a radius of the faces, and do
/// not read where the ball touches. A slope range must read the contact.
#[test]
fn today_b16_picked_faces_hold_a_shallow_pass_and_spill_on_a_steep_one() {
    let run = |of: &[usize], rings: bool| {
        let (world, mut h) = finish_world(&SLOPES, BALL);
        let mut patch = lines(&SLOPES, BALL_STEP);
        patch["waterlines"] = json!(rings);
        create(&world, &mut h, OpType::Finish3D, BALL, faces(&world, of), &patch).expect("picked faces");
        let (path, warns) = generate(&world, &mut h);
        assert_posts(&world, &warns, "picked faces");
        path
    };
    assert_cut_only(&run(&[0, 1, 4], false), &[0, 1, 4], "shallow faces, rings off");
    for (of, spilled) in [(&[0, 1, 4][..], 3), (&[2, 3][..], 1)] {
        let tips = tips(&run(of, true));
        let (least, _) = left_on(&SLOPES, BALL, &tips, spilled);
        println!("picked planes {of:?}: {least:.3} mm is left on plane {spilled}, which was not picked");
        assert!(least < UNCUT, "{of:?}: {least}");
    }
}

// ---- B3: a floor allowance on 2D Adaptive ----

const FLOOR: f64 = 4.0;
const FLOOR_STOCK: f64 = 0.5;
const WALL_STOCK: f64 = 0.3;

fn block_world() -> (World, History) {
    let (world, mut h) = world_with(FLAT);
    h.execute(&world, SetStock::new(&world, StockShape::Box { dx: 40.0, dy: 40.0, dz: 10.0 }, Default::default()).expect("stock"));
    (world, h)
}

fn clearing(bottom: f64) -> Value {
    json!({
        "stock_to_leave": WALL_STOCK, "stepdown": 3.0,
        "clearance_z": fixed(15.0), "retract_z": fixed(12.0), "top_z": fixed(10.0), "bottom_z": fixed(bottom),
    })
}

/// The lowest Z and the widest |X| that the cutting moves reach.
fn reach(path: &Toolpath) -> (f64, f64) {
    tips(path).iter().fold((f64::INFINITY, 0.0), |(z, x), t| (t.z.min(z), t.x.abs().max(x)))
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// `method` with a floor allowance: the last level stands on it, the walls
/// keep their own allowance, and a saved project keeps both.
fn assert_floor_stock(method: &str) {
    let (world, mut h) = block_world();
    let mut patch = clearing(FLOOR);
    patch["method"] = json!(method);
    create(&world, &mut h, OpType::Adaptive2D, FLAT, SrcRef::Stock, &patch).expect("2D Adaptive");
    let (z0, x0) = reach(&generate(&world, &mut h).0);
    assert!(close(z0, FLOOR), "{method}: with no allowance the last level is at {z0}");
    let edited = edit(&world, &mut h, &json!({ "floor_stock": FLOOR_STOCK }));
    assert!(edited.is_ok(), "B3 floor stock on 2D Adaptive, {method}: {edited:?}");
    let (z, x) = reach(&generate(&world, &mut h).0);
    assert!(close(z, FLOOR + FLOOR_STOCK), "{method}: the last level is at {z}");
    assert!((x - x0).abs() < 0.05, "{method}: the walls moved from {x0} to {x}");
    let why = edit(&world, &mut h, &json!({ "floor_stock": 7.0 })).expect_err("the allowance is over Top Z");
    assert!(why.contains("Floor stock"), "{why}");
    let text = project::save_text(&world).expect("save");
    let file: Value = serde_json::from_str(&text).expect("project JSON");
    assert!(file["version"].as_u64() >= Some(u64::from(project::FLOOR_STOCK_PROJECT_VERSION)), "an older reader must refuse the file");
    assert!(text.contains("\"floor_stock\""), "the file keeps the allowance");
}

#[test]
#[ignore = "gap B3: 2D Adaptive has no floor stock"]
fn want_b3_floor_stock_on_2d_adaptive_spiral() {
    assert_floor_stock("spiral");
}

#[test]
#[ignore = "gap B3: 2D Adaptive has no floor stock"]
fn want_b3_floor_stock_on_2d_adaptive_trochoidal() {
    assert_floor_stock("trochoidal");
}

/// 2D Pocket takes the field and 2D Adaptive does not know it. Until it does,
/// a Bottom Z raised by the allowance cuts to the same level.
#[test]
fn today_b3_pocket_has_floor_stock_and_adaptive_needs_a_raised_bottom() {
    let (world, mut h) = block_world();
    let mut pocket = clearing(FLOOR);
    pocket["floor_stock"] = json!(FLOOR_STOCK);
    create(&world, &mut h, OpType::Pocket, FLAT, SrcRef::Stock, &pocket).expect("2D Pocket takes floor stock");
    assert!(close(reach(&generate(&world, &mut h).0).0, FLOOR + FLOOR_STOCK));

    let (world, mut h) = block_world();
    create(&world, &mut h, OpType::Adaptive2D, FLAT, SrcRef::Stock, &clearing(FLOOR + FLOOR_STOCK)).expect("2D Adaptive");
    let (z, x) = reach(&generate(&world, &mut h).0);
    assert!(close(z, FLOOR + FLOOR_STOCK), "{z}");
    assert!(x <= 20.0 - R - WALL_STOCK + 1e-3, "the wall keeps its own allowance: {x}");
    let why = edit(&world, &mut h, &json!({ "floor_stock": FLOOR_STOCK })).expect_err("no such field today");
    assert!(why.contains("unknown field floor_stock"), "{why}");
}

#[test]
#[ignore = "prints readings only"]
fn probe_waterline_levels() {
    for tool in [FLAT, BULL] {
        for stepdown in [1.0, 0.5] {
            let (world, mut h) = finish_world(&CONVEX, tool);
            let mut patch = waterline(&CONVEX);
            patch["stepdown"] = json!(stepdown);
            create(&world, &mut h, OpType::Finish3D, tool, model_src(), &patch).expect("Waterline");
            let (path, warns) = generate(&world, &mut h);
            let tips = tips(&path);
            // levels: z of tips over the y=0 band, with max x at that z
            let mut levels: Vec<(i64, f64, f64)> = Vec::new();
            for t in tips.iter().filter(|t| t.y.abs() < 0.3) {
                let k = (t.z * 1000.0).round() as i64;
                match levels.iter_mut().find(|l| l.0 == k) {
                    Some(l) => { l.1 = l.1.min(t.x); l.2 = l.2.max(t.x); }
                    None => levels.push((k, t.x, t.x)),
                }
            }
            levels.sort_by(|a, b| b.0.cmp(&a.0));
            println!("--- {tool} stepdown {stepdown}: top {:.3}, notes {:?}", CONVEX.top(), warns.iter().map(ToString::to_string).collect::<Vec<_>>());
            for (i, _) in CONVEX.0.iter().enumerate() {
                let (least, most) = left_on(&CONVEX, tool, &tips, i);
                println!("plane {i}: left least {least:.3} most {most:.3}");
            }
            for l in levels.iter().take(40) {
                println!("  z {:.3}  x {:.2}..{:.2}", l.0 as f64 / 1000.0, l.1, l.2);
            }
        }
    }
}

/// Readings only: what the patterns with a slope rule of their own leave on
/// each plane of `SLOPES` with the ball-nose, as (least, most) in mm.
#[test]
#[ignore = "prints readings only"]
fn probe_b16_patterns_with_a_slope_rule() {
    for pattern in ["parallel", "waterline", "steep_shallow", "blend"] {
        let (world, mut h) = finish_world(&SLOPES, BALL);
        let mut patch = lines(&SLOPES, BALL_STEP);
        (patch["pattern"], patch["waterlines"]) = (json!(pattern), json!(true));
        if let Err(why) = create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &patch) {
            println!("{pattern}: refused: {why}");
            continue;
        }
        let (path, warns) = generate(&world, &mut h);
        let tips = tips(&path);
        let left: Vec<String> = SLOPES.0.iter().enumerate().map(|(i, (deg, _))| { let (a, b) = left_on(&SLOPES, BALL, &tips, i); format!("{deg} deg: {a:.3}..{b:.3}") }).collect();
        println!("{pattern}: {left:?} | blocking: {:?}", blocking(&warns));
    }
}
