//! The drawing tools as a user meets them: snap, draw, size, trim, round.

use camcraft_sketcher::*;
use camcraft_sketcher::math::*;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn at(ed: &Editor, x: f64, y: f64) -> Snap {
    snap(ed.sketch(), &Reference::default(), v(x, y), 0.5, None, None)
}

fn rect(w: f64, h: f64) -> (Editor, [usize; 4]) {
    let mut ed = Editor::new(Sketch::new());
    let (a, b) = (at(&ed, 0.0, 0.0), at(&ed, w, h));
    let lines = ed.edit(|sk| rectangle(sk, &a, &b, false)).unwrap();
    (ed, lines)
}

fn size(ed: &mut Editor, picks: &[Ent], text: Vec2, value: f64) -> Result<(), String> {
    ed.edit(|sk| {
        let mut kind = dimension(sk, picks, text).ok_or("no size")?;
        kind.set_value(angle_of(&kind, value));
        sk.add_constraint(kind, None).map(|_| ()).map_err(|e| e.to_string())
    })
}

fn corners(ed: &Editor) -> (Vec2, Vec2) {
    ed.sketch().bounds().unwrap()
}

#[test]
fn a_rectangle_from_the_origin_follows_its_two_sizes() {
    let (mut ed, l) = rect(31.0, 17.0);
    assert_eq!(ed.report().dof, 2);
    size(&mut ed, &[Ent::Curve(l[0])], v(15.0, -5.0), 50.0).unwrap();
    size(&mut ed, &[Ent::Curve(l[1])], v(40.0, 8.0), 25.0).unwrap();
    assert!(ed.report().fully_constrained());
    let (lo, hi) = corners(&ed);
    assert!(lo.dist(v(0.0, 0.0)) < 1e-6 && hi.dist(v(50.0, 25.0)) < 1e-6, "{lo:?} {hi:?}");
    let too_many = size(&mut ed, &[Ent::Curve(l[2])], v(15.0, 30.0), 50.0).unwrap_err();
    assert!(too_many.contains("already set"), "{too_many}");
    let wrong = size(&mut ed, &[Ent::Curve(l[2])], v(15.0, 30.0), 60.0).unwrap_err();
    assert!(wrong.contains("does not fit"), "{wrong}");
    assert_eq!(corners(&ed), (lo, hi), "a refused size changes nothing");
}

#[test]
fn a_centred_rectangle_grows_about_its_centre() {
    let mut ed = Editor::new(Sketch::new());
    let (a, b) = (at(&ed, 0.0, 0.0), at(&ed, 10.0, 6.0));
    let l = ed.edit(|sk| rectangle(sk, &a, &b, true)).unwrap();
    size(&mut ed, &[Ent::Curve(l[0])], v(0.0, -9.0), 40.0).unwrap();
    let (lo, hi) = corners(&ed);
    assert!((lo.x + 20.0).abs() < 1e-6 && (hi.x - 20.0).abs() < 1e-6, "{lo:?} {hi:?}");
    assert_eq!(cuts(ed.sketch()).len(), 4, "the diagonal is not cut");
}

#[test]
fn lines_join_by_snapping_and_a_level_line_stays_level() {
    let mut ed = Editor::new(Sketch::new());
    let (a, b) = (at(&ed, 5.0, 5.0), at(&ed, 30.0, 5.0));
    ed.edit(|sk| line(sk, &a, &b, true)).unwrap();
    let end = at(&ed, 30.1, 5.1);
    assert_eq!(end.kind, SnapKind::Point);
    assert!(ed.sketch().constraints.iter().any(|c| matches!(c.kind, ConstraintKind::Horizontal { .. })), "the line is held level");
    let c = at(&ed, 30.0, 20.0);
    ed.edit(|sk| line(sk, &end, &c, true)).unwrap();
    assert_eq!(ed.sketch().points.len(), 4, "the lines share their corner");
}

#[test]
fn a_fillet_keeps_the_sizes_to_the_sharp_corner() {
    let (mut ed, l) = rect(40.0, 20.0);
    size(&mut ed, &[Ent::Curve(l[0])], v(15.0, -5.0), 40.0).unwrap();
    size(&mut ed, &[Ent::Curve(l[1])], v(50.0, 8.0), 20.0).unwrap();
    let corner = at(&ed, 40.0, 20.0).point.unwrap();
    let arc = ed.edit(|sk| fillet(sk, corner, 5.0)).unwrap();
    assert!(ed.report().fully_constrained(), "dof {}", ed.report().dof);
    assert!((ed.sketch().radius(arc).unwrap() - 5.0).abs() < 1e-6);
    let (_, hi) = corners(&ed);
    assert!((hi.x - 40.0).abs() < 1e-6 && (hi.y - 20.0).abs() < 1e-6);
    let too_big = at(&ed, 0.0, 20.0).point.unwrap();
    assert!(ed.edit(|sk| fillet(sk, too_big, 30.0)).unwrap_err().contains("does not fit"));
    // The four sharp corners in turn.
    for (x, y) in [(0.0, 20.0), (0.0, 0.0), (40.0, 0.0)] {
        let p = at(&ed, x, y).point.unwrap();
        ed.edit(|sk| fillet(sk, p, 3.0)).unwrap();
    }
    assert_eq!(cuts(ed.sketch()).len(), 8);
    assert!(ed.report().fully_constrained(), "dof {}", ed.report().dof);
}

#[test]
fn trim_takes_the_piece_between_two_cuts() {
    let (mut ed, l) = rect(40.0, 20.0);
    // A circle on the top edge: take the edge inside it, then its lower half.
    let (c, rim) = (snap(ed.sketch(), &Reference::default(), v(20.0, 20.0), 0.5, None, None), at(&ed, 25.0, 21.0));
    assert_eq!(c.kind, SnapKind::Middle);
    let round = ed.edit(|sk| circle(sk, &c, &rim)).unwrap();
    let r = ed.sketch().radius(round).unwrap();
    ed.edit(|sk| trim(sk, l[2], v(20.0, 20.0))).unwrap();
    assert_eq!(cuts(ed.sketch()).len(), 6, "the edge is two lines now");
    let round = ed.sketch().curve_index("c1").unwrap();
    ed.edit(|sk| trim(sk, round, v(20.0, 20.0 - r))).unwrap();
    let (_, hi) = corners(&ed);
    assert!((hi.y - 20.0 - r).abs() < 0.05, "the upper half stays: {hi:?}");
    assert!(solidcraft_loose(&ed), "the outline is closed");
    assert!(ed.undo() && ed.undo());
    assert_eq!(cuts(ed.sketch()).len(), 5);
}

/// Does each cut curve's end meet another's?
fn solidcraft_loose(ed: &Editor) -> bool {
    let ends: Vec<Vec2> = cuts(ed.sketch())
        .iter()
        .filter(|c| !c.shape.is_full())
        .flat_map(|c| {
            let (a, b) = c.shape.range();
            [c.shape.point(a), c.shape.point(b)]
        })
        .collect();
    ends.iter().enumerate().all(|(i, a)| ends.iter().enumerate().filter(|(j, b)| i != *j && a.dist(**b) < 1e-4).count() == 1)
}

#[test]
fn trim_cuts_a_line_back_to_what_crosses_it() {
    let mut ed = Editor::new(Sketch::new());
    for (a, b) in [((0.0, 10.0), (30.0, 10.0)), ((20.0, 3.0), (20.0, 25.0))] {
        let (a, b) = (at(&ed, a.0, a.1), at(&ed, b.0, b.1));
        ed.edit(|sk| line(sk, &a, &b, true)).unwrap();
    }
    ed.edit(|sk| trim(sk, 0, v(28.0, 10.0))).unwrap();
    let Shape::Line { a, b } = ed.sketch().shape(0).unwrap() else { panic!() };
    assert!(a.dist(v(0.0, 10.0)) < 1e-6 && b.dist(v(20.0, 10.0)) < 1e-6);
    // The end stays on the line that cut it.
    let from = v(20.0, 15.0);
    ed.begin_drag();
    ed.drag(Ent::Curve(1), from, v(25.0, 15.0));
    ed.end_drag();
    let Shape::Line { b, .. } = ed.sketch().shape(0).unwrap() else { panic!() };
    assert!((b.x - 25.0).abs() < 1e-3, "{b:?}");
}

#[test]
fn an_offset_follows_its_source_and_its_own_size() {
    let (mut ed, l) = rect(40.0, 20.0);
    size(&mut ed, &[Ent::Curve(l[0])], v(15.0, -5.0), 40.0).unwrap();
    let out = offset_side(ed.sketch(), l[0], v(20.0, -3.0)).unwrap();
    assert!((out.abs() - 3.0).abs() < 1e-9);
    ed.edit(|sk| offset(sk, l[0], out)).unwrap();
    let (lo, hi) = corners(&ed);
    assert!(lo.dist(v(-3.0, -3.0)) < 1e-6 && hi.dist(v(43.0, 23.0)) < 1e-6, "{lo:?} {hi:?}");
    // The source grows, and the offset with it.
    let set = |ed: &mut Editor, want: fn(&ConstraintKind) -> bool, value: f64| {
        ed.edit(|sk| {
            sk.constraints.iter_mut().find(|c| want(&c.kind)).unwrap().kind.set_value(value);
            Ok(())
        })
    };
    set(&mut ed, |k| matches!(k, ConstraintKind::Length { .. }), 60.0).unwrap();
    assert!((corners(&ed).1.x - 63.0).abs() < 1e-6, "{:?}", corners(&ed));
    set(&mut ed, |k| matches!(k, ConstraintKind::OffsetDistance { .. }), 5.0).unwrap();
    assert!((corners(&ed).1.x - 65.0).abs() < 1e-6, "{:?}", corners(&ed));
    let inside = offset_side(ed.sketch(), l[0], v(20.0, 1.0)).unwrap();
    assert!(ed.edit(|sk| offset(sk, l[0], inside * 15.0)).unwrap_err().contains("larger than"));
}

#[test]
fn arcs_slots_and_constraints_hold() {
    let mut ed = Editor::new(Sketch::new());
    let (a, b) = (at(&ed, 0.0, 0.0), at(&ed, 30.0, 0.0));
    let s = ed.edit(|sk| slot(sk, &a, &b, 8.0)).unwrap();
    assert!(solidcraft_loose(&ed));
    size(&mut ed, &[Ent::Curve(s[2])], v(40.0, 0.0), 6.0).unwrap();
    let (lo, hi) = corners(&ed);
    assert!((lo.x + 6.0).abs() < 1e-6 && (hi.y - 6.0).abs() < 1e-6, "{lo:?} {hi:?}");
    let (a, b) = (at(&ed, 50.0, 0.0), at(&ed, 70.0, 3.0));
    let l = ed.edit(|sk| line(sk, &a, &b, false)).unwrap().0;
    let (a, b) = (at(&ed, 50.0, 20.0), at(&ed, 75.0, 12.0));
    let m = ed.edit(|sk| line(sk, &a, &b, false)).unwrap().0;
    ed.edit(|sk| relate(sk, Relation::Parallel, &[Ent::Curve(l), Ent::Curve(m)])).unwrap();
    let dir = |ed: &Editor, i| if let Some(Shape::Line { a, b }) = ed.sketch().shape(i) { (b - a).normalized().unwrap() } else { panic!() };
    assert!(dir(&ed, l).cross(dir(&ed, m)).abs() < 1e-7);
    assert!(ed.edit(|sk| relate(sk, Relation::Tangent, &[Ent::Curve(l)])).unwrap_err().contains("pick a line and an arc"));
    let (a, b) = (at(&ed, 50.0, 40.0), at(&ed, 70.0, 40.0));
    let arc = ed.edit(|sk| arc_three(sk, &a, &b, v(60.0, 45.0))).unwrap();
    assert!((corners(&ed).1.y - 45.0).abs() < 1e-3);
    assert!(ed.sketch().radius(arc).unwrap() > 10.0);
}

#[test]
fn an_angle_is_measured_on_the_side_of_its_text() {
    let mut ed = Editor::new(Sketch::new());
    let o = at(&ed, 0.0, 0.0);
    let (a, b) = (at(&ed, 30.0, 0.0), at(&ed, 20.0, 20.0));
    let l = ed.edit(|sk| line(sk, &o, &a, true)).unwrap().0;
    let m = ed.edit(|sk| line(sk, &o, &b, false)).unwrap().0;
    let picks = [Ent::Curve(l), Ent::Curve(m)];
    let inside = dimension(ed.sketch(), &picks, v(20.0, 5.0)).unwrap();
    assert!((value_of(&inside).unwrap() - 45.0).abs() < 1e-6);
    let beside = dimension(ed.sketch(), &picks, v(-5.0, 20.0)).unwrap();
    assert!((value_of(&beside).unwrap() - 135.0).abs() < 1e-6);
    size(&mut ed, &picks, v(20.0, 5.0), 30.0).unwrap();
    let Some(Shape::Line { b, .. }) = ed.sketch().shape(m) else { panic!() };
    assert!((b.angle().to_degrees() - 30.0).abs() < 1e-6);
}

#[test]
fn a_part_edge_is_copied_once_and_stays_put() {
    let edge = Shape::Round { c: v(12.0, 8.0), r: 4.0, start: 0.0, sweep: std::f64::consts::TAU };
    let part = Reference { edges: vec![edge, Shape::Line { a: v(0.0, 0.0), b: v(50.0, 0.0) }] };
    let mut ed = Editor::new(Sketch::new());
    assert_eq!(snap(ed.sketch(), &part, v(12.1, 8.1), 0.5, None, None).kind, SnapKind::PartCentre);
    assert_eq!(snap(ed.sketch(), &part, v(49.8, 0.2), 0.5, None, None).at, v(50.0, 0.0));
    let c = ed.edit(|sk| copy_edge(sk, &edge)).unwrap();
    assert!(ed.edit(|sk| copy_edge(sk, &edge)).is_err());
    ed.begin_drag();
    ed.drag(Ent::Curve(c), v(16.0, 8.0), v(20.0, 8.0));
    ed.end_drag();
    assert_eq!(ed.sketch().radius(c), Some(4.0));
    assert!(ed.report().fully_constrained());
}

#[test]
fn a_sketch_reads_back_as_it_was_written() {
    let (mut ed, l) = rect(40.0, 20.0);
    size(&mut ed, &[Ent::Curve(l[0])], v(15.0, -5.0), 40.0).unwrap();
    let text = serde_json::to_string(ed.sketch()).unwrap();
    let back: Sketch = serde_json::from_str(&text).unwrap();
    assert_eq!(&back, ed.sketch());
}
