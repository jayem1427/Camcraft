//! A DXF drawing comes back changed: what does the job keep? The drawing here
//! is the one that stands in for adaptive clearing round a part, a spiral on
//! its own layer, so each new stock size is a new drawing. A placed profile
//! has no update: these pins are what the user gets instead, over the same
//! MCP tools and commands the app uses.
//!
//! The `#[ignore]`d test at the end states the behaviour wanted. It fails
//! today; run it with `-- --ignored sketch_revision`.
//! Gate map: covers app::commands (import_dxf, delete_entity), app::mcp
//! (sketch_tools, pick), app::script (dxf).
//! Provenance: our own drawing, hand-built from Autodesk's public ASCII DXF
//! group codes, over our own commands.

use std::path::PathBuf;

use camcraft_app::mcp::Server;
use serde_json::{Value, json};

use super::{tmp_dir, write_dxf};

const TOOL: &str = "EM-0400-2FL";

struct Job {
    server: Server,
    next: i64,
    dir: PathBuf,
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Job {
    /// A sheet, a tool, and `clear.dxf` placed at (12, -7) turned 90 degrees.
    fn new(tag: &str) -> Self {
        let mut job = Job { server: Server::new(), next: 1, dir: tmp_dir(tag) };
        job.ok("set_stock", json!({ "box": { "dx": 300.0, "dy": 240.0, "dz": 10.0 } }));
        job.ok("add_tool", json!({ "catalog": TOOL }));
        let file = job.draw(3);
        job.ok("import_dxf", json!({ "path": file }));
        job.ok("move_dxf_profile", json!({ "name": "clear", "position": [12.0, -7.0], "angle": 90.0 }));
        job
    }

    fn call(&mut self, name: &str, args: Value) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        let msg = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let reply = self.server.handle(&msg).expect("a request gets a response");
        let result = &reply["result"];
        if result["isError"] == json!(true) {
            return Err(result["content"][0]["text"].as_str().unwrap_or_default().to_owned());
        }
        Ok(result["structuredContent"].clone())
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(name, args).unwrap_or_else(|why| panic!("{name} refused: {why}"))
    }

    /// Write `clear.dxf`: a spiral of `turns` turns on layer "clear", and the
    /// outline of the part on layer "part", the same in every revision.
    fn draw(&self, turns: usize) -> String {
        let mut text = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
        // Half circles whose centre steps along X: each starts where the last one ended.
        for half in 0..2 * turns {
            let radius = 20.0 + half as f64;
            let (centre, from, to) = if half % 2 == 0 { (0.0, 0, 180) } else { (1.0, 180, 360) };
            text += &format!("0\nARC\n8\nclear\n10\n{centre}\n20\n0\n40\n{radius}\n50\n{from}\n51\n{to}\n");
        }
        text += "0\nCIRCLE\n8\npart\n10\n0\n20\n0\n40\n10\n0\nENDSEC\n0\nEOF\n";
        write_dxf(&self.dir, "clear.dxf", &text).display().to_string()
    }

    /// The id of the chain on a layer of a profile.
    fn chain(&mut self, profile: &str, layer: &str) -> String {
        let list = self.ok("list_features", json!({ "model": profile, "kinds": ["chains"] }));
        let rows: Vec<&Value> = list["chains"].as_array().expect("chains").iter().filter(|r| r["layer"] == layer).collect();
        assert_eq!(rows.len(), 1, "one chain on {layer}: {list}");
        rows[0]["id"].as_str().expect("an id").to_owned()
    }

    /// A Trace of one pick of the profile "clear", generated.
    fn trace(&mut self, name: &str, pick: Value) {
        let at = |offset: f64| json!({ "reference": "top_of_stock", "offset": offset });
        let params = json!({ "clearance_z": at(10.0), "retract_z": at(5.0), "top_z": at(0.0), "bottom_z": at(-2.0), "stepdown": 2.0 });
        self.ok("add_operation", json!({ "kind": "Trace", "tool": TOOL, "source": "clear", "name": name, "params": params }));
        self.ok("set_operation_geometry", json!({ "operation": name, "picks": [pick] }));
        assert_eq!(self.generate(name), Ok(()), "{name}");
    }

    fn generate(&mut self, name: &str) -> Result<(), String> {
        let out = self.call("generate", json!({ "name": name }))?;
        let row = &out["generated"][0];
        if row["status"] == "ok" { Ok(()) } else { Err(row.to_string()) }
    }

    fn job(&mut self) -> Value {
        self.ok("get_job", json!({}))
    }

    fn profiles(&mut self) -> Vec<Value> {
        self.job()["profiles"].as_array().expect("profiles").clone()
    }

    fn status(&mut self, name: &str) -> String {
        let job = self.job();
        let row = job["operations"].as_array().expect("operations").iter().find(|o| o["name"] == name).expect("the operation").clone();
        row["status"].as_str().expect("a status").to_lowercase()
    }
}

fn layer(name: &str) -> Value {
    json!({ "model": "clear", "id": format!("sketch_layer:{name}") })
}

/// The new drawing lands beside the old one, at the stock origin. The
/// operation keeps cutting the OLD spiral and still reads current.
#[test]
fn a_changed_drawing_imported_again_is_a_second_profile_and_the_job_cuts_the_old_one() {
    let mut job = Job::new("sketch-revision-again");
    job.trace("Clear", layer("clear"));
    let file = job.draw(5);
    let landed = job.ok("import_dxf", json!({ "path": file }));
    assert_eq!(landed["profile"], "clear (2)");
    assert_eq!(landed["placement"], json!({ "x": 0.0, "y": 0.0, "angle": 0.0 }), "the placement is not carried over");
    let rows = job.profiles();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["primitives"], 7, "the old drawing: six half turns and the part");
    assert_eq!(rows[1]["primitives"], 11, "the new drawing: ten half turns and the part");
    assert_eq!(job.status("Clear"), "ok", "nothing says that the drawing it cuts is out of date");
}

#[test]
fn the_same_name_is_refused_and_a_used_profile_cannot_be_deleted_to_free_it() {
    let mut job = Job::new("sketch-revision-name");
    job.trace("Clear", layer("clear"));
    let file = job.draw(5);
    let why = job.call("import_dxf", json!({ "path": file, "name": "clear" })).expect_err("a name in use");
    assert!(why.contains("clear"), "{why}");
    let why = job.call("delete_profile", json!({ "name": "clear" })).expect_err("a profile in use");
    assert!(why.contains("Clear"), "{why}");
}

/// The shortest way round today: place the new drawing again by hand, then
/// point each operation at it. A layer pick needs no search for a chain.
#[test]
fn the_way_round_is_to_place_the_new_drawing_and_pick_its_layer() {
    let mut job = Job::new("sketch-revision-way-round");
    job.trace("Clear", layer("clear"));
    let file = job.draw(5);
    job.ok("import_dxf", json!({ "path": file }));
    job.ok("move_dxf_profile", json!({ "name": "clear (2)", "position": [12.0, -7.0], "angle": 90.0 }));
    job.ok("set_operation_geometry", json!({ "operation": "Clear", "picks": [{ "model": "clear (2)", "id": "sketch_layer:clear" }] }));
    assert_eq!(job.status("Clear"), "stale");
    assert_eq!(job.generate("Clear"), Ok(()));
    job.ok("delete_profile", json!({ "name": "clear" }));
}

/// What an update in place can carry with no matching at all: a chain's id
/// is its layer and its curves, so a chain the revision did not touch has
/// the same id in the new drawing. The spiral's id is new each time.
#[test]
fn an_untouched_chain_has_the_same_id_in_the_new_drawing() {
    let mut job = Job::new("sketch-revision-ids");
    let (spiral, part) = (job.chain("clear", "clear"), job.chain("clear", "part"));
    let file = job.draw(5);
    job.ok("import_dxf", json!({ "path": file }));
    assert_eq!(job.chain("clear (2)", "part"), part);
    assert_ne!(job.chain("clear (2)", "clear"), spiral);
}

// ---- the behaviour wanted: this fails today ------------------------------

/// Import over the profile's own name updates it in place, as `import_model`
/// does for a model: one profile, where it was placed, in one undo step. A
/// layer pick and an untouched chain stand; a changed chain is refused.
#[test]
#[ignore = "target A2: a DXF profile has no update in place yet"]
fn target_a_changed_drawing_updates_its_profile_in_place() {
    let mut job = Job::new("sketch-revision-target");
    let (spiral, part) = (job.chain("clear", "clear"), job.chain("clear", "part"));
    job.trace("By layer", layer("clear"));
    job.trace("By untouched chain", json!({ "model": "clear", "id": part }));
    job.trace("By changed chain", json!({ "model": "clear", "id": spiral }));
    let before = job.profiles();
    let file = job.draw(5);
    job.ok("import_dxf", json!({ "path": file, "name": "clear" }));

    let after = job.profiles();
    assert_eq!(after.len(), 1, "one profile, not two");
    assert_eq!(after[0]["primitives"], 11, "the new drawing");
    assert_eq!(after[0]["placement"], before[0]["placement"], "where it was placed");
    assert_eq!(job.status("By layer"), "stale");
    assert_eq!(job.generate("By layer"), Ok(()));
    assert_eq!(job.generate("By untouched chain"), Ok(()));
    let why = job.generate("By changed chain").expect_err("the chain is not in the new drawing");
    assert!(why.contains("no longer"), "{why}");

    job.ok("undo", json!({}));
    job.ok("undo", json!({}));
    job.ok("undo", json!({}));
    assert_eq!(job.profiles(), before, "the update is one undo step");
}
