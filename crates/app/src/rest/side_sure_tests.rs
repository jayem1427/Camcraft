//! Pins of the sure grid that a cut from the side opens: a slot through a bar
//! shows from above where the cuts at the earlier angles surely took the metal.

use crate::cl::{Move, MoveKind};
use crate::geometry::Point3;
use crate::rest::stock_state::Source;
use crate::rest::{Ahead, PriorPlan};
use crate::stock_sim::carry::Held;
use crate::stock_sim::{Body, CarriedStock, CarryTurn, Dexel};

/// A quarter turn about X, and the other way.
const TO_SIDE: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];
const BACK: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]];

/// A flat mill of radius 2 along `from`..`to`.
fn cut(from: [f64; 3], to: [f64; 3]) -> Ahead {
    let p = |[x, y, z]: [f64; 3]| Point3::new(x, y, z);
    Ahead {
        name: "side".into(), kind: crate::operation::OpType::Contour, path: 1, radius: 2.0, lift: 0.0, ball: false, cone: None, drill: false,
        flat_bottom: true, corner: None, tip: None, nose: None, band: 0.0, leave: 0.0, cut: true, step: true, suppressed: false,
        moves: vec![Move::new(MoveKind::Feed, p(from), p(to), None)], setup: None,
    }
}

/// A 20 x 10 x 10 bar about the X axis, cut on its side (the cut of `ops`, in
/// that setup) and turned back.
fn turned_back(ops: Vec<Ahead>) -> PriorPlan {
    let dex = Dexel::block(0.0, -5.0, 20.0, 5.0, 5.0, 0.5).expect("block");
    let turn = |m| CarryTurn::from_matrix(m, [0.0; 3]).expect("a quarter turn");
    PriorPlan {
        source: Source::Batch(Box::new(Held::Carried(CarriedStock::Column(Body::on_floor(dex, -5.0))))),
        upright: None, ahead: Vec::new(), carried: vec![(turn(TO_SIDE), ops), (turn(BACK), Vec::new())],
        box_xy: None, entry_top: Some(5.0), carried_grid: None, entered: None, over: None, past: None,
        copies: Vec::new(), kept: Vec::new(), plate: None, top: None, in_folder: false,
    }
}

fn top(plan: &PriorPlan, x: f64, y: f64) -> f64 {
    let dex = plan.carried_sure().expect("a grid");
    dex.top_at(dex.col(crate::geo2d::Point2::new(x, y)).expect("in the grid"))
}

/// On its side the bar is cut at Y -4 or +4 (one of them is its top when it is
/// turned back), all the way through.
#[test]
fn a_cut_through_from_the_side_lowers_the_top() {
    let side = |y: f64| turned_back(vec![cut([8.0, y, -6.0], [12.0, y, -6.0])]);
    let tops = [-4.0, 4.0].map(|y| top(&side(y), 10.0, 0.0));
    assert!(tops.contains(&5.0), "one of them is the underside: {tops:?}");
    let low = tops[0].min(tops[1]);
    assert!((2.0..=2.5).contains(&low), "the floor of the cut is at Z2, and a cell at most over it: {low}");
    let y = if tops[0] < 5.0 { -4.0 } else { 4.0 };
    assert_eq!(top(&side(y), 4.0, 0.0), 5.0, "beside the cut the bar is whole");
}

/// The cut stops in the middle of the bar: the far half stands.
#[test]
fn a_cut_from_the_side_opens_only_what_it_reached() {
    let half = |y: f64| {
        let plan = turned_back(vec![cut([8.0, y, 0.0], [12.0, y, 0.0])]);
        [-3.0, 3.0].map(|at| top(&plan, 10.0, at))
    };
    let mut seen = [half(-4.0), half(4.0)].concat();
    seen.sort_by(f64::total_cmp);
    assert!(seen[0] <= 2.5 && seen[1..] == [5.0; 3], "{seen:?}");
}

/// What no cut surely took stands: a wall thinner than a cell between two cuts.
#[test]
fn a_thin_wall_between_two_cuts_stands() {
    let plan = |gap: f64| {
        turned_back(vec![
            cut([8.0, 4.0, -6.0], [8.0, -4.0, -6.0]),
            cut([12.0 + gap, 4.0, -6.0], [12.0 + gap, -4.0, -6.0]),
        ])
    };
    assert_eq!(top(&plan(0.1), 10.05, 0.0), 5.0, "the wall stands");
    assert!(top(&plan(-1.0), 9.6, 0.0) < 5.0, "no wall");
}

/// The corner of the bar that a cut at 45 degrees took is open from above, to
/// two cells over the slanted face.
#[test]
fn a_cut_at_an_eighth_turn_opens_the_corner() {
    let (s, c) = 45_f64.to_radians().sin_cos();
    let eighth = [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]];
    let back = [[1.0, 0.0, 0.0], [0.0, c, s], [0.0, -s, c]];
    // On its edge the bar stands 7.07 high: cut it down to 5 over its whole length.
    let flat = vec![cut([-3.0, 0.0, 5.0], [23.0, 0.0, 5.0])];
    let mut plan = turned_back(flat);
    let turn = |m| CarryTurn::from_matrix(m, [0.0; 3]).expect("a tilt");
    plan.carried = vec![(turn(eighth), std::mem::take(&mut plan.carried[0].1)), (turn(back), Vec::new())];
    let slant = |y: f64| 5.0 * 2_f64.sqrt() - y;
    let tops = [4.2, 4.7].map(|y| [top(&plan, 10.0, y), top(&plan, 10.0, -y)]);
    for (y, t) in [4.2, 4.7].into_iter().zip(tops) {
        let low = t[0].min(t[1]);
        assert!(low < 5.0 && low <= slant(y) + 1.0 && low >= slant(y) - 0.5, "at Y{y}: {low}, and the face is at {}", slant(y));
        assert!(t.contains(&5.0), "only one corner was cut: {t:?}");
    }
    assert_eq!(top(&plan, 10.0, 0.0), 5.0);
}
