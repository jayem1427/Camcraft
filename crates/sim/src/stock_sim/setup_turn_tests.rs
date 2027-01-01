//! A move of a turned setup cuts what the turned tool cuts. Provenance: our
//! own tests, each checked against the same cut made in its own frame.

use super::*;
use crate::cl::{ArcPlane, MoveKind};
use crate::geo2d::Point2;
use crate::geometry::{cube, quat_from_euler};

fn p(x: f64, y: f64, z: f64) -> Point3 {
    Point3::new(x, y, z)
}

fn len(v: Point3) -> f64 {
    v.dot(v).sqrt()
}

fn feed(from: Point3, to: Point3) -> Move {
    Move::new(MoveKind::Feed, from, to, Some(300.0))
}

/// A turn of 30 degrees about a line off the origin.
fn turn() -> SetupTurn {
    SetupTurn::new(p(3.0, -4.0, 5.0), quat_from_euler(30f64.to_radians(), 0.0, 0.0)).expect("rigid")
}

#[test]
fn a_straight_move_is_turned_with_its_tool() {
    let m = feed(p(1.0, 2.0, 3.0), p(4.0, 5.0, 6.0));
    let out = turn().moves(&[m], 0.5);
    let [t] = out.as_slice() else { panic!("one move: {out:?}") };
    let (s, c) = 30f64.to_radians().sin_cos();
    let want = |q: Point3| p(q.x + 3.0, c * q.y - s * q.z - 4.0, s * q.y + c * q.z + 5.0);
    assert!(len(t.from - want(m.from)) < 1e-9 && len(t.to - want(m.to)) < 1e-9);
    let a = t.axis.expect("the tool's axis");
    assert!(a[0].abs() < 1e-12 && (a[1] + s).abs() < 1e-12 && (a[2] - c).abs() < 1e-12, "{a:?}");
    assert_eq!((t.kind, t.feed), (m.kind, m.feed));
}

#[test]
fn an_arc_becomes_chords_on_the_turned_circle() {
    for plane in [ArcPlane::Xy, ArcPlane::Xz] {
        let (from, to) = match plane {
            ArcPlane::Xy => (p(10.0, 0.0, 2.0), p(-10.0, 0.0, 2.0)),
            _ => (p(10.0, 2.0, 0.0), p(-10.0, 2.0, 0.0)),
        };
        let m = feed(from, to).with_arc_in(Point2::new(0.0, 0.0), true, plane);
        let out = turn().moves(&[m], 0.5);
        assert!(out.len() > 8 && out.iter().all(|t| t.arc.is_none()), "{} chords", out.len());
        let center = turn().moves(&[feed(if plane == ArcPlane::Xy { p(0.0, 0.0, 2.0) } else { p(0.0, 2.0, 0.0) }, from)], 0.5)[0].from;
        assert!(out.iter().all(|t| (len(t.to - center) - 10.0).abs() < 1e-6));
        assert!(out.windows(2).all(|w| w[0].to == w[1].from), "one path");
    }
}

#[test]
fn a_turn_that_is_not_rigid_is_refused() {
    assert!(SetupTurn::new(Point3::ZERO, [0.0, 0.0, 0.0, 2.0]).is_err());
    assert!(SetupTurn::new(p(f64::NAN, 0.0, 0.0), [0.0, 0.0, 0.0, 1.0]).is_err());
}

/// A block turned over: a slot cut from above in the second setup stands at
/// the bottom of the block of the first, whole and part way.
#[test]
fn the_playback_cuts_a_turned_setup_into_the_block_of_the_first() {
    use crate::play::{FieldPlay, PlayInputs, PlayOpPlan};
    let op = |name: &str, turn| PlayOpPlan {
        name: name.into(),
        moves: vec![feed(p(-5.0, 10.0, 8.0), p(25.0, 10.0, 8.0))],
        radius: 2.0,
        ball: false,
        cone: None,
        corner: None,
        drill: false,
        rotary: None,
        lathe: None,
        undercut: None,
        turn,
    };
    // Half a turn about X: (x, y, z) in the second setup is (x, 20 - y, 10 - z) in the first.
    let over = SetupTurn::new(p(0.0, 20.0, 10.0), [1.0, 0.0, 0.0, 0.0]).expect("rigid");
    let inputs = PlayInputs {
        stock_facets: cube(Point3::ZERO, p(20.0, 20.0, 10.0)).facets.to_vec(),
        ops: vec![op("Top", None), op("Bottom", Some(over))],
        cell: 0.5,
        part: None,
        tol: Ok(super::super::DEV_TOL),
        rest: Vec::new(),
        clock: || std::time::Duration::ZERO,
    };
    let mut play = FieldPlay::from_seed(inputs).expect("playback");
    let (top, bottom, late) = (p(5.0, 10.0, 9.0), p(5.0, 10.0, 1.0), p(18.0, 10.0, 1.0));
    let solid = |play: &FieldPlay, q| play.view().stock.distance(q) < 0.0;
    play.seek(1).expect("cut");
    assert!(!solid(&play, top) && solid(&play, bottom), "the first setup is cut, the second is not");
    play.seek_to(1, 0.6).expect("part way");
    assert!(!solid(&play, bottom) && solid(&play, late), "the tool is on its way along the bottom");
    play.seek(2).expect("cut");
    assert!(!solid(&play, top) && !solid(&play, bottom) && !solid(&play, late));
    assert!(solid(&play, p(5.0, 10.0, 5.0)) && solid(&play, p(5.0, 3.0, 1.0)), "the metal beside the slots stands");
}
