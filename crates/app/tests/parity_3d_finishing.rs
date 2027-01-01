//! 3D Finish: flat and bull-nose tools (A7), and the slope range (B16), measured on the
//! path (`want_*`), and what stays as it was (`today_*`).
//!
//! A7 (upstream #9751): 3D Finish takes a flat or bull-nose end mill in the
//! Waterline and the Parallel pattern. B16 is in `slope.rs`: a slope range on
//! 3D Finish, `slope_from` and `slope_to`, degrees from horizontal.
//!
//! Every operation is made and edited by JSON patch, as an MCP client does.
//!
//! Provenance: our own prism of planes at known slopes; the drop-cutter
//! measure is textbook geometry. No vendor material consulted.
//!
//! Gate map: covers app::operation (finish3d_tool, generate's
//! Finish3D arm), app::commands::operation::params_patch.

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
use camcraft_app::{model, posting};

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
fn want_a7_parallel_with_a_flat_end_mill() {
    let (world, mut h) = finish_world(&CONVEX, FLAT);
    let made = create(&world, &mut h, OpType::Finish3D, FLAT, model_src(), &lines(&CONVEX, SHAPED_STEP));
    assert!(made.is_ok(), "A7 flat end mill, Parallel: {made:?}");
    assert_shaped_parallel(FLAT, &world, &mut h);
}

#[test]
fn want_a7_parallel_with_a_bull_nose() {
    let (world, mut h) = finish_world(&CONVEX, BULL);
    let made = create(&world, &mut h, OpType::Finish3D, BULL, model_src(), &lines(&CONVEX, SHAPED_STEP));
    assert!(made.is_ok(), "A7 bull-nose, Parallel: {made:?}");
    assert_shaped_parallel(BULL, &world, &mut h);
}

/// Each pattern that plans with a ball refuses these tools by name.
#[test]
fn today_a7_the_other_patterns_refuse_a_flat_and_a_bull_nose() {
    for tool in [FLAT, BULL] {
        let (world, mut h) = finish_world(&CONVEX, tool);
        create(&world, &mut h, OpType::Finish3D, tool, model_src(), &lines(&CONVEX, SHAPED_STEP)).expect("Parallel takes the tool");
        edit(&world, &mut h, &waterline(&CONVEX)).expect("Waterline takes the tool");
        for pattern in ["parallel_multi", "scallop", "radial", "spiral", "contour", "flat", "steep_shallow", "flow"] {
            let why = edit(&world, &mut h, &json!({ "pattern": pattern })).expect_err(pattern);
            assert!(why.contains(tool) && why.contains("cuts with a ball-nose") && why.contains("Parallel"), "{pattern}: {why}");
        }
    }
}

/// Lines across the slopes, and turned ones, stay out of the part too; the
/// steps that they leave on a slope are a surface note, and the program posts.
#[test]
fn a7_lines_in_each_direction_stay_out_of_the_part() {
    for tool in [FLAT, BULL] {
        for (deg, step) in [(90.0, 1.0), (30.0, 1.0), (180.0, 2.0)] {
            let (world, mut h) = finish_world(&SLOPES, tool);
            let mut patch = lines(&SLOPES, step);
            patch["direction_angle"] = json!(deg);
            create(&world, &mut h, OpType::Finish3D, tool, model_src(), &patch).expect("made");
            let (path, warns) = generate(&world, &mut h);
            let tips = tips(&path);
            let gouge = deepest_gouge(&SLOPES, tool, &tips);
            assert!(gouge <= TOL, "{tool} at {deg}: cuts {gouge:.4} mm into the part");
            println!("{tool} at {deg}: {:?}", warns.iter().map(ToString::to_string).collect::<Vec<_>>());
            for (i, (slope, _)) in SLOPES.0.iter().enumerate() {
                let left = left_on(&SLOPES, tool, &tips, i).1;
                // Across the slope, a line stands a stepover's fall over the next.
                assert!(left <= step * slope.to_radians().tan() + 1.0, "{tool} at {deg}: {left:.3} mm is left on plane {i}");
            }
        }
    }
}

/// Each option that the lines of these tools do not read is refused by name.
#[test]
fn a7_an_option_that_is_not_read_is_refused() {
    let (world, mut h) = finish_world(&CONVEX, BULL);
    create(&world, &mut h, OpType::Finish3D, BULL, model_src(), &lines(&CONVEX, SHAPED_STEP)).expect("made");
    for (patch, back, word) in [
        (json!({ "stepover": null }), json!({ "stepover": 2.0 }), "stepover"),
        (json!({ "waterlines": true }), json!({ "waterlines": false }), "steep flanks"),
        (json!({ "stepdown": 1.0 }), json!({ "stepdown": null }), "stepdown"),
        (json!({ "entry_ramp": true }), json!({ "entry_ramp": false }), "ramp"),
        (json!({ "min_step": 0.1 }), json!({ "min_step": null }), "minimum step"),
        (json!({ "slope_to": 30.0 }), json!({ "slope_to": 90.0 }), "slope range"),
        (json!({ "boundary_pass": true }), json!({ "boundary_pass": false }), "boundary pass"),
        (json!({ "stepover": 7.0 }), json!({ "stepover": 2.0 }), "diameter"),
    ] {
        edit(&world, &mut h, &patch).unwrap_or_else(|e| panic!("{word}: {e}"));
        let why = GenerateOperation::new(&world, OP).err().expect(word).to_string();
        assert!(why.contains(word), "{word}: {why}");
        edit(&world, &mut h, &back).expect("back");
    }
    assert!(GenerateOperation::new(&world, OP).is_ok());
}

/// What the gap cost: the one pattern that was open to these tools leaves steps on a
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

#[path = "parity_3d_finishing/slope.rs"]
mod slope;

#[path = "parity_3d_finishing/border.rs"]
mod border;
