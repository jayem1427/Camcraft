//! What each drawing tool adds to the sketch.
//! Provenance: see the crate root.

use std::f64::consts::TAU;

use solidcraft_geom::prelude::*;

use crate::{ConstraintKind, CurveKind, SAME_MM, Shape, Sketch, Snap, Vec2, guess};

/// A pointer within this many radians of level or upright is moved onto it.
const AXIS_RAD: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Level,
    Upright,
}

/// Is the way from `a` to `b` level or upright, or nearly so?
#[must_use]
pub fn axis_of(a: Vec2, b: Vec2) -> Option<Axis> {
    let d = b - a;
    if d.len() < SAME_MM {
        None
    } else if d.y.abs() <= d.x.abs() * AXIS_RAD {
        Some(Axis::Level)
    } else if d.x.abs() <= d.y.abs() * AXIS_RAD {
        Some(Axis::Upright)
    } else {
        None
    }
}

/// Hold the line `l` from `a` to `b` level or upright when it is so already. A
/// line that is only nearly so stays as it is drawn: the solver would move its
/// ends, and what hangs on them.
fn hold_axis(sk: &mut Sketch, l: usize, a: Vec2, b: Vec2) {
    let d = b - a;
    match axis_of(a, b) {
        Some(Axis::Level) if d.y.abs() < 1e-6 => guess(sk, ConstraintKind::Horizontal { l }),
        Some(Axis::Upright) if d.x.abs() < 1e-6 => guess(sk, ConstraintKind::Vertical { l }),
        _ => {}
    }
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn apart(a: Vec2, b: Vec2) -> Result<(), String> {
    if a.dist(b) < 1e-4 { Err("the two places are the same: move the pointer further".into()) } else { Ok(()) }
}

/// A line from `a` to `b`. With `axis`, one that is level or upright stays so.
/// Returns the curve and its end point.
///
/// # Errors
/// When it has no length.
pub fn line(sk: &mut Sketch, a: &Snap, b: &Snap, axis: bool) -> Result<(usize, usize), String> {
    apart(a.at, b.at)?;
    let (p, q) = (a.place(sk)?, b.place(sk)?);
    let l = sk.add_line_pts(p, q, None).map_err(text)?;
    a.hold(sk, p);
    b.hold(sk, q);
    if axis {
        hold_axis(sk, l, a.at, b.at);
    }
    Ok((l, q))
}

/// A rectangle from corner to corner, or with `centred` from its centre to a
/// corner. Returns its four lines: bottom or top first, then round.
///
/// # Errors
/// When it has no area.
pub fn rectangle(sk: &mut Sketch, a: &Snap, b: &Snap, centred: bool) -> Result<[usize; 4], String> {
    if (a.at.x - b.at.x).abs() < 1e-4 || (a.at.y - b.at.y).abs() < 1e-4 {
        return Err("the rectangle has no area: move the pointer further".into());
    }
    let first = if centred { Snap::free(a.at * 2.0 - b.at) } else { *a };
    let p0 = first.place(sk)?;
    let p2 = b.place(sk)?;
    let p1 = sk.add_point(Vec2::new(b.at.x, first.at.y), None).map_err(text)?;
    let p3 = sk.add_point(Vec2::new(first.at.x, b.at.y), None).map_err(text)?;
    let mut lines = [0; 4];
    for (i, (p, q)) in [(p0, p1), (p1, p2), (p2, p3), (p3, p0)].into_iter().enumerate() {
        lines[i] = sk.add_line_pts(p, q, None).map_err(text)?;
    }
    for (i, l) in lines.into_iter().enumerate() {
        let kind = if i % 2 == 0 { ConstraintKind::Horizontal { l } } else { ConstraintKind::Vertical { l } };
        sk.add_constraint(kind, None).map_err(text)?;
    }
    if centred {
        let diagonal = sk.add_line_pts(p0, p2, None).map_err(text)?;
        if let Some(c) = sk.curves.get_mut(diagonal) {
            c.construction = true;
        }
        let p = a.place(sk)?;
        sk.add_constraint(ConstraintKind::Midpoint { p, l: diagonal }, None).map_err(text)?;
        a.hold(sk, p);
    } else {
        first.hold(sk, p0);
    }
    b.hold(sk, p2);
    Ok(lines)
}

/// A circle round `centre` through `rim`.
///
/// # Errors
/// When it has no size.
pub fn circle(sk: &mut Sketch, centre: &Snap, rim: &Snap) -> Result<usize, String> {
    apart(centre.at, rim.at)?;
    let c = centre.place(sk)?;
    let i = sk.add_circle(centre.at, centre.at.dist(rim.at), Some(c), None).map_err(text)?;
    centre.hold(sk, c);
    if let Some(p) = rim.point {
        guess(sk, ConstraintKind::PointOnCurve { p, c: i });
    }
    Ok(i)
}

/// An arc from `a` to `b` through `via`.
///
/// # Errors
/// When the three places lie on one line.
pub fn arc_three(sk: &mut Sketch, a: &Snap, b: &Snap, via: Vec2) -> Result<usize, String> {
    apart(a.at, b.at)?;
    let (centre, _) = circle_through(a.at, via, b.at).ok_or("the three places lie on one line: move the pointer to the side")?;
    // Arcs are stored counter-clockwise.
    let (from, to) = if (via - a.at).cross(b.at - via) > 0.0 { (a, b) } else { (b, a) };
    let (p, q) = (from.place(sk)?, to.place(sk)?);
    let i = sk.add_arc(centre, from.at, to.at, [None, Some(p), Some(q)], None).map_err(text)?;
    from.hold(sk, p);
    to.hold(sk, q);
    Ok(i)
}

/// An arc round `centre` from `a` to the direction of `b`, the way the pointer
/// went: `ccw` counter-clockwise.
///
/// # Errors
/// When it has no size.
pub fn arc_centre(sk: &mut Sketch, centre: &Snap, a: &Snap, b: &Snap, ccw: bool) -> Result<usize, String> {
    apart(centre.at, a.at)?;
    apart(centre.at, b.at)?;
    let r = centre.at.dist(a.at);
    let end = centre.at + (b.at - centre.at).normalized().unwrap_or(Vec2::X) * r;
    apart(a.at, end)?;
    let b = b.moved(end);
    let (from, to) = if ccw { (*a, b) } else { (b, *a) };
    let (c, p, q) = (centre.place(sk)?, from.place(sk)?, to.place(sk)?);
    let i = sk.add_arc(centre.at, from.at, to.at, [Some(c), Some(p), Some(q)], None).map_err(text)?;
    centre.hold(sk, c);
    from.hold(sk, p);
    to.hold(sk, q);
    Ok(i)
}

/// A slot with its two centres at `a` and `b`, `width` wide. Returns its two
/// sides and its two round ends.
///
/// # Errors
/// When it has no size.
pub fn slot(sk: &mut Sketch, a: &Snap, b: &Snap, width: f64) -> Result<[usize; 4], String> {
    apart(a.at, b.at)?;
    if !(width.is_finite() && width > 1e-4) {
        return Err("the slot has no width: move the pointer further".into());
    }
    let n = (b.at - a.at).normalized().unwrap_or(Vec2::X).perp() * (width / 2.0);
    let (ca, cb) = (a.place(sk)?, b.place(sk)?);
    let mut at = |p: Vec2| sk.add_point(p, None).map_err(text);
    let (a0, b0, b1, a1) = (at(a.at - n)?, at(b.at - n)?, at(b.at + n)?, at(a.at + n)?);
    let low = sk.add_line_pts(a0, b0, None).map_err(text)?;
    let far = sk.add_arc(b.at, b.at - n, b.at + n, [Some(cb), Some(b0), Some(b1)], None).map_err(text)?;
    let high = sk.add_line_pts(b1, a1, None).map_err(text)?;
    let near = sk.add_arc(a.at, a.at + n, a.at - n, [Some(ca), Some(a1), Some(a0)], None).map_err(text)?;
    for (l, c) in [(low, far), (high, far), (high, near), (low, near)] {
        guess(sk, ConstraintKind::Tangent { a: l, b: c });
    }
    guess(sk, ConstraintKind::Equal { a: far, b: near });
    a.hold(sk, ca);
    b.hold(sk, cb);
    hold_axis(sk, low, a.at, b.at);
    Ok([low, high, far, near])
}

/// A copy of an edge of the part, held where it is.
///
/// # Errors
/// When the sketch does not take it.
pub fn copy_edge(sk: &mut Sketch, edge: &Shape) -> Result<usize, String> {
    let held = |sk: &mut Sketch, p: Vec2| -> Result<usize, String> {
        if let Some(i) = sk.points.iter().position(|q| q.fixed && q.pos.dist(p) < 1e-4) {
            return Ok(i);
        }
        let i = sk.add_point(p, None).map_err(text)?;
        if let Some(q) = sk.points.get_mut(i) {
            q.fixed = true;
        }
        Ok(i)
    };
    let i = match *edge {
        Shape::Line { a, b } => {
            let (p, q) = (held(sk, a)?, held(sk, b)?);
            sk.add_line_pts(p, q, None)
        }
        Shape::Round { c, r, start, sweep } => {
            let o = held(sk, c)?;
            if sweep >= TAU - 1e-9 {
                sk.add_circle(c, r, Some(o), None)
            } else {
                let (a, b) = (c + Vec2::from_angle(start) * r, c + Vec2::from_angle(start + sweep) * r);
                let (p, q) = (held(sk, a)?, held(sk, b)?);
                sk.add_arc(c, a, b, [Some(o), Some(p), Some(q)], None)
            }
        }
    }
    .map_err(text)?;
    let same = sk.curves.iter().take(i).any(|c| match (&c.kind, &sk.curves[i].kind) {
        (CurveKind::Circle { c: a, r: x }, CurveKind::Circle { c: b, r: y }) => a == b && (x - y).abs() < 1e-6,
        (a, b) => a == b,
    });
    if same {
        return Err("this edge is in the sketch already".into());
    }
    if let Some(c) = sk.curves.get_mut(i) {
        c.fixed = true;
    }
    Ok(i)
}

/// The circle through three places.
fn circle_through(a: Vec2, b: Vec2, c: Vec2) -> Option<(Vec2, f64)> {
    let (u, v) = (b - a, c - a);
    let d = 2.0 * u.cross(v);
    if d.abs() < 1e-9 * u.len() * v.len() || d == 0.0 {
        return None;
    }
    let (uu, vv) = (u.len2(), v.len2());
    let o = Vec2::new(v.y * uu - u.y * vv, u.x * vv - v.x * uu) / d;
    Some((a + o, o.len()))
}

/// A shape as a polyline whose chords stay within `tol` of it, for the view.
#[must_use]
pub fn polyline_of(shape: &Shape, tol: f64) -> Vec<Vec2> {
    match *shape {
        Shape::Line { a, b } => vec![a, b],
        Shape::Round { r, sweep, .. } => {
            let step = 2.0 * (1.0 - (tol / r).clamp(1e-6, 0.5)).acos();
            let n = ((sweep / step).ceil() as usize).clamp(4, 256);
            (0..=n).map(|i| shape.point(sweep * i as f64 / n as f64)).collect()
        }
    }
}
