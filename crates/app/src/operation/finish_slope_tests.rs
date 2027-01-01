use super::*;
use crate::geometry::Triangle;

fn piece(from: f64, to: f64, touch: Option<SlopeTouch>) -> Piece {
    let at = |x: f64| Point3::new(x, 0.0, 0.0);
    let kind = if touch.is_some() { MoveKind::Feed } else { MoveKind::Rapid };
    Piece { m: Move { rotary: None, kind, from: at(from), to: at(to), feed: None, arc: None, axis: None }, touch }
}

/// An entry or a link in the air stays with the cuts beside it, and goes
/// with a cut that goes; a rapid parts two strokes.
#[test]
fn a_move_in_the_air_goes_with_the_cut_that_it_serves() {
    use SlopeTouch::{Air, Inside, Outside};
    let keep = |touches: &[Option<SlopeTouch>]| {
        let pieces: Vec<Piece> = touches.iter().enumerate().map(|(i, t)| piece(i as f64, i as f64 + 1.0, *t)).collect();
        kept(&pieces)
    };
    let (air, cut, other) = (Some(Air), Some(Inside), Some(Outside));
    assert_eq!(keep(&[air, air, cut, air, cut, air]), [true; 6], "entry, link and way out of kept cuts");
    assert_eq!(keep(&[air, air, other, air, cut]), [false, false, false, false, true]);
    assert_eq!(keep(&[cut, air, air, other]), [true, false, false, false]);
    assert_eq!(keep(&[other, air, None, air, cut]), [false, false, true, true, true]);
}

/// The plan view of the ground in the range; ground along the tool axis has
/// none, and leaves the scope as it was.
#[test]
fn the_scope_is_the_plan_view_of_the_ground_in_the_range() {
    let p = Point3::new;
    let flat = Triangle::new(p(0.0, 0.0, 0.0), p(10.0, 0.0, 0.0), p(0.0, 10.0, 0.0));
    let steep = Triangle::new(p(10.0, 0.0, 0.0), p(20.0, 0.0, 20.0), p(10.0, 10.0, 0.0));
    let wall = Triangle::new(p(0.0, 0.0, 0.0), p(0.0, 10.0, 0.0), p(0.0, 0.0, -5.0));
    // The underside of a closed part, under all of it.
    let under = Triangle::new(p(0.0, 0.0, -5.0), p(0.0, 20.0, -5.0), p(20.0, 0.0, -5.0));
    let all = [flat, steep, wall, under];
    let of = |from: f64, to: f64| scope(None, &all, Some(SlopeRange { from, to })).expect("scope");
    let low = of(0.0, 30.0).expect("the flat");
    assert!(low.contains(Point2::new(2.0, 2.0)) && !low.contains(Point2::new(12.0, 2.0)));
    let high = of(30.0, 90.0).expect("the steep");
    assert!(!high.contains(Point2::new(2.0, 2.0)) && high.contains(Point2::new(12.0, 2.0)));
    assert!(of(80.0, 90.0).is_none(), "the wall alone has no plan view");
    assert!(scope(None, &all, None).expect("scope").is_none());
}
