//! What stays where it is when a size changes: all that the size does not name.
//! Provenance: see the crate root. Our own geometry: two lines and the circle
//! that touches both.
//!
//! The solver shares a change out over every point that is free. With no other
//! size in the sketch, a new corner radius would then move the two lines of the
//! corner, and the outline would be cut larger. So:
//!
//! - **A rounded corner keeps its lines**: the arc is put between them anew. A
//!   radius that needs more than a whole line is refused.
//! - **The rest is held** as far as the sketch lets it: centres and other points
//!   that no cut line ends on, and the first point that the size names.

use solidcraft_geom::prelude::*;
use solidcraft_sketch::{Analysis, DrivingValues, Hold, solve_with};

use crate::{ConstraintKind, CurveKind, SAME_MM, Sketch, Vec2};

/// The sizes of `sk` that are not as they were in `old`.
fn changed<'a>(sk: &'a Sketch, old: &DrivingValues) -> Vec<&'a ConstraintKind> {
    let same = |id: &String, v: &f64| old.get(id).is_some_and(|o| (o - v).abs() <= 1e-12);
    let now = sk.driving_values();
    sk.constraints.iter().filter(|k| k.kind.is_dimension() && now.get(&k.id).is_some_and(|v| !same(&k.id, v))).map(|k| &k.kind).collect()
}

/// Put `sk`, whose sizes changed from `old`, in its new shape with the rest
/// held. False, with `sk` as it was: the rest cannot all stay.
///
/// # Errors
/// A radius that does not fit its corner.
pub(crate) fn hold_the_rest(sk: &mut Sketch, old: &DrivingValues) -> Result<bool, String> {
    let sizes: Vec<ConstraintKind> = changed(sk, old).into_iter().cloned().collect();
    if sizes.is_empty() {
        return Ok(false);
    }
    let mut next = sk.clone();
    for kind in &sizes {
        let (ConstraintKind::Radius { c, value } | ConstraintKind::Diameter { c, value }) = *kind else { continue };
        let radius = if matches!(kind, ConstraintKind::Diameter { .. }) { value / 2.0 } else { value };
        for arc in equal_to(sk, c) {
            round_anew(sk, &mut next, arc, radius);
        }
    }
    if let Some(l) = turned_line(sk, &next) {
        if sizes.iter().all(|k| matches!(k, ConstraintKind::Radius { .. } | ConstraintKind::Diameter { .. })) {
            let long = sk.curves[l].kind.ends().and_then(|(a, b)| Some(sk.point(a)?.dist(sk.point(b)?))).unwrap_or_default();
            return Err(format!("this radius does not fit its corner: it takes more of a line than the {long:.3} mm that are there"));
        }
        next = sk.clone();
    }
    let centres = loose_ends(sk);
    let firsts: Vec<usize> = sizes.iter().flat_map(|k| anchors(sk, k)).collect();
    let both: Vec<usize> = centres.iter().chain(&firsts).copied().collect();
    for points in [both, centres, firsts] {
        let hold = Hold { points, radii: Vec::new() };
        let mut tried = next.clone();
        if solved(&mut tried, &hold) && turned_line(sk, &tried).is_none() {
            quieten(sk, &mut tried, &hold);
            *sk = tried;
            return Ok(true);
        }
    }
    Ok(false)
}

fn solved(sk: &mut Sketch, hold: &Hold) -> bool {
    solve_with(sk, hold, None, Analysis::StatusOnly, None).keeps_orientation()
}

/// The solver steps along curved ways (a tangent arc), so a wide move in one
/// direction leaves a trace in the other. Put each coordinate that hardly
/// moved back to where it was, and solve again from there.
fn quieten(was: &Sketch, sk: &mut Sketch, hold: &Hold) {
    const TRACE: f64 = 0.02;
    for _ in 0..4 {
        let way: Vec<Vec2> = was.points.iter().zip(sk.points.iter()).map(|(a, b)| b.pos - a.pos).collect();
        let most = way.iter().fold(0.0_f64, |m, d| m.max(d.x.abs()).max(d.y.abs()));
        let trace = |d: f64| d.abs() > 1e-9 && d.abs() < most * TRACE;
        if !way.iter().any(|d| trace(d.x) || trace(d.y)) {
            return;
        }
        let mut next = sk.clone();
        for ((p, old), d) in next.points.iter_mut().zip(&was.points).zip(&way) {
            if trace(d.x) {
                p.pos.x = old.pos.x;
            }
            if trace(d.y) {
                p.pos.y = old.pos.y;
            }
        }
        if !solved(&mut next, hold) {
            return;
        }
        *sk = next;
    }
}

/// The curve `c` and the ones that are held equal to it.
fn equal_to(sk: &Sketch, c: usize) -> Vec<usize> {
    let mut all = vec![c];
    let mut i = 0;
    while let Some(now) = all.get(i).copied() {
        for k in &sk.constraints {
            if let ConstraintKind::Equal { a, b } = k.kind {
                let other = if a == now { b } else if b == now { a } else { continue };
                if !all.contains(&other) {
                    all.push(other);
                }
            }
        }
        i += 1;
    }
    all
}

/// The line that ends at point `p` and is tangent to `arc` there, as the
/// direction from its other end to `p`.
fn tangent_line(sk: &Sketch, arc: usize, p: usize) -> Option<Vec2> {
    sk.constraints.iter().find_map(|k| {
        let ConstraintKind::Tangent { a, b } = k.kind else { return None };
        let line = if a == arc { b } else if b == arc { a } else { return None };
        let CurveKind::Line { a, b } = sk.curves.get(line)?.kind else { return None };
        let far = if a == p { b } else if b == p { a } else { return None };
        (sk.point(p)? - sk.point(far)?).normalized()
    })
}

/// The sharp corner of two lines that `arc` rounds, and the directions of the
/// lines to it. `None` for every other arc.
fn corner_of(sk: &Sketch, arc: usize) -> Option<(Vec2, Vec2, Vec2)> {
    let CurveKind::Arc { a, b, .. } = sk.curves.get(arc)?.kind else { return None };
    let (pa, pb) = (sk.point(a)?, sk.point(b)?);
    let (u, v) = (tangent_line(sk, arc, a)?, tangent_line(sk, arc, b)?);
    let cross = u.cross(v);
    if cross.abs() < 1e-6 {
        return None;
    }
    let (s, t) = ((pb - pa).cross(v) / cross, (pb - pa).cross(u) / cross);
    // The long way round has no corner: the lines do not meet past the arc.
    (s > 0.0 && t > 0.0).then_some((pa + u * s, u, v))
}

/// When `arc` rounds the corner of two lines: move it in `next` so that it
/// rounds the same corner with `radius`, and the lines stay where they are.
fn round_anew(sk: &Sketch, next: &mut Sketch, arc: usize, radius: f64) -> Option<()> {
    let CurveKind::Arc { c, a, b } = sk.curves.get(arc)?.kind else { return None };
    let (corner, u, v) = corner_of(sk, arc)?;
    if [a, b, c].iter().any(|p| sk.point_locked(*p)) {
        return None;
    }
    let half = (u.dot(v).clamp(-1.0, 1.0)).acos() / 2.0;
    let back = radius / half.tan();
    let centre = corner - (u + v).normalized()? * (radius / half.sin());
    for (p, at) in [(a, corner - u * back), (b, corner - v * back), (c, centre)] {
        next.points.get_mut(p)?.pos = at;
    }
    Some(())
}

/// A cut or construction line of `next` that runs against what it was, or that
/// has no length left.
fn turned_line(was: &Sketch, next: &Sketch) -> Option<usize> {
    (0..was.curves.len()).find(|l| {
        let CurveKind::Line { a, b } = was.curves[*l].kind else { return false };
        let way = |sk: &Sketch| Some(sk.point(b)? - sk.point(a)?);
        let (Some(old), Some(new)) = (way(was), way(next)) else { return false };
        old.len() > SAME_MM && (new.len() <= SAME_MM || (new.len() < old.len() && old.dot(new) < 0.0))
    })
}

/// The points that no cut line or arc ends on: the centres, and what only
/// construction lines use. The centre of a rounded corner goes with its corner.
fn loose_ends(sk: &Sketch) -> Vec<usize> {
    let mut free = vec![true; sk.points.len()];
    for (a, b) in sk.curves.iter().filter(|c| !c.construction).filter_map(|c| c.kind.ends()) {
        for p in [a, b] {
            if let Some(f) = free.get_mut(p) {
                *f = false;
            }
        }
    }
    for (i, curve) in sk.curves.iter().enumerate() {
        if let CurveKind::Arc { c, .. } = curve.kind
            && corner_of(sk, i).is_some()
            && let Some(f) = free.get_mut(c)
        {
            *f = false;
        }
    }
    (0..free.len()).filter(|i| free[*i]).collect()
}

/// What the size `kind` is measured from.
fn anchors(sk: &Sketch, kind: &ConstraintKind) -> Vec<usize> {
    let ends = |l: usize| sk.curves.get(l).map_or_else(Vec::new, |c| c.kind.point_ids());
    match *kind {
        ConstraintKind::PointLineDistance { l, .. } => ends(l),
        ConstraintKind::Angle { a, .. } => ends(a),
        ConstraintKind::Radius { .. } | ConstraintKind::Diameter { .. } | ConstraintKind::OffsetDistance { .. } => Vec::new(),
        _ => sk.constraint_points(kind).into_iter().take(1).collect(),
    }
}
