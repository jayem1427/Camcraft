//! The stock calculated ahead of the playhead: a second cut of the same
//! program, on its own copy of the stock, that fills the one keyframe
//! store while the picture plays behind it. Provenance: our own playback
//! cut and keyframe store; nothing from vendor binaries.
//!
//! ## The laws here
//!
//! - **One program, one store.** Both cuts run `play_cut`'s one cut over
//!   the same operations, and each keyframe enters through `offer`; a
//!   keyframe is the exact prefix whoever cut it.
//! - **The picture never depends on it.** Without it a seek cuts the same
//!   moves live; with it a seek starts from a nearer keyframe.

use super::FieldPlay;
use crate::stock_sim::Stock;

/// The stock that runs ahead, and the moves it is cut by.
pub(super) struct Ahead {
    stock: Stock,
    at: usize,
}

impl FieldPlay {
    /// Start the calculation ahead from the uncut stock: keyframes every
    /// `total / keys` moves (at least `min_stride`) within `budget` bytes.
    /// The picture goes back to move 0.
    pub fn begin_ahead(&mut self, keys: usize, min_stride: usize, budget: usize) -> Result<(), String> {
        self.begin_precalc(keys, min_stride, budget)?;
        let mut stock = self.cur.clone();
        stock.set_dirty_tracking(false);
        self.ahead = Some(Ahead { stock, at: 0 });
        self.set_batched(false);
        Ok(())
    }

    /// Moves calculated ahead, while the calculation is on.
    #[must_use]
    pub fn ahead_at(&self) -> Option<usize> {
        self.ahead.as_ref().map(|a| a.at)
    }

    /// Cut at most `moves` further moves ahead, to the next keyframe at
    /// most; `Ok(true)` when the whole program is calculated.
    pub fn ahead_step(&mut self, moves: usize) -> Result<bool, String> {
        let Some(mut a) = self.ahead.take() else { return Ok(true) };
        let boundary = self.keys.next_boundary(a.at, self.total);
        let to = boundary.min(a.at.saturating_add(moves.max(1)));
        super::cut::cut_moves(&self.ops, self.layer.as_ref(), &mut a.stock, a.at, to)?;
        self.moves_cut = self.moves_cut.saturating_add(to.saturating_sub(a.at));
        a.at = to;
        if to == boundary {
            self.keys.offer(to, &a.stock);
        }
        let done = to >= self.total;
        self.ahead = Some(a);
        Ok(done)
    }

    /// Show the stock as far as it is calculated ahead: a shared copy, no
    /// cutting. `false` when the picture already stands there or past it.
    pub fn show_ahead(&mut self) -> bool {
        let Some(a) = self.ahead.as_ref().filter(|a| a.at > self.at) else { return false };
        let (stock, at) = (a.stock.clone(), a.at);
        self.drop_partial();
        self.cur = stock;
        self.cur.set_dirty_tracking(!self.batched);
        self.at = at;
        self.restored = true;
        true
    }

    /// End the calculation ahead; its keyframes stay.
    pub fn end_ahead(&mut self) {
        self.ahead = None;
    }
}
