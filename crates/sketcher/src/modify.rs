//! Trim, fillet, offset and construction lines.
//! Provenance: see the crate root.

use std::f64::consts::{PI, TAU};

use solidcraft_geom::prelude::*;
use solidcraft_sketch::{OffsetChain, intersections_within};

use crate::edit::drop_loose_points;
use crate::{ConstraintKind, CurveKind, SAME_MM, Shape, Sketch, Vec2, guess};

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// A place where another curve cuts the trimmed one.
#[derive(Clone, Copy)]
struct Cut {
    t: f64,
    at: Vec2,
    by: usize,
}

/// Where the others cut curve `ci`, along it.
fn cuts(sk: &Sketch, ci: usize) -> Vec<Cut> {
    const TOL: f64 = 1e-5;
    let Some(sh) = sk.shape(ci) else { return Vec::new() };
    let mut out: Vec<Cut> = Vec::new();
    for by in (0..sk.curves.len()).filter(|i| *i != ci) {
        let Some(other) = sk.shape(by) else { continue };
        for at in intersections_within(&sh, &other, TOL) {
            let end_on = !other.is_full() && [other.range().0, other.range().1].into_iter().any(|t| other.point(t).dist(at) <= TOL);
            if (end_on || other.param_on(at, TOL).is_some())
                && let Some(t) = sh.param_on(at, TOL)
                && !out.iter().any(|c| c.at.dist(at) <= TOL * 2.0)
            {
                out.push(Cut { t, at, by });
            }
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

/// The cuts on both sides of `at` on curve `ci`. For a full circle both are
/// there or none.
fn around(sk: &Sketch, ci: usize, at: Vec2) -> Option<(Shape, Option<Cut>, Option<Cut>)> {
    let sh = sk.shape(ci)?;
    let t = sh.param(at);
    let all = cuts(sk, ci);
    if sh.is_full() {
        if all.len() < 2 {
            return Some((sh, None, None));
        }
        let hi = all.iter().find(|c| c.t > t).or(all.first()).copied();
        let lo = all.iter().rev().find(|c| c.t <= t).or(all.last()).copied();
        return Some((sh, lo, hi));
    }
    // Past an arc's end the angle wraps: take the nearer end.
    let (_, end) = sh.range();
    let t = match sh {
        Shape::Round { .. } if t > end => if TAU - t < t - end { 0.0 } else { end },
        _ => t,
    };
    Some((sh, all.iter().rev().find(|c| c.t <= t).copied(), all.iter().find(|c| c.t > t).copied()))
}

/// The piece of curve `ci` that a trim at `at` takes away, for the view.
#[must_use]
pub fn trim_piece(sk: &Sketch, ci: usize, at: Vec2) -> Option<Shape> {
    let (sh, lo, hi) = around(sk, ci, at)?;
    let (t0, t1) = sh.range();
    Some(match sh {
        Shape::Line { a, b } => Shape::Line { a: lo.map_or(a, |c| c.at), b: hi.map_or(b, |c| c.at) },
        Shape::Round { c, r, start, .. } => {
            let from = lo.map_or(t0, |c| c.t);
            let mut to = hi.map_or(t1, |c| c.t);
            if to <= from {
                to += TAU;
            }
            Shape::Round { c, r, start: start + from, sweep: to - from }
        }
    })
}

/// A point at a cut: the cutter's own point there, or a new one on it.
fn cut_point(sk: &mut Sketch, cut: Cut) -> Result<usize, String> {
    let own = sk.curves.get(cut.by).map(|c| c.kind.point_ids()).unwrap_or_default();
    if let Some(p) = own.into_iter().find(|p| sk.point(*p).is_some_and(|q| q.dist(cut.at) <= 1e-5)) {
        return Ok(p);
    }
    sk.add_point(cut.at, None).map_err(text)
}

/// What measures the whole of curve `ci` does not hold for a piece of it. A
/// line's length stays as the distance between the ends it had.
fn release_extent(sk: &mut Sketch, ci: usize) {
    let ends = sk.curves.get(ci).and_then(|c| if let CurveKind::Line { a, b } = c.kind { Some((a, b)) } else { None });
    sk.constraints.retain_mut(|k| match k.kind {
        ConstraintKind::Length { l, value } if l == ci => {
            if let Some((p, q)) = ends {
                k.kind = ConstraintKind::Distance { p, q, value };
            }
            ends.is_some()
        }
        ConstraintKind::Equal { a, b } => ends.is_none() || (a != ci && b != ci),
        ConstraintKind::Midpoint { l, .. } => l != ci,
        ConstraintKind::ArcLength { c, .. } | ConstraintKind::ArcSweep { c, .. } => c != ci,
        _ => true,
    });
}

/// Is curve `ci` made by an offset, or the source of one? Then a trim or a
/// fillet takes the whole offset apart: its curves stay, on their own.
fn release_offsets(sk: &mut Sketch, ci: usize) {
    let Some(id) = sk.curves.get(ci).map(|c| c.id.clone()) else { return };
    let (gone, kept): (Vec<OffsetChain>, Vec<OffsetChain>) =
        std::mem::take(&mut sk.offsets).into_iter().partition(|o| o.owns_output(&id) || o.sources.iter().any(|(s, _)| *s == id));
    sk.offsets = kept;
    if !gone.is_empty() {
        sk.constraints.retain(|k| !matches!(&k.kind, ConstraintKind::OffsetDistance { output, .. } if gone.iter().any(|o| o.owns_output(output))));
    }
}

/// Take away the piece of curve `ci` at `at`, between the curves that cut it;
/// the whole curve when none does.
///
/// # Errors
/// When there is no such curve.
pub fn trim(sk: &mut Sketch, ci: usize, at: Vec2) -> Result<(), String> {
    let (_, lo, hi) = around(sk, ci, at).ok_or("there is no curve here to trim")?;
    release_offsets(sk, ci);
    let (Some(kind), id) = (sk.curves.get(ci).map(|c| c.kind.clone()), sk.curves[ci].id.clone()) else {
        return Err("there is no curve here to trim".into());
    };
    if lo.is_none() && hi.is_none() {
        sk.remove_curves(&[ci]);
        drop_loose_points(sk);
        return Ok(());
    }
    release_extent(sk, ci);
    let low = lo.map(|c| cut_point(sk, c)).transpose()?;
    let high = hi.map(|c| cut_point(sk, c)).transpose()?;
    let construction = sk.curves[ci].construction;
    let set = |sk: &mut Sketch, kind: CurveKind| {
        if let Some(c) = sk.curves.get_mut(ci) {
            c.kind = kind;
            c.fixed = false;
        }
    };
    let mut second = None;
    match (kind, low, high) {
        (CurveKind::Circle { c, .. }, Some(low), Some(high)) => set(sk, CurveKind::Arc { c, a: high, b: low }),
        (CurveKind::Line { a, b }, low, high) => match (low, high) {
            (Some(low), None) => set(sk, CurveKind::Line { a, b: low }),
            (None, Some(high)) => set(sk, CurveKind::Line { a: high, b }),
            (Some(low), Some(high)) => {
                set(sk, CurveKind::Line { a, b: low });
                second = Some(sk.add_line_pts(high, b, None).map_err(text)?);
            }
            (None, None) => {}
        },
        (CurveKind::Arc { c, a, b }, low, high) => match (low, high) {
            (Some(low), None) => set(sk, CurveKind::Arc { c, a, b: low }),
            (None, Some(high)) => set(sk, CurveKind::Arc { c, a: high, b }),
            (Some(low), Some(high)) => {
                set(sk, CurveKind::Arc { c, a, b: low });
                let at = |p: usize| sk.point(p).ok_or("the arc has lost a point");
                let (o, from, to) = (at(c)?, at(high)?, at(b)?);
                second = Some(sk.add_arc(o, from, to, [Some(c), Some(high), Some(b)], None).map_err(text)?);
            }
            (None, None) => {}
        },
        _ => return Err("this curve cannot be trimmed".into()),
    }
    if let Some(s) = second {
        let line = matches!(sk.curves[s].kind, CurveKind::Line { .. });
        if let Some(c) = sk.curves.get_mut(s) {
            c.construction = construction;
        }
        guess(sk, if line { ConstraintKind::Collinear { a: ci, b: s } } else { ConstraintKind::Equal { a: ci, b: s } });
    }
    for (cut, p) in [(lo, low), (hi, high)] {
        if let (Some(cut), Some(p)) = (cut, p)
            && sk.curves.get(cut.by).is_some_and(|c| !c.kind.uses(p))
        {
            guess(sk, ConstraintKind::PointOnCurve { p, c: cut.by });
        }
    }
    drop_loose_points(sk);
    sk.curve_index(&id).map(|_| ()).ok_or_else(|| "the trimmed curve was lost".into())
}

/// The two curves that meet at point `p`.
fn corner(sk: &Sketch, p: usize) -> Option<[usize; 2]> {
    let mut at = sk.curves.iter().enumerate().filter(|(_, c)| !c.construction && c.kind.ends().is_some_and(|(a, b)| a == p || b == p)).map(|(i, _)| i);
    let out = [at.next()?, at.next()?];
    at.next().is_none().then_some(out)
}

/// Round the corner at point `p`, where two lines meet. Returns the arc.
///
/// # Errors
/// When there is no such corner, or the radius does not fit it.
pub fn fillet(sk: &mut Sketch, p: usize, radius: f64) -> Result<usize, String> {
    if !(radius.is_finite() && radius > 1e-4) {
        return Err("give a radius larger than 0".into());
    }
    let none = "pick a corner where two lines meet";
    let pair = corner(sk, p).ok_or(none)?;
    let at = sk.point(p).ok_or(none)?;
    let mut far = [0; 2];
    for (i, l) in pair.into_iter().enumerate() {
        let CurveKind::Line { a, b } = sk.curves[l].kind else { return Err(none.into()) };
        far[i] = if a == p { b } else { a };
    }
    let way = |q: usize| sk.point(q).and_then(|q| Some(((q - at).normalized()?, q.dist(at))));
    let (Some((u, lu)), Some((v, lv))) = (way(far[0]), way(far[1])) else { return Err(none.into()) };
    let turn = u.dot(v).clamp(-1.0, 1.0).acos();
    if turn < 1e-3 || PI - turn < 1e-3 {
        return Err("the two lines run the same way: there is no corner to round".into());
    }
    let back = radius / (turn / 2.0).tan();
    if back >= lu.min(lv) - SAME_MM {
        return Err(format!("a radius of {radius:.3} mm does not fit this corner: it takes {back:.3} mm of each line"));
    }
    for l in pair {
        release_offsets(sk, l);
        release_extent(sk, l);
    }
    let centre = at + ((u + v).normalized().ok_or(none)?) * (radius / (turn / 2.0).sin());
    let (ta, tb) = (at + u * back, at + v * back);
    let pa = sk.add_point(ta, None).map_err(text)?;
    let pb = sk.add_point(tb, None).map_err(text)?;
    for (l, new) in pair.into_iter().zip([pa, pb]) {
        if let Some(c) = sk.curves.get_mut(l) {
            c.kind.map_points(&|q| if q == p { new } else { q });
        }
    }
    let arc = if (ta - centre).cross(tb - centre) > 0.0 {
        sk.add_arc(centre, ta, tb, [None, Some(pa), Some(pb)], None)
    } else {
        sk.add_arc(centre, tb, ta, [None, Some(pb), Some(pa)], None)
    }
    .map_err(text)?;
    for l in pair {
        sk.add_constraint(ConstraintKind::Tangent { a: l, b: arc }, None).map_err(text)?;
    }
    sk.add_constraint(ConstraintKind::Radius { c: arc, value: radius }, None).map_err(text)?;
    // Sizes to the sharp corner still measure to it.
    let measured = p == 0 || sk.points[p].fixed || sk.constraints.iter().any(|k| k.kind.refers_to_point(p));
    if measured {
        for c in pair {
            sk.add_constraint(ConstraintKind::PointOnCurve { p, c }, None).map_err(text)?;
        }
    }
    drop_loose_points(sk);
    Ok(arc)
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

/// Make the curves construction lines, or cut lines again when all of them
/// are construction lines.
pub fn toggle_construction(sk: &mut Sketch, curves: &[usize]) {
    let on = !curves.iter().all(|i| sk.curves.get(*i).is_some_and(|c| c.construction));
    for i in curves {
        if let Some(c) = sk.curves.get_mut(*i) {
            c.construction = on;
        }
    }
}
