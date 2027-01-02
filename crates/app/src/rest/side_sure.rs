//! The sure grid of a stock from earlier setups, lowered by what those setups
//! cut at other angles. A bar that is milled at A90 and A-90 is open from above
//! too, and no cut at A0 says so.
//!
//! What stands now is in what each setup surely left. So a full block is cut
//! by the sure law as each earlier setup held it, and a column of the present
//! grid is walked from its top down by cubes of half a cell: a cube that one of
//! those blocks shows empty holds no metal. The walk ends at the first cube that no block
//! shows empty. A cube is read at the box round its whole image, and a cube
//! past the edge of a block is full, so the grid keeps more stock than there
//! is, never less. Under a slanted face it keeps up to two cells more.
//! Provenance: our own composition of `simulate_sure`; no vendor material.

use super::{Ahead, PriorPlan, atoms, nose_tips};
use crate::geometry::Point3;
use crate::stock_sim::{CarryTurn, Dexel, SimOp, simulate_sure};

/// Float noise of a matrix entry, and of a place (mm).
const UNIT: f64 = 1e-9;
const SAME: f64 = 1e-6;

/// Where a place of this setup stood in an earlier one: a turn, and where the
/// earlier origin went.
#[derive(Clone, Copy)]
struct Back {
    rows: [[f64; 3]; 3],
    origin: [f64; 3],
}

const HERE: Back = Back { rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], origin: [0.0; 3] };

impl Back {
    /// Back through `turns`. `None`: a number that is not finite.
    fn through<'a>(turns: impl Iterator<Item = &'a CarryTurn> + Clone) -> Option<Self> {
        let go = |x: f64, y: f64, z: f64| {
            let p = turns.clone().fold(Point3::new(x, y, z), |p, t| t.apply(p));
            [p.x, p.y, p.z]
        };
        let origin = go(0.0, 0.0, 0.0);
        let rows = [go(1.0, 0.0, 0.0), go(0.0, 1.0, 0.0), go(0.0, 0.0, 1.0)]
            .map(|to| std::array::from_fn(|i| if (to[i] - origin[i]).abs() <= UNIT { 0.0 } else { to[i] - origin[i] }));
        let known = rows.iter().flatten().chain(&origin).all(|v: &f64| v.is_finite());
        known.then_some(Self { rows, origin })
    }

    fn same(&self, o: &Self) -> bool {
        let all = |b: &Self| b.rows.into_iter().flatten().chain(b.origin).collect::<Vec<f64>>();
        all(self).iter().zip(all(o)).all(|(a, b)| (a - b).abs() <= UNIT)
    }

    /// The box round the box `lo..hi` of this setup, as it stood then.
    fn of(&self, lo: [f64; 3], hi: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        let (mut l, mut h) = ([0.0; 3], [0.0; 3]);
        for ((row, l), h) in self.rows.iter().zip(&mut l).zip(&mut h) {
            for (((v, a), b), o) in row.iter().zip(&lo).zip(&hi).zip(&self.origin) {
                let (a, b) = (*v * (a - o), *v * (b - o));
                *l += a.min(b);
                *h += a.max(b);
            }
        }
        (l, h)
    }
}

/// What an earlier setup surely left of a full block, and the way back to it.
struct Left {
    back: Back,
    dex: Dexel,
}

impl Left {
    /// Does this block show the box `lo..hi` of the present setup empty?
    fn empty(&self, lo: [f64; 3], hi: [f64; 3]) -> bool {
        let ([x0, y0, z0], [x1, y1, _]) = self.back.of(lo, hi);
        let d = &self.dex;
        let first = |v: f64, o: f64| ((v + SAME - o) / d.cell).floor();
        let last = |v: f64, o: f64| ((v - SAME - o) / d.cell).floor();
        let (ax, ay, bx, by) = (first(x0, d.x0), first(y0, d.y0), last(x1, d.x0), last(y1, d.y0));
        if !(ax >= 0.0 && ay >= 0.0 && bx < d.nx as f64 && by < d.ny as f64) {
            return false;
        }
        (ay as usize..=by as usize).all(|y| (ax as usize..=bx as usize).all(|x| d.top_at(y * d.nx + x) <= z0 + SAME))
    }
}

impl PriorPlan {
    /// Lower `dex`, the sure grid of this setup, by what the earlier setups
    /// surely cut with the part at another angle.
    pub(super) fn open_from_other_angles(&self, dex: &mut Dexel) -> Result<(), String> {
        let mut poses: Vec<(Back, Vec<&[Ahead]>)> = Vec::new();
        let earlier = std::iter::once(&self.ahead).chain(self.carried.iter().map(|(_, ops)| ops)).take(self.carried.len());
        for (i, ops) in earlier.enumerate().filter(|(_, ops)| !ops.is_empty()) {
            let Some(back) = Back::through(self.carried.iter().skip(i).map(|(turn, _)| turn)) else { continue };
            // Cut in this place: these cuts are in the grid already.
            if back.same(&HERE) {
                continue;
            }
            match poses.iter_mut().find(|(b, _)| b.same(&back)) {
                Some((_, sets)) => sets.push(ops),
                None => poses.push((back, vec![ops])),
            }
        }
        let (w, h) = (dex.nx as f64 * dex.cell, dex.ny as f64 * dex.cell);
        let deep = w.max(h);
        let lo = [dex.x0, dex.y0, dex.stock_z - deep];
        let hi = [dex.x0 + w, dex.y0 + h, dex.stock_z];
        let lefts: Vec<Left> = poses.into_iter().filter_map(|(back, sets)| left(back, &sets, (lo, hi), dex.cell)).collect();
        if lefts.is_empty() {
            return Ok(());
        }
        let most = (2.0 * deep / dex.cell).floor() as usize;
        for iy in 0..dex.ny {
            camcraft_motion::cancel::check_inner().map_err(|e| e.to_string())?;
            for ix in 0..dex.nx {
                let (k, c) = (iy * dex.nx + ix, dex.cell);
                let top = dex.top_at(k);
                if !top.is_finite() {
                    continue;
                }
                let (x, y) = (dex.x0 + ix as f64 * c, dex.y0 + iy as f64 * c);
                let half = 0.5 * c;
                let edge = |n: usize| dex.stock_z - n as f64 * half;
                let from = ((dex.stock_z - top + SAME) / half).floor().max(0.0) as usize;
                // The block that showed the last cube empty is asked first.
                let mut by = 0;
                let mut seen = |u: f64, v: f64, d: f64, a: usize, b: usize| {
                    let (lo, hi) = ([x + u, y + v, edge(b)], [x + u + d, y + v + d, edge(a)]);
                    let one = (0..lefts.len()).map(|i| (by + i) % lefts.len()).find(|i| lefts[*i].empty(lo, hi));
                    by = one.unwrap_or(by);
                    one.is_some()
                };
                let mut to = from;
                while to < most {
                    // A whole cell first: most of the open places are wide.
                    if seen(0.0, 0.0, c, to, to + 2) {
                        to += 2;
                    } else if [(0.0, 0.0), (half, 0.0), (0.0, half), (half, half)].into_iter().all(|(u, v)| seen(u, v, half, to, to + 1)) {
                        to += 1;
                    } else {
                        break;
                    }
                }
                if to > from {
                    dex.set(k, edge(to).min(top));
                }
            }
        }
        Ok(())
    }
}

/// The full block `lo..hi` as it stood at `back`, cut there by `sets`. `None`:
/// it cannot be read, and so it shows nothing empty.
fn left(back: Back, sets: &[&[Ahead]], (lo, hi): ([f64; 3], [f64; 3]), cell: f64) -> Option<Left> {
    let (l, h) = back.of(lo, hi);
    let mut dex = Dexel::block(l[0], l[1], h[0], h[1], h[2], cell).ok()?;
    for ops in sets {
        let tips = nose_tips(ops);
        let cuts: Vec<SimOp> = atoms(ops, &tips).into_iter().map(|(op, _)| op).collect();
        simulate_sure(&mut dex, &cuts).ok()?;
    }
    Some(Left { back, dex })
}

#[cfg(test)]
#[path = "side_sure_tests.rs"]
mod tests;
