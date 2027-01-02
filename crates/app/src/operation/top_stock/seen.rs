//! What the notes of a Top may say of a stock that is a mesh: a model, or a
//! bar that another setup turned. A cut ahead is credited by the sampled
//! grid only where a grid sees all of the stock; else the cuts themselves
//! have to prove it (`PriorPlan::proved_top`).
//! Provenance: our own design; no vendor material.

use super::super::drill_prior::PriorCell;
use super::super::{OpParams, Region, Triangle, Z_TOL};
use super::regional_top;
use crate::stock_sim::{Columns, region_top};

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

/// Do the cuts ahead show that none of `stock` stands over `top` in `region`?
/// A bar that other setups turned is read too thick for the laws, so for the
/// note the cuts themselves say where it ends: what they prove at this angle,
/// or at the other angles too. A slanted face can put the last up to two cells
/// too high.
pub(in crate::operation) fn proved_clear(top: Option<f64>, region: &Region, stock: &[Triangle], prior: &mut PriorCell) -> bool {
    let Some(top) = top.filter(|z| z.is_finite()) else { return false };
    let clear = |left: f64| left <= top + Z_TOL;
    regional_top(region, stock)
        .filter(|raw| !clear(*raw))
        .is_some_and(|raw| prior.proved_top(raw, region).is_some_and(clear) || sure_top(region, stock, prior).is_some_and(|(z, cell)| clear(z - 2.0 * cell)))
}

/// The top over `region` of what the program ahead surely left of `stock`, if
/// it comes from an earlier setup, and the cell it is read on. Beside the box round the stock is air.
fn sure_top(region: &Region, stock: &[Triangle], prior: &mut PriorCell) -> Option<(f64, f64)> {
    if !prior.carried() {
        return None;
    }
    let b = crate::setup_align::bounds(stock.iter().flat_map(|t| [t.a, t.b, t.c]))?;
    let mut dex = prior.sure()?.clone();
    let half = 0.5 * dex.cell;
    dex.keep_columns(|x| x > b.min.x - half && x < b.max.x + half, |y| y > b.min.y - half && y < b.max.y + half);
    region_top(region, &Columns::of_grid(&dex)).map(|z| (z, dex.cell))
}

/// Where the note of an operation reads the stock: a Thread and a Bore start in
/// their holes, and the part beside a hole can stand over their Top. `None`:
/// the region of the operation.
pub(in crate::operation) fn holes_of(params: &OpParams) -> Option<Region> {
    let (OpParams::Thread { holes, external: false, .. } | OpParams::Bore { holes, .. }) = params else { return None };
    let mut all: Option<Region> = None;
    for h in holes {
        let here = super::disc(h.xy, h.radius)?;
        all = Some(match all {
            Some(all) => all.union(&here).ok()?,
            None => here,
        });
    }
    all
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
