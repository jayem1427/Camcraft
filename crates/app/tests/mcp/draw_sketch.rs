//! Sketches drawn by hand: one is drawn by numbers, cut by a 2D operation and
//! posted in the program's own coordinates; an edit keeps the picks of the
//! curves that stay; a file gives the same sketch back.
//!
//! Gate map: covers app::hand_sketch, app::commands::hand_sketch, app::project
//! (hand_sketch_dto), app::mcp::sketch_draw_tools, camcraft-sketcher as the app uses it.
//! Provenance: our own numbers over our own MCP server.

use std::path::PathBuf;

use camcraft_app::mcp::Server;
use serde_json::{Value, json};

const TOOL: &str = "EM-0400-2FL"; // a 4 mm end mill

struct Client {
    server: Server,
    dir: PathBuf,
}

impl Client {
    /// An 80 x 60 x 10 block with its zero on a corner of its top.
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("camcraft-sketch-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let mut c = Client { server: Server::new(), dir };
        c.ok("set_stock", json!({ "box": { "dx": 80.0, "dy": 60.0, "dz": 10.0 }, "origin": [40.0, 30.0, 0.0] }));
        c.ok("set_wcs", json!({ "origin": [0.0, 0.0, 10.0] }));
        c.ok("add_tool", json!({ "catalog": TOOL }));
        c
    }

    fn call(&mut self, name: &str, args: Value) -> (bool, Value) {
        let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let reply = self.server.handle(&msg).expect("reply");
        let result = &reply["result"];
        if result["isError"] == json!(true) { (true, result["content"][0]["text"].clone()) } else { (false, result["structuredContent"].clone()) }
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

    fn row(&mut self, list: &str, key: &str, name: &str) -> Value {
        let job = self.ok("get_job", json!({}));
        job[list].as_array().into_iter().flatten().find(|p| p[key] == json!(name)).cloned().unwrap_or(Value::Null)
    }

    fn chains(&mut self, profile: &str) -> Vec<String> {
        let view = self.ok("list_features", json!({ "model": profile, "kinds": ["chains"] }));
        view["chains"].as_array().into_iter().flatten().filter_map(|c| c["id"].as_str().map(str::to_owned)).collect()
    }

    /// A contour outside the first chain of `profile`, 5 mm deep.
    fn contour(&mut self, op: &str, profile: &str, id: &str) {
        self.ok("add_operation", json!({ "kind": "2D Contour", "tool": TOOL, "source": profile, "name": op,
            "params": { "top_z": { "reference": "top_of_stock", "offset": 0.0 }, "bottom_z": { "reference": "top_of_stock", "offset": -5.0 }, "stepdown": 2.5 } }));
        self.ok("set_operation_geometry", json!({ "operation": op, "picks": [{ "model": profile, "id": id, "side": "outside" }] }));
    }

    #[track_caller]
    fn cuts_clean(&mut self, op: &str) -> String {
        self.ok("generate", json!({ "name": op }));
        // The cuts after it stand on what it leaves.
        self.ok("generate", json!({}));
        let v = self.ok("verify", json!({ "name": op }));
        assert_eq!(v["ok"], json!(true), "{v}");
        let out = self.dir.join("out.nc");
        self.ok("post", json!({ "output": out, "post": "LinuxCNC" }));
        std::fs::read_to_string(out).expect("program")
    }
}

/// The lowest and highest X and Y of the moves with the tool in the stock.
fn reach(nc: &str) -> [[f64; 2]; 2] {
    let mut at = [f64::NAN; 3];
    let mut out = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for line in nc.lines().filter(|l| ["G1", "G2", "G3"].iter().any(|g| l.starts_with(g))).map(|l| l.split(['(', ';']).next().unwrap_or_default()) {
        for word in line.split_whitespace() {
            if let (Some(k), Ok(v)) = (["X", "Y", "Z"].iter().position(|w| word.starts_with(w)), word[1..].parse()) {
                at[k] = v;
            }
        }
        if at[2] < 0.0 {
            for k in 0..2 {
                out[0][k] = out[0][k].min(at[k]);
                out[1][k] = out[1][k].max(at[k]);
            }
        }
    }
    out
}

fn plate() -> Value {
    json!({ "shapes": [
        { "rectangle": { "from": [10.0, 10.0], "to": [60.0, 40.0] } },
        { "circle": { "center": [30.0, 25.0], "diameter": 12.0 } }
    ], "fillets": [{ "at": [60.0, 40.0], "radius": 6.0 }] })
}

#[test]
fn a_sketch_is_cut_in_the_coordinates_it_was_drawn_in() {
    let mut c = Client::new("cut");
    let made = c.ok("draw_sketch", plate());
    assert_eq!(made["profile"], json!("Sketch"));
    assert_eq!(made["chains"]["closed"], json!(2), "{made}");
    assert_eq!(made["sketch"]["curves"].as_array().map(Vec::len), Some(6), "{made}");
    assert_eq!(made["sketch"]["sizes"][0]["value"], json!(6.0));
    let ids = c.chains("Sketch");
    c.contour("Outside", "Sketch", &ids[0]);
    let nc = c.cuts_clean("Outside");
    let [lo, hi] = reach(&nc);
    // The 4 mm tool runs 2 mm outside the lines: the program's numbers are the sketch's.
    let (wide, high) = (hi[0] - lo[0], hi[1] - lo[1]);
    assert!(wide >= 53.9 && high >= 33.9, "{lo:?} {hi:?}");
    assert!((hi[0] - 62.0).abs() < 0.01 || (lo[0] - 8.0).abs() < 0.01, "{lo:?} {hi:?}");
    c.ok("undo", json!({}));
}

#[test]
fn picks_follow_the_curves_through_an_edit_and_lost_ones_are_named() {
    let mut c = Client::new("edit");
    let made = c.ok("draw_sketch", plate());
    let curves = made["sketch"]["curves"].as_array().cloned().unwrap_or_default();
    let circle = curves.iter().find(|k| k["shape"]["kind"] == json!("circle")).map(|k| k["id"].clone()).expect("circle");
    let fillet = made["sketch"]["sizes"][0]["id"].as_str().expect("size").to_owned();
    let ids = c.chains("Sketch");
    c.contour("Outside", "Sketch", &ids[0]);
    c.contour("Hole", "Sketch", &ids[1]);
    c.cuts_clean("Outside");

    // A new radius, and one more corner rounded: the outline is still that outline.
    let mut sizes = serde_json::Map::new();
    sizes.insert(fillet, json!(9.0));
    let out = c.ok("draw_sketch", json!({ "sketch": "Sketch", "sizes": sizes, "fillets": [{ "at": [10.0, 10.0], "radius": 4.0 }] }));
    assert_eq!(out["lost"], json!([]), "{out}");
    assert_ne!(c.chains("Sketch")[0], ids[0]);
    assert_ne!(c.row("operations", "name", "Outside")["status"], json!("ok"), "the old path is not current");
    c.cuts_clean("Outside");

    // The circle goes: its operation is named, and refused until it has a new pick.
    let out = c.ok("draw_sketch", json!({ "sketch": "Sketch", "remove": [circle] }));
    assert_eq!(out["lost"], json!(["Hole"]), "{out}");
    c.refused("generate", json!({ "name": "Hole" }));
    let gone = c.chains("Sketch").len();
    // The refused run is a step of its own, as for any operation.
    c.ok("undo", json!({}));
    c.ok("undo", json!({}));
    assert_eq!(c.chains("Sketch").len(), gone + 1, "the circle is back");
    c.ok("generate", json!({ "name": "Hole" }));
}

#[test]
fn a_file_gives_the_same_sketch_back() {
    let mut c = Client::new("file");
    let path = c.dir.join("job.cc");
    c.ok("draw_sketch", plate());
    let ids = c.chains("Sketch");
    c.contour("Outside", "Sketch", &ids[0]);
    let before = c.row("profiles", "profile", "Sketch");
    c.ok("save_project", json!({ "path": path }));
    let mut file: Value = serde_json::from_slice(&std::fs::read(&path).expect("file")).expect("a plain JSON project");
    assert_eq!(file["version"], json!(120), "an older CamCraft refuses the file");
    c.ok("open_project", json!({ "path": path }));
    assert_eq!(c.row("profiles", "profile", "Sketch"), before);
    c.cuts_clean("Outside");
    c.ok("draw_sketch", json!({ "sketch": "Sketch", "shapes": [{ "slot": { "from": [25.0, 50.0], "to": [45.0, 50.0], "width": 5.0 } }] }));

    // Lines that are not the sketch's, and a sketch with a part missing, are refused.
    let sketch = file["entities"].as_array_mut().into_iter().flatten().find(|e| e["name"] == json!("Sketch")).expect("sketch");
    sketch["sketch"]["hand"]["sketch"]["points"][1]["pos"] = json!([11.0, 10.0]);
    std::fs::write(&path, file.to_string()).expect("write");
    let why = c.refused("open_project", json!({ "path": path }));
    assert!(why.contains("not the lines of its sketch"), "{why}");
}

#[test]
fn what_cannot_be_drawn_is_refused_and_nothing_is_placed() {
    let mut c = Client::new("refuse");
    for (args, says) in [
        (json!({}), "nothing to cut"),
        (json!({ "shapes": [{ "line": { "from": [1.0, 1.0], "to": [1.0, 1.0] } }] }), "shape 1"),
        (json!({ "shapes": [{ "arc": { "from": [0.0, 0.0], "to": [9.0, 0.0], "through": [5.0, 0.0] } }] }), "one line"),
        (json!({ "shapes": [{ "rectangle": { "from": [0.0, 0.0], "to": [9.0, 9.0] } }], "fillets": [{ "at": [0.0, 0.0], "radius": 50.0 }] }), "does not fit"),
        (json!({ "sketch": "nobody" }), "'nobody'"),
    ] {
        let why = c.refused("draw_sketch", args);
        assert!(why.contains(says), "{why}");
    }
    assert_eq!(c.ok("get_job", json!({}))["profiles"], json!([]));
    c.ok("draw_sketch", plate());
    let why = c.refused("move_dxf_profile", json!({ "name": "Sketch", "position": [1.0, 0.0] }));
    assert!(why.contains("Edit sketch"), "{why}");
}

/// Only the radius changes: the outline would be cut larger without a word else.
#[test]
fn a_new_corner_radius_does_not_move_the_outline() {
    let mut c = Client::new("corner");
    let made = c.ok("draw_sketch", json!({ "shapes": [{ "rectangle": { "from": [-30.0, -20.0], "to": [10.0, 5.0] } }], "fillets": [{ "at": [10.0, 5.0], "radius": 4.0 }] }));
    let id = made["sketch"]["sizes"][0]["id"].as_str().expect("size").to_owned();
    let mut sizes = serde_json::Map::new();
    sizes.insert(id.clone(), json!(7.0));
    let out = c.ok("draw_sketch", json!({ "sketch": "Sketch", "sizes": sizes }));
    assert_eq!(out["sketch"]["curves"][0]["shape"], json!({ "kind": "line", "from": [-30.0, -20.0], "to": [10.0, -20.0] }));
    assert_eq!(out["sketch"]["curves"][1]["shape"], json!({ "kind": "line", "from": [10.0, -20.0], "to": [10.0, -2.0] }));
    assert_eq!(out["sketch"]["curves"][2]["shape"], json!({ "kind": "line", "from": [3.0, 5.0], "to": [-30.0, 5.0] }));
    sizes = serde_json::Map::new();
    sizes.insert(id, json!(30.0));
    let why = c.refused("draw_sketch", json!({ "sketch": "Sketch", "sizes": sizes }));
    assert!(why.contains("does not fit its corner"), "{why}");
}

/// The cut follows the lines and does not read the part; Verify reads it.
#[test]
fn a_cut_that_runs_into_the_part_is_caught() {
    let mut c = Client::new("part");
    let (lo, hi) = ([10.0, 10.0, 0.0], [40.0, 40.0, 9.0]);
    let mut stl = String::from("solid part\n");
    let p = |i: usize| [0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] });
    for quad in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]] {
        for t in [[0, 1, 2], [0, 2, 3]] {
            stl += "facet normal 0 0 0\nouter loop\n";
            for v in t.map(|n| p(quad[n])) {
                stl += &format!("vertex {} {} {}\n", v[0], v[1], v[2]);
            }
            stl += "endloop\nendfacet\n";
        }
    }
    let path = c.dir.join("part.stl");
    std::fs::write(&path, stl + "endsolid part\n").expect("write");
    c.ok("import_model", json!({ "path": path }));
    for (cut, name, from, clean) in [("Cut round", "Round", [10.0, 10.0], true), ("Cut across", "Across", [20.0, 10.0], false)] {
        c.ok("draw_sketch", json!({ "name": name, "shapes": [{ "rectangle": { "from": from, "to": [40.0, 40.0] } }] }));
        let ids = c.chains(name);
        c.contour(cut, name, &ids[0]);
        let op = c.row("operations", "name", cut);
        assert!(op["checks_against"].as_str().is_some_and(|s| s.contains("the part is not read here")), "{op}");
        c.ok("generate", json!({ "name": cut }));
        let v = c.ok("verify", json!({ "name": cut }));
        let blocking = v["operations"][0]["blocking"].as_u64();
        assert_eq!(blocking == Some(0), clean, "{name}: {v}");
    }
}

#[test]
fn a_zero_that_is_not_the_work_zero_is_said() {
    let mut c = Client::new("zero");
    let made = c.ok("draw_sketch", plate());
    assert!(made["zero_note"].is_null(), "{made}");
    c.ok("set_wcs", json!({ "origin": [40.0, 30.0, 10.0] }));
    let out = c.ok("draw_sketch", json!({ "sketch": "Sketch", "shapes": [{ "circle": { "center": [0.0, 0.0], "diameter": 3.0 } }] }));
    let why = out["zero_note"].as_str().expect("the sketch says where the work zero went");
    assert!(why.contains("X40.000 Y30.000 mm"), "{why}");
    let new = c.ok("draw_sketch", json!({ "shapes": [{ "circle": { "center": [0.0, 0.0], "diameter": 3.0 } }] }));
    assert!(new["zero_note"].is_null(), "a new one lies on the new work zero: {new}");

    let mut c = Client { server: Server::new(), dir: c.dir.clone() };
    c.ok("set_stock", json!({ "box": { "dx": 80.0, "dy": 60.0, "dz": 10.0 }, "origin": [40.0, 30.0, 0.0] }));
    let out = c.ok("draw_sketch", plate());
    assert!(out["zero_note"].as_str().is_some_and(|w| w.contains("no work zero looks straight down")), "{out}");
}

#[test]
fn an_auto_side_that_an_edit_turns_round_is_named() {
    let mut c = Client::new("side");
    let made = c.ok("draw_sketch", plate());
    let ids = c.chains("Sketch");
    for (op, side) in [("Auto hole", None), ("Stated hole", Some("inside"))] {
        c.ok("add_operation", json!({ "kind": "2D Contour", "tool": TOOL, "source": "Sketch", "name": op,
            "params": { "top_z": { "reference": "top_of_stock", "offset": 0.0 }, "bottom_z": { "reference": "top_of_stock", "offset": -2.0 }, "stepdown": 2.0 } }));
        let mut pick = json!({ "model": "Sketch", "id": ids[1] });
        if let Some(side) = side {
            pick["side"] = json!(side);
        }
        c.ok("set_operation_geometry", json!({ "operation": op, "picks": [pick] }));
    }
    let outline: Vec<Value> = made["sketch"]["curves"].as_array().into_iter().flatten().filter(|k| k["shape"]["kind"] != json!("circle")).map(|k| k["id"].clone()).collect();
    let out = c.ok("draw_sketch", json!({ "sketch": "Sketch", "remove": outline }));
    assert_eq!((&out["lost"], &out["other_side"]), (&json!([]), &json!(["Auto hole"])), "{out}");
    let out = c.ok("draw_sketch", json!({ "sketch": "Sketch", "shapes": [{ "circle": { "center": [5.0, 5.0], "diameter": 3.0 } }] }));
    assert_eq!(out["other_side"], json!([]), "a shape beside it turns nothing: {out}");
}
