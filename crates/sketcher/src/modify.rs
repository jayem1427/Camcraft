//! Trim, fillet and construction lines.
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
