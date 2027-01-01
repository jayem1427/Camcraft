//! The turn of a setup angle, worked out by hand for each way a machine
//! file can state its rotary. Our own; no vendor material consulted.

use super::*;
use crate::geometry::quat_rotate_point;

/// A mill with `rotaries` beside its three linear axes.
fn machine(rotaries: &str) -> Machine {
    let text = format!(
        r#"{{ "general": {{ "model": "M", "kind": "mill" }},
          "kinematics": {{ "default": {{ "units": {{ "length": "mm", "angle": "degrees" }}, "parts": [
            {{ "id": "base", "name": "table", "type": "table", "parts": [
              {{ "id": "z", "name": "Z", "type": "linear", "travel": {{ "min": -100.0, "max": 100.0 }} }}{rotaries} ] }} ] }} }} }}"#
    );
    crate::machine::parse_mch(&text).expect("a machine")
}

fn rotary(name: &str, axis: &str, more: &str) -> String {
    format!(r#", {{ "id": "{name}", "name": "{name}", "type": "rotary", "axis": {axis}{more} }}"#)
}

fn turned(m: &Machine, letter: &str, deg: f64, p: [f64; 3]) -> [f64; 3] {
    let q = rotation(m, &IndexTurn { rotary: letter.into(), angle_deg: deg }).expect("a turn");
    let r = quat_rotate_point(q, Point3::new(p[0], p[1], p[2]));
    [r.x, r.y, r.z].map(|v| (v * 1e9).round() / 1e9 + 0.0)
}

/// A on +X, word 90: the tool leans to -Y, so the side at -Y comes up.
#[test]
fn a_table_turns_the_part_against_the_tool_angle() {
    let m = machine(&rotary("A", "[1, 0, 0]", ""));
    assert_eq!(turned(&m, "A", 90.0, [1.0, -2.0, 0.0]), [1.0, 0.0, 2.0]);
    assert_eq!(turned(&m, "a", -90.0, [1.0, 2.0, 0.0]), [1.0, 0.0, 2.0]);
    assert_eq!(turned(&m, "A", 450.0, [1.0, -2.0, 0.0]), [1.0, 0.0, 2.0], "one turn more is the same place");
    assert_eq!(turned(&m, "A", 180.0, [1.0, 2.0, 3.0]), [1.0, -2.0, -3.0]);
}

#[test]
fn a_reversed_axis_and_a_table_sense_each_turn_the_other_way() {
    let back = machine(&rotary("A", "[-1, 0, 0]", ""));
    assert_eq!(turned(&back, "A", 90.0, [0.0, 2.0, 0.0]), [0.0, 0.0, 2.0]);
    let table = machine(&rotary("A", "[1, 0, 0]", r#", "sign_convention": "table_rh""#));
    assert_eq!(turned(&table, "A", 90.0, [0.0, 2.0, 0.0]), [0.0, 0.0, 2.0]);
    let both = machine(&rotary("A", "[-1, 0, 0]", r#", "sign_convention": "table_rh""#));
    assert_eq!(turned(&both, "A", 90.0, [0.0, -2.0, 0.0]), [0.0, 0.0, 2.0]);
}

#[test]
fn a_b_table_and_a_c_platter_turn_about_their_own_lines() {
    let b = machine(&rotary("B", "[0, 1, 0]", ""));
    assert_eq!(turned(&b, "B", 90.0, [2.0, 1.0, 0.0]), [0.0, 1.0, 2.0]);
    let c = machine(&rotary("C", "[0, 0, 1]", ""));
    assert_eq!(turned(&c, "C", 90.0, [0.0, 2.0, 1.0]), [2.0, 0.0, 1.0]);
}

#[test]
fn a_rotary_that_cannot_hold_the_angle_is_refused_by_name() {
    let why = |m: &Machine, l: &str, deg: f64| {
        rotation(m, &IndexTurn { rotary: l.into(), angle_deg: deg }).expect_err("refused")
    };
    let a = rotary("A", "[1, 0, 0]", r#", "travel": { "min": 0.0, "max": 120.0 }"#);
    let m = machine(&a);
    assert!(rotation(&m, &IndexTurn { rotary: "A".into(), angle_deg: 120.0 }).is_ok());
    assert!(why(&m, "A", -1.0).contains("outside the travel of M, 0 to 120 degrees"));
    assert!(why(&m, "B", 10.0).contains("M states no rotary B"));
    let two = machine(&format!("{a}{}", rotary("C", "[0, 0, 1]", "")));
    assert!(why(&two, "A", 10.0).contains("more than one rotary"));
    let mut head = m.clone();
    for (turns, says) in [(Some(false), "tilts the tool"), (None, "load the machine again")] {
        head.axes.iter_mut().filter(|a| a.rotary).for_each(|a| a.turns_part = turns);
        assert!(why(&head, "A", 10.0).contains(says), "{turns:?}");
    }
}

#[test]
fn an_index_that_is_no_angle_is_invalid() {
    let t = |rotary: &str, angle_deg: f64| IndexTurn { rotary: rotary.into(), angle_deg };
    assert_eq!(invalid(&[]), None);
    assert_eq!(invalid(&[t("A", 90.0)]), None);
    assert!(invalid(&[t("A", f64::NAN)]).is_some());
    assert!(invalid(&[t(" ", 0.0)]).is_some());
    assert!(invalid(&[t("A", 1.0), t("C", 1.0)]).is_some());
    assert_eq!(on_step(44.999_96).to_bits(), 45.0_f64.to_bits());
}
