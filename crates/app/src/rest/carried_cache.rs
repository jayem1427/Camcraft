//! The carried body's cache (#321): the body a later setup is entered
//! with is the costliest read of a carried setup (every cut ahead swept
//! through every turn of the chain), and it is read again by each op's
//! generation, its rest mask and the post gate's workholding clause. It is
//! computed once per distinct input and served from here until an input
//! moves.
//!
//! Provenance: our own design (content-addressed memo, the M1.5
//! `features_of_local` precedent); no vendor material consulted.
//!
//! ## The laws here
//!
//! - **Keyed by everything the sweep reads, never by a name.** The key
//!   digests the origin setup's stock (placement, mesh signature, shape -
//!   `write_setup_stock`), the lattice radius, every turn of the chain,
//!   and every cutting atom's exact moves and tool atom, in order. What
//!   the sweep does not read (op names, feeds of ops not ahead, the
//!   consumer setup's own ops when only the entered body is asked for,
//!   the viewport) never enters it, so an unrelated edit is a hit - and
//!   anything the sweep does read moves the key, so a stale body is never
//!   served. An input the key cannot digest (a stock with no geometry
//!   signature) is never cached: computed fresh every time.
//! - **Pure fuel.** A hit returns exactly what a miss would compute; no
//!   verdict reads the cache for truth. [`computes`] counts the misses
//!   (test-visible: the pin that an unrelated edit does not recompute).
//! - **A later setup goes on from the entry of the one before it** ([`entry`]):
//!   the stock that enters each setup is kept too, under the same key law, so
//!   a job of many angles sweeps each setup one time, not each chain from the
//!   raw block.
//! - **Bounded, freed with the document.** Thread-local, most recent
//!   [`CAP`] bodies and entries, and [`CELLS`] cells of each; opening a document or making a new world clears it
//!   ([`clear`]), so nothing of a closed document outlives it.
//! - **The box of a body goes with that body** ([`side_reach`], #9392): the
//!   read of its sides from the exact record takes seconds on a body with
//!   many cuts, and each operation of a setup asks for the same one. It is
//!   kept for the body itself, not for its key: a different body, also one
//!   with the same cuts, is read again. No body changes once it is shared.

use std::cell::{Cell, RefCell};
use std::hash::Hasher;
use std::sync::{Arc, Weak};

use super::across::Chain;
use crate::cl::{Move, MoveKind};
use crate::geometry::Point3;
use crate::stock_sim::{Body, CarriedStock, CarryTurn, TiltRead};
use flecs_ecs::prelude::World;

/// How many carried bodies are kept (the most recently used). A job with a
/// part turned to eight angles reads two bodies for each setup and tool grid in
/// one pass over its operations, and a job grouped by tool turns to them again
/// for each tool. A cache smaller than that pass never hits.
pub const CAP: usize = 256;

/// The cells that the kept bodies hold together. A job with large grids keeps
/// fewer bodies, but never fewer than [`FLOOR`].
const CELLS: usize = 16_000_000;

/// The bodies that are kept whatever their size.
const FLOOR: usize = 4;

thread_local! {
    static CACHE: RefCell<Vec<(u64, Arc<Body>)>> = const { RefCell::new(Vec::new()) };
    static COMPUTES: Cell<u64> = const { Cell::new(0) };
    /// The stock as it stands at the entry of each setup, before it is read back:
    /// the next setup of the chain goes on from there, not from the raw block.
    static ENTRIES: RefCell<Vec<(u64, Entry)>> = const { RefCell::new(Vec::new()) };
    static SWEPT: Cell<u64> = const { Cell::new(0) };
    /// The box of each body that was asked for one. A `Weak` keeps the address of
    /// its body from a second use, and nothing of the body itself.
    static SIDES: RefCell<Vec<(Weak<Body>, Side)>> = const { RefCell::new(Vec::new()) };
}

#[cfg(test)]
thread_local! {
    /// How many bodies had their sides read, for the pin of #9392.
    pub(in crate::rest) static SIDE_READS: Cell<u64> = const { Cell::new(0) };
}

/// The answer of [`Body::side_reach`].
type Side = Option<(Point3, Point3)>;

/// [`Body::side_reach`] of a carried body, read one time for each body.
pub(super) fn side_reach(body: &Arc<Body>) -> Side {
    let known = SIDES.with(|s| s.borrow().iter().find(|(b, _)| std::ptr::eq(b.as_ptr(), Arc::as_ptr(body))).map(|(_, side)| *side));
    if let Some(side) = known {
        return side;
    }
    #[cfg(test)]
    SIDE_READS.with(|n| n.set(n.get().saturating_add(1)));
    let side = body.side_reach();
    SIDES.with(|s| {
        let mut s = s.borrow_mut();
        s.retain(|(b, _)| b.strong_count() > 0);
        if s.len() >= CAP {
            s.remove(0);
        }
        s.push((Arc::downgrade(body), side));
    });
    side
}

/// How many carried bodies this thread has computed (cache misses and
/// uncacheable reads) - the counter the cache's pins read.
#[must_use]
pub fn computes() -> u64 {
    COMPUTES.with(Cell::get)
}

/// How many setups this thread has swept to get its carried bodies.
#[must_use]
pub fn setups_swept() -> u64 {
    SWEPT.with(Cell::get)
}

/// One kept entry: the stock, and its cells.
type Entry = (CarriedStock, usize);

/// Keep `value` as the most recent one, and drop the oldest over the bounds.
fn keep<T>(kept: &mut Vec<(u64, T)>, key: u64, value: T, cells: impl Fn(&T) -> usize) {
    kept.push((key, value));
    let mut all = kept.iter().map(|(_, v)| cells(v)).fold(0, usize::saturating_add);
    while kept.len() > CAP || (kept.len() > FLOOR && all > CELLS) {
        all = all.saturating_sub(cells(&kept.remove(0).1));
    }
}

/// The kept value of `key`, made the most recent one.
fn hit<T: Clone>(kept: &mut Vec<(u64, T)>, key: u64) -> Option<T> {
    let i = kept.iter().position(|(k, _)| *k == key)?;
    let entry = kept.remove(i);
    let out = entry.1.clone();
    kept.push(entry);
    Some(out)
}

/// The stock that enters the last setup of `chain`, kept for the setups after it,
/// else from `compute`. It is the very stock of the sweep, not its read-back, so
/// a sweep that goes on from it gives the same body as one from the raw block.
///
/// # Errors
/// `compute`'s own; a failed sweep is never kept.
pub(super) fn entry(
    world: &World,
    chain: &Chain,
    min_r: f64,
    read: TiltRead,
    compute: impl FnOnce() -> Result<CarriedStock, String>,
) -> Result<CarriedStock, String> {
    let k = key(world, chain, min_r, (false, read));
    if let Some(k) = k
        && let Some((stock, _)) = ENTRIES.with(|c| hit(&mut c.borrow_mut(), k))
    {
        return Ok(stock);
    }
    SWEPT.with(|n| n.set(n.get().saturating_add(1)));
    let stock = compute()?;
    if let Some(k) = k {
        let cells = stock.cells();
        ENTRIES.with(|c| keep(&mut c.borrow_mut(), k, (stock.clone(), cells), |e| e.1));
    }
    Ok(stock)
}

/// The kept stock that enters the latest setup of `chain` that has one, with the
/// number of that setup (from 1): a sweep goes on from there.
pub(super) fn kept_entry(world: &World, chain: &Chain, min_r: f64, read: TiltRead) -> Option<(usize, CarriedStock)> {
    if chain.ops().any(|a| a.nose.is_some()) {
        return None;
    }
    (2..=chain.segments.len()).rev().find_map(|n| {
        let part = Chain { segments: chain.segments[..n].to_vec() };
        let k = key(world, &part, min_r, (false, read))?;
        ENTRIES.with(|c| hit(&mut c.borrow_mut(), k)).map(|(stock, _)| (n, stock))
    })
}

/// What one thread has kept, for another thread: each value under its own key,
/// so it answers there exactly what it answers here.
#[derive(Default)]
pub struct Kept {
    bodies: Vec<(u64, Arc<Body>)>,
    entries: Vec<(u64, Entry)>,
    sides: Vec<(Weak<Body>, Side)>,
}

/// The bodies that this thread keeps, shared and not copied (an entry is a
/// whole stock: a sweep that misses one goes on from an earlier setup).
pub(crate) fn kept() -> Kept {
    Kept { bodies: CACHE.with(|c| c.borrow().clone()), entries: Vec::new(), sides: SIDES.with(|s| s.borrow().clone()) }
}

/// Everything that this thread keeps, moved out of it.
pub(crate) fn take() -> Kept {
    Kept { bodies: CACHE.with(|c| std::mem::take(&mut *c.borrow_mut())), entries: ENTRIES.with(|c| std::mem::take(&mut *c.borrow_mut())), sides: SIDES.with(|s| std::mem::take(&mut *s.borrow_mut())) }
}

/// Keep what another thread kept, beside what this one has.
pub(crate) fn adopt(from: Kept) {
    CACHE.with(|c| {
        let c = &mut *c.borrow_mut();
        for (k, body) in from.bodies {
            if hit(c, k).is_none() {
                keep(c, k, body, |b| b.dex.nx.saturating_mul(b.dex.ny));
            }
        }
    });
    ENTRIES.with(|c| {
        let c = &mut *c.borrow_mut();
        for (k, stock) in from.entries {
            if !c.iter().any(|(at, _)| *at == k) {
                keep(c, k, stock, |e| e.1);
            }
        }
    });
    SIDES.with(|s| {
        let s = &mut *s.borrow_mut();
        s.retain(|(b, _)| b.strong_count() > 0);
        for (body, side) in from.sides {
            if s.len() < CAP && body.strong_count() > 0 && !s.iter().any(|(b, _)| Weak::ptr_eq(b, &body)) {
                s.push((body, side));
            }
        }
    });
}

/// Drop every cached body (a document replaced or a new world made).
pub fn clear() {
    CACHE.with(|c| c.borrow_mut().clear());
    ENTRIES.with(|c| c.borrow_mut().clear());
    SIDES.with(|s| s.borrow_mut().clear());
}

fn f(h: &mut impl Hasher, v: f64) {
    h.write_u64(v.to_bits());
}

fn write_move(h: &mut impl Hasher, m: &Move) {
    h.write_u8(match m.kind {
        MoveKind::Rapid => 0,
        MoveKind::Feed => 1,
        MoveKind::Plunge => 2,
    });
    for v in [m.from.x, m.from.y, m.from.z, m.to.x, m.to.y, m.to.z] {
        f(h, v);
    }
    match &m.arc {
        // Debug prints every float round-trip exact, and the plane by name.
        Some(a) => h.write(format!("{a:?}").as_bytes()),
        None => h.write_u8(0xa0),
    }
    match m.axis {
        Some(a) => a.iter().for_each(|v| f(h, *v)),
        None => h.write_u8(0xa1),
    }
    match m.rotary {
        Some(c) => f(h, c),
        None => h.write_u8(0xa2),
    }
    match m.feed {
        Some(v) => f(h, v),
        None => h.write_u8(0xa3),
    }
}

/// The key of the body `chain` leaves: `None` when an input cannot be
/// digested (then the body is never cached).
pub(super) fn key(world: &World, chain: &Chain, min_r: f64, (through_consumer, read): (bool, TiltRead)) -> Option<u64> {
    let mut h = std::hash::DefaultHasher::new();
    h.write(b"camcraft-carried-body-v1");
    let origin = crate::setup::effective(world, chain.origin());
    crate::operation::write_setup_stock(world, origin.as_deref(), &mut h)?;
    f(&mut h, min_r);
    h.write_u8(u8::from(through_consumer));
    // #637: a body is the engine's own read; the column key is unchanged.
    if let crate::stock_sim::Backend::Field { band } = crate::stock_sim::carry_engine() {
        h.write(b"field");
        h.write_u32(band);
    }
    // #9351: the two reads differ after a tilted turn only.
    if read == TiltRead::Covering && chain.segments.iter().any(|s| matches!(s.turn, Some(CarryTurn::Tilted(_)))) {
        h.write(b"covering");
    }
    let last = chain.segments.len().saturating_sub(1);
    for (i, s) in chain.segments.iter().enumerate() {
        h.write_u8(0xb0);
        match &s.turn {
            Some(t) => h.write(format!("{t:?}").as_bytes()),
            None => h.write_u8(0),
        }
        if i == last && !through_consumer {
            break;
        }
        for a in s.ops.iter().filter(|a| a.cut) {
            h.write_u8(0xb1);
            f(&mut h, a.radius);
            h.write_u8(u8::from(a.ball));
            for v in [a.cone, a.corner] {
                match v {
                    Some(c) => f(&mut h, c),
                    None => h.write_u8(0),
                }
            }
            h.write_usize(a.moves.len());
            a.moves.iter().for_each(|m| write_move(&mut h, m));
        }
    }
    Some(h.finish())
}

/// The key of a crossing prior (#7577): the body `chain` leaves THROUGH
/// the consumer's own operations ahead ([`key`] with `through_consumer`),
/// with each cutting atom's drill and nose flags beside it (the prior's
/// sweep batches drills apart and cuts a nose as a ball), under its own
/// tag. `None` when an input cannot be digested (then it is swept fresh).
pub(super) fn prior_key(world: &World, chain: &Chain, min_r: f64) -> Option<u64> {
    let mut h = std::hash::DefaultHasher::new();
    h.write(b"camcraft-carried-prior-v1");
    h.write_u64(key(world, chain, min_r, (true, TiltRead::Covering))?);
    for a in chain.ops().filter(|a| a.cut) {
        h.write_u8(u8::from(a.drill));
        match a.nose {
            Some(n) => f(&mut h, n),
            None => h.write_u8(0xa4),
        }
    }
    Some(h.finish())
}

/// The body `chain` leaves, from the cache when its key is held, else
/// computed by `compute` (and kept, when the key could be taken).
///
/// # Errors
/// `compute`'s own; a failed sweep is never cached.
pub(super) fn body(
    world: &World,
    chain: &Chain,
    min_r: f64,
    how: (bool, TiltRead),
    compute: impl FnOnce() -> Result<Body, String>,
) -> Result<Arc<Body>, String> {
    let k = key(world, chain, min_r, how);
    if let Some(k) = k
        && let Some(body) = CACHE.with(|c| hit(&mut c.borrow_mut(), k))
    {
        return Ok(body);
    }
    COMPUTES.with(|n| n.set(n.get().saturating_add(1)));
    let b = Arc::new(compute()?);
    tracing::debug!(key = ?k, min_r, ?how, cells = b.dex.nx.saturating_mul(b.dex.ny), "carried body computed");
    if let Some(k) = k {
        CACHE.with(|c| keep(&mut c.borrow_mut(), k, b.clone(), |b| b.dex.nx.saturating_mul(b.dex.ny)));
    }
    Ok(b)
}
