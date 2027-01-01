//! A part that only moved from its CAD origin between two revisions.
//!
//! Provenance: our own rule. No vendor material consulted.
//!
//! A move is taken only when it is certain ([`find`]): the pairing with no
//! move failed for most faces; with the move at least two thirds of the faces
//! of both revisions are paired; and no other move does as well, or does half
//! as well and pairs a face with a different one. A turned part is not read.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::{Pairs, Side, V, pair, ready, sub};
use crate::brep_faces::{BrepFaces, FaceSurface};
use crate::geometry::feature::{self, Features, SourceSides};
use crate::geometry::{Point3, Triangle};

/// A move shorter than this is none (mm).
const LEAST_MM: f64 = 2e-3;
/// The side of one cell of the vote (mm).
const CELL_MM: f64 = 0.01;
/// The vertex pairs the vote reads at most.
const MOST_VOTES: usize = 1_000_000;
/// How many moves are tried by pairing.
const TRIED: usize = 8;

/// `facets` moved back by `by`: the new part laid where the old one was.
#[must_use]
pub fn moved_back(facets: &[Triangle], by: V) -> Vec<Triangle> {
    let p = |p: Point3| Point3::new(p.x - by[0], p.y - by[1], p.z - by[2]);
    facets.iter().map(|t| Triangle { a: p(t.a), b: p(t.b), c: p(t.c) }).collect()
}

/// The face table that goes with [`moved_back`]: its surfaces. Its edges are
/// not moved, because the pairing reads only which faces they join.
fn table_back(table: &BrepFaces, by: V) -> BrepFaces {
    let mut out = table.clone();
    for f in &mut out.faces {
        match &mut f.surface {
            FaceSurface::Plane { origin, .. } | FaceSurface::Cylinder { origin, .. } | FaceSurface::Cone { origin, .. } => {
                *origin = sub(*origin, by);
            }
            FaceSurface::Spline | FaceSurface::Other => {}
        }
    }
    out
}

#[allow(clippy::cast_possible_truncation)] // rounded; a saturated cell only loses its vote
fn cell(p: V, size: f64) -> [i64; 3] {
    p.map(|v| (v / size).round() as i64)
}

fn vertices(table: &BrepFaces) -> Vec<V> {
    let mut seen = BTreeMap::new();
    for p in table.edges.iter().flat_map(|e| e.ends) {
        if p.iter().all(|v| v.is_finite()) {
            seen.entry(cell(p, 1e-3)).or_insert(p);
        }
    }
    seen.into_values().collect()
}

/// The moves that lay the most old vertices on new ones, best first.
fn moves(old: &BrepFaces, new: &BrepFaces) -> Vec<V> {
    let (a, b) = (vertices(old), vertices(new));
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    // A large part votes with a part of its vertices.
    let skip = a.len().saturating_mul(b.len()).div_ceil(MOST_VOTES).max(1);
    let mut votes: HashMap<[i64; 3], (usize, V)> = HashMap::new();
    for p in a.iter().step_by(skip) {
        for q in &b {
            let d = sub(*q, *p);
            votes.entry(cell(d, CELL_MM)).or_insert((0, d)).0 += 1;
        }
    }
    let mut votes: Vec<_> = votes.into_iter().filter(|(_, (n, _))| *n > 1).collect();
    votes.sort_unstable_by(|(k, (n, _)), (l, (m, _))| m.cmp(n).then(k.cmp(l)));
    let mut out: Vec<V> = Vec::new();
    for (_, (_, d)) in votes {
        // Two cells can share one move that lies on their border.
        if super::len(d) >= LEAST_MM && out.iter().all(|e| super::len(sub(d, *e)) > CELL_MM) {
            out.push(d);
        }
        if out.len() == TRIED {
            break;
        }
    }
    out
}

fn paired(pairs: &Pairs) -> usize {
    pairs.iter().filter(|p| p.is_ok()).count()
}

/// Two pairings give one old face two different new ones.
fn differ(a: &Pairs, b: &Pairs) -> bool {
    a.iter().zip(b).any(|(x, y)| matches!((x, y), (Ok(x), Ok(y)) if x != y))
}

/// The move of the whole part from `old` to `new` and the pairs under it,
/// when it is certain. `still` is the pairing with no move.
#[must_use]
pub fn find(old: Side, new: Side, still: &Pairs) -> Option<(V, Pairs)> {
    let readable = |side| ready(side).iter().flatten().count();
    let faces = readable(old).max(readable(new));
    if faces == 0 || paired(still).saturating_mul(2) > faces {
        return None;
    }
    let mut tried: Vec<(V, Pairs)> = Vec::new();
    for by in moves(old.0, new.0) {
        let (table, facets) = (table_back(new.0, by), moved_back(new.1, by));
        tried.push((by, pair(old, (&table, &facets))?));
    }
    let best = (0..tried.len()).max_by_key(|&i| (tried.get(i).map_or(0, |t| paired(&t.1)), usize::MAX - i))?;
    let (by, pairs) = tried.swap_remove(best);
    let n = paired(&pairs);
    let rival = |other: &Pairs| {
        let m = paired(other);
        m >= n || (m.saturating_mul(2) >= n && differ(&pairs, other))
    };
    let sure = n.saturating_mul(3) >= faces.saturating_mul(2) && !rival(still) && !tried.iter().any(|(_, p)| rival(p));
    sure.then_some((by, pairs))
}

/// The ids of one mesh before and after [`moved_back`]: an id hashes the
/// place of its feature, so the same feature has another id after a move.
/// Both sides have the same facets in the same order, and the facets of a
/// feature find it again.
pub struct Ids<'a> {
    back: (&'a Features, &'a [SourceSides]),
    there: (&'a Features, &'a [SourceSides]),
}

/// An edge by the facets on it.
type Rim = BTreeSet<([u32; 3], u32)>;

impl<'a> Ids<'a> {
    /// `back` is the mesh moved back, `there` the mesh as it is, each with
    /// the source sides of its pick graph.
    #[must_use]
    pub fn new(back: (&'a Features, &'a [SourceSides]), there: (&'a Features, &'a [SourceSides])) -> Self {
        Ids { back, there }
    }

    /// The face `id` of the mesh moved back. `None`: it has no such face;
    /// `Some(None)`: it has, but the mesh as it is has no one face for it.
    #[must_use]
    pub fn face(&self, id: u64) -> Option<Option<u64>> {
        let f = self.back.0.faces.iter().find(|f| f.id == id)?;
        let want: BTreeSet<u32> = f.facets.iter().copied().collect();
        Some(one(self.there.0.faces.iter().filter(|g| g.facets.len() == f.facets.len() && g.facets.iter().all(|t| want.contains(t))).map(|g| g.id)))
    }

    /// [`face`](Self::face) for a curved face.
    #[must_use]
    pub fn patch(&self, id: u64) -> Option<Option<u64>> {
        let of = |f: &Features| -> Vec<(u64, BTreeSet<u32>)> {
            let facets: HashMap<u64, &[u32]> = f.faces.iter().map(|x| (x.id, x.facets.as_slice())).collect();
            feature::patches(f)
                .into_iter()
                .map(|p| (p.id, p.faces.iter().filter_map(|i| facets.get(i)).flat_map(|t| t.iter().copied()).collect()))
                .collect()
        };
        let back = of(self.back.0).into_iter().find(|(i, _)| *i == id)?.1;
        Some(one(of(self.there.0).into_iter().filter(|(_, t)| *t == back).map(|(i, _)| i)))
    }

    /// [`face`](Self::face) for an edge pick of any unit.
    #[must_use]
    pub fn chain(&self, id: u64) -> Option<Option<u64>> {
        let rim = |f: &Features, edges: &[u32]| -> Rim {
            edges.iter().filter_map(|&e| f.edges.get(usize::try_from(e).ok()?)).map(|e| (e.facets, e.n_facets)).collect()
        };
        let back = feature::chain_index_in(self.back.0, Some(self.back.1));
        let chain = back.get(&id)?;
        let want = rim(self.back.0, &chain.edges);
        let there = feature::chain_index_in(self.there.0, Some(self.there.1));
        let same = |c: &feature::Chain| c.closed == chain.closed && c.edges.len() == chain.edges.len() && rim(self.there.0, &c.edges) == want;
        Some(one(there.values().filter(|c| same(c)).map(|c| c.id)))
    }

    /// [`face`](Self::face) for a corner: the mesh was moved by `by`.
    #[must_use]
    pub fn vertex(&self, id: u64, by: V) -> Option<Option<u64>> {
        let at = |f: &Features, v: u32| usize::try_from(v).ok().and_then(|v| f.verts.get(v)).copied();
        let back = at(self.back.0, feature::resolve_vertex(self.back.0, id)?)?;
        let near = |p: V| super::len(sub(sub(p, by), back)) < 1e-4;
        let there = self.there.0;
        Some(one(
            feature::corner_verts(there)
                .into_iter()
                .filter(|&v| at(there, v).is_some_and(near))
                .filter_map(|v| feature::vertex_id(there, v)),
        ))
    }
}

/// The only id of `ids`, when it is the only one.
fn one(ids: impl Iterator<Item = u64>) -> Option<u64> {
    let ids: BTreeSet<u64> = ids.collect();
    match (ids.first(), ids.len()) {
        (Some(id), 1) => Some(*id),
        _ => None,
    }
}
