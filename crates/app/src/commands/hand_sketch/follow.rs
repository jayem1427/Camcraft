//! What the picks on a sketch become when the sketch is edited.
//!
//! Provenance: our own design (docs/decisions/10497-hand-sketch.md). `solidcraft-sketch`
//! never uses a curve id of a sketch twice (its `model.rs`, MIT OR Apache-2.0),
//! so an id names one curve for the whole life of the sketch.
//!
//! ## The laws here
//!
//! - A picked chain follows only when every curve it had is still there, in one
//!   chain that is closed or open as before and that took in no other chain.
//!   Anything else is a lost pick: it stays as it was, so generation refuses it.
//! - A cut keeps its side of an open chain. Left and Right are read along the
//!   way the chain is drawn, and an edit can turn that round: the chain's own
//!   Reverse then turns too. Where the way cannot be told the pick is lost.
//! - The Auto side of a closed chain is its place among the others: a hole is
//!   cut inside. An edit that takes its outline away makes it an outline, cut
//!   outside. Auto stays Auto, and the command names the operation.

use std::collections::BTreeSet;

use flecs_ecs::prelude::World;

use crate::commands::update_model_follow::stores;
use crate::geometry::sketch_chains::{ChainId, SketchChainRef};
use crate::model;
use crate::operation::{ChainSide, FeatureSel, auto_chains};
use crate::schema::{Operation, Sketch};

/// An operation as it stood, and with its picks on the new lines.
pub(super) struct OpChange {
    pub(super) key: String,
    pub(super) prev: Operation,
    pub(super) next: Operation,
}

/// Where a chain went, and whether the way it is drawn turned round.
struct Moved {
    from: ChainId,
    to: ChainId,
    turned: bool,
}

/// What an edit does to the operations on the sketch.
#[derive(Default)]
pub(super) struct Followed {
    pub(super) ops: Vec<OpChange>,
    /// The ones that lose a pick.
    pub(super) lost: Vec<String>,
    /// The ones that now cut a chain on the other side of its line.
    pub(super) other_side: Vec<String>,
}

/// The operations whose picks or sides change when the profile `name` goes
/// from `prev` to `next`.
pub(super) fn follow(world: &World, name: &str, prev: &Sketch, next: &Sketch) -> Followed {
    let Followed { ops: mut out, mut lost, mut other_side } = Followed::default();
    for (key, entity) in crate::setup::operation_order(world) {
        let Some(op) = model::stored_operation_of(world, &entity) else { continue };
        let (ids, sided) = picked(&op, name);
        let mut moved: Vec<Moved> = Vec::new();
        for id in ids {
            // A pick that was lost before stays as it is.
            let Some(was) = prev.data.chains().find(id) else { continue };
            match step(prev, next, was, sided.contains(&id)) {
                Some(m) => moved.push(m),
                None if !lost.contains(&key) => lost.push(key.clone()),
                None => {}
            }
        }
        let role = |s: &Sketch, id| s.data.chains().find(id).and_then(|c| c.nesting()?.as_ref().ok().map(|n| n.role));
        let turns = |id: ChainId| {
            let was = prev.data.chains().find(id)?;
            let now = step(prev, next, was, false)?;
            Some(role(prev, id)? != role(next, now.to)?)
        };
        if auto_chains(world, &op, name).into_iter().any(|id| turns(id) == Some(true)) {
            other_side.push(key.clone());
        }
        let to = |id: ChainId| moved.iter().find(|m| m.from == id);
        let mut changed = op.clone();
        stores::for_each_pick_mut(&mut changed, |g| {
            if g.entity == name
                && let FeatureSel::SketchChain(id) = g.feature
                && let Some(m) = to(id)
            {
                g.feature = FeatureSel::SketchChain(m.to);
            }
        });
        for row in changed.params.chain_overrides_mut().into_iter().flatten().filter(|r| r.entity == name) {
            if let Some(m) = to(row.chain) {
                row.chain = m.to;
                row.reverse ^= m.turned;
            }
        }
        if changed != op {
            out.push(OpChange { key, prev: op, next: changed });
        }
    }
    Followed { ops: out, lost, other_side }
}

/// The chains of the profile `name` that `op` names, each once, and the ones
/// that it cuts on a stated left or right.
fn picked(op: &Operation, name: &str) -> (Vec<ChainId>, Vec<ChainId>) {
    let mut ids: Vec<ChainId> = Vec::new();
    stores::for_each_pick(op, |g| {
        if g.entity == name
            && let FeatureSel::SketchChain(id) = g.feature
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    });
    let mut sided = Vec::new();
    // A whole profile names no chain, but its rows do.
    for row in op.params.chain_overrides().iter().filter(|r| r.entity == name) {
        if !ids.contains(&row.chain) {
            ids.push(row.chain);
        }
        if matches!(row.side, Some(ChainSide::Left | ChainSide::Right)) {
            sided.push(row.chain);
        }
    }
    (ids, sided)
}

/// Where the chain `was` goes. `None`: it is lost.
fn step(prev: &Sketch, next: &Sketch, was: SketchChainRef<'_>, sided: bool) -> Option<Moved> {
    let curves = curves_of(was, prev);
    let mut hits = next.data.chains().all().filter(|c| !curves_of(*c, next).is_disjoint(&curves));
    let (Some(now), None) = (hits.next(), hits.next()) else { return None };
    let held = curves_of(now, next);
    let joined = || {
        let mut others = prev.data.chains().all().filter(|c| c.id() != was.id());
        others.any(|c| curves_of(c, prev).iter().any(|id| held.contains(id) && !curves.contains(id)))
    };
    if !held.is_superset(&curves) || now.is_closed() != was.is_closed() || joined() {
        return None;
    }
    let turned = match turned(prev, next, was, now, &curves) {
        None if sided => return None,
        t => t.unwrap_or(false),
    };
    Some(Moved { from: was.id(), to: now.id(), turned })
}

/// The ids of the curves of a chain.
fn curves_of<'a>(chain: SketchChainRef<'_>, sketch: &'a Sketch) -> BTreeSet<&'a str> {
    let ids = sketch.hand.as_deref().map_or(&[][..], |h| &h.curve_ids);
    chain.segments().iter().filter_map(|s| ids.get(s.primitive).map(String::as_str)).collect()
}

/// Does the way an open chain is drawn run the other way along the curves that
/// it kept? `None`: no kept curve has an end that says so. A closed chain has
/// no such way.
fn turned(prev: &Sketch, next: &Sketch, was: SketchChainRef<'_>, now: SketchChainRef<'_>, curves: &BTreeSet<&str>) -> Option<bool> {
    if was.is_closed() {
        return Some(false);
    }
    curves.iter().find_map(|id| {
        let (from, to) = ends(was, prev, id)?;
        let (start, end) = ends(now, next, id)?;
        if from == start || to == end {
            Some(false)
        } else if from == end || to == start {
            Some(true)
        } else {
            None
        }
    })
}

/// The sketch points that the curve `id` runs from and to, along the way its
/// chain is drawn.
fn ends<'a>(chain: SketchChainRef<'_>, sketch: &'a Sketch, id: &str) -> Option<(&'a str, &'a str)> {
    let hand = sketch.hand.as_deref()?;
    let segment = chain.segments().iter().find(|s| hand.curve_ids.get(s.primitive).is_some_and(|i| i == id))?;
    let (a, b) = camcraft_sketcher::ends(&hand.sketch, id)?;
    Some(if segment.reversed ^ chain.authored_reversed() { (b, a) } else { (a, b) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use camcraft_sketcher::{CurveKind, Snap, Vec2};

    /// An open run: an arc, and a line from its end.
    fn run() -> camcraft_sketcher::Sketch {
        let mut sk = camcraft_sketcher::Sketch::new();
        let at = |x, y| Snap::free(Vec2::new(x, y));
        camcraft_sketcher::arc_three(&mut sk, &at(0.0, 0.0), &at(20.0, 0.0), Vec2::new(10.0, -10.0)).expect("arc");
        let end = camcraft_sketcher::snap(&sk, &camcraft_sketcher::Reference::default(), Vec2::new(20.0, 0.0), 1e-3, None, None);
        camcraft_sketcher::line(&mut sk, &end, &at(40.0, 0.0), true).expect("line");
        sk
    }

    fn profile(sk: &camcraft_sketcher::Sketch) -> Sketch {
        crate::hand_sketch::profile(None, sk.clone()).expect("a profile")
    }

    fn only(s: &Sketch) -> SketchChainRef<'_> {
        s.data.chains().all().next().expect("one chain")
    }

    #[test]
    fn an_arc_that_bulges_the_other_way_turns_the_way_the_chain_is_drawn() {
        let was = run();
        let mut now = was.clone();
        for c in now.curves.iter_mut() {
            if let CurveKind::Arc { a, b, .. } = &mut c.kind {
                std::mem::swap(a, b);
            }
        }
        let (prev, next) = (profile(&was), profile(&now));
        let m = step(&prev, &next, only(&prev), true).expect("followed");
        assert!(m.turned, "the arc is the first curve: the chain now runs from its other end");
        assert!(!step(&prev, &prev, only(&prev), true).expect("followed").turned);
    }

    #[test]
    fn a_run_that_is_closed_or_cut_in_two_loses_its_pick() {
        let was = run();
        let prev = profile(&was);
        let mut closed = was.clone();
        let snap = |sk: &camcraft_sketcher::Sketch, x, y| camcraft_sketcher::snap(sk, &camcraft_sketcher::Reference::default(), Vec2::new(x, y), 1e-3, None, None);
        let (a, b) = (snap(&closed, 40.0, 0.0), snap(&closed, 0.0, 0.0));
        camcraft_sketcher::line(&mut closed, &a, &b, false).expect("line");
        assert!(step(&prev, &profile(&closed), only(&prev), false).is_none());
        let mut shorter = was.clone();
        let line = shorter.curves[1].id.clone();
        shorter.curves.retain(|c| c.id != line);
        assert!(step(&prev, &profile(&shorter), only(&prev), false).is_none());
    }
}
