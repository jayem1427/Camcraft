//! The picks a re-import lost when the model has no face names to follow:
//! a STEP, STL or OBJ model, or one side of a change between such a file
//! and a SolidCraft one.
//!
//! Provenance: our own rule over our own feature ids. No vendor material
//! consulted.
//!
//! A pick is lost by this import when the old mesh had its feature and the
//! new one does not. A pick that was gone already is not this import's news.

use std::sync::Arc;

use super::{Follow, PickNote, chains, noun, stores};
use crate::geometry::Triangle;
use crate::operation::{FeatureSel, PickIds};
use crate::pick::{SourcePartition, feature_graph_shared_in};
use camcraft_geometry::source_follow::PickKind;

/// Why a pick on a model without face names is lost.
const NO_NAMES: &str = "its geometry changed and there is no face name to find it by";

impl Follow {
    /// Each held pick on model `name` that `old_facets` had and
    /// `new_facets`, with the source faces `part`, does not.
    pub(super) fn missing(
        &self,
        name: &str,
        old_facets: Option<&Arc<[Triangle]>>,
        new_facets: &Arc<[Triangle]>,
        part: Option<&SourcePartition>,
    ) -> Vec<PickNote> {
        let Some(old_facets) = old_facets else {
            return Vec::new();
        };
        if self.held.is_empty() {
            return Vec::new();
        }
        // The pick graph is what a click and the stale check read.
        let ids = |tris: &Arc<[Triangle]>, part: Option<&SourcePartition>| {
            let g = feature_graph_shared_in(tris, part);
            PickIds::new(g.features.clone(), g.sides.clone())
        };
        let mut old = ids(old_facets, self.old_part.as_ref());
        let mut new = ids(new_facets, part);
        let mut lost = Vec::new();
        for (key, label, op, _) in &self.held {
            stores::for_each_pick(op, |g| {
                let kind = match g.feature {
                    FeatureSel::Face(_) => noun(PickKind::Face),
                    FeatureSel::Patch(_) => noun(PickKind::Patch),
                    FeatureSel::Chain(_) => chains::NOUN,
                    FeatureSel::Vertex(_) => "vertex",
                    FeatureSel::SketchChain(_) | FeatureSel::SketchLayer(_) => return,
                };
                if g.entity == name && !new.contains(&g.feature).0 && old.contains(&g.feature).0 {
                    lost.push(PickNote {
                        operation: key.clone(),
                        label: label.clone(),
                        kind,
                        names: Vec::new(),
                        why: Some(NO_NAMES.to_owned()),
                    });
                }
            });
        }
        lost
    }
}
