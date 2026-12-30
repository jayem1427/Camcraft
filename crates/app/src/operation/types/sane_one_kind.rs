//! The link choices one operation kind reads, and their doors: the
//! vertical retract feed (#4719, the 2-D Pocket only; moved here from
//! `sane.rs` unchanged, the 400-line law) and the level-end lead-out
//! (#7479 slice B, the Rotary Offset wrap ladder only). Set on any other
//! kind either would be a silently dropped choice, so it is refused by
//! name. Its own file keeps `sane.rs` to a one-line dispatch.
//!
//! Provenance: our own parameter law (#4719, #7479); no vendor material.

use super::params::OpParams;

/// The refusal of an explicit vertical retract feed on a kind other than 2D Pocket (#4719).
pub const RETRACT_FEED_POCKET_ONLY: &str =
    "retract feed is read by the 2D Pocket only so far - clear it for this operation kind";

/// The refusal of the level-end arc on a kind that does not read it.
pub const LEVEL_EXIT_ROTARY_OFFSET_ONLY: &str =
    "the lead-out arc at each level end is read by Rotary Offset only so far - set Level end to Straight lift for this operation kind";

/// Explicit vertical retract feed asked on a kind other than the 2-D Pocket (#4719).
fn retract_feed_elsewhere(p: &OpParams) -> bool {
    !matches!(p, OpParams::Pocket { .. })
        && p.links().is_some_and(|l| l.approach.retract_feed.is_some())
}

/// The refusal of the entry ramp's own rpm on a kind that does not read it.
pub const RAMP_RPM_POCKET_ADAPTIVE_ONLY: &str =
    "the entry ramp rpm is read by the 2D Pocket, the 2D Adaptive and the 3D Pocket only so far - clear it for this operation kind";

/// The refusal of an entry ramp rpm that is not a speed.
pub const RAMP_RPM_REFUSAL: &str = "the entry ramp rpm must be a positive spindle speed - leave it out for the operation's own speed";

fn ramp_rpm_not_a_speed(p: &OpParams) -> bool {
    p.links().and_then(|l| l.approach.ramp_rpm).is_some_and(|v| !(v.is_finite() && v > 0.0))
}

fn ramp_rpm_elsewhere(p: &OpParams) -> bool {
    !matches!(p, OpParams::Pocket { .. } | OpParams::Adaptive2D { .. } | OpParams::Pocket3D { .. })
        && p.links().is_some_and(|l| l.approach.ramp_rpm.is_some())
}

/// The level-end arc asked on a kind other than Rotary Offset.
fn level_exit_elsewhere(p: &OpParams) -> bool {
    !matches!(p, OpParams::RotaryOffset { .. }) && p.links().is_some_and(|l| l.approach.level_exit_arc)
}

/// The first one-kind link choice `p` asks on a kind that does not read
/// it, in the order the door has always named them: the retract feed,
/// then the level-end arc.
pub(super) fn refusal(p: &OpParams) -> Option<&'static str> {
    if retract_feed_elsewhere(p) {
        return Some(RETRACT_FEED_POCKET_ONLY);
    }
    if ramp_rpm_not_a_speed(p) {
        return Some(RAMP_RPM_REFUSAL);
    }
    if ramp_rpm_elsewhere(p) {
        return Some(RAMP_RPM_POCKET_ADAPTIVE_ONLY);
    }
    level_exit_elsewhere(p).then_some(LEVEL_EXIT_ROTARY_OFFSET_ONLY)
}
