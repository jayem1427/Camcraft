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
//! - **It is cut away from the picture.** `ahead_take` lends the cut to
//!   another thread and `ahead_put` takes it back with its keyframe; the
//!   picture goes on from the keyframes that are there.
//! - **The picture never depends on it.** Without it a seek cuts the same
//!   moves live; with it a seek starts from a nearer keyframe.

use std::sync::Arc;

use super::{FieldPlay, PlayOp};
use crate::stock_sim::Stock;

/// The cut that runs ahead: the stock, and the moves it is cut by.
pub struct AheadCut {
    ops: Arc<Vec<PlayOp>>,
    /// The operations that the layer cuts, and the field does not.
    skip: Vec<bool>,
    stock: Stock,
    at: usize,
    /// The next keyframe, or the end.
    boundary: usize,
}

impl AheadCut {
    /// Cut at most `moves` further moves, to the next keyframe at most.
    pub fn cut(&mut self, moves: usize) -> Result<(), String> {
        let to = self.boundary.min(self.at.saturating_add(moves.max(1)));
        super::cut::cut_moves(&self.ops, |i| self.skip.get(i).copied().unwrap_or(false), &mut self.stock, self.at, to)?;
        self.at = to;
        Ok(())
    }
}

/// The calculation ahead, as the playback holds it.
pub(super) struct Ahead {
    /// Moves calculated, as of the last `ahead_put`.
    at: usize,
    /// The cut, while it is not lent.
    home: Option<AheadCut>,
}

impl FieldPlay {
    /// Start the calculation ahead from the uncut stock: keyframes every
    /// `total / keys` moves (at least `min_stride`) within `budget` bytes.
    /// The picture goes back to move 0.
    pub fn begin_ahead(&mut self, keys: usize, min_stride: usize, budget: usize) -> Result<(), String> {
        self.begin_precalc(keys, min_stride, budget)?;
        let mut stock = self.cur.clone();
        stock.set_dirty_tracking(false);
        let skip = (0..self.ops.len()).map(|i| self.layer.as_ref().is_some_and(|m| m.holds(i))).collect();
        let boundary = self.keys.next_boundary(0, self.total);
        let cut = AheadCut { ops: Arc::clone(&self.ops), skip, stock, at: 0, boundary };
        self.ahead = Some(Ahead { at: 0, home: Some(cut) });
        self.set_batched(false);
        Ok(())
    }

    /// Moves calculated ahead, while the calculation is on.
    #[must_use]
    pub fn ahead_at(&self) -> Option<usize> {
        self.ahead.as_ref().map(|a| a.at)
    }

    /// Lend the cut, for some further moves; `None` while it is lent or off.
    pub fn ahead_take(&mut self) -> Option<AheadCut> {
        self.ahead.as_mut()?.home.take()
    }

    /// Take the cut back and keep its keyframe; `true` when the whole
    /// program is calculated. A calculation that ended meanwhile drops it.
    pub fn ahead_put(&mut self, mut cut: AheadCut) -> bool {
        let Some(a) = self.ahead.as_mut() else { return true };
        self.moves_cut = self.moves_cut.saturating_add(cut.at.saturating_sub(a.at));
        a.at = cut.at;
        if cut.at == cut.boundary {
            self.keys.offer(cut.at, &cut.stock);
            cut.boundary = self.keys.next_boundary(cut.at, self.total);
        }
        let done = cut.at >= self.total;
        a.home = Some(cut);
        done
    }

    /// Show the stock as far as it is calculated ahead: a shared copy, no
    /// cutting. `false` when the picture already stands there or past it,
    /// and while the cut is lent.
    pub fn show_ahead(&mut self) -> bool {
        let Some(a) = self.ahead.as_ref().and_then(|a| a.home.as_ref()).filter(|a| a.at > self.at) else { return false };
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
