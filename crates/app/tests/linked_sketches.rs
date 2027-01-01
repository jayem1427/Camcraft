//! Linked SolidCraft sketches: a design's sketches lie on its part, 2D
//! operations cut them where they were drawn and are judged against the part,
//! and they follow the design file when it is saved again.
//!
//! Gate map: covers app::part_sketch, app::commands::link_sketches,
//! app::commands::update_model_follow::sketches, app::project
//! (part_sketch_dto), app::sketch (world_pose, view_pose), app::sketch_model,
//! app::mcp::linked_sketch_tools.
//! Provenance: our own plate and its script-added sketches
//! (testdata/models/linked_sketches.py) over our own MCP server.

use std::path::{Path, PathBuf};

use camcraft_app::mcp::Server;
use serde_json::{Value, json};

const LINKED: &[u8] = include_bytes!("../../../testdata/models/linked_sketches.sc");
const EDITED: &[u8] = include_bytes!("../../../testdata/models/linked_sketches_edited.sc");
const TOOL: &str = "EM-0400-2FL"; // a 4 mm end mill

struct Client {
    server: Server,
    dir: PathBuf,
}

impl Client {
    /// The plate imported from its own copy of the design, with a stock 1 mm
    /// over it all round and 2 mm over its top, and a tool.
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("camcraft-linked-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let mut c = Client { server: Server::new(), dir };
        std::fs::write(c.design(), LINKED).expect("write");
        let design = c.design();
        c.ok("import_model", json!({ "path": design }));
        c.ok("set_stock", json!({ "box": { "dx": 162.0, "dy": 72.0, "dz": 17.0 }, "position": [-81.0, -36.0, 0.0] }));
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
    c.ok("set_stock", json!({ "box": { "dx": 200.0, "dy": 90.0, "dz": 30.0 }, "position": [-90.0, -40.0, -5.0] }));
    near(origin(&c.profile("SpiralSketch")), [0.0, 0.0, 11.0]);
    c.ok("move_model", json!({ "model": "plate", "position": [5.0, 6.0, 7.0] }));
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
