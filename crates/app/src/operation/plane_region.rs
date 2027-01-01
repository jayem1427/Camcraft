//! Where a region stands: on the operation's own tilted plane, or as its
//! world-XY shadow (#5797).
//!
//! Provenance: rigid-frame display law over our own frame; no vendor
//! material consulted.

use super::*;

/// [`region_of`] on the operation's own plane (#5797): under a tilt the
/// region as the tool sees it, in the plane's XY. The viewport draws this
/// one, because the world shadow of a plane at 90 degrees has no area. An
/// upright operation has no such plane: its region stays in setup XY.
#[must_use]
pub fn plane_region_of(world: &World, op: &Operation) -> Option<Region> {
    let r = region_turn_of(world, op)?;
    on_plane(r.region, r.cast.as_ref())
}

/// A region of the tilted plane and the local Z it stands at.
pub(super) type Cast = (crate::cl::TiltedFrame, f64);

/// The world-XY shadow of a plane's `region`; without a tilt as it is.
pub(super) fn cast(region: Region, to: Option<&Cast>) -> Option<Region> {
    match to {
        None => Some(region),
        Some((f, z)) => f.world_region(&region, *z).ok(),
    }
}

/// `region` where the viewport draws it: on a leaning plane, else in setup XY.
pub(super) fn on_plane(region: Region, to: Option<&Cast>) -> Option<Region> {
    if to.is_some_and(|(f, _)| !f.is_upright()) { Some(region) } else { cast(region, to) }
}
