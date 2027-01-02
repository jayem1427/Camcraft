//! What the cuts of the program ahead alone prove, whatever the stock was.
//!
//! A cut that an earlier setup made with the part in the same place (the same
//! clamping, at the same angle) took its metal for good: nothing later puts
//! metal back. So it counts here as a cut of this setup does. The turned stock
//! alone says less: each turn of a grid makes it a little thicker, and after
//! some turns a small hole in it is closed.
//!
//! The grid of the program ahead samples the stock once for each cell, so a
//! thin post of a model stock can stand between two samples. In
//! [`PriorPlan::proved_top`] the cuts run through a full block instead: what
//! the block keeps bounds any stock that stood there, whatever its shape.
//! Provenance: our own composition of `simulate_sure`; no vendor material.

use super::{atoms, nose_tips, Ahead, PriorPlan};
use crate::geo2d::Region;
use crate::rest::stock_state::Source;
use crate::stock_sim::{region_top, simulate, simulate_sure, CarryTurn, Columns, Dexel, SimOp};

/// The cells across the longer side of the region, and the limits of one, mm.
const ACROSS: f64 = 200.0;
const CELL: (f64, f64) = (0.05, 0.5);

impl PriorPlan {
    /// The operations of each earlier setup that held the part where this one
    /// holds it.
    fn in_this_pose(&self) -> impl Iterator<Item = &[Ahead]> {
        let after = |i: usize| self.carried.iter().skip(i).map(|(turn, _)| turn);
        std::iter::once(self.ahead.as_slice())
            .chain(self.carried.iter().map(|(_, ops)| ops.as_slice()))
            .enumerate()
            .filter(move |(i, ops)| *i < self.carried.len() && !ops.is_empty() && CarryTurn::bring_back(after(*i)))
            .map(|(_, ops)| ops)
    }

    /// Does stock come in from an earlier setup?
    pub(crate) fn is_carried(&self) -> bool {
        !self.carried.is_empty()
    }

    /// The operations that cut with the part where it stands now: those of
    /// [`Self::in_this_pose`], and the ones ahead in this setup.
    pub(super) fn sets_here(&self) -> Vec<&[Ahead]> {
        let own = self.carried.last().map_or(self.ahead.as_slice(), |(_, ops)| ops.as_slice());
        self.in_this_pose().chain(std::iter::once(own)).collect()
    }

    /// The sure grid of a stock from earlier setups: a full block at the top of
    /// the uncut stock, cut by [`Self::sets_here`] and by what was cut at
    /// the other angles. It keeps more stock than there is, never less.
    pub(super) fn carried_sure(&self) -> Result<Dexel, String> {
        if self.in_folder || self.over.is_some() || self.past.is_some() {
            return Err("no sure grid of a carried stock with a declared block or in a pattern folder".into());
        }
        let Source::Batch(held) = &self.source else { return Err("a carried plan has no column chain".into()) };
        let top = self.entry_top.ok_or("no bound of the uncut stock after the setup turns")?;
        let mut dex = super::setup_sure::box_on_lattice(held.as_ref().clone(), self.carried.iter().map(|(t, _)| t), top)?;
        for ops in self.sets_here() {
            let tips = nose_tips(ops);
            let cuts: Vec<SimOp> = atoms(ops, &tips).into_iter().map(|(op, _)| op).collect();
            simulate_sure(&mut dex, &cuts).map_err(|e| e.to_string())?;
        }
        self.open_from_other_angles(&mut dex)?;
        Ok(dex)
    }

    /// Cut the carried grid by the operations of [`Self::in_this_pose`] again.
    /// A cut that the grid refuses leaves it as it is: too much stock, never
    /// too little.
    pub(super) fn cut_in_pose(&self, dex: &mut Dexel) {
        for ops in self.in_this_pose() {
            let tips = nose_tips(ops);
            let cuts: Vec<SimOp> = atoms(ops, &tips).into_iter().map(|(op, _)| op).collect();
            if let Err(e) = simulate(dex, &cuts) {
                tracing::debug!("the cuts of an earlier setup at this angle are not read again: {e}");
            }
        }
    }

    /// `raw`, lowered to what the operations ahead surely cut with the part in
    /// this place over the whole of `region`. `None`: the cuts prove nothing
    /// (a copy of a folder, a cut that cannot be read).
    pub(crate) fn proved_top(&self, raw: f64, region: &Region) -> Option<f64> {
        if !raw.is_finite() || !self.copies.is_empty() {
            return None;
        }
        let (lo, hi) = region.bounds()?;
        let cell = ((hi.x - lo.x).max(hi.y - lo.y) / ACROSS).clamp(CELL.0, CELL.1);
        let pad = 3.0 * cell;
        let mut block = Dexel::block(lo.x - pad, lo.y - pad, hi.x + pad, hi.y + pad, raw, cell).ok()?;
        let sets = self.sets_here();
        let tips: Vec<_> = sets.iter().map(|ops| nose_tips(ops)).collect();
        let ops: Vec<SimOp> = match &self.source {
            Source::Chain(plan) => plan.atoms().collect(),
            Source::Batch(_) => sets.iter().zip(&tips).flat_map(|(ops, tips)| atoms(ops, tips)).map(|(op, _)| op).collect(),
        };
        if ops.is_empty() {
            return None;
        }
        simulate_sure(&mut block, &ops).ok()?;
        region_top(region, &Columns::of_grid(&block)).map(|z| z.min(raw))
    }
}
