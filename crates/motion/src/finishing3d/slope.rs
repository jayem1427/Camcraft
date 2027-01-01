//! Which slope the ball of a 3D finish touches: the question that the slope
//! range of the operation asks of each point of a finished path.
//!
//! Provenance: the nearest point of a triangle mesh to a sphere's centre is
//! published geometry (Ericson, Real-Time Collision Detection); reading the
//! slope at that contact is our own design. No vendor material consulted.

use crate::geometry::{Point3, Triangle};

use super::grid::SupSet;
use super::params::TOUCH_EPS;
use super::support::{build_sups, closest_pt_tri, dist2_pt_tri};
use super::validate::{scallop_stepdown, scallop_stepover};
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

    /// Whether a face with this unit normal is in the range. One that looks
    /// down is steep: a cut from above reaches no more of it than its edge.
    fn holds(self, mz: f64) -> bool {
        let mz = mz.max(0.0);
        mz <= self.from.to_radians().cos() + LIMIT_EPS && mz >= self.to.to_radians().cos() - LIMIT_EPS
    }

    /// How far (mm along the ground) the pass runs on past a limit: its own
    /// line spacing on ground of that slope, at most the ball's radius. A
    /// pass ends up to one spacing short of a border that its lines do not
    /// cross, so two passes that only meet there can leave a strip two
    /// spacings wide. Run on by one, each has a line on or past the border.
    fn overlap(self, p: &Finish3DParams) -> f64 {
        let r = p.tool_diameter * 0.5;
        let lines = p.stepover.unwrap_or_else(|| scallop_stepover(r, p.tolerance));
        let rings = p.steep_stepover.unwrap_or(0.0).max(scallop_stepdown(r, p.tolerance));
        let at = |deg: f64| {
            let (sin, cos) = deg.to_radians().sin_cos();
            (lines / cos.max(1e-9)).max(rings / sin.max(1e-9))
        };
        let limits = [(self.from > 0.0).then_some(self.from), (self.to < 90.0).then_some(self.to)];
        limits.into_iter().flatten().map(at).fold(0.0, f64::max).min(r)
    }

    /// Whether `t` is ground of the range: its slope is in it, and it does not
    /// look down. A degenerate triangle is not.
    #[must_use]
    pub fn holds_facet(self, t: &Triangle) -> bool {
        let n = t.normal();
        n.is_finite() && n != Point3::ZERO && n.z >= -LIMIT_EPS && self.holds(n.z)
    }
}

/// What the ball touches at one point of a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlopeTouch {
    /// Ground in the range, alone or with ground outside it (a fold).
    Inside,
    /// Ground outside the range, but so near to ground in it that the pass runs on.
    Beside,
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
    /// [`SlopeRange::overlap`], less than `reach`.
    overlap: f64,
}

impl SlopeGround {
    #[must_use]
    pub fn new(facets: &[Triangle], p: &Finish3DParams, range: SlopeRange) -> Self {
        let r = p.tool_diameter * 0.5;
        // A path point stands off its ground by the deviation of the chords.
        let reach = r + p.tolerance + super::chord_budget(p) + TOUCH_EPS;
        Self { sups: build_sups(facets, reach), range, r, reach, overlap: range.overlap(p) }
    }

    /// What the ball with its tip at `tip` touches.
    #[must_use]
    pub fn touch(&self, tip: Point3) -> SlopeTouch {
        let c = Point3::new(tip.x, tip.y, tip.z + self.r);
        let (mut near, mut near_in, mut contact) = (f64::INFINITY, f64::INFINITY, c);
        for s in self.sups.near(c.x, c.y) {
            if c.x < s.xmin || c.x > s.xmax || c.y < s.ymin || c.y > s.ymax || !s.m.is_finite() || s.m == Point3::ZERO {
                continue;
            }
            let d = dist2_pt_tri(c, &s.tri).sqrt();
            if d < near {
                (near, contact) = (d, closest_pt_tri(c, &s.tri));
            }
            if self.range.holds(s.m.z) {
                near_in = near_in.min(d);
            }
        }
        if near > self.reach {
            SlopeTouch::Air
        } else if near_in <= near + FOLD_EPS {
            SlopeTouch::Inside
        } else if self.beside(contact) {
            SlopeTouch::Beside
        } else {
            SlopeTouch::Outside
        }
    }

    /// Whether ground in the range is within the overlap of `q`. The boxes
    /// are padded by `reach`, so the list at `q` holds each such facet.
    fn beside(&self, q: Point3) -> bool {
        let of = |m: Point3| m.is_finite() && m != Point3::ZERO && self.range.holds(m.z);
        self.sups.near(q.x, q.y).any(|s| of(s.m) && dist2_pt_tri(q, &s.tri) <= self.overlap * self.overlap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One line spacing on ground of the limit's slope, at most the radius.
    #[test]
    fn a_pass_runs_on_by_one_spacing() {
        let p = |stepover, steep_stepover| Finish3DParams {
            pattern: super::super::FinishPattern::Parallel,
            stepover,
            tool_diameter: 6.0,
            tolerance: 0.01,
            chord_tolerance: None,
            clearance_z: 20.0,
            retract_z: None,
            top_z: 10.0,
            bottom_z: 0.0,
            feed: 1500.0,
            plunge_feed: 300.0,
            climb: true,
            ramp: false,
            entry_ramp: false,
            min_step: None,
            ramp_angle: 45.0,
            steep_stepover,
            pencil_reference: None,
            gap_link: super::super::GapLink::Jump,
            waterlines: true,
        };
        let of = |from: f64, to: f64, p: &Finish3DParams| SlopeRange { from, to }.overlap(p);
        assert_eq!(of(0.0, 90.0, &p(Some(1.0), None)), 0.0, "no limit, nothing to run past");
        assert!((of(0.0, 60.0, &p(Some(1.0), None)) - 2.0).abs() < 1e-9, "lines");
        assert!((of(30.0, 90.0, &p(Some(0.5), Some(1.0))) - 2.0).abs() < 1e-9, "rings");
        assert!((of(0.0, 89.0, &p(Some(1.0), None)) - 3.0).abs() < 1e-9, "the radius");
        let cusp = of(30.0, 45.0, &p(None, None));
        assert!(cusp > 0.3 && cusp < 1.5, "the cusp height's own spacing: {cusp}");
    }

    #[test]
    fn only_a_rising_pair_within_0_and_90_is_a_range() {
        for (from, to) in [(0.0, 90.0), (0.0, 30.0), (30.0, 90.0), (29.9, 30.0)] {
            assert_eq!(SlopeRange { from, to }.refusal(), None, "{from} {to}");
        }
        for (from, to) in [(50.0, 20.0), (30.0, 30.0), (-1.0, 45.0), (0.0, 91.0), (f64::NAN, 45.0), (0.0, f64::NAN), (0.0, f64::INFINITY)] {
            assert!(SlopeRange { from, to }.refusal().is_some_and(|w| w.contains("slope range")), "{from} {to}");
        }
    }

    /// A face at the limit belongs to the pass on each side; the underside of
    /// a part is ground of none.
    #[test]
    fn a_face_at_the_limit_is_in_both_ranges() {
        let at = |deg: f64, up: bool| {
            let (a, b, c) = (Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 0.0, deg.to_radians().tan()), Point3::new(0.0, 1.0, 0.0));
            if up { Triangle::new(a, b, c) } else { Triangle::new(a, c, b) }
        };
        let (low, high) = (SlopeRange { from: 0.0, to: 30.0 }, SlopeRange { from: 30.0, to: 90.0 });
        assert!(low.holds_facet(&at(30.0, true)) && high.holds_facet(&at(30.0, true)));
        assert!(low.holds_facet(&at(29.0, true)) && !high.holds_facet(&at(29.0, true)));
        assert!(!low.holds_facet(&at(31.0, true)) && high.holds_facet(&at(31.0, true)));
        for deg in [0.0, 29.0, 31.0] {
            assert!(!low.holds_facet(&at(deg, false)) && !high.holds_facet(&at(deg, false)), "{deg} degrees, looks down");
        }
        let wall = Triangle::new(Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 0.0, 0.0), Point3::new(0.0, 0.0, 1.0));
        assert!(high.holds_facet(&wall) && !low.holds_facet(&wall));
        let none = Triangle::new(Point3::new(0.0, 0.0, 0.0), Point3::new(1.0, 0.0, 0.0), Point3::new(2.0, 0.0, 0.0));
        assert!(!high.holds_facet(&none) && !low.holds_facet(&none));
    }
}
