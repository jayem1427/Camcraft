//! Linked sketches: each sketch of a design's final state, with its plane and
//! curves. Provenance: our own plate and its script-added sketches
//! (testdata/models/linked_sketches.py), and two designs SolidCraft saved.

use camcraft_kernel::solidcraft::{DesignSketch, DesignSketches, SketchShape, import_sketches};
use serde_json::{Value, json};

use crate::sc_util::{Parts, entries, sample_bytes};

const PLATE: &[u8] = include_bytes!("../../../../testdata/models/hole_on_pocket_wall.sc");
const LINKED: &[u8] = include_bytes!("../../../../testdata/models/linked_sketches.sc");

#[track_caller]
fn read(bytes: &[u8]) -> DesignSketches {
    import_sketches(bytes).unwrap_or_else(|e| panic!("{e}"))
}

#[track_caller]
fn named<'a>(all: &'a DesignSketches, name: &str) -> &'a DesignSketch {
    all.sketches.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no '{name}' in {all:?}"))
}

fn ids(s: &DesignSketch) -> Vec<&str> {
    s.curves.iter().map(|c| c.id.as_str()).collect()
}

/// The linked design with the sketch record at `place` changed.
fn changed(place: usize, edit: impl FnOnce(&mut Value)) -> DesignSketches {
    let mut parts = Parts { entries: entries(LINKED) };
    parts.manifest(|m| edit(&mut m["model"]["sketches"][place]));
    read(&parts.build())
}

#[test]
fn a_saved_design_gives_each_sketch_at_its_own_height_without_construction() {
    let all = read(PLATE);
    assert!(all.skipped.is_empty(), "{:?}", all.skipped);
    let plate = named(&all, "PlateSketch");
    assert_eq!((plate.feature, plate.plane.origin), (1, [0.0; 3]));
    let pocket = named(&all, "PocketSketch");
    assert_eq!((pocket.feature, pocket.plane.origin), (4, [0.0, 0.0, 15.0]));
    assert_eq!((ids(pocket), pocket.construction), (vec!["l1", "l2", "l3", "l4"], 2));
    assert_eq!(pocket.curves[0].shape, SketchShape::Line { a: [-70.0, -25.0], b: [70.0, -25.0] });

    // A tilted plane and arcs, from the maintainer's own design.
    let all = read(&sample_bytes());
    assert_eq!(all.sketches.len(), 4);
    let tilted = named(&all, "Sketch3");
    assert!((tilted.plane.y_dir[2] - 0.949_927_673).abs() < 1e-8);
    let arcs = named(&all, "Sketch4");
    assert_eq!(ids(arcs), ["a1", "a2", "a3", "a4", "c1"]);
}

#[test]
fn every_curve_type_is_read() {
    let all = read(LINKED);
    let spiral = named(&all, "SpiralSketch");
    assert_eq!(ids(spiral), ["s1", "c1"]);
    let SketchShape::Spline { degree, knots, points, weights } = &spiral.curves[0].shape else {
        panic!("{:?}", spiral.curves[0]);
    };
    assert_eq!((*degree, points.len(), weights.len()), (3, 3 * 40 + 1, 0));
    assert_eq!(knots.len(), points.len() + 4);
    // The interpolation passes through the drawn points.
    assert_eq!(points[0], [-36.0, 0.0]);
    assert!((points[120][0] + 26.0).abs() < 1e-9 && points[120][1].abs() < 1e-9);
    let shapes = named(&all, "ShapesSketch");
    assert_eq!(
        shapes.curves[0].shape,
        SketchShape::Ellipse { c: [0.0, 0.0], major: [10.0, 0.0], minor: 4.0 }
    );
    let SketchShape::Spline { degree: 2, weights, .. } = &shapes.curves[1].shape else {
        panic!("{:?}", shapes.curves[1]);
    };
    assert_eq!(weights, &[1.0, 1.0, 1.0], "rho one half is a parabola");
}

#[test]
fn closed_handled_and_control_splines_become_b_splines() {
    let square = json!([
        {"pos": [0.0, 0.0]}, {"pos": [10.0, 0.0]}, {"pos": [10.0, 10.0]}, {"pos": [0.0, 10.0]},
        {"pos": [1.0, 0.0]}, {"pos": [11.0, 0.0]}
    ]);
    let spline = |more: Value| {
        let mut curve = json!({"id": "s1", "type": "spline"});
        for (k, v) in more.as_object().into_iter().flatten() {
            curve[k] = v.clone();
        }
        let all = changed(2, |s| {
            s["sketch"]["points"] = square.clone();
            s["sketch"]["curves"] = json!([curve]);
        });
        assert!(all.skipped.is_empty(), "{more}: {:?}", all.skipped);
        match &named(&all, "SpiralSketch").curves[0].shape {
            SketchShape::Spline { degree, knots, points, .. } => {
                (*degree, knots.clone(), points.clone())
            }
            other => panic!("{other:?}"),
        }
    };
    let (_, _, closed) = spline(json!({"pts": [0, 1, 2, 3, 0], "periodic": true}));
    assert_eq!((closed.len(), closed[0], closed[12]), (13, [0.0, 0.0], [0.0, 0.0]));
    // A circle-like closed fit leaves its first corner along the chord of
    // its neighbours.
    assert!(closed[1][0] > 0.0 && closed[1][1] < 0.0, "{closed:?}");
    // Handles one mm along +X: the curve leaves and arrives along X.
    let (_, _, handled) = spline(json!({"pts": [0, 1], "handles": [4, 5]}));
    assert_eq!(handled.len(), 4);
    assert!(handled[1][1].abs() < 1e-12 && handled[1][0] > 0.0, "{handled:?}");
    let (degree, knots, points) = spline(json!({"pts": [0, 1, 2, 3], "control": true}));
    assert_eq!((degree, points.len()), (3, 4));
    assert_eq!(knots, [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
    let (_, knots, points) =
        spline(json!({"pts": [0, 1, 2, 3], "control": true, "periodic": true}));
    assert_eq!((points.len(), knots.len()), (7, 11));
}

#[test]
fn a_linked_curve_behind_its_cut_piece_is_hidden() {
    let all = changed(3, |s| {
        s["sketch"]["curves"][0]["link"] = json!("edge");
        s["sketch"]["curves"][1]["cut_from"] = json!("l1");
    });
    assert_eq!(ids(named(&all, "GrooveSketch")), ["l2"]);
}

#[test]
fn a_sketch_with_one_bad_curve_is_left_out_whole_and_named() {
    type Edit = fn(&mut Value);
    let cases: [(&str, Edit); 7] = [
        ("does not have", |s| s["sketch"]["curves"][0]["a"] = json!(99)),
        ("type 'helix'", |s| s["sketch"]["curves"][0]["type"] = json!("helix")),
        ("two curves have the id", |s| s["sketch"]["curves"][0]["id"] = json!("l2")),
        ("no usable position", |s| s["sketch"]["points"][1]["pos"] = json!([null, 0.0])),
        ("not unit and square", |s| s["plane"]["x_dir"] = json!([2.0, 0.0, 0.0])),
        ("no usable origin", |s| s["plane"]["origin"] = json!([0.0, 0.0])),
        ("not in the design", |s| s["feature"] = json!(4242)),
    ];
    for (why, edit) in cases {
        let all = changed(3, edit);
        assert_eq!(all.sketches.len(), 6, "{why}: the others stay");
        let [skipped] = all.skipped.as_slice() else { panic!("{why}: {:?}", all.skipped) };
        assert!(skipped.name == "GrooveSketch" && skipped.why.contains(why), "{skipped:?}");
    }
}

#[test]
fn a_component_sketch_is_left_out_by_name() {
    let mut parts = Parts { entries: entries(LINKED) };
    let mut doc = parts.json("document.json");
    for f in doc["features"].as_array_mut().into_iter().flatten() {
        if f["id"] == json!(102) {
            f["component"] = json!(3);
        }
    }
    parts.set_json("document.json", &doc);
    parts.rekey();
    let all = read(&parts.build());
    assert!(all.skipped[0].name == "GrooveSketch" && all.skipped[0].why.contains("component"));
}

#[test]
fn a_cache_that_is_not_the_documents_or_is_damaged_is_refused() {
    let refused = |bytes: &[u8], want: &str| match import_sketches(bytes) {
        Ok(_) => panic!("{want}: read"),
        Err(e) => assert!(e.to_string().contains(want), "'{e}' does not say '{want}'"),
    };
    refused(b"", "empty file");
    let base = Parts { entries: entries(LINKED) };
    let mut stale = base.clone();
    let mut doc = stale.get("document.json");
    doc.push(b' ');
    stale.set("document.json", doc);
    refused(&stale.build(), "document");
    let mut runs = base.clone();
    runs.manifest(|m| {
        let last = m["model"]["states"].as_array().map_or(0, Vec::len) - 1;
        m["model"]["states"][last]["sketches"] = json!([[0, 8]]);
    });
    refused(&runs.build(), "sketch run out of range");
    let mut bare = base;
    bare.entries.retain(|(n, _)| n != "cache/model.json");
    refused(&bare.build(), "no model cache");
}
