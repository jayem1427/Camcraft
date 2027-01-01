//! Which B-rep face of a revised STEP model is which face of the old one.
//!
//! A STEP file has no lasting face names. This module gives both revisions
//! names that say the same face ([`records`]), so the one follow law of
//! [`crate::source_follow`] and [`crate::source_chains`] can read them: a
//! pair of faces that is surely the same face gets one name, and every other
//! face gets a name that the other revision does not have.
//!
//! Provenance: our own rule over the face tables of [`crate::brep_faces`].
//! No vendor material consulted.
//!
//! ## The law here
//!
//! A wrong pair sends a tool to the wrong place; a missed pair only asks for
//! a new pick. So a pair must pass every rule, and anything else is a
//! [`Why`]:
//!
//! - Both faces lie on one plane, cylinder or cone, with the material on the
//!   same side. A spline or any other surface is never paired, and neither is
//!   a face of a body that is not a closed solid.
//! - Their outlines overlap in at least half of the larger one
//!   ([`MIN_SHARE`]). Two features can meet on one plane after an edit: a
//!   ledge raised to the height of the old top, or a part that moved down.
//! - No second face on that surface overlaps either of them. A face that was
//!   cut in two has no one answer.
//! - Their neighbours agree: a neighbour that is paired must still be a
//!   neighbour, both ways. A new pocket floor at the
//!   height of the old top overlaps it, but the outer walls do not reach it.
//!   The neighbours that stayed must also hold the face in place: between two
//!   parallel walls alone it could be another face that slid in, so a flat
//!   face needs walls in two directions, and a round one a face at an end.
//!   One thing excuses a lost neighbour: a new face laid between two faces
//!   that hardly changed (a chamfer or a fillet on their edge).

pub mod shift;

use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};

use crate::brep_faces::{BodyKind, BrepFaces, FaceSurface};
use crate::geometry::Triangle;
use crate::source_faces::{FaceName, SourceFaces};

/// Two surfaces nearer than this are one (mm).
const SAME_MM: f64 = 1e-3;
/// The sine between two directions that still are one direction.
const SAME_DIR: f64 = 1e-5;
/// The overlap of a pair, as a share of the larger face.
const MIN_SHARE: f64 = 0.5;
/// The overlap of two faces that hardly changed.
const ALMOST_WHOLE: f64 = 0.9;
/// The sine past which two directions hold a face in place.
const HOLDS: f64 = 0.1;
/// Cells of the sampling grid on each side.
const GRID: usize = 128;
/// A face, or an overlap, of fewer cells is too thin to judge.
const MIN_CELLS: usize = 24;

/// Why an old face has no partner in the new model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The face is not a plane, cylinder or cone of a closed solid.
    Unreadable,
    /// No new face lies on its surface where it was.
    Moved,
    /// A new face is there, but it is not surely the same one.
    Unsure,
}

impl Why {
    /// The reason in a few words, for the re-import report.
    #[must_use]
    pub fn reason(self) -> &'static str {
        match self {
            Why::Unreadable => "its surface is not a plane, cylinder or cone that can be compared",
            Why::Moved => "no face lies on its surface now",
            Why::Unsure => "a face lies on its surface now, but it is not surely the same one",
        }
    }
}

/// The new face of each old face, or why it has none.
pub type Pairs = Vec<Result<u32, Why>>;

/// One revision: its face table and the facets it was made from.
pub type Side<'a> = (&'a BrepFaces, &'a [Triangle]);

type V = [f64; 3];

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V) -> Option<V> {
    let l = len(a);
    (l.is_finite() && l > 1e-12).then(|| a.map(|v| v / l))
}

/// A surface with unit directions. For a plane `dir` is its normal.
#[derive(Clone, Copy, Debug)]
struct Surface {
    kind: Kind,
    at: V,
    dir: V,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Plane,
    /// The radius at `at`, and its slope along `dir` (0 for a cylinder).
    Round { radius: f64, slope: f64 },
}

impl Surface {
    fn of(s: &FaceSurface) -> Option<Self> {
        let (kind, at, dir) = match *s {
            FaceSurface::Plane { origin, normal } => (Kind::Plane, origin, normal),
            FaceSurface::Cylinder { origin, axis, radius } => (Kind::Round { radius, slope: 0.0 }, origin, axis),
            FaceSurface::Cone { origin, axis, radius_at_origin, half_angle } => {
                (Kind::Round { radius: radius_at_origin, slope: half_angle.tan() }, origin, axis)
            }
            FaceSurface::Spline | FaceSurface::Other => return None,
        };
        Some(Surface { kind, at, dir: unit(dir)? })
    }

    fn radius_at(&self, v: f64) -> f64 {
        match self.kind {
            Kind::Plane => 0.0,
            Kind::Round { radius, slope } => radius + v * slope,
        }
    }

    /// `other` is this surface, near the points `near` of the old face.
    fn same(&self, other: &Surface, near: &[V; 2]) -> bool {
        if len(cross(self.dir, other.dir)) > SAME_DIR {
            return false;
        }
        match (self.kind, other.kind) {
            (Kind::Plane, Kind::Plane) => near
                .iter()
                .all(|&p| (dot(sub(p, self.at), self.dir) * dot(self.dir, other.dir).signum() - dot(sub(p, other.at), other.dir)).abs() <= SAME_MM),
            (Kind::Round { .. }, Kind::Round { .. }) => near.iter().all(|&p| {
                // The point of this axis beside `p`, seen from the other axis.
                let v = dot(sub(p, self.at), self.dir);
                let on: V = std::array::from_fn(|k| self.at[k] + v * self.dir[k]);
                let d = sub(on, other.at);
                let w = dot(d, other.dir);
                let off = len(cross(d, other.dir));
                off <= SAME_MM && (self.radius_at(v) - other.radius_at(w)).abs() <= SAME_MM
            }),
            _ => false,
        }
    }
}

/// A face made ready: its surface, which side is out, its box corners and
/// its facets.
struct Ready<'a> {
    surface: Surface,
    /// The facets face along `dir` (a plane) or away from the axis (round).
    outward: bool,
    near: [V; 2],
    facets: Vec<&'a Triangle>,
}

fn corners(t: &Triangle) -> [V; 3] {
    [t.a, t.b, t.c].map(|p| [p.x, p.y, p.z])
}

fn ready<'a>((table, facets): Side<'a>) -> Vec<Option<Ready<'a>>> {
    let mut of_face: Vec<Vec<&Triangle>> = vec![Vec::new(); table.faces.len()];
    for r in &table.ranges {
        let slot = usize::try_from(r.face).ok().and_then(|f| of_face.get_mut(f));
        if let (Some(slot), Some(run)) = (slot, facets.get(r.start..r.end)) {
            slot.extend(run);
        }
    }
    let solid = |body: u32| usize::try_from(body).ok().and_then(|b| table.bodies.get(b)).is_some_and(|b| b.kind == BodyKind::Solid);
    let one = |face: &crate::brep_faces::BrepFace, facets: Vec<&'a Triangle>| {
        let surface = Surface::of(&face.surface).filter(|_| solid(face.body) && !facets.is_empty())?;
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        let mut side = 0.0;
        for t in &facets {
            let [a, b, c] = corners(t);
            for p in [a, b, c] {
                lo = std::array::from_fn(|k| lo[k].min(p[k]));
                hi = std::array::from_fn(|k| hi[k].max(p[k]));
            }
            let n = cross(sub(b, a), sub(c, a));
            let out = match surface.kind {
                Kind::Plane => surface.dir,
                Kind::Round { .. } => {
                    let mid: V = std::array::from_fn(|k| (a[k] + b[k] + c[k]) / 3.0 - surface.at[k]);
                    let v = dot(mid, surface.dir);
                    std::array::from_fn(|k| mid[k] - v * surface.dir[k])
                }
            };
            side += dot(n, out);
        }
        (side.is_finite() && side != 0.0).then_some(Ready { surface, outward: side > 0.0, near: [lo, hi], facets })
    };
    table.faces.iter().zip(of_face).map(|(f, t)| one(f, t)).collect()
}

/// Two boxes with a gap between them: their faces cannot overlap.
fn apart(a: &[V; 2], b: &[V; 2]) -> bool {
    (0..3).any(|k| a[0][k] > b[1][k] + SAME_MM || b[0][k] > a[1][k] + SAME_MM)
}

/// The cells of a grid over a surface that each of two faces covers.
struct Overlap {
    old: usize,
    new: usize,
    both: usize,
}

impl Overlap {
    /// The overlap as a share of the larger face.
    fn share(&self) -> f64 {
        #[allow(clippy::cast_precision_loss)] // at most GRID * GRID
        let (both, whole) = (self.both as f64, self.old.max(self.new).max(1) as f64);
        both / whole
    }

    /// More than the grid's own noise along a common border.
    fn real(&self) -> bool {
        self.both > 2 && self.both.saturating_mul(200) > self.old.min(self.new)
    }
}

/// Lay `old` and `new` on the surface of `old` and sample both. `None` when
/// they cannot be laid flat (a cone's tip), or one is too thin to sample.
fn overlap(old: &Ready, new: &Ready) -> Option<Overlap> {
    let s = &old.surface;
    // The grid stands square to the longest side of a facet, so a thin strip
    // is not stepped over.
    let mut along = ([0.0; 3], -1.0);
    for t in &old.facets {
        let [a, b, c] = corners(t);
        for (p, q) in [(a, b), (b, c), (c, a)] {
            let d = sub(q, p);
            let d = std::array::from_fn(|k| d[k] - dot(d, s.dir) * s.dir[k]);
            if len(d) > along.1 {
                along = (d, len(d));
            }
        }
    }
    let x = unit(along.0)?;
    let y = cross(s.dir, x);
    let round = s.kind != Kind::Plane;
    // A facet in the flat: (x, y), or (angle, height along the axis).
    let flat = |t: &Triangle| -> Option<[[f64; 2]; 3]> {
        let mut out = corners(t).map(|p| {
            let d = sub(p, s.at);
            if round { [dot(d, y).atan2(dot(d, x)), dot(d, s.dir)] } else { [dot(d, x), dot(d, y)] }
        });
        if round {
            if corners(t).iter().any(|&p| len(cross(sub(p, s.at), s.dir)) < SAME_MM) {
                return None;
            }
            let first = out[0][0];
            for q in &mut out {
                // The short way round from the first corner.
                let turn = q[0] - first;
                q[0] = first + turn - TAU * (turn / TAU).round();
            }
        }
        out.iter().flatten().all(|v| v.is_finite()).then_some(out)
    };
    let lay = |r: &Ready| r.facets.iter().map(|t| flat(t)).collect::<Option<Vec<_>>>();
    let (a, b) = (lay(old)?, lay(new)?);
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in a.iter().chain(&b).flatten() {
        lo = std::array::from_fn(|k| lo[k].min(p[k]));
        hi = std::array::from_fn(|k| hi[k].max(p[k]));
    }
    if round {
        (lo[0], hi[0]) = (-PI, PI);
    }
    let step: [f64; 2] = std::array::from_fn(|k| (hi[k] - lo[k]) / GRID as f64);
    if step.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return None;
    }
    let cells = |tris: &[[[f64; 2]; 3]]| {
        let mut on = vec![false; GRID * GRID];
        for t in tris {
            let turns: &[f64] = if round { &[-TAU, 0.0, TAU] } else { &[0.0] };
            for turn in turns {
                let t = t.map(|p| [(p[0] + turn - lo[0]) / step[0], (p[1] - lo[1]) / step[1]]);
                paint(&t, &mut on);
            }
        }
        on
    };
    let (a, b) = (cells(&a), cells(&b));
    let count = |on: &[bool]| on.iter().filter(|c| **c).count();
    let o = Overlap { old: count(&a), new: count(&b), both: a.iter().zip(&b).filter(|(p, q)| **p && **q).count() };
    (o.old >= MIN_CELLS && o.new >= MIN_CELLS).then_some(o)
}

/// Mark each cell of the grid whose centre lies in `t`, row by row.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)] // clamped to 0..=GRID first
fn paint(t: &[[f64; 2]; 3], on: &mut [bool]) {
    let top = GRID as f64;
    // The first cell whose centre is at or past `v`.
    let cell = |v: f64| (v - 0.5).ceil().clamp(0.0, top) as usize;
    let low = t.iter().fold(f64::INFINITY, |m, p| m.min(p[1]));
    let high = t.iter().fold(f64::NEG_INFINITY, |m, p| m.max(p[1]));
    for row in cell(low)..cell(high) {
        let at = row as f64 + 0.5;
        let (mut from, mut to) = (f64::INFINITY, f64::NEG_INFINITY);
        for (p, q) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if (p[1] <= at) != (q[1] <= at) {
                let x = p[0] + (at - p[1]) / (q[1] - p[1]) * (q[0] - p[0]);
                from = from.min(x);
                to = to.max(x);
            }
        }
        if from <= to {
            let (a, b) = (row * GRID + cell(from), row * GRID + cell(to));
            if let Some(run) = on.get_mut(a..b) {
                run.fill(true);
            }
        }
    }
}

/// The faces beside each face, over its edges.
fn beside(table: &BrepFaces) -> Vec<BTreeSet<usize>> {
    let mut out = vec![BTreeSet::new(); table.faces.len()];
    for e in &table.edges {
        let faces: Vec<usize> = e.faces.iter().filter_map(|f| usize::try_from(*f).ok()).collect();
        for &a in &faces {
            for &b in &faces {
                if let Some(set) = out.get_mut(a).filter(|_| a != b) {
                    set.insert(b);
                }
            }
        }
    }
    out
}

/// A pair that stands so far: the new face, and the share of their overlap.
type Held = Option<(usize, f64)>;

/// Which faces lie beside each other, before and after, and the surfaces of
/// the old ones.
struct Graph<'a> {
    faces: &'a [Option<Ready<'a>>],
    old: &'a [BTreeSet<usize>],
    new: &'a [BTreeSet<usize>],
}

impl Graph<'_> {
    /// The old faces `agree` hold the old face `i` where it is: it cannot
    /// slide on its surface and still lie beside each of them.
    fn held(&self, i: usize, agree: &[usize]) -> bool {
        let surface = |k: usize| self.faces.get(k).and_then(Option::as_ref).map(|r| &r.surface);
        let Some(own) = surface(i) else { return false };
        let mut first: Option<V> = None;
        for beside in agree.iter().filter_map(|&k| surface(k)) {
            match (own.kind, beside.kind) {
                // A round wall holds a flat face in both directions, unless
                // its axis lies along the face.
                (Kind::Plane, Kind::Round { .. }) if dot(own.dir, beside.dir).abs() > HOLDS => return true,
                // Two flat walls hold it when their edges are not parallel.
                (Kind::Plane, _) => {
                    let along = match beside.kind {
                        Kind::Plane => unit(cross(own.dir, beside.dir)),
                        Kind::Round { .. } => Some(beside.dir),
                    };
                    match (along, first) {
                        (Some(a), Some(b)) if len(cross(a, b)) > HOLDS => return true,
                        (Some(a), None) => first = Some(a),
                        _ => {}
                    }
                }
                (Kind::Round { .. }, Kind::Plane) if dot(own.dir, beside.dir).abs() > HOLDS => return true,
                // A round wall on the same axis ends it, one beside it does not.
                (Kind::Round { .. }, Kind::Round { .. }) if len(cross(own.dir, beside.dir)) <= SAME_DIR => {
                    let d = sub(beside.at, own.at);
                    if len(cross(d, own.dir)) <= SAME_MM {
                        return true;
                    }
                }
                (Kind::Round { .. }, _) => {}
            }
        }
        false
    }

    /// The old neighbours of the pair (`i`, `j`) that agree, and how many
    /// neighbours object.
    /// `there` holds the new face of each old one, `back` the other way.
    fn votes(&self, there: &[Held], back: &[Held], (i, j, share): (usize, usize, f64)) -> (Vec<usize>, usize) {
        let (mut agree, mut object) = (Vec::new(), 0_usize);
        let empty = BTreeSet::new();
        let old = |k: usize| self.old.get(k).unwrap_or(&empty);
        let new = |k: usize| self.new.get(k).unwrap_or(&empty);
        for &n in old(i) {
            let Some((m, whole)) = there.get(n).copied().flatten() else { continue };
            if new(j).contains(&m) {
                agree.push(n);
            } else {
                // A new face laid on the edge of two faces that hardly changed.
                let laid = share >= ALMOST_WHOLE
                    && whole >= ALMOST_WHOLE
                    && new(j).iter().any(|b| new(m).contains(b) && back.get(*b).copied().flatten().is_none());
                object += usize::from(!laid);
            }
        }
        for &m in new(j) {
            let Some((n, whole)) = back.get(m).copied().flatten() else { continue };
            if !old(i).contains(&n) {
                // The same the other way: a chamfer that was taken off.
                let taken = share >= ALMOST_WHOLE
                    && whole >= ALMOST_WHOLE
                    && old(i).iter().any(|b| old(n).contains(b) && there.get(*b).copied().flatten().is_none());
                object += usize::from(!taken);
            }
        }
        (agree, object)
    }
}

/// Pair the faces of two revisions of one model. `None` when a table does
/// not tile its facets.
#[must_use]
pub fn pair(old: Side, new: Side) -> Option<Pairs> {
    if !old.0.tiles(old.1.len()) || !new.0.tiles(new.1.len()) {
        return None;
    }
    let (a, b) = (ready(old), ready(new));
    let mut why = vec![Why::Moved; a.len()];
    let mut there: Vec<Held> = vec![None; a.len()];
    let mut back: Vec<Held> = vec![None; b.len()];
    // How many old faces overlap each new one.
    let mut claims = vec![0_usize; b.len()];
    for (i, x) in a.iter().enumerate() {
        let Some(x) = x else {
            why[i] = Why::Unreadable;
            continue;
        };
        let mut found: Vec<(usize, f64)> = Vec::new();
        let mut thin = false;
        for (j, y) in b.iter().enumerate() {
            let Some(y) = y else { continue };
            // The two normals of a plane can be written opposite ways.
            let turned = x.surface.kind == Kind::Plane && dot(x.surface.dir, y.surface.dir) < 0.0;
            if (x.outward == y.outward) == turned || apart(&x.near, &y.near) || !x.surface.same(&y.surface, &x.near) {
                continue;
            }
            match overlap(x, y) {
                Some(o) if o.real() => {
                    claims[j] += 1;
                    found.push((j, o.share()));
                }
                Some(_) => {}
                None => thin = true,
            }
        }
        match found.as_slice() {
            [] if !thin => {}
            [(j, share)] if !thin && *share >= MIN_SHARE => there[i] = Some((*j, *share)),
            _ => why[i] = Why::Unsure,
        }
    }
    for (i, held) in there.iter_mut().enumerate() {
        if let Some((j, share)) = *held {
            if claims[j] == 1 {
                back[j] = Some((i, share));
            } else {
                (*held, why[i]) = (None, Why::Unsure);
            }
        }
    }
    let (old_beside, new_beside) = (beside(old.0), beside(new.0));
    let graph = Graph { faces: &a, old: &old_beside, new: &new_beside };
    // Take out the pair that its neighbours object to most, then ask again:
    // one wrong pair makes its right neighbours look wrong too.
    loop {
        let mut worst: Option<(usize, usize)> = None;
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (i, held) in there.iter().enumerate() {
            let Some((j, share)) = *held else { continue };
            let (agree, object) = graph.votes(&there, &back, (i, j, share));
            if object == 0 && graph.held(i, &agree) {
                continue;
            }
            // More objections first, then fewer agreements.
            let rank = (object, usize::MAX - agree.len());
            if worst.is_none_or(|w| rank > w) {
                worst = Some(rank);
                out.clear();
            }
            if worst == Some(rank) {
                out.push((i, j));
            }
        }
        if out.is_empty() {
            break;
        }
        for (i, j) in out {
            (there[i], back[j], why[i]) = (None, None, Why::Unsure);
        }
    }
    Some(there.iter().zip(why).map(|(held, why)| held.and_then(|(j, _)| u32::try_from(j).ok()).ok_or(why)).collect())
}

/// Both tables as name records for the follow: a paired face has the same
/// name in both, and no other name is in both. An old face has the name
/// [`old_name`] of its index.
#[must_use]
pub fn records(old: &BrepFaces, new: &BrepFaces, pairs: &Pairs) -> (SourceFaces, SourceFaces) {
    let name = |name: String| FaceName { name, verified: true, former: None };
    let mut theirs: Vec<FaceName> = (0..new.faces.len()).map(|j| name(format!("new {j}"))).collect();
    for (i, to) in pairs.iter().enumerate() {
        if let Some(slot) = to.ok().and_then(|j| usize::try_from(j).ok()).and_then(|j| theirs.get_mut(j)) {
            *slot = name(old_name(i));
        }
    }
    let mine = (0..old.faces.len()).map(|i| name(old_name(i))).collect();
    (
        SourceFaces { names: mine, ranges: old.ranges.clone() },
        SourceFaces { names: theirs, ranges: new.ranges.clone() },
    )
}

/// The name that [`records`] gives old face `i`.
#[must_use]
pub fn old_name(i: usize) -> String {
    format!("old {i}")
}

#[cfg(test)]
mod tests;
