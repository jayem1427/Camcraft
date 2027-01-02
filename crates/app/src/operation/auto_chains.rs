//! The closed chains of a profile whose cutting side an operation leaves to
//! Auto: their side is their place in the nesting, so an edit of the other
//! lines of the profile can change it (#10497).
//!
//! Provenance: our own glue over this repo's chain nesting; no vendor material
//! consulted.
//!
//! Gate map: covered by the `mcp` suite, draw_sketch.

use flecs_ecs::prelude::World;

use crate::geometry::sketch_chains::ChainId;
use crate::machining2d::Side;
use crate::schema::Operation;

use super::{ChainOverride, OpParams};

/// The closed chains of the profile `name` that `op` cuts on their Auto side.
pub(crate) fn auto_chains(world: &World, op: &Operation, name: &str) -> Vec<ChainId> {
    let rows: &[ChainOverride] = match &op.params {
        OpParams::PlasmaProfile(p) => &p.chain_overrides,
        OpParams::Contour { side: Side::Auto, chain_overrides, .. } => chain_overrides,
        OpParams::Chamfer2D { side: Side::Auto, .. } | OpParams::LaserProfile(_) => &[],
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    // A source that is refused cuts nothing, and says so itself.
    let _ = super::contour_sketch_pick::visit_src_chains(world, &op.src, |entity, _, chain, _| {
        let named = rows.iter().any(|o| o.entity == entity && o.chain == chain.id() && o.side.is_some());
        if entity == name && chain.is_closed() && !named {
            out.push(chain.id());
        }
        Ok(())
    });
    out
}
