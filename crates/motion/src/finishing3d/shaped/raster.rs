//! Parallel lines for a flat end mill or bull-nose: the Parallel pattern
//! of 3D Finish for those tools ([`shaped_raster`]).
//!
//! Each line is the drop of the cutter's own shape on the mesh
//! ([`ShapedDrop`]), so the rim or the corner rides uphill ground and the
//! flat bottom rides level ground. Two laws stand on every cut:
//!
//! - **No cut enters the mesh by more than the chord budget.** Every move
//!   is swept whole against the mesh ([`ShapedDrop::swept_clear`]); one
//!   that is not clear is split, at last into a climb and a level step.
//! - **No cut stands off its drop by more than that budget**, read each
//!   sixteenth of a radius along the line.
//!
//! The tool stays off ground whose drop is below Bottom: the line stops
//! there and starts again behind it.
//!
//! Provenance: the drop cutter and parallel (zigzag) finishing are textbook
//! CAM (see `rotary_shaped_drop`); the split and the links are our own. No
//! vendor material consulted.

use crate::cl::{MoveKind, PathBuilder, Toolpath};
use crate::geometry::{Point3, Triangle};
use crate::machining2d::GenError;
use crate::multiaxis::rotary_shaped_drop::{ShapedCutter, ShapedDrop};
use crate::multiaxis::axis::Axis;

use super::super::finish_seam::parallel_direction;
use super::super::validate::MARCH_CHORD_CAP;
use super::job::{travel, Travel};

const UP: Point3 = Point3 { x: 0.0, y: 0.0, z: 1.0 };
/// The shortest step along a line, mm: ground that jumps inside it is a wall.
const STEP: f64 = 1e-3;
/// Lines stand this far inside the part's silhouette, mm, so that none runs
/// exactly along its border.
const INSET: f64 = 1e-4;
/// The most lines of one pass, as in the ball raster.
const MAX_LINES: f64 = 8192.0;

/// One flat or bull-nose Parallel job, in the generator's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapedRaster {
    pub cutter: ShapedCutter,
    /// The lines' direction, degrees from X.
    pub direction_deg: f64,
    /// The most between two lines.
    pub stepover: f64,
    /// The tolerance of the finish, mm ([`ShapedRaster::chord`]).
    pub tolerance: f64,
    pub bottom_z: f64,
    pub clearance_z: f64,
    /// As in [`super::ShapedWaterline`].
    pub retract_z: Option<f64>,
    pub stock_top_z: f64,
    pub feed: f64,
    pub plunge_feed: f64,
}

impl ShapedRaster {
    /// How far a cut may stand off its drop, or enter the mesh, mm: the chord
    /// budget of the ball's march.
    fn chord(&self) -> f64 {
        (self.tolerance * 0.25).min(MARCH_CHORD_CAP)
    }
}

/// A point of a line: the station along it, and the tip's Z.
type At = (f64, f64);

/// The drop along one line.
struct Row<'a> {
    drop: &'a ShapedDrop,
    job: &'a ShapedRaster,
    dir: (f64, f64),
    v: f64,
    /// The top of the mesh: no drop is over it.
    top: f64,
}

impl Row<'_> {
    fn at(&self, (u, z): At) -> Point3 {
        let (ux, uy) = self.dir;
        Point3::new(u * ux - self.v * uy, u * uy + self.v * ux, z)
    }

    /// The tip's Z on the mesh at `u`; `None` where it is below Bottom.
    fn z(&self, u: f64) -> Result<Option<f64>, GenError> {
        drop_at(self.drop, self.at((u, self.top)), self.job.bottom_z)
    }

    /// Whether the straight cut from `a` to `b` stays out of the mesh.
    fn clear(&self, a: At, b: At) -> Result<bool, GenError> {
        self.drop.swept_clear(self.at(a), self.at(b), UP, self.job.chord())
    }

    /// The pieces of `span` whose drop is at Bottom or over it, their ends
    /// found to [`STEP`].
    fn runs(&self, span: (f64, f64), probe: f64) -> Result<Vec<(At, At)>, GenError> {
        let n = ((span.1 - span.0) / probe).ceil().max(1.0) as usize;
        let mut out: Vec<(At, At)> = Vec::new();
        let mut prev: Option<(f64, Option<f64>)> = None;
        for k in 0..=n {
            let u = span.0 + (span.1 - span.0) * k as f64 / n as f64;
            let z = self.z(u)?;
            if let Some((pu, pz)) = prev
                && pz.is_some() != z.is_some()
            {
                let edge = self.edge(if z.is_some() { (pu, u) } else { (u, pu) })?;
                match (z, out.last_mut()) {
                    (None, Some(run)) => run.1 = edge,
                    _ => out.push((edge, edge)),
                }
            }
            match (z, out.last_mut()) {
                (Some(z), Some(run)) if prev.is_some() => run.1 = (u, z),
                (Some(z), _) => out.push(((u, z), (u, z))),
                (None, _) => {}
            }
            prev = Some((u, z));
        }
        out.retain(|(a, b)| b.0 - a.0 > STEP);
        Ok(out)
    }

    /// The last point over Bottom between `off` (below it) and `on`.
    fn edge(&self, (mut off, mut on): (f64, f64)) -> Result<At, GenError> {
        let mut z = self.z(on)?.unwrap_or(self.job.bottom_z);
        while (on - off).abs() > STEP {
            let mid = 0.5 * (on + off);
            match self.z(mid)? {
                Some(m) => (on, z) = (mid, m),
                None => off = mid,
            }
        }
        Ok((on, z))
    }

    /// The cuts from `a` to `b`, both on the drop, pushed after `a`.
    fn fit(&self, a: At, b: At, probe: f64, out: &mut Vec<At>) -> Result<(), GenError> {
        let len = b.0 - a.0;
        let n = ((len / probe).ceil() as usize).max(2);
        // The probe farthest from the chord, and how far.
        let (mut worst, mut off) = (0.5 * (a.0 + b.0), 0.0);
        for k in 1..n {
            let t = k as f64 / n as f64;
            let u = a.0 + len * t;
            let d = (self.z(u)?.unwrap_or(self.job.bottom_z) - (a.1 + (b.1 - a.1) * t)).abs();
            if d > off {
                (worst, off) = (u, d);
            }
        }
        if off <= self.job.chord() && self.clear(a, b)? {
            out.push(b);
            return Ok(());
        }
        if len <= STEP {
            return self.wall(a, b, out);
        }
        if off <= self.job.chord() {
            worst = 0.5 * (a.0 + b.0); // the mesh meets the cut between two probes
        }
        let mid = (worst, self.z(worst)?.unwrap_or(self.job.bottom_z));
        self.fit(a, mid, probe, out)?;
        self.fit(mid, b, probe, out)
    }

    /// Ground that jumps between `a` and `b`: up or down the column on the
    /// low side, and level over the edge.
    fn wall(&self, a: At, b: At, out: &mut Vec<At>) -> Result<(), GenError> {
        let mut z = a.1.max(b.1);
        for lift in [0.0, self.job.chord(), 4.0 * self.job.chord(), 16.0 * self.job.chord()] {
            z += lift;
            if self.clear((a.0, z), (b.0, z))? {
                out.extend([(a.0, z), (b.0, z), b]);
                return Ok(());
            }
        }
        let p = self.at(a);
        Err(GenError::Invalid(format!(
            "Parallel with a flat end mill or bull-nose: no cut is clear of the model at X{:.3} Y{:.3} Z{:.3}",
            p.x, p.y, p.z
        )))
    }
}

/// The tip's Z where the cutter over `tip` rests on the mesh, `None` below
/// `bottom`. Ground at Bottom itself is ground.
fn drop_at(drop: &ShapedDrop, tip: Point3, bottom: f64) -> Result<Option<f64>, GenError> {
    Ok(drop.lift_over(tip, UP, bottom - 1e-6 - tip.z)?.map(|l| (tip.z + l).max(bottom)))
}

/// Where the line `v` runs over the part: the stations of its silhouette, with
/// each gap that is narrower than `bridge` closed.
fn spans(flat: &[[(f64, f64); 3]], v: f64, bridge: f64) -> Vec<(f64, f64)> {
    let mut all: Vec<(f64, f64)> = flat
        .iter()
        .filter_map(|t| {
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for (p, q) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                if (p.1 <= v) != (q.1 <= v) {
                    let u = p.0 + (v - p.1) / (q.1 - p.1) * (q.0 - p.0);
                    (lo, hi) = (lo.min(u), hi.max(u));
                }
            }
            (hi > lo).then_some((lo, hi))
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (lo, hi) in all {
        match out.last_mut() {
            Some(s) if lo - s.1 <= bridge => s.1 = s.1.max(hi),
            _ => out.push((lo, hi)),
        }
    }
    out.retain(|s| s.1 - s.0 > 4.0 * INSET);
    for s in &mut out {
        *s = (s.0 + INSET, s.1 - INSET);
    }
    out
}

/// Parallel lines over the whole model, back and forth, `stepover` apart at
/// most, with straight moves. Two lines are joined on the surface where that
/// move is clear of the model, else over the clearance plane.
pub fn shaped_raster(facets: &[Triangle], job: &ShapedRaster) -> Result<Toolpath, GenError> {
    let what = "Parallel with a flat end mill or bull-nose";
    let bad = |why: String| GenError::Invalid(format!("{what} {why}"));
    if !(job.stepover.is_finite() && job.stepover > 0.0 && job.stepover <= 2.0 * job.cutter.radius) {
        return Err(bad(format!("needs a stepover over 0 and at most the tool's diameter, not {}", job.stepover)));
    }
    let sane = [job.direction_deg, job.bottom_z].into_iter().all(f64::is_finite);
    if !(sane && job.tolerance > 0.0 && job.chord() < 0.25 * job.cutter.radius && job.feed > 0.0 && job.plunge_feed > 0.0) {
        return Err(bad("needs a finite direction and Bottom, a positive tolerance and positive feeds".into()));
    }
    let go = travel(facets, job.stock_top_z, job.clearance_z, job.retract_z, what)?;
    let (ux, uy) = parallel_direction(job.direction_deg);
    let flat: Vec<[(f64, f64); 3]> =
        facets.iter().map(|t| [t.a, t.b, t.c].map(|p| (p.x * ux + p.y * uy, p.y * ux - p.x * uy))).collect();
    let ends = |k: fn(&(f64, f64)) -> f64| flat.iter().flatten().map(k).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), c| (a.min(c), b.max(c)));
    let zs = facets.iter().flat_map(|t| [t.a.z, t.b.z, t.c.z]).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| (a.min(z), b.max(z)));
    let (us, vs) = (ends(|p| p.0), ends(|p| p.1));
    // The drop reads a tool that stands square to an axis, which here lies
    // level along the lines, far under the part.
    let deep = zs.0 - 4.0 * (us.1 - us.0 + vs.1 - vs.0 + zs.1 - zs.0) - 100.0;
    let vm = 0.5 * (vs.0 + vs.1);
    let axis = Axis { origin: Point3::new(-vm * uy, vm * ux, deep), dir: Point3::new(ux, uy, 0.0) };
    let drop = ShapedDrop::new(facets, &axis, &job.cutter)?;
    let (v0, v1) = (vs.0 + INSET, vs.1 - INSET);
    let gaps = ((v1 - v0) / job.stepover).ceil().max(1.0);
    if !(v1 > v0 && gaps < MAX_LINES) {
        return Err(bad(format!("needs {gaps} lines (at most {MAX_LINES}): widen the stepover")));
    }
    let probe = job.cutter.radius / 16.0;
    let mut b = PathBuilder::approached(Point3::new(0.0, 0.0, job.clearance_z));
    let mut last: Option<Point3> = None;
    crate::progress::expect(gaps as usize + 1);
    for k in 0..=gaps as usize {
        crate::cancel::check()?;
        let row = Row { drop: &drop, job, dir: (ux, uy), v: v0 + (v1 - v0) * k as f64 / gaps, top: zs.1 };
        let mut lines: Vec<Vec<At>> = Vec::new();
        for span in spans(&flat, row.v, 2.0 * job.cutter.radius) {
            for (from, to) in row.runs(span, probe)? {
                let mut line = vec![from];
                row.fit(from, to, probe, &mut line)?;
                lines.push(line);
            }
        }
        if k % 2 == 1 {
            lines.reverse();
            lines.iter_mut().for_each(|l| l.reverse());
        }
        for line in lines {
            let start = row.at(line[0]);
            link(&mut b, &row, &go, last, start)?;
            for p in &line[1..] {
                step(&mut b, job, row.at(*p));
            }
            last = Some(b.at());
        }
    }
    if last.is_none() {
        return Err(GenError::Empty(format!("{what} finds no ground over Bottom Z")));
    }
    go.lift(&mut b, job.feed);
    let mut path = b.finish();
    if !path.all_finite() || !path.is_chained() || path.has_arcs() {
        return Err(bad("made a broken, curved or non-finite path".into()));
    }
    path.notes.extend(go.note);
    Ok(path)
}

/// One cut to `to`: straight down at the plunge feed, else at the feed.
fn step(b: &mut PathBuilder, job: &ShapedRaster, to: Point3) {
    let at = b.at();
    if (at.x - to.x).hypot(at.y - to.y) < 1e-9 && to.z < at.z {
        b.push(MoveKind::Plunge, to, Some(job.plunge_feed));
    } else if at != to {
        b.push(MoveKind::Feed, to, Some(job.feed));
    }
}

/// From the end of a line to the start of the next: level across where the
/// lines are neighbours and that move is clear, else by clearance.
fn link(b: &mut PathBuilder, row: &Row, go: &Travel, last: Option<Point3>, start: Point3) -> Result<(), GenError> {
    let job = row.job;
    if let Some(at) = last {
        let gap = (start.x - at.x).hypot(start.y - at.y);
        if gap <= job.stepover + job.cutter.radius {
            let mut z = at.z.max(start.z);
            let n = (gap / (job.cutter.radius / 16.0)).ceil().max(1.0) as usize;
            for k in 1..n {
                let t = k as f64 / n as f64;
                let over = Point3::new(at.x + (start.x - at.x) * t, at.y + (start.y - at.y) * t, row.top);
                z = z.max(drop_at(row.drop, over, job.bottom_z)?.unwrap_or(job.bottom_z));
            }
            let (up, across) = (Point3::new(at.x, at.y, z), Point3::new(start.x, start.y, z));
            if row.drop.swept_clear(up, across, UP, job.chord())? {
                for p in [up, across, start] {
                    step(b, job, p);
                }
                return Ok(());
            }
        }
        go.lift(b, job.feed);
    }
    b.push(MoveKind::Rapid, Point3::new(start.x, start.y, go.clearance_z), None);
    b.push(MoveKind::Rapid, Point3::new(start.x, start.y, go.rapid_floor_z), None);
    b.push(MoveKind::Plunge, start, Some(job.plunge_feed));
    Ok(())
}

#[cfg(test)]
#[path = "raster_tests.rs"]
mod tests;
