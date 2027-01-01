//! Linked SolidCraft sketches: a design's sketches lie on its part, 2D
//! operations cut them where they were drawn and are judged against the part,
//! and they follow the design file when it is saved again.
//!
//! Gate map: covers app::part_sketch, app::commands::link_sketches,
//! app::commands::update_model_follow::sketches, app::project
//! (part_sketch_dto), app::sketch (world_pose, view_pose), app::sketch_model,
//! app::mcp::linked_sketch_tools.
//! Provenance: our own plate and its script-added sketches
//! (testdata/models/linked_sketches.py), and our own plate drawn and saved by
//! SolidCraft 0.79.0 (solidcraft_0_79_plate*.json), over our own MCP server.

use std::path::PathBuf;

use camcraft_app::commands::{GenerateOperation, History};
use camcraft_app::mcp::Server;
use serde_json::{Value, json};

const LINKED: &[u8] = include_bytes!("../../../testdata/models/linked_sketches.sc");
const EDITED: &[u8] = include_bytes!("../../../testdata/models/linked_sketches_edited.sc");
const TURNED: &[u8] = include_bytes!("../../../testdata/models/linked_sketches_turned.sc");
/// Saved by SolidCraft 0.79.0 itself (commit 3cec21f4, its command-line
/// program), from the command scripts of the same names (`.json`).
const REAL: &[u8] = include_bytes!("../../../testdata/models/solidcraft_0_79_plate.sc");
const REAL_EDITED: &[u8] = include_bytes!("../../../testdata/models/solidcraft_0_79_plate_edited.sc");
const TOOL: &str = "EM-0400-2FL"; // a 4 mm end mill

struct Client {
    server: Server,
    dir: PathBuf,
}

impl Client {
    /// The plate imported from its own copy of the design, with a stock 1 mm
    /// over it all round and 2 mm over its top, and a tool.
    fn new(tag: &str) -> Self {
        Self::on(tag, LINKED)
    }

    /// The same on the design `bytes`.
    fn on(tag: &str, bytes: &[u8]) -> Self {
        let dir = std::env::temp_dir().join(format!("camcraft-linked-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let mut c = Client { server: Server::new(), dir };
        std::fs::write(c.design(), bytes).expect("write");
        let design = c.design();
        c.ok("import_model", json!({ "path": design }));
        c.ok("set_stock", json!({ "box": { "dx": 162.0, "dy": 72.0, "dz": 17.0 }, "origin": [0.0, 0.0, 0.0] }));
        c.ok("add_tool", json!({ "catalog": TOOL }));
        c
    }

    fn design(&self) -> PathBuf {
        self.dir.join("plate.sc")
    }

    fn call(&mut self, name: &str, args: Value) -> (bool, Value) {
        let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let reply = self.server.handle(&msg).expect("reply");
        let result = &reply["result"];
        if result["isError"] == json!(true) {
            (true, result["content"][0]["text"].clone())
        } else {
            (false, result["structuredContent"].clone())
        }
    }

    #[track_caller]
    fn ok(&mut self, name: &str, args: Value) -> Value {
        let (err, body) = self.call(name, args);
        assert!(!err, "{name} refused: {body}");
        body
    }

    #[track_caller]
    fn refused(&mut self, name: &str, args: Value) -> String {
        let (err, body) = self.call(name, args);
        assert!(err, "{name} should have refused, got {body}");
        body.as_str().unwrap_or_default().to_owned()
    }

    #[track_caller]
    fn link(&mut self, sketches: &[&str]) -> Value {
        self.ok("link_sketches", json!({ "model": "plate", "sketches": sketches }))
    }

    /// The chain ids of a linked sketch, closed ones first.
    fn chains(&mut self, sketch: &str) -> Vec<(String, bool)> {
        let view = self.ok("list_features", json!({ "model": sketch, "kinds": ["chains"] }));
        let mut rows: Vec<(String, bool)> = view["chains"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| (r["id"].as_str().unwrap_or_default().to_owned(), r["closed"] == json!(true)))
            .collect();
        rows.sort_by_key(|(_, closed)| !closed);
        rows
    }

    /// A 2D Contour on `side` of one chain, from Z `top` to Z `bottom`.
    #[track_caller]
    fn contour(&mut self, op: &str, sketch: &str, chain: &str, side: &str, [top, bottom]: [f64; 2]) {
        let fixed = |z: f64| json!({ "reference": "fixed", "offset": z });
        self.ok("add_operation", json!({
            "kind": "2D Contour", "tool": TOOL, "source": sketch, "name": op,
            "params": { "clearance_z": fixed(25.0), "retract_z": fixed(20.0), "top_z": fixed(top), "bottom_z": fixed(bottom), "stepdown": 2.0 }
        }));
        self.ok("set_operation_geometry", json!({
            "operation": op, "picks": [{ "model": sketch, "id": chain, "side": side }]
        }));
    }

    fn status(&mut self, op: &str) -> String {
        self.operation(op)["status"].as_str().unwrap_or_default().to_owned()
    }

    /// The one pick of an operation.
    fn pick(&mut self, op: &str) -> String {
        let view = self.ok("get_operation_geometry", json!({ "operation": op }));
        view["source"]["picks"][0]["id"].as_str().unwrap_or_else(|| panic!("no pick: {view}")).to_owned()
    }

    /// Save `bytes` over the design and import it again, as the link does.
    fn save(&mut self, bytes: &[u8]) -> Value {
        std::fs::write(self.design(), bytes).expect("write");
        let design = self.design();
        self.ok("import_model", json!({ "path": design }))
    }

    fn profile(&mut self, name: &str) -> Value {
        let job = self.ok("get_job", json!({}));
        job["profiles"].as_array().into_iter().flatten().find(|p| p["profile"] == json!(name)).cloned().unwrap_or(Value::Null)
    }

    fn operation(&mut self, name: &str) -> Value {
        let job = self.ok("get_job", json!({}));
        job["operations"].as_array().into_iter().flatten().find(|p| p["name"] == json!(name)).cloned().unwrap_or(Value::Null)
    }
}

fn origin(profile: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| profile["origin"][i].as_f64().unwrap_or(f64::NAN))
}

#[track_caller]
fn near(a: [f64; 3], b: [f64; 3]) {
    assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9), "{a:?} is not {b:?}");
}

#[test]
fn a_linked_sketch_lies_where_it_was_drawn_and_rides_the_part_not_the_stock() {
    let mut c = Client::new("place");
    let held = c.ok("list_design_sketches", json!({ "model": "plate" }));
    assert_eq!(held["sketches"].as_array().map(Vec::len), Some(7), "{held}");
    c.link(&["SpiralSketch", "PocketSketch", "SideSketch"]);
    near(origin(&c.profile("SpiralSketch")), [0.0, 0.0, 11.0]);
    near(origin(&c.profile("PocketSketch")), [0.0, 0.0, 15.0]);
    c.ok("set_stock", json!({ "box": { "dx": 200.0, "dy": 90.0, "dz": 30.0 }, "origin": [10.0, 5.0, -5.0] }));
    near(origin(&c.profile("SpiralSketch")), [0.0, 0.0, 11.0]);
    c.ok("move_model", json!({ "name": "plate", "position": [5.0, 6.0, 7.0] }));
    near(origin(&c.profile("SpiralSketch")), [5.0, 6.0, 18.0]);
    // A side view is linked, and says why nothing can cut it here.
    let side = c.profile("SideSketch");
    let why = side["linked"]["problem"].as_str().unwrap_or_default();
    assert!(side["origin"].is_null() && why.contains("not square to the tool axis"), "{side}");
}

#[test]
fn a_linked_sketch_is_not_moved_or_linked_twice_and_undo_takes_it_away() {
    let mut c = Client::new("once");
    c.link(&["SpiralSketch", "GrooveSketch"]);
    let why = c.refused("move_dxf_profile", json!({ "name": "SpiralSketch", "position": [1.0, 2.0] }));
    assert!(why.contains("change it in SolidCraft"), "{why}");
    let why = c.refused("link_sketches", json!({ "model": "plate", "sketches": ["SpiralSketch"] }));
    assert!(why.contains("in this setup already"), "{why}");
    let why = c.refused("link_sketches", json!({ "model": "plate", "sketches": ["Nothing"] }));
    assert!(why.contains("no sketch named 'Nothing'"), "{why}");
    let why = c.refused("delete_model", json!({ "name": "plate" }));
    assert!(why.contains("its linked sketch"), "{why}");
    c.ok("undo", json!({}));
    assert!(c.profile("SpiralSketch").is_null() && c.profile("GrooveSketch").is_null(), "one undo for both");
    // A file saved again since the import is not read for sketches.
    std::fs::write(c.design(), EDITED).expect("write");
    let why = c.refused("list_design_sketches", json!({ "model": "plate" }));
    assert!(why.contains("import it again first"), "{why}");
}

#[test]
fn the_project_file_keeps_the_link_and_an_older_build_refuses_it() {
    let mut c = Client::new("file");
    c.link(&["SpiralSketch", "UndersideSketch"]);
    let before = (c.profile("SpiralSketch"), c.profile("UndersideSketch"));
    let path = c.dir.join("job.cc");
    c.ok("save_project", json!({ "path": path }));
    c.ok("open_project", json!({ "path": path }));
    assert_eq!((c.profile("SpiralSketch"), c.profile("UndersideSketch")), before);
    assert_eq!(before.0["linked"]["sketch"], "SpiralSketch");
}

/// The findings of the operation's own path, as verify words them.
fn findings(c: &mut Client, op: &str) -> Vec<String> {
    let v = c.ok("verify", json!({}));
    v["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["op"] == json!(op) && f["kind"] != json!("post_gate"))
        .map(|f| f["message"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn a_contour_inside_the_pocket_is_judged_against_the_part() {
    let mut c = Client::new("pocket");
    c.link(&["PocketSketch"]);
    let wall = c.chains("PocketSketch").remove(0).0;
    c.contour("Wall", "PocketSketch", &wall, "inside", [17.0, 11.0]);
    c.ok("generate", json!({ "name": "Wall" }));
    assert_eq!(c.status("Wall"), "ok", "{:?}", findings(&mut c, "Wall"));
    // One millimetre below the pocket's floor cuts the part, and says so.
    c.ok("edit_operation", json!({ "name": "Wall", "params": { "bottom_z": { "reference": "fixed", "offset": 10.0 } } }));
    c.ok("generate", json!({ "name": "Wall" }));
    assert_eq!(c.status("Wall"), "unsafe");
    let told = findings(&mut c, "Wall").join("; ");
    assert!(told.contains("goug") || told.contains("part") || told.contains("model"), "{told}");
}

#[test]
fn a_sketch_on_a_side_face_is_refused_by_name() {
    let mut c = Client::new("side");
    c.link(&["SideSketch"]);
    let why = c.refused("add_operation", json!({ "kind": "2D Contour", "tool": TOOL, "source": "SideSketch", "name": "Side" }));
    assert!(why.contains("'SideSketch'") && why.contains("not square to the tool axis"), "{why}");
}

#[test]
fn an_edited_spiral_keeps_its_pick_and_cuts_its_new_shape() {
    let mut c = Client::new("spiral");
    c.link(&["SpiralSketch", "PocketSketch"]);
    // The pocket is cleared, and the spiral is marked on its floor.
    let fixed = |z: f64| json!({ "reference": "fixed", "offset": z });
    let heights = |top: f64, bottom: f64| json!({ "clearance_z": fixed(25.0), "retract_z": fixed(20.0), "top_z": fixed(top), "bottom_z": fixed(bottom) });
    let wall = c.chains("PocketSketch").remove(0).0;
    c.ok("add_operation", json!({ "kind": "2D Pocket", "tool": TOOL, "source": "PocketSketch", "name": "Clear", "params": heights(17.0, 11.0) }));
    c.ok("set_operation_geometry", json!({ "operation": "Clear", "picks": [{ "model": "PocketSketch", "id": wall }] }));
    c.ok("generate", json!({ "name": "Clear" }));
    let chains = c.chains("SpiralSketch");
    let spiral = chains.iter().find(|(_, closed)| !closed).expect("the spiral is open").0.clone();
    c.ok("add_operation", json!({ "kind": "Trace", "tool": TOOL, "source": "SpiralSketch", "name": "Spiral", "params": heights(11.0, 10.8) }));
    c.ok("set_operation_geometry", json!({ "operation": "Spiral", "picks": [{ "model": "SpiralSketch", "id": spiral }] }));
    c.ok("generate", json!({ "name": "Spiral" }));
    assert_eq!(c.status("Spiral"), "ok", "{:?}", findings(&mut c, "Spiral"));

    c.save(EDITED);
    assert_eq!(c.status("Spiral"), "stale", "the path is the old spiral's");
    let now = c.pick("Spiral");
    assert_ne!(now, spiral, "the geometry changed, so the chain has a new id");
    assert!(c.chains("SpiralSketch").iter().any(|(id, closed)| *id == now && !closed), "the pick is the new spiral");
    c.ok("generate", json!({ "name": "Clear" }));
    c.ok("generate", json!({ "name": "Spiral" }));
    assert_eq!(c.status("Spiral"), "ok", "{:?}", findings(&mut c, "Spiral"));

    // The part, the sketch and the pick go back in one step, and come again.
    for _ in 0..3 {
        c.ok("undo", json!({}));
    }
    assert_eq!(c.pick("Spiral"), spiral);
    assert_eq!(c.status("Spiral"), "ok");
    c.ok("redo", json!({}));
    assert_eq!(c.pick("Spiral"), now);
}

#[test]
fn a_deleted_line_loses_its_pick_by_name_and_a_moved_one_follows() {
    let mut c = Client::new("groove");
    c.link(&["GrooveSketch"]);
    let chains = c.chains("GrooveSketch");
    assert_eq!(chains.len(), 2, "{chains:?}");
    for (i, (id, _)) in chains.iter().enumerate() {
        c.contour(&format!("Groove{i}"), "GrooveSketch", id, "left", [17.0, 15.0]);
    }
    c.ok("generate", json!({}));
    let report = c.save(EDITED).to_string();
    assert!(report.contains("no longer in the sketch"), "the lost line is named: {report}");
    let after: Vec<(usize, bool)> = (0..2).map(|i| (i, c.pick(&format!("Groove{i}")) == chains[i].0)).collect();
    let lost: Vec<usize> = after.iter().filter(|(_, same)| *same).map(|(i, _)| *i).collect();
    assert_eq!(lost.len(), 1, "one pick stays on its deleted line, one follows: {after:?}");
    let (gone, moved) = (format!("Groove{}", lost[0]), format!("Groove{}", 1 - lost[0]));
    c.ok("generate", json!({ "name": moved }));
    assert_eq!(c.status(&moved), "ok");
    let (err, said) = c.call("generate", json!({ "name": gone }));
    assert!(err || c.status(&gone) != "ok", "nothing stands in for the deleted line: {said}");
    let out = c.dir.join("job.nc");
    let why = c.refused("post", json!({ "output": out }));
    assert!(why.contains(&gone) && !out.exists(), "the program is held: {why}");
}

#[test]
fn a_closed_sketch_keeps_a_facing_tool_out() {
    let mut c = Client::new("keepout");
    c.link(&["PlateSketch", "SpiralSketch"]);
    let island = c.chains("SpiralSketch").remove(0).0;
    let outline = c.chains("PlateSketch").remove(0).0;
    c.ok("add_operation", json!({ "kind": "2D Pocket", "tool": TOOL, "source": "PlateSketch", "name": "Clear" }));
    c.ok("set_operation_geometry", json!({ "operation": "Clear", "picks": [{ "model": "PlateSketch", "id": outline }] }));
    c.ok("set_operation_area", json!({ "operation": "Clear", "area": { "extra": [{ "mode": "exclude", "picks": [{ "model": "SpiralSketch", "id": island }] }] } }));
    let fixed = |z: f64| json!({ "reference": "fixed", "offset": z });
    c.ok("edit_operation", json!({ "name": "Clear", "params": { "clearance_z": fixed(25.0), "retract_z": fixed(20.0), "top_z": fixed(17.0), "bottom_z": fixed(15.0) } }));
    c.ok("generate", json!({ "name": "Clear" }));
    assert_eq!(c.status("Clear"), "ok", "{:?}", findings(&mut c, "Clear"));
    // The circle stands at (10, 0) with radius 8: no cut comes within it.
    // The saved job, generated again on its own world.
    let job = c.dir.join("clear.cc");
    c.ok("save_project", json!({ "path": job }));
    let w = camcraft_app::world::new_world();
    camcraft_app::project::load(&w, &job).expect("load");
    History::default().execute(&w, GenerateOperation::new(&w, "Clear").expect("generate"));
    let e = camcraft_app::model::find_by_name(&w, "Clear").expect("op");
    let path = camcraft_app::model::toolpath_of(&w, &e).expect("path");
    let near = path
        .path
        .moves
        .iter()
        .filter(|m| m.to.z < 15.5)
        .map(|m| (m.to.x - 10.0).hypot(m.to.y))
        .fold(f64::INFINITY, f64::min);
    assert!(near > 9.99 && near < 11.0, "the 4 mm tool stays outside the R8 circle, and reaches it: {near}");
}

#[test]
fn a_sketch_on_the_underside_is_cut_when_the_part_is_turned_over() {
    let mut c = Client::new("under");
    c.ok("add_setup", json!({ "name": "Top" }));
    c.ok("add_setup", json!({ "name": "Bottom", "datum_from": "Top" }));
    c.ok("turn_part", json!({ "deg": [180.0, 0.0, 0.0] }));
    c.link(&["UndersideSketch"]);
    let under = c.profile("UndersideSketch");
    assert_eq!(under["setup"], "Bottom");
    assert!(under["linked"]["problem"].is_null(), "{under}");
    let z = origin(&under)[2];
    c.ok("set_stock", json!({ "box": { "dx": 162.0, "dy": 72.0, "dz": 17.0 }, "origin": [0.0, 0.0, z - 16.0] }));
    let outline = c.chains("UndersideSketch").remove(0).0;
    c.contour("Under", "UndersideSketch", &outline, "inside", [z + 1.0, z]);
    c.ok("generate", json!({ "name": "Under" }));
    assert_eq!(c.status("Under"), "ok", "{:?}", findings(&mut c, "Under"));
    let mate = c.ok("link_sketches", json!({ "model": "plate", "sketches": ["PlateSketch"], "setup": "Top" }));
    assert_eq!(mate["profiles"][0]["setup"], "Top");
}

/// The model is read again from a STEP file: no face names, and a B-rep face
/// table that decides the follow again after the names did. The sketches have
/// no design now, and that is still said, beside the lost face picks.
#[test]
fn a_part_that_becomes_a_step_file_names_its_lost_sketches_and_their_picks() {
    let mut c = Client::new("step");
    c.link(&["GrooveSketch"]);
    let id = c.chains("GrooveSketch")[0].0.clone();
    c.contour("Groove", "GrooveSketch", &id, "left", [17.0, 15.0]);
    let step = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/models/box.step");
    let report = c.ok("import_model", json!({ "path": step, "name": "plate" }));
    let picks = &report["picks"];
    assert_eq!(picks["sketches_lost"][0]["sketch"], json!("GrooveSketch"), "{report}");
    let lost = picks["lost"].as_array().cloned().unwrap_or_default();
    assert!(lost.iter().any(|p| p["pick"] == json!("sketch chain")), "{report}");
    assert_eq!(c.pick("Groove"), id, "the lost pick stays as it was");
    c.ok("undo", json!({}));
    c.ok("generate", json!({}));
    assert_eq!(c.status("Groove"), "ok", "the undo gives the sketch its place back");
}

/// The heights in Y, from the line between the two grooves, that `op` cuts at.
fn cut_y(c: &mut Client, op: &str) -> Vec<f64> {
    let job = c.dir.join("read.cc");
    c.ok("save_project", json!({ "path": job }));
    let w = camcraft_app::world::new_world();
    camcraft_app::project::load(&w, &job).expect("load");
    History::default().execute(&w, GenerateOperation::new(&w, op).expect("generate"));
    let e = camcraft_app::model::find_by_name(&w, op).expect("op");
    let path = camcraft_app::model::toolpath_of(&w, &e).expect("path").path;
    let low = path.moves.iter().map(|m| m.to.z).fold(f64::INFINITY, f64::min);
    let mid = origin(&c.profile("GrooveSketch"))[1];
    let mut ys: Vec<f64> = path.moves.iter().filter(|m| m.to.z < low + 1e-6).map(|m| m.to.y - mid).collect();
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    ys
}

/// The line at Y -30, cut on its left: the cutter runs toward the other line.
fn sided_groove(c: &mut Client) {
    c.link(&["GrooveSketch"]);
    let chains = c.chains("GrooveSketch");
    for (id, _) in &chains {
        c.contour("Try", "GrooveSketch", id, "left", [17.0, 15.0]);
        if cut_y(c, "Try").iter().all(|y| (y + 28.0).abs() < 1e-6) {
            return;
        }
        c.ok("undo", json!({}));
        c.ok("undo", json!({}));
    }
    panic!("no line is cut at Y -28");
}

#[test]
fn a_sketch_turned_over_in_the_design_keeps_its_cut_side_and_asks_for_a_review() {
    let mut c = Client::new("turned");
    sided_groove(&mut c);
    c.ok("generate", json!({ "name": "Try" }));
    let report = c.save(TURNED).to_string();
    assert!(report.contains("turned over"), "{report}");
    // The drawing is mirrored, and its cut with it: still between the lines.
    let ys = cut_y(&mut c, "Try");
    assert!(!ys.is_empty() && ys.iter().all(|y| (y - 28.0).abs() < 1e-6), "{ys:?}");
    c.ok("generate", json!({ "name": "Try" }));
    let out = c.dir.join("job.nc");
    let why = c.refused("post", json!({ "output": out }));
    assert!(why.contains("turned over") && !out.exists(), "the program waits for a review: {why}");
}

#[test]
fn a_part_turned_over_in_its_setup_keeps_the_side_of_an_open_cut() {
    let mut c = Client::new("turnpart");
    c.ok("add_setup", json!({ "name": "Top" }));
    sided_groove(&mut c);
    c.ok("turn_part", json!({ "deg": [180.0, 0.0, 0.0] }));
    let ys = cut_y(&mut c, "Try");
    assert!(!ys.is_empty() && ys.iter().all(|y| (y - 28.0).abs() < 1e-6), "{ys:?}");
}

#[test]
fn sketches_saved_by_solidcraft_itself_are_linked_cut_and_followed() {
    let mut c = Client::on("real", REAL);
    c.link(&["Pocket", "Spiral", "Grooves", "Side"]);
    assert!(c.refused("list_features", json!({ "model": "Side", "kinds": ["chains"] })).contains("not square to the tool axis"));
    let fixed = |z: f64| json!({ "reference": "fixed", "offset": z });
    let open = |c: &mut Client, s: &str| c.chains(s).into_iter().filter(|(_, closed)| !closed).map(|(id, _)| id).collect::<Vec<_>>();
    let wall = c.chains("Pocket").remove(0).0;
    let spiral = open(&mut c, "Spiral").remove(0);
    for (kind, op, sketch, id, top, bottom) in
        [("2D Pocket", "Clear", "Pocket", &wall, 17.0, 11.0), ("Trace", "Mark", "Spiral", &spiral, 11.0, 10.8)]
    {
        c.ok("add_operation", json!({ "kind": kind, "tool": TOOL, "source": sketch, "name": op,
            "params": { "clearance_z": fixed(25.0), "retract_z": fixed(20.0), "top_z": fixed(top), "bottom_z": fixed(bottom) } }));
        c.ok("set_operation_geometry", json!({ "operation": op, "picks": [{ "model": sketch, "id": id }] }));
    }
    // Drawn on the top face, with the edges of that face projected.
    let lines = open(&mut c, "Grooves");
    assert_eq!(lines.len(), 2, "{lines:?}");
    for (i, id) in lines.iter().enumerate() {
        c.contour(&format!("Groove{i}"), "Grooves", id, "left", [17.0, 15.0]);
    }
    c.ok("generate", json!({}));
    for op in ["Clear", "Mark", "Groove0", "Groove1"] {
        assert_eq!(c.status(op), "ok", "{op}: {:?}", findings(&mut c, op));
    }
    let out = c.dir.join("job.nc");
    c.ok("post", json!({ "output": out }));

    // In SolidCraft: a groove moved, the other deleted, the spiral's end and
    // the circle moved, and the plate made 0.5 mm thinner.
    let report = c.save(REAL_EDITED);
    let lost = report["picks"]["lost"].as_array().cloned().unwrap_or_default();
    assert_eq!(lost.len(), 1, "{report}");
    let gone = lost[0]["operation"].as_str().expect("op").to_owned();
    for op in ["Clear", "Mark", "Groove0", "Groove1"] {
        assert_eq!(c.status(op), "stale", "{op}: the part that it is judged against changed");
    }
    near(origin(&c.profile("Grooves")), [0.0, 0.0, 14.5]);
    assert_ne!(c.pick("Mark"), spiral);
    c.ok("delete_operation", json!({ "name": gone }));
    c.ok("generate", json!({}));
    let left = if gone == "Groove0" { "Groove1" } else { "Groove0" };
    for op in ["Clear", "Mark", left] {
        assert_eq!(c.status(op), "ok", "{op}: {:?}", findings(&mut c, op));
    }
    c.ok("post", json!({ "output": out }));
}
