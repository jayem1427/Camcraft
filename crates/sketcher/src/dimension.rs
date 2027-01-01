//! Sizes and constraints between what the user picked.
//! Provenance: see the crate root.

use solidcraft_geom::prelude::*;
use solidcraft_sketch::{
    DimFrame, Hold, LinearAxis, dim_frame, dim_frame_at, dim_layout_reaching, dim_reach, encode_text, in_sector, linear_axis, measure_dimension, solve_holding,
};

use crate::{ConstraintKind, CurveKind, DimLayout, Ent, Sketch, Vec2};

/// What the user can ask of the picked points and curves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Level,
    Upright,
    Coincident,
    Parallel,
    Perpendicular,
    Tangent,
    Equal,
    Concentric,
    Midpoint,
    Collinear,
    Symmetric,
    Fix,
}

impl Relation {
    pub const ALL: [Relation; 12] = [
        Relation::Level,
        Relation::Upright,
        Relation::Coincident,
        Relation::Parallel,
        Relation::Perpendicular,
        Relation::Tangent,
        Relation::Equal,
        Relation::Concentric,
        Relation::Midpoint,
        Relation::Collinear,
        Relation::Symmetric,
        Relation::Fix,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Relation::Level => "Horizontal",
            Relation::Upright => "Vertical",
            Relation::Coincident => "Coincident",
            Relation::Parallel => "Parallel",
            Relation::Perpendicular => "Perpendicular",
            Relation::Tangent => "Tangent",
            Relation::Equal => "Equal",
            Relation::Concentric => "Concentric",
            Relation::Midpoint => "Midpoint",
            Relation::Collinear => "Collinear",
            Relation::Symmetric => "Symmetric",
            Relation::Fix => "Fix",
        }
    }

    /// What to pick for it.
    #[must_use]
    pub fn needs(self) -> &'static str {
        match self {
            Relation::Level | Relation::Upright => "pick one or more lines, or two points",
            Relation::Coincident => "pick two points, or a point and a curve",
            Relation::Parallel | Relation::Perpendicular | Relation::Collinear => "pick two lines",
            Relation::Tangent => "pick a line and an arc or circle, or two arcs or circles",
            Relation::Equal => "pick two lines, or two arcs or circles",
            Relation::Concentric => "pick two arcs or circles",
            Relation::Midpoint => "pick a point and a line",
            Relation::Symmetric => "pick two points and the line between them",
            Relation::Fix => "pick one or more points or curves",
        }
    }

    /// The mark beside a curve that it holds.
    #[must_use]
    pub fn mark(kind: &ConstraintKind) -> Option<&'static str> {
        use ConstraintKind::*;
        Some(match kind {
            Horizontal { .. } | HorizontalPoints { .. } => "H",
            Vertical { .. } | VerticalPoints { .. } => "V",
            Parallel { .. } => "//",
            Perpendicular { .. } => "L",
            Tangent { .. } => "T",
            Equal { .. } => "=",
            Concentric { .. } => "O",
            Midpoint { .. } => "M",
            Collinear { .. } => "--",
            Symmetric { .. } | SymmetricLines { .. } => "S",
            Fix { .. } => "F",
            _ => return None,
        })
    }
}

fn is_line(sk: &Sketch, i: usize) -> bool {
    matches!(sk.curves.get(i).map(|c| &c.kind), Some(CurveKind::Line { .. }))
}

fn is_round(sk: &Sketch, i: usize) -> bool {
    matches!(sk.curves.get(i).map(|c| &c.kind), Some(CurveKind::Circle { .. } | CurveKind::Arc { .. }))
}

fn split(sk: &Sketch, picks: &[Ent]) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let (mut points, mut lines, mut rounds) = (Vec::new(), Vec::new(), Vec::new());
    for e in picks {
        match *e {
            Ent::Point(p) => points.push(p),
            Ent::Curve(c) if is_line(sk, c) => lines.push(c),
            Ent::Curve(c) if is_round(sk, c) => rounds.push(c),
            Ent::Curve(_) => {}
        }
    }
    (points, lines, rounds)
}

/// Hold the picks so. The first pick stays where it is when it can.
///
/// # Errors
/// What to pick for it, or that the solver does not take it.
pub fn relate(sk: &mut Sketch, relation: Relation, picks: &[Ent]) -> Result<(), String> {
    use ConstraintKind as K;
    let (p, l, r) = split(sk, picks);
    let all: Vec<K> = match (relation, p.as_slice(), l.as_slice(), r.as_slice()) {
        (Relation::Level, [], lines @ [_, ..], []) => lines.iter().map(|l| K::Horizontal { l: *l }).collect(),
        (Relation::Upright, [], lines @ [_, ..], []) => lines.iter().map(|l| K::Vertical { l: *l }).collect(),
        (Relation::Level, &[p, q], [], []) => vec![K::HorizontalPoints { p, q }],
        (Relation::Upright, &[p, q], [], []) => vec![K::VerticalPoints { p, q }],
        (Relation::Coincident, &[p, q], [], []) => vec![K::Coincident { p, q }],
        (Relation::Coincident, &[p], &[c], []) | (Relation::Coincident, &[p], [], &[c]) => vec![K::PointOnCurve { p, c }],
        (Relation::Parallel, [], [a, rest @ ..], []) if !rest.is_empty() => rest.iter().map(|b| K::Parallel { a: *a, b: *b }).collect(),
        (Relation::Collinear, [], [a, rest @ ..], []) if !rest.is_empty() => rest.iter().map(|b| K::Collinear { a: *a, b: *b }).collect(),
        (Relation::Perpendicular, [], &[a, b], []) => vec![K::Perpendicular { a, b }],
        (Relation::Tangent, [], &[a], &[b]) | (Relation::Tangent, [], [], &[a, b]) => vec![K::Tangent { a, b }],
        (Relation::Equal, [], [a, rest @ ..], []) | (Relation::Equal, [], [], [a, rest @ ..]) if !rest.is_empty() => {
            rest.iter().map(|b| K::Equal { a: *a, b: *b }).collect()
        }
        (Relation::Concentric, [], [], [a, rest @ ..]) if !rest.is_empty() => rest.iter().map(|b| K::Concentric { a: *a, b: *b }).collect(),
        (Relation::Midpoint, &[p], &[l], []) => vec![K::Midpoint { p, l }],
        (Relation::Symmetric, &[p, q], &[l], []) => vec![K::Symmetric { p, q, l }],
        (Relation::Fix, ..) if !picks.is_empty() => {
            let mut points = p.clone();
            points.extend(l.iter().chain(&r).filter_map(|c| sk.curves.get(*c)).flat_map(|c| c.kind.point_ids()));
            points.sort_unstable();
            points.dedup();
            points.into_iter().filter(|p| *p != 0).map(|p| K::Fix { p }).collect()
        }
        _ => return Err(format!("{}: {}", relation.label(), relation.needs())),
    };
    for kind in all {
        sk.add_constraint(kind, None).map_err(|e| e.to_string())?;
    }
    // Only a start for the edit's own solve: the second pick goes to the first.
    let hold = match picks.first() {
        Some(Ent::Point(p)) => Hold { points: vec![*p], radii: Vec::new() },
        Some(Ent::Curve(c)) => Hold { points: sk.curves.get(*c).map(|c| c.kind.point_ids()).unwrap_or_default(), radii: vec![*c] },
        None => Hold::default(),
    };
    let _ = solve_holding(sk, &hold);
    Ok(())
}

/// The size that the picks and the place of its text ask for, with the value
/// it has now. `None` while the picks say no size.
#[must_use]
pub fn dimension(sk: &Sketch, picks: &[Ent], text: Vec2) -> Option<ConstraintKind> {
    use ConstraintKind as K;
    let (points, lines, rounds) = split(sk, picks);
    let centre = |c: usize| sk.curves.get(c).and_then(|c| if let CurveKind::Circle { c, .. } | CurveKind::Arc { c, .. } = c.kind { Some(c) } else { None });
    let between = |p: usize, q: usize| -> Option<K> {
        let (a, b) = (sk.point(p)?, sk.point(q)?);
        Some(match linear_axis(a, b, text) {
            LinearAxis::Aligned => K::Distance { p, q, value: 0.0 },
            LinearAxis::Horizontal => K::DistanceX { p, q, value: 0.0 },
            LinearAxis::Vertical => K::DistanceY { p, q, value: 0.0 },
        })
    };
    let kind = match (points.as_slice(), lines.as_slice(), rounds.as_slice()) {
        ([], &[l], []) => {
            let CurveKind::Line { a, b } = sk.curves.get(l)?.kind else { return None };
            match between(a, b)? {
                K::Distance { .. } => K::Length { l, value: 0.0 },
                // A level line has no height to measure, and an upright one no width.
                other if measure_dimension(sk, &other)?.abs() < 1e-3 => K::Length { l, value: 0.0 },
                _ if sk.constraints.iter().any(|k| matches!(k.kind, K::Horizontal { l: m } | K::Vertical { l: m } if m == l)) => K::Length { l, value: 0.0 },
                other => other,
            }
        }
        ([], [], &[c]) => {
            if matches!(sk.curves.get(c)?.kind, CurveKind::Arc { .. }) { K::Radius { c, value: 0.0 } } else { K::Diameter { c, value: 0.0 } }
        }
        (&[p, q], [], []) => between(p, q)?,
        (&[p], &[l], []) => K::PointLineDistance { p, l, value: 0.0 },
        (&[p], [], &[c]) => between(centre(c)?, p)?,
        ([], &[l], &[c]) => K::PointLineDistance { p: centre(c)?, l, value: 0.0 },
        ([], [], &[a, b]) => between(centre(a)?, centre(b)?)?,
        ([], &[a, b], []) => {
            let ends = |l: usize| if let Some(CurveKind::Line { a, b }) = sk.curves.get(l).map(|c| &c.kind) { Some((*a, *b)) } else { None };
            let (ea, eb) = (ends(a)?, ends(b)?);
            let way = |(p, q): (usize, usize)| (sk.point(q)? - sk.point(p)?).normalized();
            if way(ea)?.cross(way(eb)?).abs() < 1e-4 {
                K::PointLineDistance { p: eb.0, l: a, value: 0.0 }
            } else {
                angle_at(sk, a, b, text)?
            }
        }
        _ => return None,
    };
    let now = measure_dimension(sk, &kind)?;
    let mut kind = kind;
    if now < 0.0 {
        kind = turned(kind)?;
    }
    kind.set_value(now.abs());
    Some(kind)
}

/// The same size measured the other way.
fn turned(kind: ConstraintKind) -> Option<ConstraintKind> {
    use ConstraintKind::*;
    Some(match kind {
        DistanceX { p, q, value } => DistanceX { p: q, q: p, value },
        DistanceY { p, q, value } => DistanceY { p: q, q: p, value },
        other => other,
    })
}

/// The angle between two lines on the side of `text`.
fn angle_at(sk: &Sketch, a: usize, b: usize, text: Vec2) -> Option<ConstraintKind> {
    let mut best: Option<(f64, ConstraintKind)> = None;
    for (a, b) in [(a, b), (b, a)] {
        for flip in [false, true] {
            let mut kind = ConstraintKind::Angle { a, b, value: 0.0, flip };
            let Some(value) = measure_dimension(sk, &kind) else { continue };
            if !(1e-4..std::f64::consts::PI - 1e-4).contains(&value) {
                continue;
            }
            kind.set_value(value);
            let Some(DimFrame::Angular { vertex, .. }) = dim_frame(sk, &kind) else { continue };
            let Some(DimFrame::Angular { d0, sweep, .. }) = dim_frame_at(sk, &kind, Some(text - vertex)) else { continue };
            if in_sector(d0, sweep, text - vertex) {
                return Some(kind);
            }
            if best.as_ref().is_none_or(|(v, _)| value < *v) {
                best = Some((value, kind));
            }
        }
    }
    best.map(|(_, k)| k)
}

/// How a dimension is drawn when one screen pixel is `px` mm: `half` is half
/// the size of its text, mm.
#[must_use]
pub fn layout(sk: &Sketch, kind: &ConstraintKind, text: Option<Vec2>, px: f64, half: Vec2) -> Option<DimLayout> {
    let frame = dim_frame_at(sk, kind, text)?;
    Some(dim_layout_reaching(&frame, text, px, half, dim_reach(sk, kind)))
}

/// `at` as the place of the text that a dimension keeps.
#[must_use]
pub fn text_of(sk: &Sketch, kind: &ConstraintKind, at: Vec2) -> Option<Vec2> {
    Some(encode_text(&dim_frame(sk, kind)?, at))
}

/// A dimension's value: mm, or degrees for an angle.
#[must_use]
pub fn value_of(kind: &ConstraintKind) -> Option<f64> {
    let v = kind.value()?;
    Some(if kind.is_angle() { v.to_degrees() } else { v })
}

/// A typed value, in the solver's unit.
#[must_use]
pub fn angle_of(kind: &ConstraintKind, typed: f64) -> f64 {
    if kind.is_angle() { typed.to_radians() } else { typed }
}
