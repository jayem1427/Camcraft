//! The entry ramp's speed changes stand in air, on their moves.

use super::*;

const TOP: f64 = 7.0;

fn arc(from: Point3, to: Point3, c: Point2) -> Move {
    Move::new(MoveKind::Feed, from, to, Some(800.0)).with_arc(c, true)
}

/// Rapids to the entry, `half` half turns of a 3 mm helix down to Z0, one cut.
fn helix(half: i32) -> Vec<Move> {
    let (a, b, c) = ((0.0, 0.0), (6.0, 0.0), Point2::new(3.0, 0.0));
    let p = |(x, y): (f64, f64), z| Point3::new(x, y, z);
    let mut out = vec![Move::new(MoveKind::Rapid, p(a, 30.0), p(a, TOP), None)];
    for i in 0..half {
        let z = |i: i32| TOP * (1.0 - f64::from(i) / f64::from(half));
        let (s, e) = if i % 2 == 0 { (a, b) } else { (b, a) };
        out.push(arc(p(s, z(i)), p(e, z(i + 1)), c));
    }
    let end = out[out.len() - 1].to;
    out.push(Move::new(MoveKind::Feed, end, Point3::new(9.0, 4.0, 0.0), Some(2000.0)));
    out
}

fn run(moves: Vec<Move>) -> Result<Toolpath, GenError> {
    split(Toolpath::new(moves), 12_000.0, 300.0)
}

#[test]
fn the_speed_changes_above_the_entry_and_not_on_the_floor() {
    let t = run(helix(8)).expect("split");
    assert!(crate::cl::spindle_changes_sane(&t.spindle, &t.moves));
    let [down, up] = t.spindle.as_slice() else { panic!("two changes: {:?}", t.spindle) };
    assert_eq!((down.rpm, up.rpm), (Some(12_000.0), None));
    assert!((down.from.z - 30.0).abs() < 1e-9, "before the rapid: {:?}", down.from);
    assert!((up.from.z - TOP).abs() < 1e-9 && (up.from.x - 3.0).abs() < 1e-9, "at the top, on the axis: {:?}", up.from);
    assert!(t.moves.windows(2).all(|w| w[0].to == w[1].from), "one unbroken path");
    let cut = t.moves[t.moves.len() - 1];
    assert_eq!(cut, helix(8)[9], "the cut after the helix is not changed");
}

#[test]
fn the_tool_goes_to_the_axis_only_over_the_last_turns_ramp() {
    let t = run(helix(8)).expect("split");
    let last_turn = TOP * 2.0 / 8.0;
    let sideways = t.moves.iter().filter(|m| m.arc.is_none() && (m.to.x - m.from.x).abs() > 1e-9 && m.feed == Some(300.0));
    let z: Vec<f64> = sideways.map(|m| m.from.z).collect();
    assert_eq!(z.len(), 2);
    assert!(z.iter().all(|z| *z >= last_turn + FLOOR_CLEAR - 1e-9), "{z:?} over {last_turn}");
}

#[test]
fn a_helix_that_the_tool_leaves_by_a_rapid_gets_no_lift() {
    let mut m = helix(8);
    let end = m.pop().expect("cut").from;
    m.push(Move::new(MoveKind::Rapid, end, Point3::new(end.x, end.y, 30.0), None));
    m.push(Move::new(MoveKind::Rapid, m[m.len() - 1].to, Point3::new(50.0, 0.0, 30.0), None));
    let t = run(m.clone()).expect("split");
    assert_eq!(t.moves, m);
    assert!((t.spindle[1].from.z - 30.0).abs() < 1e-9);
}

#[test]
fn two_entries_in_a_row_keep_the_changes_in_order() {
    let mut m = helix(4);
    let end = m.pop().expect("cut").from;
    let over = Point3::new(end.x, end.y, 30.0);
    m.push(Move::new(MoveKind::Rapid, end, over, None));
    m.push(Move::new(MoveKind::Rapid, over, Point3::new(0.0, 0.0, 30.0), None));
    let second = helix(4);
    m.retain(|m| m.from != m.to);
    m.extend(second);
    let t = run(m).expect("split");
    assert!(crate::cl::spindle_changes_sane(&t.spindle, &t.moves), "{:?}", t.spindle);
    assert_eq!(t.spindle.last().map(|c| c.rpm), Some(None), "the last cut runs at the operation's speed");
}

#[test]
fn an_entry_that_cannot_be_done_is_refused_by_name() {
    let ramp = vec![helix(2)[0], Move::new(MoveKind::Feed, Point3::new(0.0, 0.0, TOP), Point3::new(9.0, 0.0, 0.0), Some(300.0))];
    let from_the_cut = helix(4)[1..].to_vec();
    for (moves, why) in [(ramp, "straight ramp"), (from_the_cut, "does not start from a rapid")] {
        let e = run(moves).expect_err("refused").to_string();
        assert!(e.contains(why) && e.contains("ramp rpm"), "{e}");
    }
}

#[test]
fn a_path_without_a_ramp_keeps_its_moves_and_says_so() {
    let m = vec![Move::new(MoveKind::Rapid, Point3::new(0.0, 0.0, 30.0), Point3::new(0.0, 0.0, 2.0), None), helix(2)[3]];
    let t = run(m.clone()).expect("a note, not a refusal");
    assert_eq!((t.moves, t.spindle.len()), (m, 0));
    assert!(t.notes.iter().any(|n| n.contains("not used")));
}

#[test]
fn a_micro_lift_over_the_cut_floor_is_no_ramp() {
    let mut m = helix(4);
    let glide = |a: (f64, f64), b: (f64, f64)| Move::new(MoveKind::Feed, Point3::new(a.0, 4.0, a.1), Point3::new(b.0, 4.0, b.1), Some(2000.0));
    m.extend([glide((9.0, 0.0), (10.0, 0.3)), glide((10.0, 0.3), (11.0, 0.0))]);
    assert_eq!(run(m.clone()).expect("no ramp").spindle.len(), 2);
    m.push(glide((11.0, 0.0), (20.0, -1.0)));
    assert!(run(m).is_err(), "a straight ramp to a new depth");
}
