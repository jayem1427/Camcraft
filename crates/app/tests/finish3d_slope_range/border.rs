//! B16: the border between two slope ranges. Each pass runs one line past its
//! limit, so no strip stands between two passes that share a limit, and a note
//! names the slopes between two ranges that do not meet.
//!
//! Provenance: see the parent module. No vendor material consulted.

use camcraft_app::operation::slope_gap::{SLOPE_GAP, warnings};

use super::*;

/// A round shoulder: the slope grows by 3 degrees for each 0.8 mm.
const ROUND: Part = Part(&[
    (0.0, 6.0), (3.0, 0.8), (6.0, 0.8), (9.0, 0.8), (12.0, 0.8), (15.0, 0.8), (18.0, 0.8), (21.0, 0.8), (24.0, 0.8), (27.0, 0.8),
    (30.0, 0.8), (33.0, 0.8), (36.0, 0.8), (39.0, 0.8), (42.0, 0.8), (45.0, 0.8), (48.0, 0.8), (51.0, 0.8), (54.0, 2.0),
]);

/// The tips of a Parallel pass whose lines run along the border, `step` apart.
/// No rings: the same rings in two passes would hide a strip between lines.
fn pass(step: f64, from: f64, to: f64) -> Vec<Point3> {
    let (world, mut h) = finish_world(&ROUND, BALL);
    let mut patch = lines(&ROUND, step);
    patch["direction_angle"] = json!(90.0);
    (patch["slope_from"], patch["slope_to"]) = (json!(from), json!(to));
    create(&world, &mut h, OpType::Finish3D, BALL, model_src(), &patch).expect("made");
    let (path, warns) = generate(&world, &mut h);
    assert_posts(&world, &warns, "a pass");
    let out = tips(&path);
    let gouge = deepest_gouge(&ROUND, BALL, &out);
    assert!(gouge <= TOL, "{step} {from} to {to}: cuts {gouge:.4} mm into the part");
    out
}

/// The most stock (mm, straight up) that `tips` leave within 3 mm of the
/// middle of the shoulder, on a strip along X.
fn left(tips: &[Point3]) -> f64 {
    let line = ROUND.profile();
    let mid = 0.5 * (line[1].0 + line[line.len() - 2].0);
    let near: Vec<&Point3> = tips.iter().filter(|t| t.y.abs() <= R + 1.0 && (t.x - mid).abs() <= 3.0 + R).collect();
    let mut most = 0.0_f64;
    for i in -60..=60 {
        let x = mid + f64::from(i) * 0.05;
        let h = height(&line, x).expect("on the part");
        for y in [-0.6, -0.3, 0.0, 0.3, 0.6] {
            let low = near.iter().filter_map(|t| underside(BALL, (t.x - x).hypot(t.y - y)).map(|up| t.z + up)).fold(ROUND.top() + OVER, f64::min);
            most = most.max(low - h);
        }
    }
    most
}

/// Two passes that share a limit leave no more at the border than the coarse
/// one alone would, whichever lines happen to stand beside it.
#[test]
fn b16_two_ranges_that_meet_leave_no_strip() {
    let (coarse, fine) = (1.3, 1.25);
    let one = left(&pass(coarse, 0.0, 90.0));
    let mut most = 0.0_f64;
    for limit in [20.0, 23.0, 26.0, 29.0, 32.0] {
        let mut both = pass(coarse, 0.0, limit);
        both.extend(pass(fine, limit, 90.0));
        let two = left(&both);
        println!("limit {limit}: one pass leaves {one:.3} mm, two {two:.3} mm");
        most = most.max(two);
    }
    assert!(most <= one + 0.01, "one pass leaves {one:.3} mm, two {most:.3} mm");
}

/// A job of 3D Finish operations over the whole of `SLOPES`: (name, patch).
fn job(ops: &[(&str, Value)]) -> (World, History) {
    let (world, mut h) = finish_world(&SLOPES, BALL);
    for (name, patch) in ops {
        let mut all = lines(&SLOPES, 1.0);
        for (k, v) in patch.as_object().expect("an object") {
            all[k] = v.clone();
        }
        let cmd = CreateOperation::with_params_patch(&world, name, BALL, model_src(), seed_params(OpType::Finish3D.ordinal()), Some(&all)).expect("made");
        h.execute(&world, cmd);
    }
    (world, h)
}

fn to(limit: f64) -> Value {
    json!({ "slope_to": limit })
}

fn from(limit: f64) -> Value {
    json!({ "slope_from": limit, "waterlines": true })
}

/// `SLOPES` has planes at 15, 40 and 55 degrees.
#[test]
fn b16_a_gap_between_two_ranges_is_a_note() {
    let told = |ops: &[(&str, Value)]| warnings(&job(ops).0).iter().map(|w| w.op.clone()).collect::<Vec<_>>();
    assert_eq!(told(&[("A", to(30.0)), ("B", from(45.0))]), ["B"], "the 40 degree plane is in no pass");
    assert_eq!(told(&[("B", from(45.0)), ("A", to(30.0))]), ["B"], "the order does not matter");
    let none: [(&str, &[(&str, Value)]); 8] = [
        ("the limits meet", &[("A", to(30.0)), ("B", from(30.0))]),
        ("the ranges overlap", &[("A", to(45.0)), ("B", from(30.0))]),
        ("no ground is in the gap", &[("A", to(20.0)), ("B", from(30.0))]),
        ("one pass alone", &[("B", from(45.0))]),
        ("a pass between them", &[("A", to(30.0)), ("M", json!({ "slope_from": 30.0, "slope_to": 45.0 })), ("B", from(45.0))]),
        ("a pass over every slope", &[("W", json!({})), ("A", to(30.0)), ("B", from(45.0))]),
        ("no pass has a limit", &[("A", json!({})), ("B", json!({}))]),
        ("the lower pass is a rough one", &[("A", json!({ "slope_to": 30.0, "stock_to_leave": 0.3 })), ("B", from(45.0))]),
    ];
    for (why, ops) in none {
        assert!(told(ops).is_empty(), "{why}: {:?}", told(ops));
    }
    // A pass that leaves stock, and one that cuts corners only, finish no gap.
    for other in [json!({ "stock_to_leave": 0.3 }), json!({ "pattern": "pencil" })] {
        assert_eq!(told(&[("W", other.clone()), ("A", to(30.0)), ("B", from(45.0))]), ["B"], "{other}");
    }
}

/// The note is in the verdict and in the written file's warnings, names both
/// limits and both passes, and holds nothing.
#[test]
fn b16_a_gap_does_not_hold_the_post() {
    let (world, mut h) = job(&[("Shallow", to(30.0)), ("Steep", from(45.0))]);
    for name in ["Shallow", "Steep"] {
        h.execute(&world, GenerateOperation::new(&world, name).expect("generate"));
    }
    let made = posting::post_setup_unwritten(&world).expect("the post writes the program");
    let found: Vec<Value> = made.warning_findings().into_iter().filter(|f| f["kind"] == SLOPE_GAP).collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["blocks_post"], false);
    let text = found[0]["message"].as_str().expect("a text");
    assert!(text.starts_with("Steep: ") && text.contains("30 to 45 degrees") && text.contains("'Shallow'"), "{text}");
}
