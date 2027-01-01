//! #1531: the Waterline pattern of 3D Finish for a flat or bull-nose
//! cutter, as one call: plan every level, then cut the contours.
//!
//! Provenance: a Z-level finish at a stated stepdown is general
//! machining practice. The travel margin is our own rule. No vendor
//! material consulted.

use crate::cl::{MoveKind, PathBuilder, Toolpath};
use crate::geometry::{Point3, Triangle};
use crate::machining2d::GenError;

use super::{emit, plan, work_top, Schedule, ShapedMotion, ShapedTool};

/// How far above the top of the model and stock the tool may rapid, mm.
/// Below this plane it moves at a feed. A rapid exactly at the top could
/// run along the top face.
pub const TRAVEL_MARGIN: f64 = 1.0;

/// One flat or bull-nose Waterline job, in the generator's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapedWaterline {
    pub diameter: f64,
    /// 0 for a flat end mill, less than the radius for a bull-nose.
    pub corner_radius: f64,
    /// The cutting length above the tip.
    pub flute_len: f64,
    /// Tip-Z of the first level.
    pub top_z: f64,
    /// Tip-Z of the last level.
    pub bottom_z: f64,
    /// The stated Z step between levels.
    pub stepdown: f64,
    pub clearance_z: f64,
    /// The plane the tool rapids down to before it feeds in. `None` is
    /// clearance. It is raised to [`TRAVEL_MARGIN`] over the work top.
    pub retract_z: Option<f64>,
    /// The top of the stock, which may stand over the model.
    pub stock_top_z: f64,
    pub feed: f64,
    pub plunge_feed: f64,
    pub climb: bool,
}

/// The contours at every level from `top_z` down to `bottom_z`, cut with
/// straight moves. Every contour is a whole closed loop: a vertical feed
/// in on its first point, the loop, and a feed out up the same column.
///
/// A level whose loop counts disagree ([`super::Level::agrees`]) is named
/// in a note: a loop the pad opened, closed or dropped leaves stock there,
/// and never moves the tool into the model.
pub fn shaped_waterline(facets: &[Triangle], job: &ShapedWaterline) -> Result<Toolpath, GenError> {
    let tool = ShapedTool { diameter: job.diameter, corner: job.corner_radius, flute: job.flute_len };
    let schedule = Schedule::new(job.top_z, job.bottom_z, job.stepdown)?;
    let go = travel(facets, job.stock_top_z, job.clearance_z, job.retract_z, "Waterline with a flat end mill or bull-nose")?;
    let levels = plan(facets, &tool, &schedule)?;
    let motion = ShapedMotion {
        work_top_z: go.work_top_z,
        clearance_z: job.clearance_z,
        rapid_floor_z: go.rapid_floor_z,
        feed: job.feed,
        plunge_feed: job.plunge_feed,
        climb: job.climb,
    };
    let mut path = emit(&levels, &motion)?;
    let odd: Vec<String> = levels.iter().filter(|l| !l.agrees()).map(|l| format!("{:.4}", l.tip)).collect();
    if !odd.is_empty() {
        path.notes.push(format!(
            "Waterline: the loop counts disagree at tip Z {} - stock may be left there",
            odd.join(", ")
        ));
    }
    path.notes.extend(go.note);
    Ok(path)
}

/// The planes that a flat or bull-nose finish travels on.
pub(super) struct Travel {
    work_top_z: f64,
    pub(super) clearance_z: f64,
    /// No rapid goes below this plane.
    pub(super) rapid_floor_z: f64,
    /// Said where the retract plane is raised.
    pub(super) note: Option<String>,
}

impl Travel {
    /// Straight up from the cut to clearance.
    pub(super) fn lift(&self, b: &mut PathBuilder, feed: f64) {
        let at = b.at();
        b.push(MoveKind::Feed, Point3::new(at.x, at.y, self.rapid_floor_z), Some(feed));
        b.push(MoveKind::Rapid, Point3::new(at.x, at.y, self.clearance_z), None);
    }
}

/// The travel planes over the model and the stock; `what` names the job in a
/// refusal, its first word in the note.
pub(super) fn travel(facets: &[Triangle], stock_top_z: f64, clearance_z: f64, retract_z: Option<f64>, what: &str) -> Result<Travel, GenError> {
    let work_top_z = work_top(facets, stock_top_z);
    let floor = work_top_z + TRAVEL_MARGIN;
    if !(floor.is_finite() && clearance_z.is_finite() && clearance_z >= floor) {
        return Err(GenError::Invalid(format!(
            "{what} needs Clearance Z at least {TRAVEL_MARGIN} mm above the top of the model and stock (z {work_top_z:.3})"
        )));
    }
    let wanted = retract_z.unwrap_or(clearance_z);
    if !wanted.is_finite() {
        return Err(GenError::Invalid(format!("{what} needs a finite retract plane")));
    }
    let rapid_floor_z = wanted.clamp(floor, clearance_z);
    let pattern = what.split(' ').next().unwrap_or(what);
    let note = (rapid_floor_z > wanted).then(|| {
        format!("{pattern}: the retract plane is raised to z {rapid_floor_z:.3}, {TRAVEL_MARGIN} mm over the top of the model and stock")
    });
    Ok(Travel { work_top_z, clearance_z, rapid_floor_z, note })
}
