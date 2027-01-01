//! Which slope the ball of a 3D finish touches: the question that the slope
//! range of the operation asks of each point of a finished path.
//!
//! Provenance: the nearest point of a triangle mesh to a sphere's centre is
//! published geometry (Ericson, Real-Time Collision Detection); reading the
//! slope at that contact is our own design. No vendor material consulted.

use crate::geometry::{Point3, Triangle};

use super::grid::SupSet;
use super::params::TOUCH_EPS;
use super::support::{build_sups, dist2_pt_tri};
use super::Finish3DParams;

/// Slopes this close (in the normal's Z) to a limit are on it: a face at the
/// limit belongs to the pass on each side of it.
const LIMIT_EPS: f64 = 1e-6;
/// Ground this much (mm) farther than the nearest is touched too, so a fold
/// belongs to each of its faces.
const FOLD_EPS: f64 = 0.005;

/// The slopes, in degrees from horizontal, that one 3D finish cuts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlopeRange {
    pub from: f64,
    pub to: f64,
}

impl SlopeRange {
    /// Every slope: no limit.
    pub const ALL: Self = Self { from: 0.0, to: 90.0 };

    #[must_use]
    pub fn is_all(self) -> bool {
        self == Self::ALL
    }

    /// Why the two numbers are not a range, by name.
    #[must_use]
    pub fn refusal(self) -> Option<String> {
        let Self { from, to } = self;
        let ok = from.is_finite() && to.is_finite() && from >= 0.0 && to <= 90.0 && from < to;
        (!ok).then(|| format!("the slope range {from} to {to} is not a range: 'Slope from' must be 0 or more and less than 'Slope to', and 'Slope to' at most 90 degrees"))
    }

    /// Whether a face with this unit normal is in the range, whichever way it looks.
    fn holds(self, mz: f64) -> bool {
        let mz = mz.abs();
        mz <= self.from.to_radians().cos() + LIMIT_EPS && mz >= self.to.to_radians().cos() - LIMIT_EPS
    }

    /// Whether the slope of `t` is in the range. A degenerate triangle is not.
    #[must_use]
    pub fn holds_facet(self, t: &Triangle) -> bool {
        let n = t.normal();
        n.is_finite() && n != Point3::ZERO && self.holds(n.z)
    }
}

/// What the ball touches at one point of a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlopeTouch {
    /// Ground in the range, alone or with ground outside it (a fold).
    Inside,
    /// Ground outside the range only.
    Outside,
    /// No ground: a link or an entry in the air.
    Air,
}

/// The ground of one finish, read by the ball of `p`.
pub struct SlopeGround {
    sups: SupSet,
    range: SlopeRange,
    r: f64,
    /// A centre at most this far from the ground touches it.
    reach: f64,
}

impl SlopeGround {
    #[must_use]
    pub fn new(facets: &[Triangle], p: &Finish3DParams, range: SlopeRange) -> Self {
        let r = p.tool_diameter * 0.5;
        // A path point stands off its ground by the deviation of the chords.
        let reach = r + p.tolerance + super::chord_budget(p) + TOUCH_EPS;
        Self { sups: build_sups(facets, reach), range, r, reach }
    }

    /// What the ball with its tip at `tip` touches.
    #[must_use]
    pub fn touch(&self, tip: Point3) -> SlopeTouch {
        let c = Point3::new(tip.x, tip.y, tip.z + self.r);
        let (mut near, mut near_in) = (f64::INFINITY, f64::INFINITY);
        for s in self.sups.near(c.x, c.y) {
            if c.x < s.xmin || c.x > s.xmax || c.y < s.ymin || c.y > s.ymax || !s.m.is_finite() || s.m == Point3::ZERO {
                continue;
            }
            let d = dist2_pt_tri(c, &s.tri).sqrt();
            near = near.min(d);
            if self.range.holds(s.m.z) {
                near_in = near_in.min(d);
            }
        }
        if near > self.reach {
            SlopeTouch::Air
        } else if near_in <= near + FOLD_EPS {
            SlopeTouch::Inside
        } else {
            SlopeTouch::Outside
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_rising_pair_within_0_and_90_is_a_range() {
        for (from, to) in [(0.0, 90.0), (0.0, 30.0), (30.0, 90.0), (29.9, 30.0)] {
            assert_eq!(SlopeRange { from, to }.refusal(), None, "{from} {to}");
        }
        for (from, to) in [(50.0, 20.0), (30.0, 30.0), (-1.0, 45.0), (0.0, 91.0), (f64::NAN, 45.0), (0.0, f64::NAN), (0.0, f64::INFINITY)] {
            assert!(SlopeRange { from, to }.refusal().is_some_and(|w| w.contains("slope range")), "{from} {to}");
        }
    }

    /// A face at the limit belongs to the pass on each side; the look of a
    /// face (up or down) does not change its slope.
    #[test]
    fn a_face_at_the_limit_is_in_both_ranges() {
        let at = |deg: f64, up: bool| {
            let (a, b, c) = (Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 0.0, deg.to_radians().tan()), Point3::new(0.0, 1.0, 0.0));
            if up { Triangle::new(a, b, c) } else { Triangle::new(a, c, b) }
        };
        let (low, high) = (SlopeRange { from: 0.0, to: 30.0 }, SlopeRange { from: 30.0, to: 90.0 });
        for up in [true, false] {
            assert!(low.holds_facet(&at(30.0, up)) && high.holds_facet(&at(30.0, up)));
            assert!(low.holds_facet(&at(29.0, up)) && !high.holds_facet(&at(29.0, up)));
            assert!(!low.holds_facet(&at(31.0, up)) && high.holds_facet(&at(31.0, up)));
        }
        let wall = Triangle::new(Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 0.0, 0.0), Point3::new(0.0, 0.0, 1.0));
        assert!(high.holds_facet(&wall) && !low.holds_facet(&wall));
        let none = Triangle::new(Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 0.0, 0.0), Point3::new(2.0, 0.0, 0.0));
        assert!(!high.holds_facet(&none) && !low.holds_facet(&none));
    }
}
