//! A fixture in a setup that a rotary turns, judged where the part was
//! clamped.
//!
//! A turn that is no quarter turn leaves the carried stock with no continuous
//! history, so a jaw that touches it is not judged there (#8503). But nobody
//! clamped the part again: the jaw stands on the part as in the setup that
//! clamps it, and that setup knows its stock exactly.
//!
//! Provenance: our own design; a rigid turn keeps what touches what.
//!
//! ## The laws here
//!
//! - **The same place on the part.** Each corner of the fixture is a corner of
//!   one fixture of the clamping setup, turned with the part. A copy that
//!   stands anywhere else is judged against the carried stock, as before.
//! - **The stock only gets smaller.** The chain starts at the clamping setup,
//!   so what it carries here is that setup's own stock less the cuts. Steel
//!   clear of the first is clear of the second. A chain that starts at another
//!   setup, or a clamping setup that takes its stock over, says nothing here.
//! - **It only acquits.** A fixture that is not clear there keeps the answer
//!   of the carried stock.

use flecs_ecs::prelude::{Entity, World};

use super::CARRIED_CONTACT_TOL;
use crate::geometry::{Point3, transform_point};
use crate::{fixture, held_stock, model, setup_align, setup_index};

/// How far a corner may stand from its place, mm: half of what is contact.
const SAME_PLACE: f64 = 0.5 * CARRIED_CONTACT_TOL;

/// The fixture of the clamping setup that stands where `fe` stands in
/// `setup`, and the stock of that setup. `origin`: where the chain starts.
pub(super) fn at_the_clamping(world: &World, setup: &str, origin: &str, fe: &Entity) -> Option<(Entity, held_stock::Held)> {
    let (base, first) = same_steel(world, setup, fe)?;
    if base != origin {
        return None;
    }
    let stock = held_stock::own(world, Some(&base)).ok().flatten()?;
    // A stock in pieces is read by the piece with the part only.
    (stock.pieces == 1 && stock.exact()).then_some((first, stock))
}

/// The clamping setup of `setup`, where that is another one, and its fixture
/// that stands on the part where `fe` stands.
pub(crate) fn same_steel(world: &World, setup: &str, fe: &Entity) -> Option<(String, Entity)> {
    setup_index::of(world, Some(setup))?;
    let base = setup_index::clamping(world, setup);
    if base == setup {
        return None;
    }
    let held = |s: &str| setup_align::stored(world, s).unwrap_or_default();
    let turn = setup_align::compose(held(setup), setup_align::inverse(held(&base)));
    let here = model::world_facets(world, fe)?;
    let same = |e: &Entity| {
        model::world_facets(world, e).is_some_and(|there| {
            let near = |p: Point3, q: Point3| {
                let d = transform_point(p, turn.pos, turn.rot) - q;
                d.dot(d) <= SAME_PLACE * SAME_PLACE
            };
            there.len() == here.len() && there.iter().zip(here.iter()).all(|(t, h)| near(t.a, h.a) && near(t.b, h.b) && near(t.c, h.c))
        })
    };
    let (_, first) = fixture::tagged(world, Some(&base)).into_iter().find(|(_, e)| same(e))?;
    Some((base, first))
}
