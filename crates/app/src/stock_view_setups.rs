//! The playback's picture of a program that goes through several setups
//! (#637, the picture only): one field, in the frame of the setup that the
//! program starts on. The operations of each later setup are cut into it with
//! their tool and path turned back by the transform between the two setups, so
//! nothing is read again on a new grid and no cavity is filled.
//! Provenance: our own design, over `setup_relative::transform_between`; no
//! vendor material consulted.
//!
//! ## The laws here
//!
//! - **The stock law decides, not the picture.** Only a setup that takes what
//!   the setup before it leaves, on each step of the way (`route`), is drawn so.
//!   A new block, a clip and a carry that is refused stay refusals.
//! - **Refuse a kind that is not verified turned.** A rotary, a turning and an
//!   undercut operation in a turned setup keep the refusal, by name.

use flecs_ecs::prelude::World;

use crate::schema::Location;
use crate::setup_relative::transform_between;
use crate::stock_sim::carry::{entry, Entry};
use crate::stock_sim::route::route;
use crate::stock_sim::{Planned, SetupTurn};

use super::{multi_setup_refusal, MULTI_SETUP_REFUSAL};

/// The setup whose frame a picture of `planned` is cut in, when the program
/// goes through more than one setup.
pub(crate) fn frame_of(world: &World, planned: &[Planned]) -> Option<String> {
    let first = effective(world, planned.first()?)?;
    planned.iter().any(|p| effective(world, p).as_ref() != Some(&first)).then_some(first)
}

fn effective(world: &World, p: &Planned) -> Option<String> {
    crate::setup::effective(world, p.setup.as_deref())
}

/// For each operation of `planned`, the turn from its setup's frame to the
/// frame of `first`; `None` where the two hold the part alike.
///
/// # Errors
/// A setup that does not take the stock of the one before it, or an operation
/// that the picture cannot cut turned. Each starts with [`MULTI_SETUP_REFUSAL`].
pub(crate) fn turns(world: &World, planned: &[Planned], first: &str) -> Result<Vec<Option<SetupTurn>>, String> {
    let refusal = || multi_setup_refusal(world, planned.iter().map(|p| p.setup.as_deref()));
    let mut at = first.to_owned();
    let mut turn = None;
    let mut out = Vec::with_capacity(planned.len());
    for p in planned {
        let Some(setup) = effective(world, p) else { return Err(refusal()) };
        if setup != at {
            let mut from = Some(at);
            for to in route(world, from.as_deref(), Some(&setup)) {
                match entry(world, from.as_deref(), to.as_deref()) {
                    Ok(Entry::Carry(_)) => from = to,
                    Ok(Entry::Clip | Entry::NewBlock) => return Err(refusal()),
                    Err(why) => return Err(format!("{MULTI_SETUP_REFUSAL}: {why}")),
                }
            }
            turn = turn_into(world, &setup, first)?;
            at = setup;
        }
        if turn.is_some() && (p.rotary.is_some() || p.lathe.is_some() || p.undercut.is_some()) {
            return Err(format!("{MULTI_SETUP_REFUSAL}: {} is a rotary, turning or undercut operation in the turned setup {at}", p.name));
        }
        out.push(turn);
    }
    Ok(out)
}

fn turn_into(world: &World, from: &str, to: &str) -> Result<Option<SetupTurn>, String> {
    let l = transform_between(world, from, to)?;
    if l == Location::default() {
        return Ok(None);
    }
    SetupTurn::new(l.pos, l.rot).map(Some).map_err(|e| e.to_string())
}

/// Where the view of the setup `shown` holds a picture that was cut in the
/// frame of the setup `frame`; `None` where it lies as it was cut.
#[must_use]
pub fn placed_in(world: &World, frame: &str, shown: Option<&str>) -> Option<Location> {
    let shown = shown.filter(|s| *s != frame)?;
    transform_between(world, frame, shown).ok().filter(|l| *l != Location::default())
}

#[cfg(test)]
#[path = "stock_view_setups_tests.rs"]
mod tests;
