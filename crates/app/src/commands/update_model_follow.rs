//! Picks follow their faces when a model imports again, by SolidCraft name
//! (#3915) or, between two STEP files, by the surface they lie on: the undoable half of the follow, inside `UpdateModel`.
//!
//! Provenance: our own design (#4213, `docs/decisions/4213-sc-face-name-follow.md`);
//! the match itself is `camcraft_geometry::source_follow`. No vendor
//! material consulted.
//!
//! ## The law here
//!
//! - A pick follows only when the old model and the new mesh both hold a
//!   source face record, or both a STEP file's B-rep face table
//!   (`by_surface`). The plan runs only from `UpdateModel::with_source_faces` -
//!   the step that brings the new record - never from `UpdateModel::new`.
//! - It rewrites only `Face`, `Patch` and `Chain` picks on this model,
//!   stored inside operations (`stores`); a carried pick is untouched. A
//!   chain follows the faces its edges join (#4215, `chains`). Setup WCS
//!   and alignment picks, fixture-locate picks and electrodes are not
//!   followed (D7).
//! - With neither on one side (an STL or OBJ model, a change of file kind)
//!   nothing follows and no operation changes, but each pick that the old
//!   model had and the new one does not is reported lost (`missing`). The
//!   question is the one the stale check asks (`PickIds`), on the pick
//!   graph of each mesh, so the report and the refusal agree.
//! - Between two STEP files the whole part can have moved from its origin
//!   (`surface_match::shift`). Every pick then moves with it, a corner too,
//!   and the review line says how far, because the work offset may not have.
//! - It is visible, never assumed (`revision`'s law): each operation with
//!   a followed pick gets one `needs_review` line, which holds the post
//!   until the user marks the operation reviewed; each pick that could
//!   not follow is named in the re-import report and stays as it was, so
//!   generation refuses it exactly as before.
//! - Everything lands in the update's own undo step: the operations are
//!   snapshotted whole at construction and written back by `invert`.

use std::sync::Arc;

use camcraft_geometry::brep_faces::BrepFaces;
use camcraft_geometry::source_faces::SourceFaces;
use camcraft_geometry::source_follow::{self, PickKind, Revision};
use flecs_ecs::prelude::World;

use crate::geometry::Triangle;
use crate::geometry::feature;
use crate::model;
use crate::operation::FeatureSel;
use crate::pick::SourcePartition;
use crate::schema::{Operation, OperationMeta};

mod by_surface;
mod chains;
mod missing;
mod report;
pub(super) mod sketches;
pub(super) mod stores;

pub use report::{FollowReport, PickNote};
use report::{noun, review_line};

/// The old and the new name record of one follow.
type Records<'a> = (&'a SourceFaces, &'a SourceFaces);

/// Why the pick of a Probe or a Slot does not follow (`stores::seeds_from_picks`).
const SEEDED: &str = "its pick set the operation's numbers - pick it again";

/// One operation the follow rewrites: as it stood, and after.
struct OpChange {
    key: String,
    prev: Operation,
    next: Operation,
    prev_meta: OperationMeta,
    next_meta: OperationMeta,
}

/// An operation that holds a pick on the model, as it stood at construction: key, label, definition and meta.
type Held = (String, String, Operation, OperationMeta);

/// The follow of one `UpdateModel`: the snapshot taken at construction,
/// then what [`Follow::plan`] decided once the new record arrived.
#[derive(Default)]
pub(crate) struct Follow {
    /// The model's name.
    name: String,
    /// The linked SolidCraft sketches of the model, as they stood.
    links: Vec<(String, crate::schema::Sketch)>,
    /// What [`Follow::plan_sketches`] makes of them.
    sketches: Vec<sketches::SketchChange>,
    old: Option<Arc<SourceFaces>>,
    /// The source faces of the old facets, for the ids of its edge picks.
    old_part: Option<SourcePartition>,
    /// The B-rep face table of the old facets, for the follow by surface.
    old_brep: Option<Arc<BrepFaces>>,
    /// The last plan had no names to follow on one side.
    nameless: bool,
    held: Vec<Held>,
    changes: Vec<OpChange>,
    report: FollowReport,
}

impl Follow {
    /// Snapshot the old record of model `name` and every operation that
    /// holds a pick on it, and its linked sketches with every operation that
    /// reads one.
    pub(crate) fn snapshot(world: &World, name: &str) -> Self {
        let Some(entity) = model::find_by_name(world, name) else {
            return Self::default();
        };
        let links = crate::part_sketch::of_model(world, name);
        let held = crate::setup::operation_order(world)
            .into_iter()
            .filter_map(|(key, e)| {
                let op = model::stored_operation_of(world, &e)?;
                let holds = stores::holds_pick(&op, name)
                    || links.iter().any(|(sketch, _)| sketches::reads(&op, sketch));
                holds.then(|| {
                    let label = model::operation_label(world, &key, &e);
                    (key, label, op, model::operation_meta_of(world, &e))
                })
            })
            .collect();
        Follow {
            name: name.to_owned(),
            links,
            old: crate::source_faces::of(world, &entity),
            old_brep: crate::brep_faces::of(world, &entity),
            old_part: crate::pick::source_partition(world, &entity),
            held,
            ..Self::default()
        }
    }

    /// Decide the follow from the old facets to the new ones, with the
    /// new record. Called again, it starts over. Nothing follows unless
    /// both records tile the facets they ride. When they do not, the picks
    /// that are gone are reported instead, and [`Follow::with_brep`]
    /// may make that report again.
    pub(crate) fn plan(
        &mut self,
        name: &str,
        old_facets: Option<&Arc<[Triangle]>>,
        new_facets: &Arc<[Triangle]>,
        new: Option<&Arc<SourceFaces>>,
    ) {
        self.changes.clear();
        self.report = FollowReport::default();
        self.nameless = !self.by_name(name, old_facets, new_facets, new);
        if self.nameless {
            let part = new.cloned().map(SourcePartition::of_names);
            self.report.lost = self.missing(name, old_facets, new_facets, part.as_ref());
        }
    }

    /// The B-rep faces of the new mesh arrived (a STEP import states them
    /// after the names). A plan that had no names to follow is made again:
    /// by surface when the old model has such a table too, else as a report
    /// of lost picks, whose edge ids these faces decide (#6582).
    pub(crate) fn with_brep(
        &mut self,
        name: &str,
        old_facets: Option<&Arc<[Triangle]>>,
        new_facets: &Arc<[Triangle]>,
        new: &Arc<BrepFaces>,
    ) {
        debug_assert!(self.sketches.is_empty(), "the sketches are planned last");
        if self.nameless && !self.by_surface(name, old_facets, new_facets, new) {
            let part = SourcePartition::of_brep(Arc::clone(new));
            self.report.lost = self.missing(name, old_facets, new_facets, Some(&part));
        }
    }

    /// The follow by SolidCraft name. `false`: one side has no names that
    /// can be read, and nothing was decided.
    fn by_name(
        &mut self,
        name: &str,
        old_facets: Option<&Arc<[Triangle]>>,
        new_facets: &Arc<[Triangle]>,
        new: Option<&Arc<SourceFaces>>,
    ) -> bool {
        let (Some(old), Some(new), Some(old_facets)) =
            (self.old.clone(), new.map(Arc::as_ref), old_facets)
        else {
            return false;
        };
        self.follow_records(name, old_facets, new_facets, (&old, new), None)
    }

    /// The follow over two name records. With `surface` the names are the
    /// pairs of a follow by surface, and it words the report.
    fn follow_records(
        &mut self,
        name: &str,
        old_facets: &Arc<[Triangle]>,
        new_facets: &Arc<[Triangle]>,
        (old, new): Records,
        mut surface: Option<&mut by_surface::Surface>,
    ) -> bool {
        if self.held.is_empty() {
            return true;
        }
        if !old.tiles(old_facets.len()) || !new.tiles(new_facets.len()) {
            tracing::warn!(
                "model '{name}': a source face record does not tile its facets; no pick follows by name"
            );
            return false;
        }
        // Built here, not from the features caches: the record names facets
        // by position, and this read needs no memo. The ids come out the
        // same (they hash positions in space, never indexes), so the stored
        // picks still match.
        let (fa, fb) = (
            feature::features_of_facets(old_facets),
            feature::features_of_facets(new_facets),
        );
        let (Some(ra), Some(rb)) = (Revision::new(&fa, old), Revision::new(&fb, new)) else {
            return false;
        };
        let mut chain_follow =
            chains::Chains::new((&fa, &old_facets[..], old), (&fb, &new_facets[..], new));
        let how = surface.as_ref().map(|s| s.how());
        let mut lost: Vec<PickNote> = Vec::new();
        let mut followed_all: Vec<PickNote> = Vec::new();
        let mut changes: Vec<OpChange> = Vec::new();
        for (key, label, prev, prev_meta) in &self.held {
            // A Probe's or a Slot's pick set its numbers; it never follows.
            let seeded = stores::seeds_from_picks(prev);
            let mut next = prev.clone();
            let mut followed: Vec<PickNote> = Vec::new();
            // The picks that are lost, yet name what stands in their place.
            let mut false_stand = 0_usize;
            stores::for_each_pick_mut(&mut next, |g| {
                if g.entity != name {
                    return;
                }
                let found = match g.feature {
                    FeatureSel::Face(id) | FeatureSel::Patch(id) => {
                        let kind = match g.feature {
                            FeatureSel::Face(_) => PickKind::Face,
                            _ => PickKind::Patch,
                        };
                        source_follow::follow(&ra, &rb, kind, id).map(|v| {
                            let to = v.to.map_err(|why| why.reason()).map(|to| match kind {
                                PickKind::Face => FeatureSel::Face(to),
                                PickKind::Patch => FeatureSel::Patch(to),
                            });
                            (noun(kind), v.names, to)
                        })
                    }
                    FeatureSel::Chain(id) => {
                        chain_follow.follow(id).map(|(names, to)| (chains::NOUN, names, to))
                    }
                    _ => None,
                };
                // The names of a follow by surface are our own numbers, and a
                // part that moved has its own ids.
                let found = match &mut surface {
                    Some(s) => s.settle(&g.feature, found, &mut false_stand),
                    None => found,
                };
                let Some((kind, names, to)) = found else {
                    return;
                };
                let mut note = PickNote {
                    operation: key.clone(),
                    label: label.clone(),
                    kind,
                    names,
                    why: None,
                };
                match to {
                    Ok(_) if seeded => {
                        note.why = Some(SEEDED.to_owned());
                        lost.push(note);
                    }
                    Ok(to) => {
                        g.feature = to;
                        followed.push(note);
                    }
                    Err(why) => {
                        note.why = Some(why);
                        lost.push(note);
                    }
                }
            });
            if followed.is_empty() && false_stand == 0 {
                continue;
            }
            let mut next_meta = prev_meta.clone();
            let mut lines: Vec<String> = Vec::new();
            if !followed.is_empty() {
                lines.push(review_line(name, &followed, how.as_ref()));
            }
            if false_stand > 0 {
                lines.push(report::false_stand_line(name, false_stand));
            }
            for line in lines {
                if !next_meta.needs_review.contains(&line) {
                    next_meta.needs_review.push(line);
                }
            }
            changes.push(OpChange {
                key: key.clone(),
                prev: prev.clone(),
                next,
                prev_meta: prev_meta.clone(),
                next_meta,
            });
            followed_all.extend(followed);
        }
        self.changes = changes;
        self.report = FollowReport {
            followed: followed_all,
            lost,
            by_surface: how,
            ..FollowReport::default()
        };
        true
    }

    /// `true`: land the followed picks and the review lines (apply);
    /// `false`: put the operations back as they stood (invert).
    pub(crate) fn write(&self, world: &World, forward: bool) {
        for c in &self.sketches {
            if let Some((e, _)) = crate::sketch::find(world, &c.name) {
                let sketch = if forward { &c.next } else { &c.prev };
                e.entity_view(world).set(sketch.clone());
            }
        }
        for c in &self.changes {
            if let Some(e) = model::find_by_name(world, &c.key) {
                let (op, meta) = if forward {
                    (&c.next, &c.next_meta)
                } else {
                    (&c.prev, &c.prev_meta)
                };
                e.entity_view(world).set(op.clone());
                e.entity_view(world).set(meta.clone());
            }
        }
    }

    pub(crate) fn report(&self) -> &FollowReport {
        &self.report
    }
}
