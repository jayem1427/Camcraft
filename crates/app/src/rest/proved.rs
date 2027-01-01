//! The top of the stock that the cuts ahead alone prove over a region.
//!
//! The grid of the program ahead samples the stock once for each cell, so a
//! thin post of a model stock can stand between two samples. Here the cuts
//! run through a full block instead: what the block keeps bounds any stock
//! that stood there, whatever its shape.
//! Provenance: our own composition of `simulate_sure`; no vendor material.

use super::{atoms, nose_tips, PriorPlan};
use crate::geo2d::Region;
use crate::rest::stock_state::Source;
use crate::stock_sim::{region_top, simulate_sure, Columns, Dexel, SimOp};

/// The cells across the longer side of the region, and the limits of one, mm.
const ACROSS: f64 = 200.0;
const CELL: (f64, f64) = (0.05, 0.5);

impl PriorPlan {
    /// `raw`, lowered to what the operations ahead in this setup surely cut
    /// over the whole of `region`. `None`: the cuts prove nothing (a stock
    /// from another setup, a copy of a folder, a cut that cannot be read).
    pub(crate) fn proved_top(&self, raw: f64, region: &Region) -> Option<f64> {
        if !raw.is_finite() || !self.carried.is_empty() || !self.copies.is_empty() {
            return None;
        }
        let (lo, hi) = region.bounds()?;
        let cell = ((hi.x - lo.x).max(hi.y - lo.y) / ACROSS).clamp(CELL.0, CELL.1);
        let pad = 3.0 * cell;
        let mut block = Dexel::block(lo.x - pad, lo.y - pad, hi.x + pad, hi.y + pad, raw, cell).ok()?;
        let tips = nose_tips(&self.ahead);
        let ops: Vec<SimOp> = match &self.source {
            Source::Chain(plan) => plan.atoms().collect(),
            // The tip of a twist drill is no flat disc.
            Source::Batch(_) => atoms(&self.ahead, &tips).into_iter().filter(|(_, drill)| !drill).map(|(op, _)| op).collect(),
        };
        if ops.is_empty() {
            return None;
        }
        simulate_sure(&mut block, &ops).ok()?;
        region_top(region, &Columns::of_grid(&block)).map(|z| z.min(raw))
    }
}
