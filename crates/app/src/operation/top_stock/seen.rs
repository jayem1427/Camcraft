//! What the notes of a Top may say of a stock that is a mesh: a model, or a
//! bar that another setup turned. A cut ahead is credited by the sampled
//! grid only where a grid sees all of the stock; else the cuts themselves
//! have to prove it (`PriorPlan::proved_top`).
//! Provenance: our own design; no vendor material.

use super::super::drill_prior::PriorCell;
use super::super::{Region, Triangle, Z_TOL};
use super::regional_top;

/// The most triangles of a mesh that [`whole`] reads.
const MOST: usize = 2_000;
/// How far a corner may stand over a facet of a convex mesh, mm.
const FLAT: f64 = 1e-6;

/// Can no part of `stock` stand between the samples of a grid? True of a
/// convex solid (a block or a bar at any angle): it has no thin post.
pub(in crate::operation) fn whole(stock: &[Triangle]) -> bool {
    !stock.is_empty() && stock.len() <= MOST && stock.iter().all(|t| {
        let n = t.normal();
        n.dot(n) <= 0.0 || stock.iter().all(|o| [o.a, o.b, o.c].iter().all(|&p| (p - t.a).dot(n) <= FLAT * n.dot(n).sqrt()))
    })
}

/// What stands over the Top of what the ladder carried, for its note. The
/// ladder of a stock that is a mesh starts over the uncut one: that is safe,
/// and the note must not say that the first level cuts what the operations
/// ahead cut away. `whole`: the grid may say so.
pub(in crate::operation) fn stands_over(
    top: Option<f64>,
    (carried, step): (Option<f64>, f64),
    (prior, whole): (&mut PriorCell, bool),
    region: &Region,
) -> (Option<f64>, f64) {
    let left = carried.map(|m| if whole { prior.lowered_top(m, region) } else { prior.proved_top(m, region) }.unwrap_or(m));
    (left.filter(|&m| top.is_none_or(|t| m > t + Z_TOL)), step)
}

/// Do the cuts ahead prove that none of `stock` stands over `top` in `region`?
pub(in crate::operation) fn proved_clear(top: Option<f64>, region: &Region, stock: &[Triangle], prior: &PriorCell) -> bool {
    let Some(top) = top.filter(|z| z.is_finite()) else { return false };
    regional_top(region, stock)
        .filter(|raw| *raw > top + Z_TOL)
        .and_then(|raw| prior.proved_top(raw, region))
        .is_some_and(|left| left <= top + Z_TOL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{cube, Point3};

    #[test]
    fn a_block_is_whole_and_a_block_with_a_post_is_not() {
        let mut stock = cube(Point3::ZERO, Point3::new(20.0, 20.0, 5.0)).facets.to_vec();
        assert!(whole(&stock));
        stock.extend(cube(Point3::new(8.1, 8.1, 5.0), Point3::new(8.2, 8.2, 10.0)).facets.iter().copied());
        assert!(!whole(&stock));
    }
}
