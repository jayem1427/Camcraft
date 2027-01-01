//! The follow between two STEP files: a pick follows its face to the face of
//! the new model that is surely the same one.
//!
//! Provenance: our own rule; the pairing is `camcraft_geometry::surface_match`.
//! No vendor material consulted.
//!
//! The pairs are written as two name records, so the faces, curved faces and
//! edges follow by the very law of the SolidCraft names: one answer, of the
//! same kind, that was not in the old model. Every pick that is gone and did
//! not follow is reported lost, a corner pick too. When the whole part moved,
//! the new mesh is laid back on the old one for that law, and each answer is
//! then read in the mesh as it is ([`Moved`]).

use std::sync::Arc;

use camcraft_geometry::brep_faces::BrepFaces;
use camcraft_geometry::source_follow::PickKind;
use camcraft_geometry::surface_match::{self, Pairs, shift};

use super::report::{BySurface, noun};
use super::{Follow, chains};
use crate::geometry::Triangle;
use crate::geometry::feature::{self, Features, SourceSides};
use crate::operation::{FeatureSel, PickIds};
use crate::pick::feature_graph::feature_edges_in;
use crate::pick::{SourcePartition, feature_graph_shared_in};

/// Why a pick did not follow when each of its faces has a partner.
const NO_ONE_ANSWER: &str = "its faces are there, but no one pick matches it";

/// What the follow found for one pick: its kind in words, its names, and its
/// new feature or the reason.
type Found = (&'static str, Vec<String>, Result<FeatureSel, String>);

/// How a follow by surface reads its answers.
pub(super) struct Surface {
    /// Why each old face has no partner, for the words of the report.
    pairs: Pairs,
    moved: Option<Moved>,
}

/// The whole part moved: its mesh laid back on the old one, and as it is.
/// The two have the same facets in the same order.
struct Moved {
    by: [f64; 3],
    old: Features,
    back: (Features, Vec<SourceSides>),
    there: (Features, Vec<SourceSides>),
    /// The ids of the mesh as it is, as the stale check asks for them.
    ids: PickIds,
}

impl Moved {
    fn new(by: [f64; 3], old: &[Triangle], back: &[Triangle], there: &Arc<[Triangle]>, part: &SourcePartition) -> Self {
        let read = |tris: &[Triangle]| {
            let f = feature::features_of_facets(tris);
            let sides = feature::source_sides(&f, &feature_edges_in(&f, tris, Some(part)), |t| part.face_of(t));
            (f, sides)
        };
        let graph = feature_graph_shared_in(there, Some(part));
        Moved {
            by,
            old: feature::features_of_facets(old),
            back: read(back),
            there: read(there),
            ids: PickIds::new(graph.features.clone(), graph.sides.clone()),
        }
    }

    /// The feature `sel` of the mesh laid back, in the mesh as it is. `None`:
    /// there is no such feature; `Some(None)`: no one feature is the same.
    fn read(&self, sel: &FeatureSel) -> Option<Option<FeatureSel>> {
        let ids = shift::Ids::new((&self.back.0, &self.back.1), (&self.there.0, &self.there.1));
        match *sel {
            FeatureSel::Face(id) => ids.face(id).map(|to| to.map(FeatureSel::Face)),
            FeatureSel::Patch(id) => ids.patch(id).map(|to| to.map(FeatureSel::Patch)),
            FeatureSel::Chain(id) => ids.chain(id).map(|to| to.map(FeatureSel::Chain)),
            FeatureSel::Vertex(id) => ids.vertex(id, self.by).map(|to| to.map(FeatureSel::Vertex)),
            FeatureSel::SketchChain(_) | FeatureSel::SketchLayer(_) => None,
        }
    }
}

impl Surface {
    /// The reason for a pick whose faces have these names (`a | b` for an
    /// edge): that of its first face with no partner.
    fn why(&self, names: &[String]) -> String {
        let mut lost = self.pairs.iter().enumerate().filter_map(|(i, to)| to.err().map(|why| (surface_match::old_name(i), why)));
        lost.find(|(name, _)| names.iter().any(|n| n.split(" | ").any(|part| part == name)))
            .map_or(NO_ONE_ANSWER, |(_, why)| why.reason())
            .to_owned()
    }

    pub(super) fn how(&self) -> BySurface {
        let words = |[x, y, z]: [f64; 3]| format!("X {x:.3} Y {y:.3} Z {z:.3}");
        BySurface { moved: self.moved.as_ref().map(|m| words(m.by)) }
    }

    /// Turn what the follow found for the pick `sel` into words and ids of
    /// the mesh as it is. `false_stand` counts a pick that is lost although
    /// its id stands: the part moved, so what lies there now is not surely its
    /// feature.
    pub(super) fn settle(&mut self, sel: &FeatureSel, found: Option<Found>, false_stand: &mut usize) -> Option<Found> {
        let found = found.map(|(kind, names, to)| (kind, Vec::new(), to.map_err(|_| self.why(&names))));
        let Some(moved) = &mut self.moved else {
            return found;
        };
        let none = || Err(NO_ONE_ANSWER.to_owned());
        let settled = match found {
            Some((kind, names, Ok(to))) => (kind, names, moved.read(&to).flatten().map_or_else(none, Ok)),
            Some(lost) => lost,
            // Carried, were it not for the move; or gone before this import.
            None => {
                let kind = match sel {
                    FeatureSel::Face(_) => noun(PickKind::Face),
                    FeatureSel::Patch(_) => noun(PickKind::Patch),
                    FeatureSel::Chain(_) => chains::NOUN,
                    FeatureSel::Vertex(_) => "vertex",
                    FeatureSel::SketchChain(_) | FeatureSel::SketchLayer(_) => return None,
                };
                let corner = matches!(sel, FeatureSel::Vertex(id) if feature::resolve_vertex(&moved.old, *id).is_some());
                match moved.read(sel) {
                    Some(to) => (kind, Vec::new(), to.map_or_else(none, Ok)),
                    None if corner => (kind, Vec::new(), none()),
                    None => return None,
                }
            }
        };
        if settled.2.is_err() && moved.ids.contains(sel).0 {
            *false_stand += 1;
        }
        Some(settled)
    }
}

impl Follow {
    /// Follow by surface. `false`: one side has no face table that can be
    /// read, and nothing was decided.
    pub(super) fn by_surface(
        &mut self,
        name: &str,
        old_facets: Option<&Arc<[Triangle]>>,
        new_facets: &Arc<[Triangle]>,
        new: &Arc<BrepFaces>,
    ) -> bool {
        let (Some(old), Some(old_facets)) = (self.old_brep.clone(), old_facets) else {
            return false;
        };
        // Not "no pick is gone": a part that moved can lay another feature
        // exactly where the picked one was.
        if self.held.is_empty() || old_facets[..] == new_facets[..] {
            self.report.lost.clear();
            return true;
        }
        let part = SourcePartition::of_brep(Arc::clone(new));
        let gone = self.missing(name, Some(old_facets), new_facets, Some(&part));
        let Some(still) = surface_match::pair((&old, old_facets), (new, new_facets)) else {
            return false;
        };
        let moved = shift::find((&old, old_facets), (new, new_facets), &still);
        if gone.is_empty() && moved.is_none() {
            self.report.lost.clear();
            return true;
        }
        let (pairs, laid, moved) = match moved {
            Some((by, pairs)) => {
                let back: Arc<[Triangle]> = shift::moved_back(new_facets, by).into();
                let moved = Moved::new(by, old_facets, &back, new_facets, &part);
                (pairs, back, Some(moved))
            }
            None => (still, Arc::clone(new_facets), None),
        };
        let (mine, theirs) = surface_match::records(&old, new, &pairs);
        let mut surface = Surface { pairs, moved };
        if !self.follow_records(name, old_facets, &laid, (&mine, &theirs), Some(&mut surface)) {
            return false;
        }
        self.add_silent(gone);
        true
    }

    /// Add each pick of `gone` that the follow said nothing about: a corner,
    /// or an edge that it could not read. Each pick is one note, so the notes
    /// of one operation and kind are counted off against each other.
    fn add_silent(&mut self, gone: Vec<super::PickNote>) {
        let mut said: Vec<(String, &str)> =
            self.report.followed.iter().chain(&self.report.lost).map(|n| (n.operation.clone(), n.kind)).collect();
        for note in gone {
            match said.iter().position(|(op, kind)| *op == note.operation && *kind == note.kind) {
                Some(at) => {
                    said.swap_remove(at);
                }
                None => self.report.lost.push(note),
            }
        }
    }
}
