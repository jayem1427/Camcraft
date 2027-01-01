//! Paths drawn from a part's own shape: a clearing spiral round it, and its
//! outline at a distance. Plane geometry only: `camcraft_app::drawn` reads the
//! part and the stock, and keeps the drawing with the document.
//!
//! Provenance: our own design (docs/decisions/drawn-on-part.md). The spiral is
//! the offset curve of a convex polygon whose distance falls evenly with the
//! way round it: textbook plane geometry. No vendor material consulted.
//!
//! ## The laws here
//!
//! - **The spiral goes round the convex hull.** Offsets of a convex outline
//!   never pinch, so the cutter meets at most one stepover of metal all the way
//!   in. In a hollow the rings would close on themselves and the cutter would
//!   take a far wider bite, so a hollow is bridged and stays uncut.
//! - **It starts clear of the stock** and ends with one whole round at the
//!   stated distance, so no wall stock outside that distance is left.
//! - **The path is never nearer than stated** by more than [`FIT_MM`].

use crate::drawing::{Entity2D as Primitive, ImportSummary, LayeredEntity as LayeredPrimitive, Unit, Units};
use crate::geo2d::{Loop, Point2, Region};
use crate::sketch_chains::DEFAULT_JOIN_TOLERANCE;
use crate::sketch_data::{SketchData, SourceUnits};
use std::f64::consts::TAU;

/// The layer of every drawn path.
pub const LAYER: &str = "drawn";
/// How far a fitted line or arc may lie from the exact path, mm.
pub const FIT_MM: f64 = 0.005;
/// The air between the cutter's edge and the stock at the spiral's start, mm.
pub const START_AIR_MM: f64 = 1.0;
/// The last round lies this far inside the fall before it, mm: joints of two
/// rounds on one spot would be a branch, and the path no single line.
const STEP_IN_MM: f64 = 0.02;
/// The least length of the way on which the path steps in, mm.
const STEP_WAY_MM: f64 = 0.05;
/// The least stepover, mm: rounds nearer to each other are one line.
const MIN_STEPOVER_MM: f64 = 0.05;
/// Points nearer to each other than this are one point, mm: a piece no longer
/// than the tolerance at which a drawing's ends join cannot be told from a joint.
const MIN_PIECE_MM: f64 = 1.1 * DEFAULT_JOIN_TOLERANCE;
/// The most rounds of one spiral: more is a typing mistake, not a cut.
pub const MAX_ROUNDS: f64 = 1000.0;
/// The chord error of the points the fit reads, mm.
const SAMPLE_MM: f64 = 0.000_5;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum PathError {
    #[error("the {0} must be a finite number")]
    NotFinite(&'static str),
    #[error("the {name} must be more than 0, not {value} mm")]
    NotPositive { name: &'static str, value: f64 },
    #[error("the stock to leave must be 0 or more, not {0} mm")]
    Negative(f64),
    #[error("the stepover {stepover} mm is larger than the tool diameter {diameter} mm: it would leave ridges")]
    Stepover { stepover: f64, diameter: f64 },
    #[error("the stepover {0} mm is too small to draw: give at least {MIN_STEPOVER_MM} mm")]
    Fine(f64),
    #[error("the stepover {stepover} mm gives more than {MAX_ROUNDS} rounds: make it larger")]
    Rounds { stepover: f64 },
    #[error("the part has no outline there")]
    NoOutline,
    #[error("nothing of the outline is left at that distance")]
    Collapsed,
    #[error("the drawing is not usable: {0}")]
    Sketch(String),
}

/// A clearing spiral, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spiral {
    pub diameter: f64,
    /// How much nearer the path comes with each round.
    pub stepover: f64,
    /// The wall stock that the last round leaves.
    pub leave: f64,
    /// Clockwise seen from above: a climb cut round an outside.
    pub climb: bool,
}

impl Spiral {
    /// Check each number; refuse the first bad one by name.
    pub fn validate(&self) -> Result<(), PathError> {
        positive("tool diameter", self.diameter)?;
        positive("stepover", self.stepover)?;
        if self.stepover < MIN_STEPOVER_MM {
            return Err(PathError::Fine(self.stepover));
        }
        if self.stepover > self.diameter {
            return Err(PathError::Stepover { stepover: self.stepover, diameter: self.diameter });
        }
        if !self.leave.is_finite() {
            return Err(PathError::NotFinite("stock to leave"));
        }
        if self.leave < 0.0 {
            return Err(PathError::Negative(self.leave));
        }
        Ok(())
    }

    /// The path of the tool's centre round `part`, from outside `stock` (the
    /// corners of its convex outline) to `diameter / 2 + leave` from the
    /// part's hull.
    pub fn path(&self, part: &[Point2], stock: &[Point2]) -> Result<Vec<Point2>, PathError> {
        self.validate()?;
        if !self.climb {
            return self.counterclockwise(part, stock);
        }
        // Clockwise is counterclockwise in a mirror.
        let mirror = |pts: &[Point2]| pts.iter().map(|p| Point2::new(-p.x, p.y)).collect::<Vec<_>>();
        Ok(mirror(&self.counterclockwise(&mirror(part), &mirror(stock))?))
    }

    fn counterclockwise(&self, part: &[Point2], stock: &[Point2]) -> Result<Vec<Point2>, PathError> {
        let hull = Loop::convex_hull(part).ok().flatten().ok_or(PathError::NoOutline)?;
        let hull = hull.points();
        let end = self.diameter / 2.0 + self.leave;
        // The distance to a convex shape is greatest at a corner of the stock.
        let far = stock.iter().map(|p| outside(hull, *p)).fold(0.0, f64::max);
        let fallen = end + STEP_IN_MM;
        let start = (far + self.diameter / 2.0 + START_AIR_MM).max(fallen);
        let rounds = (start - fallen) / self.stepover;
        if !rounds.is_finite() || rounds > MAX_ROUNDS {
            return Err(PathError::Rounds { stepover: self.stepover });
        }
        let mid = f64::midpoint(start, end);
        let (legs, length) = legs(hull, mid);
        // `at` counts rounds. The distance falls by one stepover in each, then
        // steps in, and the path ends where that step began: one whole round at
        // the end distance. The path is slowest about a corner, with radius `end`.
        let inside = rounds + STEP_WAY_MM * mid / (length * end);
        let distance = |at: f64| {
            if at <= rounds { start - self.stepover * at } else { end + STEP_IN_MM * ((inside - at) / (inside - rounds)).max(0.0) }
        };
        let last = rounds + 1.0;
        let mut out: Vec<Point2> = Vec::new();
        for turn in 0..=(last as usize) {
            for leg in &legs {
                let (a, b) = (turn as f64 + leg.from, turn as f64 + leg.to);
                // The fall and the step can stop inside this leg, and so can the path.
                let stop = b.min(last).max(a);
                let mut ends = vec![a, rounds.clamp(a, stop), inside.clamp(a, stop), stop];
                ends.dedup();
                for pair in ends.windows(2).filter(|w| w[1] > w[0]) {
                    let n = leg.pieces((pair[1] - pair[0]) / (b - a), start);
                    for k in 0..=n {
                        let at = if k == n { pair[1] } else { pair[0] + (pair[1] - pair[0]) * k as f64 / n as f64 };
                        out.push(leg.point((at - a) / (b - a), distance(at)));
                    }
                }
            }
        }
        out.dedup_by(|a, b| apart(*a, *b) < 1e-9);
        Ok(out)
    }
}

/// One piece of a round: an edge of the hull, or the turn about a corner.
struct Leg {
    /// Where it lies in the round, 0 to 1.
    from: f64,
    to: f64,
    a: Point2,
    b: Point2,
    /// The direction of the hull's outward normal at its two ends, radians.
    normal: (f64, f64),
}

impl Leg {
    /// The point at the share `t` of the leg, `d` from the hull.
    fn point(&self, t: f64, d: f64) -> Point2 {
        let n = self.normal.0 + (self.normal.1 - self.normal.0) * t;
        let (sin, cos) = n.sin_cos();
        Point2::new(self.a.x + (self.b.x - self.a.x) * t + d * cos, self.a.y + (self.b.y - self.a.y) * t + d * sin)
    }

    /// Into how many chords `share` of the leg is laid at up to `d`. Along an
    /// edge the distance falls evenly, so the path is one straight line.
    fn pieces(&self, share: f64, d: f64) -> usize {
        let turn = (self.normal.1 - self.normal.0).abs() * share;
        if turn == 0.0 {
            return 1;
        }
        let step = 2.0 * (1.0 - SAMPLE_MM / d.max(1.0)).acos();
        (turn / step).ceil().max(1.0) as usize
    }
}

/// The round of a counterclockwise hull. Each leg takes the share of the round
/// that its length has at the distance `mid`; that whole length comes with them.
fn legs(hull: &[Point2], mid: f64) -> (Vec<Leg>, f64) {
    let n = hull.len();
    let heading = |i: usize| {
        let (a, b) = (hull[i % n], hull[(i + 1) % n]);
        (b.y - a.y).atan2(b.x - a.x)
    };
    let mut out = Vec::with_capacity(2 * n);
    let mut total = 0.0;
    for i in 0..n {
        let (a, b) = (hull[i], hull[(i + 1) % n]);
        let normal = heading(i) - TAU / 4.0;
        let turn = (heading(i + 1) - heading(i)).rem_euclid(TAU);
        for (a, b, normal, length) in [(a, b, (normal, normal), apart(a, b)), (b, b, (normal, normal + turn), turn * mid)] {
            if length > 0.0 {
                out.push(Leg { from: total, to: total + length, a, b, normal });
                total += length;
            }
        }
    }
    for leg in &mut out {
        leg.from /= total;
        leg.to /= total;
    }
    (out, total)
}

/// The outer outlines of `part`, `distance` outside it (less than 0: inside),
/// each a closed run of points without the repeated first one.
pub fn outline(part: &Region, distance: f64) -> Result<Vec<Vec<Point2>>, PathError> {
    if !distance.is_finite() {
        return Err(PathError::NotFinite("distance from the part"));
    }
    if part.is_empty() {
        return Err(PathError::NoOutline);
    }
    let moved = if distance == 0.0 { part.clone() } else { part.offset(distance).map_err(|e| PathError::Sketch(e.to_string()))? };
    let out: Vec<Vec<Point2>> = moved.loops().iter().filter(|l| l.is_ccw()).map(|l| l.points().to_vec()).collect();
    if out.is_empty() { Err(PathError::Collapsed) } else { Ok(out) }
}

/// A drawing of `runs`, each laid as lines and arcs within [`FIT_MM`].
pub fn sketch(runs: &[Vec<Point2>], closed: bool) -> Result<SketchData, PathError> {
    let mut primitives = Vec::new();
    for run in runs {
        let mut pts = run.clone();
        pts.dedup_by(|next, kept| apart(*next, *kept) < MIN_PIECE_MM);
        if closed && let Some(first) = pts.first().copied() {
            while pts.len() > 1 && pts.last().is_some_and(|last| apart(*last, first) < MIN_PIECE_MM) {
                pts.pop();
            }
            pts.push(first);
        }
        primitives.extend(fit(&pts).into_iter().map(|primitive| LayeredPrimitive { layer: LAYER.to_owned(), primitive }));
    }
    let units = SourceUnits { stated: Units::Known(Unit::Millimeters), applied: Unit::Millimeters };
    let data = SketchData::from_parts(primitives, vec![LAYER.to_owned()], units, None, ImportSummary::default())
        .map_err(|e| PathError::Sketch(e.to_string()))?;
    let chains = data.chains();
    let (wanted, other) = if closed { (chains.closed.len(), chains.open.len()) } else { (chains.open.len(), chains.closed.len()) };
    if wanted != runs.len() || other != 0 || !chains.rejected.is_empty() {
        return Err(PathError::Sketch("its lines do not join into one path".into()));
    }
    Ok(data)
}

/// The run as lines and arcs: each takes as many points as it can hold.
fn fit(pts: &[Point2]) -> Vec<Primitive> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < pts.len() {
        let line = reach(pts, i, 1, |j| on_line(pts, i, j));
        // Three chords at least, or any two lines would be an arc.
        let arc = reach(pts, i, 3, |j| arc_over(pts, i, j).is_some());
        let (j, piece) = match arc_over(pts, i, arc) {
            Some(piece) if arc > line && arc >= i + 3 => (arc, piece),
            _ => (line, Primitive::Line { start: pts[i], end: pts[line] }),
        };
        out.push(piece);
        i = j;
    }
    out
}

/// The farthest end from `i`, at least `i + least` where there are so many
/// points, for which `holds` was seen to be true: doubling, then halving.
fn reach(pts: &[Point2], i: usize, least: usize, holds: impl Fn(usize) -> bool) -> usize {
    let top = pts.len() - 1;
    let mut good = (i + least).min(top);
    let mut step = 1;
    let mut bad = top + 1;
    while good + step <= top {
        if holds(good + step) {
            good += step;
            step *= 2;
        } else {
            bad = good + step;
            break;
        }
    }
    bad = bad.min(top + 1);
    while bad - good > 1 {
        let mid = usize::midpoint(good, bad);
        if holds(mid) { good = mid } else { bad = mid }
    }
    good
}

fn on_line(pts: &[Point2], i: usize, j: usize) -> bool {
    let (a, b) = (pts[i], pts[j]);
    let length = apart(a, b);
    let along = |p: Point2| ((p.x - a.x) * (b.x - a.x) + (p.y - a.y) * (b.y - a.y)) / length;
    length > 1e-6
        && pts[i..=j].windows(2).all(|w| along(w[1]) > along(w[0]))
        && pts[i + 1..j].iter().all(|p| crate::geo2d::point_segment_distance(*p, a, b) <= FIT_MM)
}

/// The arc from `i` through the middle point to `j`, when the whole run
/// between them lies on it and goes one way round.
fn arc_over(pts: &[Point2], i: usize, j: usize) -> Option<Primitive> {
    if j < i + 3 {
        return None;
    }
    let (a, m, b) = (pts[i], pts[usize::midpoint(i, j)], pts[j]);
    let (c, r) = circle(a, m, b)?;
    let on = |p: Point2| (apart(c, p) - r).abs() <= FIT_MM;
    let angle = |p: Point2| (p.y - c.y).atan2(p.x - c.x);
    let mut sweep = 0.0;
    for w in pts[i..=j].windows(2) {
        // The chord's middle too: two far points say nothing about the line between them.
        if !on(w[1]) || !on(Point2::new(f64::midpoint(w[0].x, w[1].x), f64::midpoint(w[0].y, w[1].y))) {
            return None;
        }
        let turn = (angle(w[1]) - angle(w[0]) + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
        if sweep * turn < 0.0 {
            return None;
        }
        sweep += turn;
    }
    // Under a whole turn, so the two ends say which way it goes.
    (sweep.abs() > 1e-6 && sweep.abs() < 0.9 * TAU)
        .then_some(Primitive::Arc { center: c, radius: r, start_angle: angle(a), sweep_angle: sweep })
}

fn circle(a: Point2, m: Point2, b: Point2) -> Option<(Point2, f64)> {
    let (ux, uy, vx, vy) = (m.x - a.x, m.y - a.y, b.x - a.x, b.y - a.y);
    let cross = 2.0 * (ux * vy - uy * vx);
    let (u, v) = (ux * ux + uy * uy, vx * vx + vy * vy);
    let (x, y) = ((vy * u - uy * v) / cross, (ux * v - vx * u) / cross);
    let r = x.hypot(y);
    (r.is_finite() && r < 10_000.0).then(|| (Point2::new(a.x + x, a.y + y), r))
}

/// How far `p` lies outside a counterclockwise convex loop; 0 inside.
fn outside(hull: &[Point2], p: Point2) -> f64 {
    let edges = || (0..hull.len()).map(|i| (hull[i], hull[(i + 1) % hull.len()]));
    if edges().all(|(a, b)| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) >= 0.0) {
        return 0.0;
    }
    edges().map(|(a, b)| crate::geo2d::point_segment_distance(p, a, b)).fold(f64::INFINITY, f64::min)
}

fn apart(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn positive(name: &'static str, value: f64) -> Result<(), PathError> {
    if !value.is_finite() {
        Err(PathError::NotFinite(name))
    } else if value <= 0.0 {
        Err(PathError::NotPositive { name, value })
    } else {
        Ok(())
    }
}
