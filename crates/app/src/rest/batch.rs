//! The batch plan of a program ahead, swept: from its first stock, or on from
//! the stock that was kept at the entry of a later setup, so that an operation
//! at the end of a job of many setups does not cut all of them again.
//! Provenance: our own design; no vendor material.

use super::{CARRIED_PRIOR_SWEEPS, PriorPlan, stock_state, sweep};
use crate::stock_sim::carry::Held;
use crate::stock_sim::{Dexel, TiltRead};

impl PriorPlan {
    /// The batch plan swept, from the kept stock of a later setup if there is one.
    pub(super) fn sweep_batch(&self) -> Result<Dexel, String> {
        let mut held = match &self.source {
            stock_state::Source::Chain(plan) => return plan.simulate(stock_state::Kind::Left, true),
            stock_state::Source::Batch(held) => held.as_ref().clone(),
        };
        if let (Some(over), Some((_, own))) = (&self.over, self.carried.last()) {
            return over.grid(held, self.carried.iter().map(|(t, _)| t), own);
        }
        if !self.carried.is_empty() {
            CARRIED_PRIOR_SWEEPS.with(|n| n.set(n.get().saturating_add(1)));
        }
        let kept = self.entered.as_ref();
        match kept {
            Some((_, stock)) => held = Held::Carried(stock.clone()),
            None => sweep(&mut held, &self.ahead)?,
        }
        // The kept stock is turned for the setup that it enters.
        let first = kept.map_or(0, |(upto, _)| upto.saturating_sub(2));
        for (i, (turn, ops)) in self.carried.iter().enumerate().skip(first) {
            held = match held {
                _ if kept.is_some() && i == first => held,
                // #9351: laws read this grid, so it covers what a tilt leaves between the columns.
                Held::Carried(c) => Held::Carried(c.carry_read(turn, TiltRead::Covering)?),
                // `prior_plan` builds every crossing plan carried.
                Held::Plain(_) => return Err("a plain prior stock cannot be carried between setups".into()),
            };
            sweep(&mut held, ops)?;
        }
        let mut dex = held.into_tops()?;
        self.cut_in_pose(&mut dex);
        self.cap_proved_box(&mut dex);
        Ok(dex)
    }
}
