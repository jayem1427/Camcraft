//! The 3+2 height fold (#2389): a tilted operation's reference heights
//! measured along its turned tool axis, not as the setup's world Z.
//!
//! Provenance: rigid-frame projection of the referenced geometry onto
//! the tool axis; our own frame doctrine (#763), no vendor material.
//!
//! The generation fold is `h - origin.z` (`run_job`, `source_region`):
//! a Fixed height keeps that law (the number is spoken in the setup's Z,
//! as the tilt suites pin). A reference height (stock, model, work
//! offset) is a place on the geometry, and its distance from the plane
//! is read along the tool axis: the highest (lowest) point of the
//! referenced geometry in the local frame, handed back as
//! `z_local + origin.z` so the fold's `- origin.z` lands exactly on the
//! local value. An upright frame (no tilt, or A0 B0) reads the setup
//! resolve verbatim: every prismatic path keeps its bits.

use flecs_ecs::prelude::World;

use super::*;
use crate::cl::TiltedFrame;

/// A feature vertex is kept on a 1e-6 mm grid of the model's axes, so along
/// another axis a flat floor reads up to 1e-6 mm off. A level ladder would
/// cut that as one more level. The pick is read to 1e-5 mm.
const PICK_GRID: f64 = 1e-5;

/// One height in the fold's coordinate (see the module doc). `frame` is
/// the op's checked tilt frame; None or upright = [`resolve_height`].
/// A Selection reference reads the picks along the tool axis (#5797).
#[must_use]
pub fn fold_height(
    world: &World,
    setup: Option<&str>,
    src: Option<&SrcRef>,
    frame: Option<&TiltedFrame>,
    h: Height,
) -> Option<f64> {
    let Some(f) = frame.filter(|f| !f.is_upright()) else {
        return resolve_height(world, setup, src, h);
    };
    let span = |facets: &[Triangle]| -> Option<(f64, f64)> {
        let mut it = facets.iter().flat_map(|t| [t.a, t.b, t.c]).map(|p| f.z_local(p));
        let first = it.next()?;
        Some(it.fold((first, first), |(lo, hi), z| (lo.min(z), hi.max(z))))
    };
    let base = match h.reference {
        HeightReference::Fixed => return resolve_height(world, setup, src, h),
        HeightReference::TopOfSelection | HeightReference::BottomOfSelection => match src {
            Some(SrcRef::Selection(items)) => {
                let (lo, hi) = super::heights_sel::picks_z_range_along(world, setup, items, Some(f)).ok()?;
                let z = if matches!(h.reference, HeightReference::TopOfSelection) { hi } else { lo };
                (z / PICK_GRID).round() * PICK_GRID
            }
            _ => return resolve_height(world, setup, src, h),
        },
        HeightReference::TopOfModel | HeightReference::BottomOfModel => {
            let (lo, hi) = span(&crate::setup_align::parts_facets_in(world, setup))?;
            if matches!(h.reference, HeightReference::TopOfModel) { hi } else { lo }
        }
        HeightReference::TopOfStock | HeightReference::BottomOfStock => {
            // #7976: the stock the setup stands on, as the upright resolve
            // reads it - the carried one, never a copied block that the
            // setup before it left behind. A refused carry is no height.
            let (lo, hi) = span(&crate::setup_stock::effective_stock_facets(world, setup)?)?;
            if matches!(h.reference, HeightReference::TopOfStock) { hi } else { lo }
        }
        HeightReference::WorkOffset => {
            let entity = crate::setup::wcs_entity(world, setup)?;
            f.z_local(model::transform_of(world, &entity).unwrap_or_default().pos)
        }
    };
    let z = base + f.origin.z + h.offset;
    z.is_finite().then_some(z)
}

/// Every height of `params` in the fold's coordinate; the refusals are
/// [`resolve_params`]'s, word for word.
pub fn resolve_params_folded(
    world: &World,
    setup: Option<&str>,
    src: Option<&SrcRef>,
    params: &OpParams,
    frame: Option<&TiltedFrame>,
) -> Result<ResolvedHeights, String> {
    resolve_params_with(world, setup, src, params, &|h| fold_height(world, setup, src, frame, h))
}
