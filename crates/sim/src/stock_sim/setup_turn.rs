//! The turn of one setup's moves into the frame of another setup, for a
//! picture that cuts the operations of several setups into one field.
//! Provenance: our own design; a rigid turn of the tool and its path.
//!
//! ## The laws here
//!
//! - **The tool turns with its path.** A turned move states its tool axis
//!   (`Move::axis`), so the field cuts with the tool as the setup held it,
//!   also for a move that states no axis because it stood upright.
//! - **An arc becomes chords.** An arc lies in a plane of its own setup's
//!   frame, which no `ArcPlane` names after a turn. Its chords are the ones
//!   the field engine cuts a tilted arc by (`arc_true::arc_sag`).
//! - **Display only.** No verdict and no posted move reads a turned move.

use crate::cl::Move;
use crate::geometry::{quat_rotate_point, transform_point, Point3};

use super::arc_true::arc_sag;
use super::backend::Stock;
use super::cut::SimOp;
use super::kernel::StockError;
use super::partial::PartialCut;

/// A rigid turn, `p' = rot * p + pos`, with `rot` a unit quaternion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SetupTurn {
    pos: Point3,
    rot: [f64; 4],
}

impl SetupTurn {
    /// # Errors
    /// A placement that is not finite, or a rotation that is not unit.
    pub fn new(pos: Point3, rot: [f64; 4]) -> Result<Self, StockError> {
        let n = rot.iter().map(|c| c * c).sum::<f64>();
        if pos.is_finite() && (n - 1.0).abs() < 1e-9 {
            Ok(SetupTurn { pos, rot })
        } else {
            Err(StockError::Invalid("the turn between the two setups is not rigid".into()))
        }
    }

    /// `moves` in the other frame, for a field of cell size `cell`.
    #[must_use]
    pub fn moves(&self, moves: &[Move], cell: f64) -> Vec<Move> {
        let at = |p: Point3| transform_point(p, self.pos, self.rot);
        let mut out = Vec::with_capacity(moves.len());
        for m in moves {
            let [x, y, z] = m.axis.unwrap_or([0.0, 0.0, 1.0]);
            let up = quat_rotate_point(self.rot, Point3::new(x, y, z));
            for (from, to) in m.segments3(arc_sag(cell * 0.25)) {
                out.push(Move { from: at(from), to: at(to), arc: None, axis: Some([up.x, up.y, up.z]), rotary: None, ..*m });
            }
        }
        out
    }
}

impl Stock {
    /// [`Self::with_partial`] for an operation of a turned setup: the part
    /// of `m` that the tool has travelled, then turned.
    pub fn with_partial_turned(&self, op: &SimOp, m: &Move, f: f64, turn: &SetupTurn) -> Result<Option<PartialCut>, StockError> {
        self.partial_cut_with(m, f, |shown, sub| {
            let moves = turn.moves(&[sub], shown.cell());
            shown.simulate_display(&[SimOp { moves: &moves, ..*op }])
        })
    }
}

#[cfg(test)]
#[path = "setup_turn_tests.rs"]
mod tests;
