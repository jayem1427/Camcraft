//! The sketch arm of the follow: when a SolidCraft design is read again, each
//! linked sketch of its model takes its new drawing and plane, and each picked
//! chain follows its curves by their SolidCraft ids, in the model update's own
//! undo step.
//!
//! Provenance: our own design (docs/decisions/9234-linked-sketches.md). SolidCraft
//! never uses a curve id of a sketch twice (crates/sketch/src/model.rs,
//! Apache-2.0), so an id names one curve for the sketch's whole life. No
//! HSMWorks material consulted.
//!
//! ## The law here
//!
//! - A sketch is found by its timeline id. One that the design no longer gives
//!   keeps its old drawing but loses its place (`PartSketch::lost`).
//! - A picked chain follows only when every curve it had is still there, in
//!   one chain, that is closed or open as before and that took in no other
//!   chain. Anything else is a lost pick, named and left as it was, so
//!   generation refuses it.
//! - A chain with the very same curves is the same chain, however they moved:
//!   its operation goes stale and needs no more. A chain that gained a curve
//!   is a new outline, so its operation asks for a review.
//! - An operation that cuts an open chain on a stated Left or Right also asks
//!   for a review when the sketch was turned over or the direction the chain
//!   is read in turned round: its side is then another one in the setup.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::geometry::{Point3, quat_rotate_point};
use crate::geometry::design_sketches::DesignSketches;
use crate::geometry::sketch_chains::{ChainId, SketchChainRef};
use crate::operation::{ChainSide, FeatureSel, SrcRef};
use crate::schema::{Operation, PartSketch, Sketch};

use super::{Follow, OpChange, PickNote, stores};

/// The pick's kind, as the report and the review line name it.
const NOUN: &str = "sketch chain";

/// One linked sketch as it stood, and after.
pub(super) struct SketchChange {
    pub(super) name: String,
    pub(super) prev: Sketch,
    pub(super) next: Sketch,
}

/// Does `op` take its geometry from the profile `name` in any way?
pub(super) fn reads(op: &Operation, name: &str) -> bool {
    let mut found = matches!(&op.src, SrcRef::Entity(e) if e == name);
    stores::for_each_pick(op, |g| found |= g.entity == name);
    found
}

impl Follow {
    /// Decide what the linked sketches and the picks on them become with
    /// `design`, the sketches read from the same file as the new mesh. `None`:
    /// that file gives no sketches. Called last, after [`Follow::plan`]
    /// and [`Follow::with_brep`], whose changes it adds to.
    pub(crate) fn plan_sketches(&mut self, design: Option<&DesignSketches>) {
        if self.links.is_empty() {
            return;
        }
        let changes: Vec<SketchChange> = self
            .links
            .iter()
            .filter_map(|(name, prev)| {
                let next = next_of(prev, design)?;
                (next != *prev).then(|| SketchChange { name: name.clone(), prev: prev.clone(), next })
            })
            .collect();
        for change in &changes {
            let part = change.next.part.as_deref();
            match part.and_then(|p| p.lost.as_ref()) {
                Some(why) => self.report.sketches_lost.push((change.name.clone(), why.clone())),
                None => self.report.sketches.push(change.name.clone()),
            }
        }
        for (key, label, prev, prev_meta) in &self.held {
            let at = self.changes.iter().position(|c| &c.key == key);
            let mut next = at.map_or_else(|| prev.clone(), |i| self.changes[i].next.clone());
            let note = |names: Vec<String>, why: Option<String>| PickNote {
                operation: key.clone(),
                label: label.clone(),
                kind: NOUN,
                names,
                why,
            };
            let mut grown: Vec<PickNote> = Vec::new();
            let mut moved: Vec<(String, ChainId, ChainId)> = Vec::new();
            for change in changes.iter().filter(|c| reads(prev, &c.name)) {
                if let Some(why) = change.next.part.as_deref().and_then(|p| p.lost.clone()) {
                    self.report.lost.push(note(vec![change.name.clone()], Some(why)));
                    continue;
                }
                let mut ids: Vec<ChainId> = Vec::new();
                stores::for_each_pick(prev, |g| {
                    if let FeatureSel::SketchChain(id) = g.feature
                        && g.entity == change.name
                        && !ids.contains(&id)
                    {
                        ids.push(id);
                    }
                });
                // A whole profile names no chain, but its rows do.
                for row in prev.params.chain_overrides().iter().filter(|r| r.entity == change.name) {
                    if !ids.contains(&row.chain) {
                        ids.push(row.chain);
                    }
                }
                for id in ids {
                    // A pick lost before this update stays as it is.
                    let Some(was) = change.prev.data.chains().find(id) else { continue };
                    let sided = next.params.chain_overrides().iter().any(|row| {
                        row.entity == change.name
                            && row.chain == id
                            && matches!(row.side, Some(ChainSide::Left | ChainSide::Right))
                    });
                    let curves = curve_ids(was, change.prev.part.as_deref());
                    let mut names = vec![format!("{}: {}", change.name, listed(&curves))];
                    match follow(&change.prev, &change.next, was, &curves) {
                        Ok(Followed { to, same, turned }) => {
                            moved.push((change.name.clone(), id, to));
                            let turned = turned.filter(|_| sided);
                            names.extend(turned.map(|t| format!("{t}, check its side")));
                            if !same || turned.is_some() {
                                grown.push(note(names, None));
                            }
                        }
                        Err(why) => self.report.lost.push(note(names, Some(why))),
                    }
                }
            }
            if moved.iter().all(|(_, from, to)| from == to) && grown.is_empty() {
                continue;
            }
            let to = |entity: &str, id: ChainId| {
                moved.iter().find(|(e, from, _)| e == entity && *from == id).map(|(_, _, to)| *to)
            };
            stores::for_each_pick_mut(&mut next, |g| {
                if let FeatureSel::SketchChain(id) = g.feature
                    && let Some(to) = to(&g.entity, id)
                {
                    g.feature = FeatureSel::SketchChain(to);
                }
            });
            for row in next.params.chain_overrides_mut().into_iter().flatten() {
                if let Some(to) = to(&row.entity, row.chain) {
                    row.chain = to;
                }
            }
            let mut next_meta = at.map_or_else(|| prev_meta.clone(), |i| self.changes[i].next_meta.clone());
            if !grown.is_empty() {
                let line = super::report::review_line(&self.name, &grown, None);
                if !next_meta.needs_review.contains(&line) {
                    next_meta.needs_review.push(line);
                }
                self.report.followed.extend(grown);
            }
            match at {
                Some(i) => {
                    self.changes[i].next = next;
                    self.changes[i].next_meta = next_meta;
                }
                None => self.changes.push(OpChange {
                    key: key.clone(),
                    prev: prev.clone(),
                    next,
                    prev_meta: prev_meta.clone(),
                    next_meta,
                }),
            }
        }
        self.sketches = changes;
    }
}

/// The sketch after the update: its new drawing under its own name here, or
/// its old one marked lost. `None` for a profile that is not linked.
fn next_of(prev: &Sketch, design: Option<&DesignSketches>) -> Option<Sketch> {
    let part = prev.part.as_deref()?;
    let lost = |why: String| {
        Some(Sketch {
            part: Some(Arc::new(PartSketch { lost: Some(why), ..part.clone() })),
            ..prev.clone()
        })
    };
    let source = &part.source_name;
    let Some(design) = design else {
        return lost("the file the part was last read from gives no SolidCraft sketches".into());
    };
    if let Some(from) = design.sketches.iter().find(|s| s.feature == part.feature) {
        return crate::part_sketch::linked(&part.model, prev.setup.clone(), from)
            .or_else(|| lost(format!("the plane of its sketch '{source}' cannot be read")));
    }
    lost(match design.unusable.iter().find(|s| s.feature == Some(part.feature)) {
        Some(s) => format!("its sketch '{}' cannot be read: {}", s.name, s.why),
        None => format!("its sketch '{source}' is no longer in the design"),
    })
}

fn curve_ids<'a>(chain: SketchChainRef<'_>, part: Option<&'a PartSketch>) -> BTreeSet<&'a str> {
    let ids = part.map_or(&[][..], |p| &p.curve_ids);
    chain.segments().iter().filter_map(|s| ids.get(s.primitive).map(String::as_str)).collect()
}

/// Curve ids in words, the first few.
fn listed(ids: &BTreeSet<&str>) -> String {
    const SHOWN: usize = 4;
    let first: Vec<&str> = ids.iter().take(SHOWN).copied().collect();
    let more = if ids.len() > SHOWN { format!(" and {} more", ids.len() - SHOWN) } else { String::new() };
    format!("{}{more}", first.join(", "))
}

/// Where a chain went.
struct Followed {
    to: ChainId,
    /// It has the very same curves.
    same: bool,
    /// What turned, for a cut on a stated left or right.
    turned: Option<&'static str>,
}

/// Where the chain `was` goes, or why it is lost.
fn follow(
    prev: &Sketch,
    next: &Sketch,
    was: SketchChainRef<'_>,
    curves: &BTreeSet<&str>,
) -> Result<Followed, String> {
    let (old, new) = (prev.part.as_deref(), next.part.as_deref());
    let there: BTreeSet<&str> = new.map_or(&[][..], |p| &p.curve_ids).iter().map(String::as_str).collect();
    let gone: BTreeSet<&str> = curves.difference(&there).copied().collect();
    if curves.is_empty() {
        return Err("its curves have no SolidCraft ids".into());
    }
    if !gone.is_empty() {
        return Err(format!("{} {} no longer in the sketch", listed(&gone), if gone.len() == 1 { "is" } else { "are" }));
    }
    let mut hits = next.data.chains().all().filter(|c| !curve_ids(*c, new).is_disjoint(curves));
    let (Some(now), None) = (hits.next(), hits.next()) else {
        return Err("its curves no longer make one chain".into());
    };
    let held = curve_ids(now, new);
    if !held.is_superset(curves) {
        return Err("its curves no longer make one chain".into());
    }
    if now.is_closed() != was.is_closed() {
        return Err(if now.is_closed() { "it was open and is now closed" } else { "it was closed and is now open" }.into());
    }
    let joined = prev
        .data
        .chains()
        .all()
        .filter(|c| c.id() != was.id())
        .any(|c| curve_ids(c, old).iter().any(|id| held.contains(id) && !curves.contains(id)));
    if joined {
        return Err("it was joined to another chain of the sketch".into());
    }
    let turned = if old.zip(new).is_some_and(|(a, b)| turned_over(a, b)) {
        Some("the sketch was turned over")
    } else if curves.iter().any(|id| heading(was, old, id) != heading(now, new, id)) {
        Some("its direction turned round")
    } else {
        None
    };
    Ok(Followed { to: now.id(), same: held.len() == curves.len(), turned })
}

/// Does the plane of the sketch now face the other way?
fn turned_over(was: &PartSketch, now: &PartSketch) -> bool {
    let normal = |p: &PartSketch| quat_rotate_point(p.at.rot, Point3::new(0.0, 0.0, 1.0));
    let (a, b) = (normal(was), normal(now));
    a.x * b.x + a.y * b.y + a.z * b.z < 0.0
}

/// Does the curve `id` run with the direction the chain is read in?
fn heading(chain: SketchChainRef<'_>, part: Option<&PartSketch>, id: &str) -> Option<bool> {
    let ids = part.map_or(&[][..], |p| &p.curve_ids);
    chain
        .segments()
        .iter()
        .find(|s| ids.get(s.primitive).is_some_and(|i| i == id))
        .map(|s| s.reversed == chain.authored_reversed())
}
