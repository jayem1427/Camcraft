//! A size that changes moves what it names; the rest stays where it was drawn,
//! with no other size in the sketch to hold it.

use camcraft_sketcher::*;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn at(ed: &Editor, x: f64, y: f64) -> Snap {
    snap(ed.sketch(), &Reference::default(), v(x, y), 1e-3, None, None)
}

fn plate() -> (Editor, [usize; 4]) {
    let mut ed = Editor::new(Sketch::new());
    let (a, b) = (at(&ed, -30.0, -20.0), at(&ed, 10.0, 5.0));
    let lines = ed.edit(|sk| rectangle(sk, &a, &b, false)).unwrap();
    (ed, lines)
}

/// Round the corner at a place; the id of the radius.
fn round(ed: &mut Editor, x: f64, y: f64, radius: f64) -> String {
    let p = at(ed, x, y).point.unwrap();
    ed.edit(|sk| fillet(sk, p, radius)).unwrap();
    last_size(ed)
}

fn last_size(ed: &Editor) -> String {
    ed.sketch().constraints.iter().rfind(|c| c.kind.is_dimension()).unwrap().id.clone()
}

fn size(ed: &mut Editor, picks: &[Ent], value: f64) -> String {
    ed.edit(|sk| {
        let mut kind = dimension(sk, picks, v(100.0, 100.0)).ok_or("no size")?;
        kind.set_value(value);
        sk.add_constraint(kind, None).map(|_| ()).map_err(|e| e.to_string())
    })
    .unwrap();
    last_size(ed)
}

#[track_caller]
fn outline(ed: &Editor, lo: (f64, f64), hi: (f64, f64)) {
    let (a, b) = ed.sketch().bounds().unwrap();
    for (got, want) in [(a.x, lo.0), (a.y, lo.1), (b.x, hi.0), (b.y, hi.1)] {
        assert!((got - want).abs() < 1e-6, "{a:?} {b:?}");
    }
}

fn radius(ed: &Editor, c: usize) -> f64 {
    let Some(Shape::Round { r, .. }) = ed.sketch().shape(c) else { panic!("curve {c} is not round") };
    r
}

#[test]
fn a_new_corner_radius_leaves_the_outline_as_it_was_drawn() {
    let (mut ed, _) = plate();
    let first = round(&mut ed, 10.0, 5.0, 4.0);
    for r in [7.0, 7.5, 2.0, 24.0, 4.0] {
        ed.set_size(&first, r).unwrap();
        outline(&ed, (-30.0, -20.0), (10.0, 5.0));
        assert!((radius(&ed, 4) - r).abs() < 1e-9);
    }
    // The other corners too, and the ones beside them stay.
    for (i, (x, y)) in [(-30.0, -20.0), (10.0, -20.0), (-30.0, 5.0)].into_iter().enumerate() {
        let id = round(&mut ed, x, y, 3.0);
        ed.set_size(&id, 6.0).unwrap();
        outline(&ed, (-30.0, -20.0), (10.0, 5.0));
        assert!((radius(&ed, 4) - 4.0).abs() < 1e-9 && (radius(&ed, 5 + i) - 6.0).abs() < 1e-9);
    }
}

#[test]
fn equal_corners_change_together_and_the_outline_stays() {
    let (mut ed, _) = plate();
    let id = round(&mut ed, 10.0, 5.0, 4.0);
    let p = at(&ed, -30.0, -20.0).point.unwrap();
    ed.edit(|sk| {
        let arc = fillet(sk, p, 4.0)?;
        let own = sk.constraints.len() - 1;
        sk.constraints.remove(own);
        sk.add_constraint(ConstraintKind::Equal { a: 4, b: arc }, None).map(|_| ()).map_err(|e| e.to_string())
    })
    .unwrap();
    ed.set_size(&id, 7.0).unwrap();
    outline(&ed, (-30.0, -20.0), (10.0, 5.0));
    assert!((radius(&ed, 5) - 7.0).abs() < 1e-9);
}

#[test]
fn a_radius_that_needs_more_than_a_line_is_refused() {
    let (mut ed, _) = plate();
    let id = round(&mut ed, 10.0, 5.0, 4.0);
    let why = ed.set_size(&id, 26.0).unwrap_err();
    assert!(why.contains("does not fit its corner"), "{why}");
    outline(&ed, (-30.0, -20.0), (10.0, 5.0));
    assert!((radius(&ed, 4) - 4.0).abs() < 1e-9);
}

#[test]
fn a_new_width_keeps_the_side_it_is_measured_from() {
    let (mut ed, l) = plate();
    round(&mut ed, 10.0, 5.0, 4.0);
    size(&mut ed, &[Ent::Curve(l[0])], 50.0);
    outline(&ed, (-30.0, -20.0), (20.0, 5.0));
    assert!((radius(&ed, 4) - 4.0).abs() < 1e-9);
}

#[test]
fn slots_circles_and_offsets_stay_in_their_place() {
    let mut ed = Editor::new(Sketch::new());
    let (a, b) = (at(&ed, 10.0, 10.0), at(&ed, 40.0, 10.0));
    ed.edit(|sk| slot(sk, &a, &b, 8.0)).unwrap();
    let id = size(&mut ed, &[Ent::Curve(1)], 4.0);
    ed.set_size(&id, 6.0).unwrap();
    outline(&ed, (4.0, 4.0), (46.0, 16.0));

    // A circle on the middle of a side, then half of it with the side cut away.
    let (mut ed, l) = plate();
    let (c, rim) = (at(&ed, 10.0, -7.5), Snap::free(v(15.0, -7.5)));
    ed.edit(|sk| circle(sk, &c, &rim)).unwrap();
    let id = size(&mut ed, &[Ent::Curve(4)], 10.0);
    ed.set_size(&id, 16.0).unwrap();
    outline(&ed, (-30.0, -20.0), (18.0, 5.0));
    ed.edit(|sk| trim(sk, l[1], v(10.0, -7.5))).unwrap();
    ed.edit(|sk| trim(sk, 4, v(2.0, -7.5))).unwrap();
    outline(&ed, (-30.0, -20.0), (18.0, 5.0));
    ed.set_size(&id, 12.0).unwrap();
    outline(&ed, (-30.0, -20.0), (16.0, 5.0));

    // An offset outside: the source stays, also under a new corner radius.
    let (mut ed, l) = plate();
    let corner = round(&mut ed, 10.0, 5.0, 4.0);
    ed.edit(|sk| offset(sk, l[0], -3.0)).unwrap();
    outline(&ed, (-33.0, -23.0), (13.0, 8.0));
    let id = last_size(&ed);
    ed.set_size(&id, 5.0).unwrap();
    outline(&ed, (-35.0, -25.0), (15.0, 10.0));
    ed.set_size(&corner, 7.0).unwrap();
    outline(&ed, (-35.0, -25.0), (15.0, 10.0));
}
