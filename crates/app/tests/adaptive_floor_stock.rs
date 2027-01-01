//! Floor stock on 2D Adaptive: the field that Face, 2D Contour and 2D Pocket
//! have (#4718), with both methods, both planners' heights and the file step.
//!
//! Provenance: our own block and heights. No vendor material consulted.
//!
//! Gate map: covers app::operation (floor_stock, generate's Adaptive2D arm),
//! app::commands::operation::params_patch, app::project.

use camcraft_app::cl::{MoveKind, Toolpath};
use camcraft_app::commands::{AddTool, CreateOperation, EditOperationParams, GenerateOperation, History, SetStock};
use camcraft_app::operation::{OpType, SrcRef, seed_params};
use camcraft_app::stock::StockShape;
use camcraft_app::tools::catalog;
use camcraft_app::world::new_world;
use camcraft_app::{model, posting, project};
use flecs_ecs::prelude::World;
use serde_json::{Value, json};

const TOOL: &str = "EM-0600-4FL";
const OP: &str = "Op";
const FLOOR: f64 = 4.0;
const STOCK: f64 = 0.5;
const METHODS: [&str; 2] = ["spiral", "trochoidal"];

/// A 2D Adaptive of the whole 40 x 40 x 10 stock, `patch` over its heights.
fn job(method: &str, patch: &Value) -> Result<(World, History), String> {
    let (world, mut h) = (new_world(), History::default());
    h.execute(&world, SetStock::new(&world, StockShape::Box { dx: 40.0, dy: 40.0, dz: 10.0 }, Default::default()).expect("stock"));
    let tool = catalog().into_iter().find(|(n, _)| *n == TOOL).expect("catalog tool").1;
    h.execute(&world, AddTool::new(&world, TOOL, tool).expect("tool"));
    let z = |z: f64| json!({ "reference": "fixed", "offset": z });
    let mut base = json!({
        "method": method, "stock_to_leave": 0.3, "stepdown": stepdown(method),
        "clearance_z": z(15.0), "retract_z": z(12.0), "top_z": z(10.0), "bottom_z": z(FLOOR),
    });
    base.as_object_mut().expect("object").extend(patch.as_object().expect("object").clone());
    let seed = seed_params(OpType::Adaptive2D.ordinal());
    h.execute(&world, CreateOperation::with_params_patch(&world, OP, TOOL, SrcRef::Stock, seed, Some(&base)).map_err(|e| e.to_string())?);
    Ok((world, h))
}

fn edit(world: &World, h: &mut History, patch: &Value) -> Result<(), String> {
    h.execute(world, EditOperationParams::with_params_patch(world, OP, patch).map_err(|e| e.to_string())?);
    Ok(())
}

fn path(world: &World, h: &mut History) -> Toolpath {
    h.execute(world, GenerateOperation::new(world, OP).expect("generate"));
    model::toolpath_of(world, &model::find_by_name(world, OP).expect("operation")).expect("path").path
}

/// The levels of the cutting moves that run flat, from the floor up.
fn levels(path: &Toolpath) -> Vec<f64> {
    let mut zs: Vec<f64> = path.moves.iter().filter(|m| m.kind != MoveKind::Rapid && (m.from.z - m.to.z).abs() < 1e-9).map(|m| m.to.z).collect();
    zs.sort_by(f64::total_cmp);
    zs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    zs
}

/// One level for the Trochoidal method: its loops are slow to plan in a debug build.
fn stepdown(method: &str) -> f64 {
    if method == "trochoidal" { 7.0 } else { 3.0 }
}

/// The path with the allowance is the path to a Bottom Z raised by it, move
/// for move: the floor keeps the stock and the walls keep their own.
#[test]
fn the_last_level_stands_on_the_allowance_and_the_walls_do_not_move() {
    for method in METHODS {
        for stock in [STOCK, -STOCK] {
            let (world, mut h) = job(method, &json!({ "floor_stock": stock })).expect("2D Adaptive takes floor stock");
            let cut = path(&world, &mut h);
            assert!((levels(&cut)[0] - (FLOOR + stock)).abs() < 1e-9, "{method}: {:?}", levels(&cut));
            let raised = json!({ "bottom_z": { "reference": "fixed", "offset": FLOOR + stock } });
            let (world, mut h) = job(method, &raised).expect("2D Adaptive");
            assert_eq!(cut.moves, path(&world, &mut h).moves, "{method}, {stock}");
        }
    }
}

/// A saved path does not stay current under another allowance, and zero
/// gives the first path back.
#[test]
fn an_edit_of_the_allowance_makes_the_path_stale() {
    let (world, mut h) = job("spiral", &json!({})).expect("2D Adaptive");
    let plain = path(&world, &mut h);
    let posts = |world: &World| {
        let nc = std::env::temp_dir().join(format!("camcraft_adaptive_floor_{}.nc", std::process::id()));
        let out = posting::post_setup(world, &nc).map(drop);
        let _ = std::fs::remove_file(&nc);
        out
    };
    posts(&world).expect("the plain path posts");
    edit(&world, &mut h, &json!({ "floor_stock": STOCK })).expect("floor stock");
    posts(&world).expect_err("the path of another floor does not post");
    assert!((levels(&path(&world, &mut h))[0] - (FLOOR + STOCK)).abs() < 1e-9);
    posts(&world).expect("the new path posts");
    edit(&world, &mut h, &json!({ "floor_stock": 0.0 })).expect("zero");
    assert_eq!(path(&world, &mut h).moves, plain.moves);
}

/// An allowance that leaves nothing to cut is refused, at create and at edit.
#[test]
fn an_allowance_at_or_over_top_z_is_refused_by_name() {
    for method in METHODS {
        for stock in [6.0, 7.0] {
            let patch = json!({ "floor_stock": stock });
            let why = job(method, &patch).err().expect("no depth is left");
            assert!(why.contains("Floor stock puts the last cut at or above Top Z"), "{why}");
            let (world, mut h) = job(method, &json!({})).expect("2D Adaptive");
            let why = edit(&world, &mut h, &patch).expect_err("no depth is left");
            assert!(why.contains("Floor stock puts the last cut at or above Top Z"), "{why}");
        }
    }
}

/// The readers of v98 to v118 drop the key from a 2D Adaptive, so the file
/// has a version that they refuse. It opens here with the same path.
#[test]
fn a_saved_project_keeps_the_allowance_and_steps_the_file_version() {
    let (world, mut h) = job("trochoidal", &json!({ "floor_stock": STOCK })).expect("2D Adaptive");
    let cut = path(&world, &mut h);
    let text = project::save_text(&world).expect("save");
    let file: Value = serde_json::from_str(&text).expect("project JSON");
    assert_eq!(file["version"], json!(project::ADAPTIVE_FLOOR_PROJECT_VERSION));
    let back = new_world();
    project::open(&back, &text).expect("open");
    assert_eq!(project::save_text(&back).expect("save again"), text);
    assert_eq!(path(&back, &mut History::default()).moves, cut.moves);
}
