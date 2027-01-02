//! The field's cost law (M7.3): a cut walks only the bricks its sweep
//! can change, and a batch of moves visits each brick once.
//!
//! Provenance: the brick-map discipline the Phase 7 reference note
//! names (dirty bricks from a sweep's reach, never a dense window),
//! with every skip proved from the same 1-Lipschitz bound the sphere
//! tracer stands on (Hart's law: a distance bounds what can change
//! within it). Nothing from vendor binaries.
//!
//! ## The laws here
//!
//! - **Skips are proofs, never opinions.** A cut changes `distance`
//!   only where the mesh term is not `+cap`; outside `region` (the
//!   allocated band and the shell's box, dilated) it is `+cap` by
//!   construction, so no claim there can move an answer. Inside, a
//!   brick whose center stands `cap` + its half-diagonal clear of the
//!   swept solid holds no cell the per-cell law would claim; a brick
//!   whose center is that deep INSIDE holds only cells the law clamps
//!   to `cap` (and whose vertical entry is the center itself). Both
//!   bounds carry the golden section's own residual as slack, so the
//!   fast path writes bit for bit what the per-cell walk would.
//! - **A full cell is final.** `cap` is the cut layer's ceiling, and
//!   a cell at `cap` answers air whatever the mesh says, so its
//!   ray-entry companion is never read (the march reads it only at a
//!   material center): later claims on it are skipped, and a brick
//!   whose 512 cells are all full is skipped whole.
//! - **Batches commute.** The layers are a running max and a running
//!   min, so walking a batch brick-major (every sweep that reaches a
//!   brick, while it is hot) answers exactly what move-major does -
//!   and a long program stops re-walking the same brick per move.
//! - **Bricks are independent, so they are cut side by side.** A visit
//!   reads and writes its own brick's layers and no other's, and each
//!   brick takes its sweeps in batch order on one thread. So a large
//!   batch runs on the shared thread pool and answers bit for bit what
//!   one thread answers, for any thread count; the counters are sums.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;

use super::field::{brick_of, cell_of, SdfField, BRICK, BRICK3};
use super::field_cut::Sweep;

/// Moves per batch: a long program walks in batches this size, so the
/// brick work list stays bounded while each brick is visited once per
/// batch rather than once per move.
pub(crate) const BATCH_MOVES: usize = 1024;

/// (brick, sweep) pairs from which a batch is worth the thread pool: a
/// play step of a few moves stays on the caller's thread.
const PARALLEL_PAIRS: usize = 64;

/// The field's cost-law state: where a cut can matter, which cut
/// bricks are full (count of cells at `cap`; 512 means final), and
/// what the walks cost so far.
#[derive(Clone, Debug)]
pub(crate) struct CostLedger {
    pub(crate) region: [(i32, i32); 3],
    pub(crate) full: HashMap<[i32; 3], u16>,
    pub(crate) stats: CutStats,
    /// M13.1's upload ledger: the cut bricks whose values moved since
    /// the last `take_dirty_bricks` - what a playback picture re-sends.
    pub(crate) dirty: HashSet<[i32; 3]>,
    /// Whether the ledger is kept (off during a playback jump, whose
    /// picture is sent whole: the per-cell insert is then pure cost).
    pub(crate) track_dirty: bool,
    /// Test only (#5263): walk every brick by the reference walk, the
    /// per-cell law over every cell with every entry searched.
    #[cfg(test)]
    pub(crate) reference: bool,
    /// Test only (#5263): each entry search the reference walk ran -
    /// the cell, its `phi`, the sweep's residual and the entry found.
    #[cfg(test)]
    pub(crate) searched: Vec<([i32; 3], f64, f64, f64)>,
}

impl Default for CostLedger {
    fn default() -> Self {
        CostLedger {
            region: [(0, -1); 3],
            full: HashMap::new(),
            stats: CutStats::default(),
            dirty: HashSet::new(),
            track_dirty: true,
            #[cfg(test)]
            reference: false,
            #[cfg(test)]
            searched: Vec::new(),
        }
    }
}

/// What the cut walks cost: the cost law's evidence, counted cheaply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CutStats {
    /// Chords subtracted (an arc counts its chords).
    pub sweeps: u64,
    /// Distinct bricks a batch walked (its dirty-brick work list):
    /// one visit per brick per batch, however many moves reach it.
    pub bricks_visited: u64,
    /// (brick, sweep) pairs that did per-cell or fill work.
    pub bricks_touched: u64,
    /// Brick visits dismissed in O(1): full, or proved out of reach.
    pub bricks_skipped: u64,
    /// Per-cell swept-distance evaluations.
    pub cells_evaluated: u64,
    /// Ray-entry searches run (#5263: only where one can lower the
    /// entry layer).
    pub entry_searches: u64,
}

impl CutStats {
    fn add(&mut self, o: &CutStats) {
        self.sweeps += o.sweeps;
        self.bricks_visited += o.bricks_visited;
        self.bricks_touched += o.bricks_touched;
        self.bricks_skipped += o.bricks_skipped;
        self.cells_evaluated += o.cells_evaluated;
        self.entry_searches += o.entry_searches;
    }
}

impl SdfField {
    /// The cost counters since construction (or the last reset).
    #[must_use]
    pub fn cut_stats(&self) -> CutStats {
        self.cost.stats
    }

    /// Zero the cost counters - a bench measures one program at a time.
    pub fn reset_cut_stats(&mut self) {
        self.cost.stats = CutStats::default();
    }

    /// Bytes the cut layers' bricks hold (the mesh layer is shared): the
    /// price of a whole copy. A clone shares the bricks until a write
    /// (`cut_bytes_after` is what a playback snapshot holds of its own).
    #[must_use]
    pub fn cut_layer_bytes(&self) -> usize {
        (self.cuts.len() + self.cut_ups.len() + self.cut_downs.len()).saturating_mul(BRICK3 * std::mem::size_of::<f64>())
    }

    /// Cut bricks (brick keys) whose cut-layer values changed since the
    /// last take: a superset of what moved, never a subset.
    #[must_use]
    pub fn dirty_bricks(&self) -> &HashSet<[i32; 3]> {
        &self.cost.dirty
    }

    /// Hand over the dirty-brick set and start a fresh one.
    pub fn take_dirty_bricks(&mut self) -> HashSet<[i32; 3]> {
        std::mem::take(&mut self.cost.dirty)
    }

    /// Keep (or stop keeping) the dirty ledger. While it is off the
    /// ledger is incomplete and a consumer must send the whole layer;
    /// turning it back on starts a fresh ledger, so what it then holds
    /// is relative to the next whole upload, never to a cut it missed.
    pub fn set_dirty_tracking(&mut self, on: bool) {
        if on && !self.cost.track_dirty {
            self.cost.dirty.clear();
        }
        self.cost.track_dirty = on;
    }

    /// Whether the dirty ledger is being kept.
    #[must_use]
    pub fn tracks_dirty(&self) -> bool {
        self.cost.track_dirty
    }
}

impl super::backend::Stock {
    /// The field arm's dirty-brick set, taken (see
    /// `SdfField::take_dirty_bricks`); `None` for a column stock.
    pub fn take_dirty_bricks(&mut self) -> Option<HashSet<[i32; 3]>> {
        match self {
            super::backend::Stock::Field(f) => Some(f.take_dirty_bricks()),
            super::backend::Stock::Column(_) => None,
        }
    }

    /// `SdfField::set_dirty_tracking` on the field arm; a column stock
    /// keeps no ledger and ignores it.
    pub fn set_dirty_tracking(&mut self, on: bool) {
        if let super::backend::Stock::Field(f) = self {
            f.set_dirty_tracking(on);
        }
    }
}

/// The cell box a cut can matter in: the allocated band's bricks and
/// the shell's bounding box dilated by the band (cap) plus three
/// cells - the preview pack's margin and one more - all dilated by
/// two cells so a trilinear stencil that touches a non-`cap` mesh
/// cell lies wholly inside. Outside it, a cell is in no allocated
/// brick (magnitude `cap`) and outside the shell's box (parity: air),
/// so the mesh term is `+cap` and `max(+cap, claim <= cap)` is `+cap`.
pub(crate) fn region_of(f: &SdfField) -> [(i32, i32); 3] {
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for k in f.bricks.keys() {
        for a in 0..3 {
            lo[a] = lo[a].min(k[a].saturating_mul(BRICK));
            hi[a] = hi[a].max(k[a].saturating_mul(BRICK).saturating_add(BRICK - 1));
        }
    }
    let b = f.bounds();
    let pad = (f.cap / f.cell).ceil().clamp(0.0, 1e6) as i32 + 3;
    let (bl, bh) = ([b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z]);
    for a in 0..3 {
        if bl[a].is_finite() && bh[a].is_finite() {
            lo[a] = lo[a].min(cell_of(bl[a], f.cell).saturating_sub(pad));
            hi[a] = hi[a].max(cell_of(bh[a], f.cell).saturating_add(pad));
        }
    }
    let mut r = [(0, -1); 3];
    for a in 0..3 {
        if lo[a] <= hi[a] {
            r[a] = (lo[a].saturating_sub(2), hi[a].saturating_add(2));
        }
    }
    r
}

impl SdfField {
    /// Fold a batch of prepared sweeps into the cut layers, brick by
    /// brick (see the module law). The caller proved every window
    /// payable, so this walk cannot refuse.
    pub(crate) fn cut_batch(&mut self, sweeps: &[([f64; 3], Sweep)]) {
        let mut work: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
        for (n, (ax, sw)) in sweeps.iter().enumerate() {
            self.cost.stats.sweeps += 1;
            let Some(w) = self.clipped(sw.window(self.cell, self.cap, *ax)) else {
                continue; // the whole reach lies where no cut can matter
            };
            let lo = brick_of([w[0].0, w[1].0, w[2].0]);
            let hi = brick_of([w[0].1, w[1].1, w[2].1]);
            for bx in lo[0]..=hi[0] {
                for by in lo[1]..=hi[1] {
                    for bz in lo[2]..=hi[2] {
                        work.entry([bx, by, bz]).or_default().push(n as u32);
                    }
                }
            }
        }
        self.cost.stats.bricks_visited += work.len() as u64;
        self.cut_work(work.into_iter().collect(), sweeps);
    }

    /// One brick's sweeps, in batch order, until the brick is full.
    fn cut_listed(&mut self, bk: [i32; 3], list: &[u32], sweeps: &[([f64; 3], Sweep)]) {
        for n in list {
            if self.cost.full.get(&bk).copied() == Some(BRICK3 as u16) {
                self.cost.stats.bricks_skipped += 1;
                break; // a full brick is final (the module law)
            }
            let Some((ax, sw)) = sweeps.get(*n as usize) else {
                continue;
            };
            self.cut_brick(bk, *ax, sw);
        }
    }

    /// Cut the listed bricks: side by side on the shared thread pool when
    /// the batch is worth it, else here (the module law).
    fn cut_work(&mut self, mut work: Vec<([i32; 3], Vec<u32>)>, sweeps: &[([f64; 3], Sweep)]) {
        let pairs: usize = work.iter().map(|(_, list)| list.len()).sum();
        let threads = if cfg!(target_arch = "wasm32") { 1 } else { rayon::current_num_threads() };
        if threads < 2 || pairs < PARALLEL_PAIRS || work.len() < 2 {
            for (bk, list) in &work {
                self.cut_listed(*bk, list, sweeps);
            }
            return;
        }
        // Small groups, so a thread that gets cheap bricks takes more.
        let size = work.len().div_ceil(threads * 8).max(1);
        let mut groups = Vec::with_capacity(work.len().div_ceil(size));
        while !work.is_empty() {
            let rest = work.split_off(size.min(work.len()));
            let group = std::mem::replace(&mut work, rest);
            let part = self.lend(&group);
            groups.push((part, group));
        }
        let done: Vec<SdfField> = groups
            .into_par_iter()
            .map(|(mut part, group)| {
                for (bk, list) in &group {
                    part.cut_listed(*bk, list, sweeps);
                }
                part
            })
            .collect();
        for part in done {
            self.take_back(part);
        }
    }

    /// A field that holds only the listed cut bricks, MOVED out of this one
    /// (no copy, so copy-on-write shares stay what they were), and shares
    /// the mesh layer. `take_back` ends the loan.
    fn lend(&mut self, group: &[([i32; 3], Vec<u32>)]) -> SdfField {
        let mut part = SdfField {
            cell: self.cell,
            cap: self.cap,
            mesh: Arc::clone(&self.mesh),
            bricks: Arc::clone(&self.bricks),
            cuts: HashMap::new(),
            cut_ups: HashMap::new(),
            cut_downs: HashMap::new(),
            cost: Box::new(CostLedger {
                region: self.cost.region,
                track_dirty: self.cost.track_dirty,
                #[cfg(test)]
                reference: self.cost.reference,
                ..CostLedger::default()
            }),
            analytic: self.analytic.clone(),
            bounded_cuts: self.bounded_cuts,
        };
        for (bk, _) in group {
            if let Some(b) = self.cuts.remove(bk) {
                part.cuts.insert(*bk, b);
            }
            if let Some(b) = self.cut_ups.remove(bk) {
                part.cut_ups.insert(*bk, b);
            }
            if let Some(n) = self.cost.full.remove(bk) {
                part.cost.full.insert(*bk, n);
            }
        }
        part
    }

    /// The bricks and the ledger of a `lend` part, back in this field.
    fn take_back(&mut self, part: SdfField) {
        self.cuts.extend(part.cuts);
        self.cut_ups.extend(part.cut_ups);
        let cost = *part.cost;
        self.cost.full.extend(cost.full);
        self.cost.dirty.extend(cost.dirty);
        self.cost.stats.add(&cost.stats);
        #[cfg(test)]
        self.cost.searched.extend(cost.searched);
    }

    /// The sweep's window intersected with the cut region.
    pub(crate) fn clipped(&self, w: [(i32, i32); 3]) -> Option<[(i32, i32); 3]> {
        let mut out = w;
        for a in 0..3 {
            out[a] = (w[a].0.max(self.cost.region[a].0), w[a].1.min(self.cost.region[a].1));
            if out[a].0 > out[a].1 {
                return None;
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Point3;

    /// The same batch on one thread and on several gives the same bricks,
    /// bit for bit, the same ledger and the same counters.
    #[test]
    fn a_batch_cut_on_many_threads_is_the_batch_cut_on_one() {
        use crate::cl::{Move, MoveKind};
        use crate::stock_sim::SdfTool;
        let c = crate::geometry::cube(Point3::ZERO, Point3::new(30.0, 30.0, 12.0));
        let moves: Vec<Move> = (0..60)
            .map(|i| {
                let (y, z) = (f64::from(i) * 0.5, 9.0 - f64::from(i % 7));
                Move { rotary: None, kind: MoveKind::Feed, from: Point3::new(-2.0, y, z), to: Point3::new(32.0, 30.0 - y, z - 0.3), feed: Some(500.0), arc: None, axis: None }
            })
            .collect();
        let run = |threads: usize| {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
            pool.install(|| {
                let mut f = SdfField::from_mesh(&c.facets, 0.5, 4).unwrap();
                for (chunk, tool) in moves.chunks(20).zip([SdfTool::Flat { r: 2.0, flank: 20.0 }, SdfTool::Ball { r: 3.0 }, SdfTool::Shanked { r: 1.5, shank: 20.0 }]) {
                    f.subtract_batch(chunk, &tool, 0.1).unwrap();
                }
                f
            })
        };
        let bits = |l: &super::super::field::CutLayer| {
            let mut v: Vec<_> = l.iter().map(|(k, b)| (*k, b.iter().map(|x| x.to_bits()).collect::<Vec<_>>())).collect();
            v.sort();
            v
        };
        let (one, many) = (run(1), run(4));
        assert!(one.cuts.len() > 50, "the cut is large: {}", one.cuts.len());
        assert_eq!(bits(&one.cuts), bits(&many.cuts));
        assert_eq!(bits(&one.cut_ups), bits(&many.cut_ups));
        assert_eq!(one.cost.full, many.cost.full);
        assert_eq!(one.cost.dirty, many.cost.dirty);
        assert_eq!(one.cost.stats, many.cost.stats);
    }

    #[test]
    fn the_region_holds_the_band_and_the_box() {
        let f = SdfField::from_mesh(&super::super::field_shell::tests::box_facets(), 1.0, 4).unwrap();
        for (a, r) in f.cost.region.iter().enumerate() {
            // the 4-cell box, its band of 4, the pad, all inside
            assert!(r.0 <= -9 && r.1 >= 12, "axis {a}: {r:?}");
        }
        for k in f.bricks.keys() {
            for (kk, r) in k.iter().zip(f.cost.region.iter()) {
                assert!(kk * BRICK >= r.0 && kk * BRICK + BRICK - 1 <= r.1);
            }
        }
    }
}
