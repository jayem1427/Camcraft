//! The follow between two STEP files: a pick follows its face to the face of
//! the new model that is surely the same one.
//!
//! Provenance: our own rule; the pairing is `camcraft_geometry::surface_match`.
//! No vendor material consulted.
//!
//! The pairs are written as two name records, so the faces, curved faces and
//! edges follow by the very law of the SolidCraft names: one answer, of the
//! same kind, that was not in the old model. Every pick that is gone and did
//! not follow is reported lost, a corner pick too.

use std::sync::Arc;

use camcraft_geometry::brep_faces::BrepFaces;
use camcraft_geometry::surface_match::{self, Pairs};

use super::Follow;
use crate::geometry::Triangle;
use crate::pick::SourcePartition;

/// Why a pick did not follow when each of its faces has a partner.
const NO_ONE_ANSWER: &str = "its faces are there, but no one pick matches it";

/// Why each old face has no partner, for the words of the report.
pub(super) struct Why(Pairs);

impl Why {
    /// The reason for a pick whose faces have these names (`a | b` for an
    /// edge): that of its first face with no partner.
    pub(super) fn of(&self, names: &[String]) -> &'static str {
        let mut lost = self.0.iter().enumerate().filter_map(|(i, to)| to.err().map(|why| (surface_match::old_name(i), why)));
        lost.find(|(name, _)| names.iter().any(|n| n.split(" | ").any(|part| part == name)))
            .map_or(NO_ONE_ANSWER, |(_, why)| why.reason())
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
        let part = SourcePartition::of_brep(Arc::clone(new));
        let gone = self.missing(name, Some(old_facets), new_facets, Some(&part));
        if gone.is_empty() {
            self.report.lost.clear();
            return true;
        }
        let Some(pairs) = surface_match::pair((&old, old_facets), (new, new_facets)) else {
            return false;
        };
        let (mine, theirs) = surface_match::records(&old, new, &pairs);
        if !self.follow_records(name, old_facets, new_facets, (&mine, &theirs), Some(&Why(pairs))) {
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
