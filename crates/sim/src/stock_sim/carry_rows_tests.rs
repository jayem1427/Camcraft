//! An exact read on several threads is the read on one, bit for bit, and a
//! refusal is the same refusal. Provenance: our own tests.

use super::super::carried::CarriedStock;
use super::super::carry::Body;
use super::super::carry_side::CarryTurn;
use super::super::cut::SimOp;
use super::super::dexel::Dexel;
use super::{read_rows, THREADS};
use crate::cl::{Move, MoveKind};
use crate::geometry::Point3;

fn on<T>(threads: usize, read: impl FnOnce() -> T) -> T {
    THREADS.with(|t| t.set(threads));
    let out = read();
    THREADS.with(|t| t.set(0));
    out
}

#[test]
fn a_turned_body_is_the_same_on_one_thread_and_on_four() {
    let block = Body::on_floor(Dexel::block(0.0, 0.0, 30.0, 20.0, 10.0, 0.5).expect("block"), 0.0);
    let mut body = CarriedStock::Column(block);
    let at = |x: f64, y: f64, z: f64| Point3::new(x, y, z);
    let moves = [
        Move::new(MoveKind::Feed, at(-5.0, 6.0, 7.0), at(35.0, 6.0, 7.0), Some(300.0)),
        Move::new(MoveKind::Feed, at(12.0, -5.0, 4.0), at(12.0, 25.0, 6.0), Some(300.0)),
    ];
    body.simulate(&[SimOp { moves: &moves, radius: 3.0, ball: false, cone: None, corner: Some(1.0) }]).expect("cut");
    let (s, c) = 40f64.to_radians().sin_cos();
    let turn = CarryTurn::from_matrix([[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]], [1.0, 2.0, 3.0]).expect("turn");
    let read = |n| match on(n, || body.clone().carry_through(&turn).expect("carried")) {
        CarriedStock::Column(b) => b,
        CarriedStock::Field(_) => panic!("a block stays in columns"),
    };
    let (one, four) = (read(1), read(4));
    assert!(one.dex.cells() > 1000);
    for k in 0..one.dex.cells() {
        assert_eq!(one.dex.top_at(k).to_bits(), four.dex.top_at(k).to_bits(), "top of column {k}");
        assert_eq!(one.floor_at(k).to_bits(), four.floor_at(k).to_bits(), "floor of column {k}");
    }
}

#[test]
fn the_first_refused_row_answers_on_any_count_of_threads() {
    let row = |iy: usize| if iy % 7 == 5 { Err(format!("row {iy}")) } else { Ok((vec![iy as f64], vec![0.0])) };
    for n in [1, 3, 4] {
        assert_eq!(on(n, || read_rows(40, 40, row)).expect_err("refused"), "row 5", "{n} threads");
        let rows = on(n, || read_rows(5, 5, row)).expect("rows");
        assert_eq!(rows.iter().map(|r| r.0[0]).collect::<Vec<_>>(), [0.0, 1.0, 2.0, 3.0, 4.0]);
    }
}

#[test]
fn a_column_hull_is_the_same_on_one_thread_and_on_four() {
    let mut dex = Dexel::block(0.0, 0.0, 30.0, 20.0, 10.0, 0.25).expect("block");
    dex.cut_ball(Point3::new(4.0, 5.0, 6.0), Point3::new(24.0, 14.0, 4.0), 3.0);
    let body = Body::on_floor(dex, 0.0);
    let (s, c) = 40f64.to_radians().sin_cos();
    let turn = super::super::carry_tilt::TiltTurn::from_matrix([[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]], [1.0, 2.0, 3.0]).expect("turn");
    let (one, four) = (on(1, || body.column_tilted(&turn)).expect("hull"), on(4, || body.column_tilted(&turn)).expect("hull"));
    assert!(one.dex.cells() > 5000 && one.dex.cells() == four.dex.cells());
    for k in 0..one.dex.cells() {
        assert_eq!(one.dex.top_at(k).to_bits(), four.dex.top_at(k).to_bits(), "top of column {k}");
        assert_eq!(one.floor_at(k).to_bits(), four.floor_at(k).to_bits(), "floor of column {k}");
    }
}
