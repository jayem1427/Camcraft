//! The fixtures of a setup that takes over a stock which the rest chain cannot cut (#10286): a block that stands
//! turned off the machine axes, for example. An operation that does not read the rest gives its path all the same,
//! so no refusal of an operation holds the post.
//!
//! Provenance: our own design. The overlap test is the one of `fixture_clash`.
//!
//! - **The uncut block is enough to acquit.** A cut only takes metal away, so steel that is clear of the whole block
//!   is clear of what is left of it. Contact is clear, as it is on a stock that the chain reads.
//! - **Steel in the block is not judged, and that holds the post** by name. A cut can have made room for it, and
//!   nobody knows.
//! - **Each block that can come in is asked.** The simulation can start in a setup before the one of the chain
//!   (#10010).
//! - **A body that cannot be read is not clear.** An open mesh, and a mesh with a large or unknown error, are judged by
//!   the box.

use flecs_ecs::prelude::{Entity, World};

use super::{CARRIED_CONTACT_TOL, FIXTURE_HOLD_NOT_JUDGED, MESH_JUDGE_MAX_CHORD};
use crate::fixture_clash::{Solid, place};
use crate::geometry::{Triangle, cube};
use crate::held_stock::{Program, Way};
use crate::{model, model_fidelity, setup, setup_relative, setup_stock};

/// One line for each fixture of `setup` that can stand in the stock it takes over. `why`: the refusal of the chain.
/// Empty where the carry itself is refused: each operation of the setup refuses then.
pub(super) fn problems(program: &Program, setup: Option<&str>, fixtures: &[(String, Entity)], why: &str) -> Vec<String> {
    let world = program.world;
    let Some(to) = setup::effective(world, setup) else { return Vec::new() };
    let Some((origin, _, _)) = setup_stock::carried_origin_stock(world, Some(&to)) else { return Vec::new() };
    let drawn = |from: String| (block(world, &from, &to), from);
    let mut blocks = vec![drawn(origin.clone())];
    match program.way(&to, Some(&origin)) {
        Way::InTheChain => {}
        Way::Real(start) => blocks.push(drawn(start.setup)),
        Way::Unknown(_) => blocks.push((None, origin.clone())),
    }
    let blocks: Vec<_> = blocks.iter().map(|(tris, from)| (tris.as_deref().map(Solid::new), from)).collect();
    // The setup of the first block that the fixture is not clear of. With nothing drawn there is no steel.
    let stands_in = |e: &Entity| {
        let steel = steel(world, e)?;
        let steel = Solid::new(&steel);
        let clear = |b: &Solid| !b.unread(&steel, CARRIED_CONTACT_TOL) && b.clash(&steel, CARRIED_CONTACT_TOL).is_none();
        blocks.iter().find(|(b, _)| !b.as_ref().is_some_and(clear)).map(|(_, from)| *from)
    };
    let line = |(name, e): &(String, Entity)| {
        stands_in(e).map(|from| {
            format!(
                "setup '{to}': fixture '{name}' {FIXTURE_HOLD_NOT_JUDGED} setup '{origin}': {why}. The fixture stands in the \
                 uncut block of '{from}', and what the cuts leave there is not known - the post is held; move the fixture \
                 clear of that block, or give '{to}' its own stock"
            )
        })
    };
    fixtures.iter().filter_map(line).collect()
}

/// The uncut block of the setup `from`, as it stands in `to`.
fn block(world: &World, from: &str, to: &str) -> Option<Vec<Triangle>> {
    let turn = setup_relative::transform_between(world, from, to).ok()?;
    let drawn = model::world_facets(world, &setup::stock_entity(world, Some(from))?)?;
    Some(drawn.into_iter().map(|t| place(t, turn)).collect())
}

/// The faces of a fixture, or its box where the error of its mesh is too large to judge by them (#8432).
fn steel(world: &World, e: &Entity) -> Option<Vec<Triangle>> {
    if model_fidelity::chord_of(world, e).is_some_and(|c| model_fidelity::is_unknown(c) || c > MESH_JUDGE_MAX_CHORD) {
        return model::entity_world_aabb(world, e).map(|b| cube(b.min, b.max).facets.to_vec());
    }
    model::world_facets(world, e)
}
