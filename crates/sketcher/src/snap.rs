//! Where the pointer lands: on a point of the sketch, the middle of a line, a
//! crossing, a curve, the part under the sketch, or the grid.
//! Provenance: see the crate root.

use solidcraft_geom::prelude::*;
use solidcraft_sketch::nearest_curve_intersection;

use crate::{ConstraintKind, CurveKind, Shape, Sketch, Vec2};

/// What of the part and the stock can be seen and snapped to, in the sketch's
/// plane. It is looked at only: nothing of it is in the sketch.
#[derive(Clone, Debug, Default)]
pub struct Reference {
    pub edges: Vec<Shape>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapKind {
    Point,
    Origin,
    Middle,
    Crossing,
    Curve,
    PartPoint,
    PartCentre,
    PartEdge,
    Grid,
    Free,
}

impl SnapKind {
    /// What the pointer says while it is there.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            SnapKind::Point => "point",
            SnapKind::Origin => "origin",
            SnapKind::Middle => "midpoint",
            SnapKind::Crossing => "crossing",
            SnapKind::Curve => "on curve",
            SnapKind::PartPoint => "part corner",
            SnapKind::PartCentre => "part centre",
            SnapKind::PartEdge => "part edge",
            SnapKind::Grid | SnapKind::Free => "",
        }
    }
}

/// A place the pointer stands for, and what holds a point placed there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub at: Vec2,
    pub kind: SnapKind,
    /// The sketch point it is.
    pub point: Option<usize>,
    /// The curves it lies on.
    pub on: [Option<usize>; 2],
}

impl Snap {
    #[must_use]
    pub fn free(at: Vec2) -> Self {
        Snap { at, kind: SnapKind::Free, point: None, on: [None, None] }
    }

    /// The same hold at no place of the sketch: a typed size moved it.
    #[must_use]
    pub fn moved(self, at: Vec2) -> Self {
        if at.dist(self.at) <= crate::SAME_MM { self } else { Snap::free(at) }
    }

    /// The sketch point for this place: the one that is there, or a new one
    /// that the curves it lies on hold.
    pub(crate) fn place(&self, sk: &mut Sketch) -> Result<usize, String> {
        if let Some(p) = self.point.filter(|p| *p < sk.points.len()) {
            return Ok(p);
        }
        let p = sk.add_point(self.at, None).map_err(|e| e.to_string())?;
        Ok(p)
    }

    /// Hold the point `p` where the pointer found it.
    pub(crate) fn hold(&self, sk: &mut Sketch, p: usize) {
        if self.point.is_some() {
            return;
        }
        for c in self.on.into_iter().flatten() {
            if sk.curves.get(c).is_none_or(|k| k.kind.uses(p)) {
                continue;
            }
            let middle = self.kind == SnapKind::Middle;
            crate::guess(sk, if middle { ConstraintKind::Midpoint { p, l: c } } else { ConstraintKind::PointOnCurve { p, c } });
        }
    }
}

fn nearest<T: Copy>(p: Vec2, tol: f64, all: impl Iterator<Item = (Vec2, T)>) -> Option<(Vec2, T)> {
    all.map(|(q, t)| (q.dist(p), q, t)).filter(|(d, ..)| *d <= tol).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, q, t)| (q, t))
}

fn ends(shape: &Shape) -> Option<[Vec2; 2]> {
    (!shape.is_full()).then(|| {
        let (a, b) = shape.range();
        [shape.point(a), shape.point(b)]
    })
}

/// The place for a pointer at `p`: the strongest thing within `tol`, else the
/// grid of `grid` mm, else `p` itself. `skip` is a point being dragged or drawn.
#[must_use]
pub fn snap(sk: &Sketch, part: &Reference, p: Vec2, tol: f64, grid: Option<f64>, skip: Option<usize>) -> Snap {
    let points = sk.points.iter().enumerate().filter(|(i, _)| Some(*i) != skip).map(|(i, q)| (q.pos, i));
    if let Some((at, i)) = nearest(p, tol, points) {
        return Snap { at, kind: if i == 0 { SnapKind::Origin } else { SnapKind::Point }, point: Some(i), on: [None, None] };
    }
    let free = |i: usize| skip.is_none_or(|s| sk.curves.get(i).is_none_or(|c| !c.kind.uses(s)));
    let middles = sk.curves.iter().enumerate().filter(|(i, _)| free(*i)).filter_map(|(i, c)| match c.kind {
        CurveKind::Line { a, b } => Some(((sk.point(a)? + sk.point(b)?) * 0.5, i)),
        _ => None,
    });
    if let Some((at, i)) = nearest(p, tol, middles) {
        return Snap { at, kind: SnapKind::Middle, point: None, on: [Some(i), None] };
    }
    if let Some((at, a, b)) = nearest_curve_intersection(sk, p, tol)
        && free(a)
        && free(b)
    {
        return Snap { at, kind: SnapKind::Crossing, point: None, on: [Some(a), Some(b)] };
    }
    let corners = part.edges.iter().filter_map(ends).flatten().map(|q| (q, SnapKind::PartPoint));
    let centres = part.edges.iter().filter_map(|e| if let Shape::Round { c, .. } = e { Some((*c, SnapKind::PartCentre)) } else { None });
    if let Some((at, kind)) = nearest(p, tol, corners.chain(centres)) {
        return Snap { at, kind, point: None, on: [None, None] };
    }
    let on = |shape: &Shape| {
        let d = shape.dist(p);
        (d <= tol).then(|| (d, shape.project(p)))
    };
    let curve = (0..sk.curves.len()).filter(|i| free(*i)).filter_map(|i| on(&sk.shape(i)?).map(|(d, q)| (d, q, i))).min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, at, i)) = curve {
        return Snap { at, kind: SnapKind::Curve, point: None, on: [Some(i), None] };
    }
    if let Some((_, at)) = part.edges.iter().filter_map(on).min_by(|a, b| a.0.total_cmp(&b.0)) {
        return Snap { at, kind: SnapKind::PartEdge, point: None, on: [None, None] };
    }
    match grid.filter(|g| *g > 0.0) {
        Some(g) => Snap { kind: SnapKind::Grid, ..Snap::free(Vec2::new((p.x / g).round() * g, (p.y / g).round() * g)) },
        None => Snap::free(p),
    }
}
