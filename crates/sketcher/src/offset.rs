//! Offset copies of a chain of curves.
//! Provenance: see the crate root.

use solidcraft_geom::prelude::*;
use solidcraft_sketch::{OffsetChain, intersections_within};

use crate::{ConstraintKind, CurveKind, SAME_MM, Shape, Sketch, Vec2};

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The curves joined to `ci` end to end, each with "runs the way of the chain".
fn chain(sk: &Sketch, ci: usize) -> (Vec<(usize, bool)>, bool) {
    let near = |p: usize, q: usize| p == q || sk.point(p).zip(sk.point(q)).is_some_and(|(a, b)| a.dist(b) < SAME_MM);
    let Some((start, mut end)) = sk.curves.get(ci).and_then(|c| c.kind.ends()) else { return (vec![(ci, true)], true) };
    let construction = sk.curves[ci].construction;
    let next = |at: usize, used: &[(usize, bool)]| -> Option<(usize, bool, usize)> {
        let mut all = sk.curves.iter().enumerate().filter(|(i, c)| c.construction == construction && !used.iter().any(|(u, _)| u == i)).filter_map(|(i, c)| {
            let (a, b) = c.kind.ends()?;
            if near(a, at) { Some((i, true, b)) } else if near(b, at) { Some((i, false, a)) } else { None }
        });
        let one = all.next()?;
        // At a branch the chain ends: which way it goes on is not said.
        all.next().is_none().then_some(one)
    };
    let mut out = vec![(ci, true)];
    while !near(end, start) {
        let Some((i, forward, to)) = next(end, &out) else { break };
        out.push((i, forward));
        end = to;
    }
    if out.len() > 1 && near(end, start) {
        return (out, true);
    }
    let mut begin = start;
    while let Some((i, forward, to)) = next(begin, &out) {
        out.insert(0, (i, !forward));
        begin = to;
    }
    (out, false)
}

/// The signed offset of curve `ci`'s chain that goes through `at`.
#[must_use]
pub fn offset_side(sk: &Sketch, ci: usize, at: Vec2) -> Option<f64> {
    let (order, _) = chain(sk, ci);
    let (shape, forward) = order.iter().filter_map(|(c, f)| Some((sk.shape(*c)?, *f))).min_by(|a, b| a.0.dist(at).total_cmp(&b.0.dist(at)))?;
    let (t, foot) = (shape.param(at), shape.project(at));
    let side = shape.tangent(t).cross(at - foot) * if forward { 1.0 } else { -1.0 };
    Some(shape.dist(at).copysign(side))
}

/// Copy the chain of curve `ci` at the signed `distance`, positive to the left
/// of the way it runs. The copy follows its source, and its distance is a size
/// that can be changed. Returns the new curves.
///
/// # Errors
/// When the distance does not fit the shape.
pub fn offset(sk: &mut Sketch, ci: usize, distance: f64) -> Result<Vec<usize>, String> {
    if !(distance.is_finite() && distance.abs() > 1e-4) {
        return Err("give a distance larger than 0".into());
    }
    let (order, closed) = chain(sk, ci);
    let source = |i: usize| sk.shape(i).ok_or("this curve cannot be offset");
    // The moved shapes, each with where it starts and ends along the chain.
    let mut pieces: Vec<(Shape, Vec2, Vec2)> = Vec::new();
    for &(i, forward) in &order {
        let sh = source(i)?;
        let (t0, t1) = sh.range();
        let moved = match sh {
            Shape::Line { a, b } => {
                let n = (b - a).normalized().ok_or("a line of the chain has no length")?.perp() * if forward { distance } else { -distance };
                Shape::Line { a: a + n, b: b + n }
            }
            Shape::Round { c, r, start, sweep } => {
                let r = r - if forward { distance } else { -distance };
                if r <= 1e-4 {
                    return Err("the offset is larger than an arc of the shape allows".into());
                }
                Shape::Round { c, r, start, sweep }
            }
        };
        let (a, b) = (moved.point(t0), moved.point(t1));
        pieces.push(if forward { (moved, a, b) } else { (moved, b, a) });
    }
    let n = pieces.len();
    let mut made = Vec::new();
    if let (1, CurveKind::Circle { c, .. }, Shape::Round { c: o, r, .. }) = (n, &sk.curves[ci].kind, pieces[0].0) {
        let c = *c;
        made.push(sk.add_circle(o, r, Some(c), None).map_err(text)?);
    } else {
        let joint = |k: usize, l: usize| -> Result<Vec2, String> {
            let (end, start) = (pieces[k].2, pieces[l].1);
            if end.dist(start) < 1e-5 {
                return Ok(end);
            }
            let middle = (end + start) * 0.5;
            intersections_within(&pieces[k].0, &pieces[l].0, 1e-6)
                .into_iter()
                .min_by(|a, b| a.dist(middle).total_cmp(&b.dist(middle)))
                .ok_or_else(|| "the offset curves do not meet at a corner: try the other side or a smaller distance".to_owned())
        };
        let mut joints = Vec::new();
        for k in 0..=n {
            joints.push(match k {
                0 if closed => joint(n - 1, 0)?,
                0 => pieces[0].1,
                k if k == n && closed => joints[0],
                k if k == n => pieces[n - 1].2,
                k => joint(k - 1, k)?,
            });
        }
        for (k, (sh, a, b)) in pieces.iter().enumerate() {
            if matches!(sh, Shape::Line { .. }) && (joints[k + 1] - joints[k]).dot(*b - *a) <= 1e-9 {
                return Err("the offset is larger than the shape allows".into());
            }
        }
        let mut points = Vec::new();
        for at in joints.iter().take(if closed { n } else { n + 1 }) {
            points.push(sk.add_point(*at, None).map_err(text)?);
        }
        for (k, &(i, forward)) in order.iter().enumerate() {
            let (p, q) = (points[k], points[(k + 1) % points.len()]);
            let curve = match sk.curves[i].kind {
                CurveKind::Arc { c, .. } => {
                    let (from, to) = if forward { (p, q) } else { (q, p) };
                    let at = |i: usize| sk.point(i).unwrap_or_default();
                    let (o, a, b) = (at(c), at(from), at(to));
                    sk.add_arc(o, a, b, [Some(c), Some(from), Some(to)], None)
                }
                _ => sk.add_line_pts(p, q, None),
            };
            made.push(curve.map_err(text)?);
        }
    }
    let id = |sk: &Sketch, i: usize| sk.curves[i].id.clone();
    let outputs: Vec<String> = made.iter().map(|i| id(sk, *i)).collect();
    let sources = order.iter().map(|(i, f)| (id(sk, *i), *f)).collect();
    let output = outputs[0].clone();
    sk.offsets.push(OffsetChain { sources, outputs, distance, closed, topology: None });
    sk.add_constraint(ConstraintKind::OffsetDistance { output, value: distance.abs(), reverse: distance < 0.0 }, None).map_err(text)?;
    sk.refresh_offsets().map_err(text)?;
    Ok(made)
}
