//! A sketch drawn as a person draws it: the mouse moves, clicks and drags, and
//! the keys type sizes.

use std::f64::consts::{FRAC_PI_2, TAU};

use camcraft_sketcher::math::*;
use camcraft_sketcher::*;

const PX: f64 = 0.1;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn start(tool: Tool) -> Session {
    let mut s = Session::new(Sketch::new(), Reference::default(), 1.0);
    s.take(tool);
    s
}

fn click(s: &mut Session, x: f64, y: f64) {
    s.hover(v(x, y), PX);
    s.press(false);
    s.release();
}

fn drag(s: &mut Session, from: Vec2, to: Vec2) {
    s.hover(from, PX);
    s.press(false);
    for i in 1..=4 {
        s.hover(from + (to - from) * (f64::from(i) / 4.0), PX);
        s.drag();
    }
    s.release();
}

fn keys(s: &mut Session, text: &str) {
    for c in text.chars() {
        match c {
            '\t' => s.next_field(),
            '\n' => s.enter(),
            c => assert!(s.type_char(c), "{c:?} is typed: {:?}", s.fields()),
        }
    }
}

fn shapes(s: &Session) -> Vec<Shape> {
    cuts(s.sketch()).into_iter().map(|c| c.shape).collect()
}

fn corners(s: &Session) -> (Vec2, Vec2) {
    s.sketch().bounds().unwrap()
}

fn near(a: Vec2, b: Vec2) -> bool {
    a.dist(b) < 1e-5
}

#[test]
fn a_rectangle_takes_its_two_typed_sizes_and_keeps_them() {
    let mut s = start(Tool::Rectangle);
    click(&mut s, 0.1, -0.1);
    s.hover(v(-31.0, 17.0), PX);
    assert_eq!(s.fields().iter().map(|f| f.label).collect::<Vec<_>>(), ["Width", "Height"]);
    keys(&mut s, "50\t25\n");
    assert_eq!(s.note(), None);
    let (lo, hi) = corners(&s);
    assert!(near(lo, v(-50.0, 0.0)) && near(hi, v(0.0, 25.0)), "on the pointer's side: {lo:?} {hi:?}");
    assert!(s.editor().report().fully_constrained(), "from the origin with both sizes");
    let mut words: Vec<String> = s.sizes().into_iter().map(|d| d.text).collect();
    words.sort();
    assert_eq!(words, ["25", "50"]);
}

#[test]
fn a_run_of_lines_closes_on_its_start_and_ends() {
    let mut s = start(Tool::Line);
    for (x, y) in [(10.0, 10.0), (40.0, 10.4), (40.0, 30.0), (10.0, 10.0)] {
        click(&mut s, x, y);
    }
    let all = shapes(&s);
    assert_eq!(all.len(), 3, "{:?}", s.note());
    assert!(matches!(all[0], Shape::Line { a, b } if (a.y - b.y).abs() < 1e-9), "nearly level is level: {all:?}");
    assert!(s.places().is_empty(), "the run ended where it began");
    assert!(s.marks().iter().any(|m| m.sign == "H"));
    // A typed length and angle.
    click(&mut s, 60.0, 0.0);
    s.hover(v(70.0, 5.0), PX);
    keys(&mut s, "20\t30\n");
    let Some(Shape::Line { a, b }) = shapes(&s).last().copied() else { panic!() };
    assert!((a.dist(b) - 20.0).abs() < 1e-6 && (b.y - a.y - 10.0).abs() < 1e-6, "{a:?} {b:?}");
    assert_eq!(s.places().len(), 1, "the run goes on");
    assert!(s.escape());
    assert!(s.places().is_empty());
    assert!(s.escape());
    assert_eq!(s.tool(), Tool::Select);
    assert!(!s.escape(), "nothing is left to leave");
}

#[test]
fn a_dimension_is_clicked_typed_and_changed() {
    let mut s = start(Tool::Circle);
    click(&mut s, 20.0, 20.0);
    click(&mut s, 30.0, 20.0);
    s.take(Tool::Dimension);
    click(&mut s, 20.0, 30.0);
    assert!(s.next_size().is_some());
    click(&mut s, 35.0, 35.0);
    assert!(s.sizing_at().is_some(), "{:?}", s.note());
    keys(&mut s, "12.5\n");
    assert!(matches!(shapes(&s)[0], Shape::Round { r, .. } if (r - 6.25).abs() < 1e-9));
    // From the origin to the centre, level.
    click(&mut s, 0.0, 0.0);
    click(&mut s, 20.0, 20.0);
    click(&mut s, 4.0, -12.0);
    keys(&mut s, "15\n");
    assert!(matches!(shapes(&s)[0], Shape::Round { c, .. } if near(c, v(15.0, 20.0))), "{:?} {:?}", shapes(&s), s.note());
    // Typed again with a double-click on it, and a wrong number is refused.
    s.take(Tool::Select);
    let size = s.sizes().into_iter().find(|d| d.text == "15").unwrap();
    s.hover(size.layout.text, PX);
    s.double();
    keys(&mut s, "1/0\n");
    assert!(s.note().unwrap().contains("not a number"));
    s.hover(size.layout.text, PX);
    s.double();
    keys(&mut s, "18\n");
    assert!(matches!(shapes(&s)[0], Shape::Round { c, .. } if near(c, v(18.0, 20.0))));
    s.undo();
    assert!(matches!(shapes(&s)[0], Shape::Round { c, .. } if near(c, v(15.0, 20.0))));
    s.redo();
    assert!(matches!(shapes(&s)[0], Shape::Round { c, .. } if near(c, v(18.0, 20.0))));
}

#[test]
fn picks_are_dragged_held_and_deleted() {
    let mut s = start(Tool::Line);
    click(&mut s, 0.0, 10.0);
    click(&mut s, 20.0, 17.0);
    s.escape();
    click(&mut s, 0.0, 30.0);
    click(&mut s, 20.0, 31.5);
    s.take(Tool::Select);
    let Shape::Line { a, b } = shapes(&s)[0] else { panic!() };
    drag(&mut s, b, v(25.0, 20.0));
    let Shape::Line { a: c, b: d } = shapes(&s)[0] else { panic!() };
    assert!(near(a, c) && near(d, v(25.0, 20.0)), "only the end moved: {c:?} {d:?}");
    s.undo();
    assert_eq!(shapes(&s)[0], Shape::Line { a, b }, "a drag is one step");
    // Two lines are made parallel.
    s.hover((a + b) * 0.5 + v(2.0, 0.7), PX);
    s.press(false);
    s.release();
    s.hover(v(5.0, 30.375), PX);
    s.press(true);
    s.release();
    assert_eq!(s.picks().len(), 2);
    s.relate(Relation::Parallel);
    assert_eq!(s.note(), None);
    let way = |s: Shape| if let Shape::Line { a, b } = s { (b - a).normalized().unwrap() } else { panic!() };
    assert!(way(shapes(&s)[0]).cross(way(shapes(&s)[1])).abs() < 1e-6);
    // A box takes what is whole in it.
    drag(&mut s, v(-5.0, 40.0), v(40.0, -5.0));
    assert_eq!(s.picks().len(), 2);
    s.delete();
    assert!(shapes(&s).is_empty());
    s.relate(Relation::Equal);
    assert!(s.note().unwrap().contains("pick two lines"));
}

#[test]
fn slots_arcs_offsets_fillets_and_trims_are_clicked_with_typed_sizes() {
    let mut s = start(Tool::Slot);
    click(&mut s, 0.0, 0.0);
    s.hover(v(20.0, 0.0), PX);
    keys(&mut s, "30\n");
    s.hover(v(30.0, 5.0), PX);
    keys(&mut s, "8\n");
    assert_eq!(s.note(), None);
    let (lo, hi) = corners(&s);
    assert!(near(lo, v(-4.0, -4.0)) && near(hi, v(34.0, 4.0)), "{lo:?} {hi:?}");
    assert!(s.editor().report().fully_constrained(), "length and width are kept: {:?}", s.editor().report().dof);

    let mut s = start(Tool::CentreArc);
    click(&mut s, 0.0, 0.0);
    click(&mut s, 10.0, 0.0);
    s.hover(v(7.0, -7.0), PX);
    keys(&mut s, "90\n");
    assert!(matches!(shapes(&s)[0], Shape::Round { sweep, start, .. } if (sweep - FRAC_PI_2).abs() < 1e-3 && (start + FRAC_PI_2).rem_euclid(TAU) < 1e-3 || (start - 3.0 * FRAC_PI_2).abs() < 1e-3), "clockwise, as the pointer went: {:?}", shapes(&s));

    let mut s = start(Tool::Arc);
    click(&mut s, 0.0, 0.0);
    click(&mut s, 10.0, 0.0);
    s.hover(v(5.0, 2.0), PX);
    keys(&mut s, "13\n");
    assert!(matches!(shapes(&s)[0], Shape::Round { r, c, .. } if (r - 13.0).abs() < 1e-6 && c.y < 0.0), "{:?}", shapes(&s));

    let mut s = start(Tool::Rectangle);
    click(&mut s, 0.0, 0.0);
    click(&mut s, 40.0, 20.0);
    s.take(Tool::Fillet);
    s.hover(v(40.0, 20.0), PX);
    keys(&mut s, "5");
    assert_eq!(s.preview().len(), 1);
    click(&mut s, 40.0, 20.0);
    assert_eq!((shapes(&s).len(), s.note()), (5, None));
    s.take(Tool::Offset);
    click(&mut s, 20.0, 0.0);
    s.hover(v(20.0, -4.0), PX);
    keys(&mut s, "2\n");
    let (lo, hi) = corners(&s);
    assert!(near(lo, v(-2.0, -2.0)) && near(hi, v(42.0, 22.0)), "{lo:?} {hi:?} {:?}", s.note());
    s.take(Tool::Line);
    click(&mut s, 10.0, -10.0);
    click(&mut s, 10.0, 30.0);
    s.take(Tool::Trim);
    let n = shapes(&s).len();
    s.hover(v(10.0, -8.0), PX);
    assert_eq!(s.preview().len(), 1);
    click(&mut s, 10.0, -8.0);
    assert!(shapes(&s).len() == n && corners(&s).0.y > -3.0, "{:?} {:?}", corners(&s), s.note());
}

#[test]
fn inches_construction_lines_and_the_parts_edges() {
    let part = Reference { edges: vec![Shape::Line { a: v(0.0, 0.0), b: v(50.8, 0.0) }] };
    let mut s = Session::new(Sketch::new(), part, 25.4);
    s.take(Tool::PartEdge);
    click(&mut s, 12.0, 0.3);
    assert_eq!((shapes(&s).len(), s.note()), (1, None));
    s.take(Tool::Circle);
    click(&mut s, 50.7, 0.1);
    s.hover(v(60.0, 0.0), PX);
    keys(&mut s, "1/2\n");
    assert!(matches!(shapes(&s)[1], Shape::Round { c, r, .. } if near(c, v(50.8, 0.0)) && (r - 6.35).abs() < 1e-9), "{:?}", shapes(&s));
    assert_eq!(s.sizes()[0].text, "\u{d8}0.5");
    s.take(Tool::Select);
    click(&mut s, 20.0, 0.0);
    s.construction();
    assert_eq!((shapes(&s).len(), s.sketch().curves.len()), (1, 2), "{:?}", s.note());
}

/// A pointer that is nearly level draws a level line, but a line between two
/// drawn points goes from one to the other: nothing that was drawn moves for it.
#[test]
fn a_nearly_level_line_or_slot_moves_nothing_that_is_drawn() {
    let mut free = start(Tool::Line);
    click(&mut free, 5.0, 5.0);
    click(&mut free, 30.0, 5.4);
    assert!(free.sketch().points.iter().skip(1).all(|p| (p.pos.y - 5.0).abs() < 1e-9), "the pointer was moved onto the level: {:?}", free.sketch().points);

    for tool in [Tool::Line, Tool::Slot] {
        for (a, b) in [(v(10.0, 10.0), v(60.0, 12.0)), (v(10.0, 10.0), v(12.0, 60.0))] {
            let mut s = start(Tool::Circle);
            for c in [a, b] {
                click(&mut s, c.x, c.y);
                click(&mut s, c.x + 4.0, c.y);
            }
            let before = s.sketch().clone();
            assert_eq!(before.points.len(), 3, "the origin and the two centres");
            s.take(tool);
            click(&mut s, a.x, a.y);
            click(&mut s, b.x, b.y);
            if tool == Tool::Slot {
                keys(&mut s, "6\n");
            }
            assert!(s.sketch().curves.len() > before.curves.len(), "{tool:?} is drawn: {:?}", s.note());
            for p in &before.points {
                let i = s.sketch().point_index(&p.id).unwrap();
                assert!(s.sketch().point(i).unwrap().dist(p.pos) < 1e-9, "{tool:?} moved {} from {:?}", p.id, p.pos);
            }
            if tool == Tool::Slot {
                let l = s.sketch().curves.iter().position(|c| matches!(c.kind, CurveKind::Arc { .. })).unwrap();
                assert!((s.sketch().radius(l).unwrap() - 3.0).abs() < 1e-9, "as wide as it was typed");
            }
        }
    }
}
