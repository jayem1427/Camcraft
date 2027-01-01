//! Profiles that CamCraft draws from a part: a clearing spiral is drawn, cut
//! by its 2D Contour, verified and posted; it goes out of date with the part,
//! the stock or the tool, and a redraw brings the operations back.
//!
//! Gate map: covers app::drawn, app::commands::draw_on_part, app::project
//! (drawn_dto), app::sketch_bounds, app::mcp::draw_tools, geometry::part_paths.
//! Provenance: our own box parts over our own MCP server.

use std::path::PathBuf;

use camcraft_app::mcp::Server;
use serde_json::{Value, json};

const TOOL: &str = "EM-0400-2FL"; // a 4 mm end mill
type Box3 = [[f64; 3]; 2];
const PLATE: Box3 = [[-20.0, -15.0, 0.0], [20.0, 15.0, 2.0]];
const BOSS: Box3 = [[-10.0, -6.0, 2.0], [10.0, 6.0, 8.0]];
/// The boss with a 6 mm wide notch in its +Y side.
const NOTCHED: [Box3; 3] =
    [[[-10.0, -6.0, 2.0], [10.0, 0.0, 8.0]], [[-10.0, 0.0, 2.0], [-3.0, 6.0, 8.0]], [[3.0, 0.0, 2.0], [10.0, 6.0, 8.0]]];

fn stl(boxes: &[Box3]) -> String {
    let mut out = String::from("solid part\n");
    for [lo, hi] in boxes {
        let p = |i: usize| [0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] });
        for quad in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]] {
            for t in [[0, 1, 2], [0, 2, 3]] {
                out += "facet normal 0 0 0\nouter loop\n";
                for v in t.map(|n| p(quad[n])) {
                    out += &format!("vertex {} {} {}\n", v[0], v[1], v[2]);
                }
                out += "endloop\nendfacet\n";
            }
        }
    }
    out + "endsolid part\n"
}

struct Client {
    server: Server,
    dir: PathBuf,
}

impl Client {
    /// A plate with a boss, in a stock that is the plate's size and 1 mm
    /// higher than the boss.
    fn new(tag: &str, boss: &[Box3]) -> Self {
        let dir = std::env::temp_dir().join(format!("camcraft-drawn-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let mut c = Client { server: Server::new(), dir };
        c.save_part(boss);
        c.ok("set_stock", json!({ "box": { "dx": 40.0, "dy": 30.0, "dz": 9.0 }, "origin": [0.0, 0.0, 0.0] }));
        c.ok("add_tool", json!({ "catalog": TOOL }));
        c
    }

    fn save_part(&mut self, boss: &[Box3]) {
        let path = self.dir.join("part.stl");
        std::fs::write(&path, stl(&[&[PLATE], boss].concat())).expect("write");
        self.ok("import_model", json!({ "path": path }));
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

    fn row(&mut self, list: &str, key: &str, name: &str) -> Value {
        let job = self.ok("get_job", json!({}));
        job[list].as_array().into_iter().flatten().find(|p| p[key] == json!(name)).cloned().unwrap_or(Value::Null)
    }

    fn problem(&mut self, name: &str) -> String {
        self.row("profiles", "profile", name)["drawn"]["problem"].as_str().unwrap_or_default().to_owned()
    }

    fn status(&mut self, op: &str) -> String {
        self.row("operations", "name", op)["status"].as_str().unwrap_or_default().to_owned()
    }

    fn pick(&mut self, op: &str) -> String {
        let view = self.ok("get_operation_geometry", json!({ "operation": op }));
        view["source"]["picks"][0]["id"].as_str().unwrap_or_else(|| panic!("no pick: {view}")).to_owned()
    }

    fn chain(&mut self, profile: &str) -> String {
        let view = self.ok("list_features", json!({ "model": profile, "kinds": ["chains"] }));
        assert_eq!(view["chains"].as_array().map(Vec::len), Some(1), "{view}");
        view["chains"][0]["id"].as_str().expect("id").to_owned()
    }

    /// The cut of the spiral, generated, clean in Verify, and posted.
    #[track_caller]
    fn cuts_clean(&mut self, op: &str) -> String {
        self.ok("generate", json!({ "name": op }));
        assert_eq!(self.status(op), "ok", "nothing to review on a good cut");
        let v = self.ok("verify", json!({ "name": op }));
        assert_eq!(v["ok"], json!(true), "{v}");
        let out = self.dir.join("out.nc");
        self.ok("post", json!({ "output": out, "post": "LinuxCNC" }));
        std::fs::read_to_string(out).expect("program")
    }
}

/// A spiral round the boss, down to 0.1 mm over the plate.
fn spiral(depth: f64) -> Value {
    json!({ "shape": "spiral", "model": "part", "depth": depth, "tool": TOOL, "stepover": 0.6, "stock_to_leave": 0.2 })
}

fn bottom(c: &mut Client, op: &str) -> f64 {
    let view = c.row("operations", "name", op);
    view["params"]["contour"]["bottom_z"]["offset"].as_f64().unwrap_or_else(|| panic!("{view}"))
}

/// The X and Y words of a program's moves below `z`, each word modal; Z 0 is
/// the bottom of the stock.
fn cutting_points(nc: &str, z: f64) -> Vec<[f64; 2]> {
    let mut at = [f64::NAN; 3];
    let mut out = Vec::new();
    for line in nc.lines().filter(|l| ["G1", "G2", "G3"].iter().any(|g| l.starts_with(g))).map(|l| l.split(['(', ';']).next().unwrap_or_default()) {
        for word in line.split_whitespace() {
            if let (Some(k), Ok(v)) = (["X", "Y", "Z"].iter().position(|w| word.starts_with(w)), word[1..].parse()) {
                at[k] = v;
            }
        }
        if at[2] < z {
            out.push([at[0], at[1]]);
        }
    }
    out
}

#[test]
fn a_spiral_and_its_cut_are_one_step_and_post_clean() {
    let mut c = Client::new("cut", &[BOSS]);
    let made = c.ok("add_spiral_cut", json!({ "drawing": spiral(6.9), "params": { "stepdown": 4.0 } }));
    assert_eq!(made["operation"], json!("Contour1"), "{made}");
    assert_eq!(made["profile"]["profile"], json!("Clearing spiral"));
    assert_eq!(made["profile"]["warning"], Value::Null, "it starts off the stock on purpose");
    assert_eq!(made["profile"]["drawn"]["note"], Value::Null, "a box has no hollows");
    assert_eq!(c.pick("Contour1"), c.chain("Clearing spiral"));
    c.ok("undo", json!({}));
    assert_eq!(c.row("profiles", "profile", "Clearing spiral"), Value::Null);
    assert_eq!(c.row("operations", "name", "Contour1"), Value::Null);
    c.ok("redo", json!({}));
    let nc = c.cuts_clean("Contour1");
    // The centre never comes nearer to the boss than the radius and the
    // allowance, and it does come that near on each side.
    let gap = |[x, y]: [f64; 2]| (x.abs() - 10.0).max(0.0).hypot((y.abs() - 6.0).max(0.0));
    let points = cutting_points(&nc, 9.0);
    let near = points.iter().map(|p| gap(*p)).fold(f64::INFINITY, f64::min);
    assert!((near - 2.2).abs() < 0.02, "nearest {near}");
    for side in [[12.2, 0.0], [-12.2, 0.0], [0.0, 8.2], [0.0, -8.2]] {
        let k = usize::from(side[0] == 0.0);
        assert!(points.iter().any(|p| (p[k] - side[k]).abs() < 0.02), "side {side:?} is not finished");
    }
}

#[test]
fn a_changed_part_stock_or_tool_holds_the_cut_until_it_is_drawn_again() {
    let mut c = Client::new("stale", &[BOSS]);
    c.ok("add_spiral_cut", json!({ "drawing": spiral(6.9), "params": { "stepdown": 4.0 } }));
    c.cuts_clean("Contour1");
    assert_eq!(c.problem("Clearing spiral"), "");
    let wider: Box3 = [[-12.0, -8.0, 2.0], [12.0, 8.0, 8.0]];

    let held = |c: &mut Client| {
        assert!(c.problem("Clearing spiral").contains("draw it again"), "{}", c.problem("Clearing spiral"));
        assert_ne!(c.status("Contour1"), "fresh");
        let why = c.refused("generate", json!({ "name": "Contour1" }));
        assert!(why.contains("Clearing spiral") && why.contains("draw it again"), "{why}");
        let out = c.dir.join("held.nc");
        c.refused("post", json!({ "output": out, "post": "LinuxCNC" }));
        c.ok("redraw_on_part", json!({ "name": "Clearing spiral" }));
        // Undo takes the lines and the pick back together.
        let pick = c.pick("Contour1");
        c.ok("undo", json!({}));
        assert!(c.problem("Clearing spiral").contains("draw it again"));
        assert_ne!(c.pick("Contour1"), pick);
        c.ok("redo", json!({}));
        assert_eq!(c.problem("Clearing spiral"), "");
        assert_eq!(c.pick("Contour1"), c.chain("Clearing spiral"), "the pick follows the line");
    };
    c.save_part(&[wider]);
    held(&mut c);
    let nc = c.cuts_clean("Contour1");
    let near = cutting_points(&nc, 9.0).iter().map(|p| p[0].abs() - 12.0).fold(f64::NEG_INFINITY, f64::max);
    assert!(near > 2.1, "round the wider boss");

    c.ok("set_stock", json!({ "box": { "dx": 44.0, "dy": 30.0, "dz": 9.0 }, "origin": [0.0, 0.0, 0.0] }));
    held(&mut c);
    c.cuts_clean("Contour1");
}

#[test]
fn new_numbers_move_the_depth_of_the_cut_and_keep_its_pick() {
    let mut c = Client::new("numbers", &[BOSS]);
    c.ok("add_spiral_cut", json!({ "drawing": spiral(5.0), "params": { "stepdown": 4.0 } }));
    let old = c.chain("Clearing spiral");
    let mut drawing = spiral(6.0);
    drawing["stepover"] = json!(0.8);
    c.ok("redraw_on_part", json!({ "name": "Clearing spiral", "drawing": drawing }));
    assert_ne!(c.chain("Clearing spiral"), old);
    assert_eq!(c.pick("Contour1"), c.chain("Clearing spiral"));
    assert!((bottom(&mut c, "Contour1") + 6.0).abs() < 1e-9);
    c.cuts_clean("Contour1");

    // A depth that the user gave the cut stays.
    c.ok("edit_operation", json!({ "name": "Contour1", "params": { "bottom_z": { "reference": "top_of_stock", "offset": -3.0 } } }));
    c.ok("redraw_on_part", json!({ "name": "Clearing spiral", "drawing": spiral(6.5) }));
    assert!((bottom(&mut c, "Contour1") + 3.0).abs() < 1e-9);
}

#[test]
fn a_notch_is_bridged_and_said() {
    let mut c = Client::new("notch", &NOTCHED);
    let made = c.ok("add_spiral_cut", json!({ "drawing": spiral(6.9), "params": { "stepdown": 4.0 } }));
    let note = made["profile"]["drawn"]["note"].as_str().unwrap_or_default();
    assert!(note.contains("36 mm2 stays uncut"), "{note}");
    c.cuts_clean("Contour1");
}

#[test]
fn an_outline_follows_the_hollows_and_cuts_as_a_contour() {
    let mut c = Client::new("outline", &NOTCHED);
    let drawing = json!({ "shape": "outline", "model": "part", "depth": 6.9, "distance": 0.0 });
    let made = c.ok("draw_on_part", json!({ "drawing": drawing }));
    assert_eq!(made["profile"], json!("Part outline"));
    assert_eq!(made["chains"]["closed"], json!(1), "{made}");
    let view = c.ok("list_features", json!({ "model": "Part outline", "kinds": ["chains"] }));
    let id = view["chains"][0]["id"].clone();
    c.ok("add_operation", json!({ "kind": "2D Contour", "tool": TOOL, "source": "Part outline", "name": "Finish",
        "params": { "top_z": { "reference": "top_of_stock", "offset": 0.0 }, "bottom_z": { "reference": "top_of_stock", "offset": -6.9 }, "stepdown": 3.0 } }));
    c.ok("set_operation_geometry", json!({ "operation": "Finish", "picks": [{ "model": "Part outline", "id": id, "side": "outside" }] }));
    c.cuts_clean("Finish");

    let wider: Box3 = [[-12.0, -8.0, 2.0], [12.0, 8.0, 8.0]];
    c.save_part(&[wider]);
    let why = c.refused("generate", json!({ "name": "Finish" }));
    assert!(why.contains("draw it again"), "{why}");
    c.ok("redraw_on_part", json!({ "name": "Part outline" }));
    c.cuts_clean("Finish");
}

#[test]
fn a_drawn_profile_is_saved_and_an_old_reader_refuses_the_file() {
    let mut c = Client::new("save", &[BOSS]);
    let path = c.dir.join("job.cc");
    c.ok("save_project", json!({ "path": path }));
    let version = |p: &PathBuf| -> u64 {
        let out: Value = serde_json::from_slice(&std::fs::read(p).expect("file")).expect("a plain JSON project");
        out["version"].as_u64().expect("version")
    };
    assert!(version(&path) < 123, "a file without a drawn profile keeps its version");
    c.ok("add_spiral_cut", json!({ "drawing": spiral(6.9), "params": { "stepdown": 4.0 } }));
    c.ok("save_project", json!({ "path": path }));
    assert_eq!(version(&path), 123);
    c.ok("open_project", json!({ "path": path }));
    assert_eq!(c.problem("Clearing spiral"), "", "nothing changed by saving");
    c.cuts_clean("Contour1");
    c.ok("redraw_on_part", json!({ "name": "Clearing spiral", "drawing": spiral(6.0) }));
    c.cuts_clean("Contour1");
}

#[test]
fn what_cannot_be_drawn_or_changed_is_refused_by_name() {
    let mut c = Client::new("refuse", &[BOSS]);
    let with = |key: &str, v: Value| {
        let mut d = spiral(6.9);
        d[key] = v;
        d
    };
    for (drawing, says) in [
        (with("model", json!("nobody")), "'nobody'"),
        (with("tool", json!("nothing")), "'nothing'"),
        (with("depth", json!(0.5)), "nothing of 'part' stands above"),
        (with("depth", json!(-1.0)), "depth"),
        (with("stepover", json!(0.0)), "stepover"),
        (with("stepover", json!(9.0)), "stepover"),
    ] {
        let why = c.refused("add_spiral_cut", json!({ "drawing": drawing }));
        assert!(why.contains(says), "{why}");
    }
    assert_eq!(c.ok("get_job", json!({}))["profiles"], json!([]));
    c.ok("add_spiral_cut", json!({ "drawing": spiral(6.9) }));
    let why = c.refused("move_dxf_profile", json!({ "name": "Clearing spiral", "position": [1.0, 0.0] }));
    assert!(why.contains("drawn from the part 'part'"), "{why}");
    let why = c.refused("delete_model", json!({ "name": "part" }));
    assert!(why.contains("Clearing spiral"), "{why}");
    let why = c.refused("redraw_on_part", json!({ "name": "Clearing spiral", "drawing": { "shape": "outline", "model": "part", "depth": 5.0, "distance": 0.0 } }));
    assert!(why.contains("same kind"), "{why}");
}

/// The cut is judged against the solid part, not against the lines alone.
#[test]
fn a_cut_into_the_part_is_found_by_verify() {
    let mut c = Client::new("gouge", &[BOSS]);
    c.ok("add_spiral_cut", json!({ "drawing": spiral(6.9), "params": { "stepdown": 4.0 } }));
    let against = c.row("operations", "name", "Contour1")["checks_against"].as_str().unwrap_or_default().to_owned();
    assert!(against.contains("the part 'part'"), "{against}");
    c.ok("edit_operation", json!({ "name": "Contour1", "params": { "bottom_z": { "reference": "top_of_stock", "offset": -8.0 } } }));
    c.ok("generate", json!({ "name": "Contour1" }));
    let v = c.ok("verify", json!({ "name": "Contour1" }));
    assert_eq!(v["ok"], json!(false), "1 mm into the plate: {v}");
}

/// A boundary on an outline that is out of date would keep the tool out of the
/// wrong place.
#[test]
fn a_boundary_on_a_drawn_outline_is_held_with_it() {
    let mut c = Client::new("boundary", &[BOSS]);
    c.ok("add_sketch_recipe", json!({ "recipe": { "shape": "rectangle", "width": 38.0, "height": 28.0 }, "name": "Field", "position": [0.0, 0.0] }));
    c.ok("draw_on_part", json!({ "drawing": { "shape": "outline", "model": "part", "depth": 6.9, "distance": 0.5 } }));
    let (field, keep) = (c.chain("Field"), c.chain("Part outline"));
    c.ok("add_operation", json!({ "kind": "2D Pocket", "tool": TOOL, "source": "Field", "name": "Clear", "params": {
        "top_z": { "reference": "top_of_stock", "offset": 0.0 }, "bottom_z": { "reference": "top_of_stock", "offset": -6.5 } } }));
    c.ok("set_operation_geometry", json!({ "operation": "Clear", "picks": [{ "model": "Field", "id": field }] }));
    c.ok("set_operation_area", json!({ "operation": "Clear", "area": { "extra": [{ "mode": "exclude", "picks": [{ "model": "Part outline", "id": keep }] }] } }));
    c.cuts_clean("Clear");
    c.save_part(&[[[-12.0, -8.0, 2.0], [12.0, 8.0, 8.0]]]);
    let why = c.refused("generate", json!({ "name": "Clear" }));
    assert!(why.contains("Part outline") && why.contains("draw it again"), "{why}");
    c.ok("redraw_on_part", json!({ "name": "Part outline" }));
    c.cuts_clean("Clear");
}

/// The same lines again after the part changed under them: the cut is still
/// generated and judged again.
#[test]
fn a_redraw_with_the_same_lines_leaves_no_old_verdict() {
    let mut c = Client::new("verdict", &[BOSS]);
    c.ok("add_spiral_cut", json!({ "drawing": spiral(6.9), "params": { "stepdown": 4.0 } }));
    c.cuts_clean("Contour1");
    let old = c.chain("Clearing spiral");
    // A step beside the boss, under the depth that is read.
    c.save_part(&[BOSS, [[12.0, -6.0, 2.0], [18.0, 6.0, 2.05]]]);
    c.ok("redraw_on_part", json!({ "name": "Clearing spiral" }));
    assert_eq!(c.chain("Clearing spiral"), old);
    assert_eq!(c.status("Contour1"), "stale");
}
