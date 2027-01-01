//! Which side of the part a hole belongs to, as the tool sees it at one
//! angle: a hole that starts inside the part (in the wall of a cross bore,
//! or in the far ear of a fork) opens to the outside at another angle.
//!
//! Provenance: our own rule; vertical rays on the facets of the part. No
//! vendor implementation inspected.

use crate::drilling::{Counterbore, Hole};
use crate::geometry::{Point3, Triangle};
use crate::pick::ray_triangle;

/// Rays round the axis.
const RAYS: u32 = 8;
/// Just outside the wall, just inside it, and out on a countersink, in radii.
const OUTSIDE: f64 = 1.05;
const INSIDE: f64 = 0.9;
const ON_CONE: f64 = 1.3;
/// A cone falls at least this from [`OUTSIDE`] to [`ON_CONE`], in radii. A
/// slope or a small deburring edge is no head pocket.
const CONE_FALL: f64 = 0.1;
/// Off a face, and two readings of one height, mm.
const OFF: f64 = 1e-3;
const SAME_Z: f64 = 0.05;

/// What stands between the tool and a hole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Side {
    /// The hole starts under material all round: the tool goes through
    /// another hole, or through a gap of the part, to get to it.
    pub(super) inside: bool,
    /// Material stands over the hole itself: the tool cannot get to it.
    pub(super) covered: bool,
    /// The pocket for the head of a screw opens at the low end.
    pub(super) far_pocket: bool,
}

impl Side {
    /// The hole is for the other side of the part, if that side can be up.
    pub(super) fn is_other(self) -> bool {
        self.covered || (self.inside && self.far_pocket)
    }

    pub(super) fn of(tris: &[Triangle], rings: &[Counterbore], h: &Hole) -> Self {
        let at = |k: f64, z: f64| {
            (0..RAYS).map(move |i| {
                // Off the corners that a mesh likes: 0, 45, 90.
                let a = 0.1 + std::f64::consts::TAU * f64::from(i) / f64::from(RAYS);
                Point3::new(h.xy.x + k * h.radius * a.cos(), h.xy.y + k * h.radius * a.sin(), z)
            })
        };
        // A face that looks down, over the mouth, is a roof. A face that
        // looks up is only the slope that the hole stands on.
        let roof = |p: Point3| faces_down(tris, p, 1.0).next().is_some();
        let over = h.entry_z + OFF;
        let covered = at(INSIDE, over).any(roof);
        let inside = covered || at(OUTSIDE, over).all(roof);
        let ring = || {
            rings.iter().any(|c| {
                !c.at_mouth
                    && (c.xy.x - h.xy.x).hypot(c.xy.y - h.xy.y) <= SAME_Z
                    && (c.hole_radius - h.radius).abs() <= SAME_Z
                    && (c.floor_z - h.floor_z).abs() <= SAME_Z
            })
        };
        let low = |p: Point3| faces_down(tris, p, -1.0).min_by(f64::total_cmp).map(|t| p.z - t);
        let under = h.entry_z - OFF;
        let cone = || at(OUTSIDE, under).zip(at(ON_CONE, under)).all(|(a, b)| matches!((low(a), low(b)), (Some(a), Some(b)) if a - b >= CONE_FALL * h.radius));
        Side { inside, covered, far_pocket: inside && (ring() || cone()) }
    }
}

/// How far the faces that look down are from `p`, up (`way` 1) or down (-1).
fn faces_down(tris: &[Triangle], p: Point3, way: f64) -> impl Iterator<Item = f64> + '_ {
    tris.iter()
        .filter(move |t| {
            let (x, y) = ([t.a.x, t.b.x, t.c.x], [t.a.y, t.b.y, t.c.y]);
            let holds = |v: [f64; 3], at: f64| v.iter().any(|q| *q <= at) && v.iter().any(|q| *q >= at);
            holds(x, p.x) && holds(y, p.y) && (t.b - t.a).cross(t.c - t.a).z < 0.0
        })
        .filter_map(move |t| ray_triangle(*t, p, Point3::new(0.0, 0.0, way)))
}
