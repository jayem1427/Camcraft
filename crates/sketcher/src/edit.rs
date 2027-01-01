//! One sketch being edited: undo, the solver's word on each edit, dragging,
//! deleting and what lies under the pointer.
//! Provenance: see the crate root.

use solidcraft_geom::prelude::*;
use solidcraft_sketch::{Analysis, Hold, SolveStatus, move_line_towards, move_point_towards, solve, solve_after_value_edit, solve_with};

use crate::resize::hold_the_rest;
use crate::{ConstraintKind, CurveKind, Sketch, SolveReport, Vec2};

/// A point or a curve of the sketch, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Ent {
    Point(usize),
    Curve(usize),
}

/// The most steps that undo goes back.
const MAX_UNDO: usize = 200;

/// A sketch with its solved state and its undo steps.
pub struct Editor {
    sketch: Sketch,
    report: SolveReport,
    undo: Vec<Sketch>,
    redo: Vec<Sketch>,
}

impl Editor {
    #[must_use]
    pub fn new(mut sketch: Sketch) -> Self {
        let report = settle(&mut sketch, None);
        Editor { sketch, report, undo: Vec::new(), redo: Vec::new() }
    }

    #[must_use]
    pub fn sketch(&self) -> &Sketch {
        &self.sketch
    }

    #[must_use]
    pub fn report(&self) -> &SolveReport {
        &self.report
    }

    /// Is the sketch other than the one it was opened with?
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Make one undoable edit. It is refused, and nothing changes, when `f`
    /// refuses it or the constraints do not hold after it.
    ///
    /// # Errors
    /// Why, in words.
    pub fn edit<T>(&mut self, f: impl FnOnce(&mut Sketch) -> Result<T, String>) -> Result<T, String> {
        let mut next = self.sketch.clone();
        let old = next.driving_values();
        let out = f(&mut next)?;
        let held = hold_the_rest(&mut next, &old)?;
        let report = settle(&mut next, if held { None } else { Some(&old) });
        if !report.keeps_orientation() {
            return Err(refusal(&next, &report));
        }
        // What is implied already would read as a second, conflicting size.
        if let Some(k) = report.redundant.iter().filter_map(|id| next.constraints.iter().find(|c| c.id == *id)).find(|c| {
            !c.driven && c.kind.is_dimension() && !self.sketch.constraints.iter().any(|o| o.id == c.id)
        }) {
            return Err(format!("the {} is already set by the other sizes and constraints", plain_name(&k.kind)));
        }
        if next != self.sketch {
            self.push_undo();
            self.sketch = next;
        }
        self.report = report;
        Ok(out)
    }

    fn push_undo(&mut self) {
        self.redo.clear();
        self.undo.push(self.sketch.clone());
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.sketch, prev));
        self.report = settle(&mut self.sketch, None);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.sketch, next));
        self.report = settle(&mut self.sketch, None);
        true
    }

    /// Start a drag: every [`Editor::drag`] up to the next edit is one undo step.
    pub fn begin_drag(&mut self) {
        self.push_undo();
    }

    /// Move what was grabbed at `from` to `to` as far as the constraints let it.
    pub fn drag(&mut self, what: Ent, from: Vec2, to: Vec2) {
        let before: Vec<Vec2> = self.sketch.points.iter().map(|p| p.pos).collect();
        let mut next = self.sketch.clone();
        if pull(&mut next, what, from, to, &before) {
            let report = settle(&mut next, None);
            if report.ok() {
                self.sketch = next;
                self.report = report;
            }
        }
    }

    /// End a drag; one that moved nothing leaves no undo step.
    pub fn end_drag(&mut self) {
        if self.undo.last() == Some(&self.sketch) {
            self.undo.pop();
        }
    }

    /// Leave a drag: everything is as it was when it began.
    pub fn cancel_drag(&mut self) {
        if let Some(was) = self.undo.pop() {
            self.sketch = was;
            self.report = settle(&mut self.sketch, None);
        }
    }

    /// Put the text of the size `id` at `at`, as a part of a drag.
    pub fn place_text(&mut self, id: &str, at: Vec2) {
        let Some(k) = self.sketch.constraints.iter().find(|k| k.id == id).map(|k| k.kind.clone()) else { return };
        let text = crate::text_of(&self.sketch, &k, at);
        if let Some(k) = self.sketch.constraints.iter_mut().find(|k| k.id == id) {
            k.text = text;
        }
    }

    /// Give the size `id` the value `value` (mm, or radians).
    ///
    /// # Errors
    /// When the sketch cannot take it.
    pub fn set_size(&mut self, id: &str, value: f64) -> Result<(), String> {
        self.edit(|sk| {
            let k = sk.constraints.iter_mut().find(|k| k.id == id).ok_or("this size is gone")?;
            k.kind.set_value(value);
            Ok(())
        })
    }

    /// Delete curves, and constraints by id.
    pub fn delete(&mut self, what: &[Ent], constraints: &[String]) -> Result<(), String> {
        self.edit(|sk| {
            sk.constraints.retain(|c| !constraints.contains(&c.id));
            let curves: Vec<usize> = what.iter().filter_map(|e| if let Ent::Curve(c) = e { Some(*c) } else { None }).collect();
            let points: Vec<String> = what
                .iter()
                .filter_map(|e| if let Ent::Point(p) = e { sk.points.get(*p).map(|p| p.id.clone()) } else { None })
                .collect();
            sk.remove_curves(&curves);
            let points: Vec<usize> = points.iter().filter_map(|id| sk.point_index(id)).collect();
            sk.remove_points(&points);
            drop_loose_points(sk);
            Ok(())
        })
    }
}

/// Solve, with the offsets that follow their sources.
fn settle(sk: &mut Sketch, old: Option<&solidcraft_sketch::DrivingValues>) -> SolveReport {
    let run = |sk: &mut Sketch| match old {
        Some(old) => solve_after_value_edit(sk, old),
        None => solve(sk),
    };
    let report = run(sk);
    if sk.offsets.is_empty() || !report.ok() {
        return report;
    }
    let mut next = sk.clone();
    let refused = next.refresh_offsets();
    let mut report = solve(&mut next);
    if let Err(why) = refused {
        report.status = SolveStatus::Failed;
        report.failing = vec![why.to_string()];
    } else if report.ok() {
        *sk = next;
    }
    report
}

/// The reason of a failed solve, in words.
fn refusal(sk: &Sketch, report: &SolveReport) -> String {
    let ids = if report.failing.is_empty() { &report.folded } else { &report.failing };
    let mut names: Vec<String> = Vec::new();
    for id in ids {
        let name = sk.constraints.iter().find(|c| c.id == *id).map_or_else(|| id.clone(), |c| plain_name(&c.kind).to_owned());
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        return "the sketch cannot be solved with this change".into();
    }
    names.truncate(4);
    format!("this does not fit the other constraints and sizes ({})", names.join(", "))
}

pub(crate) fn plain_name(k: &ConstraintKind) -> &'static str {
    use ConstraintKind::*;
    match k {
        Length { .. } | Distance { .. } | DistanceX { .. } | DistanceY { .. } | PointLineDistance { .. } => "length",
        Radius { .. } => "radius",
        Diameter { .. } => "diameter",
        Angle { .. } | LineAngle { .. } => "angle",
        OffsetDistance { .. } => "offset",
        other => other.name(),
    }
}

/// Add a constraint that a tool guessed: it goes again when it does not hold
/// or says nothing new.
pub fn guess(sk: &mut Sketch, kind: ConstraintKind) {
    let mut next = sk.clone();
    let Ok(id) = next.add_constraint(kind, None) else { return };
    let report = solve(&mut next);
    if report.ok() && !report.redundant.contains(&id) {
        *sk = next;
    }
}

/// Points that no curve and no constraint uses are left over from an edit.
pub(crate) fn drop_loose_points(sk: &mut Sketch) {
    let mut used = vec![false; sk.points.len()];
    for p in sk.curves.iter().flat_map(|c| c.kind.point_ids()) {
        if let Some(u) = used.get_mut(p) {
            *u = true;
        }
    }
    // A corner that a fillet rounded stays while a size is measured to it.
    for k in sk.constraints.iter().filter(|k| k.kind.is_dimension()) {
        for p in sk.constraint_points(&k.kind) {
            if let Some(u) = used.get_mut(p) {
                *u = true;
            }
        }
    }
    let loose: Vec<usize> = (1..used.len()).filter(|i| !used[*i]).collect();
    sk.remove_points(&loose);
}

fn pull(sk: &mut Sketch, what: Ent, from: Vec2, to: Vec2, before: &[Vec2]) -> bool {
    let held = |sk: &mut Sketch, hold: Hold| {
        let report = solve_with(sk, &hold, Some(before), Analysis::StatusOnly, None);
        report.ok()
    };
    let step = (to - from).len().max(1.0);
    match what {
        Ent::Point(0) => false,
        Ent::Point(p) => {
            if sk.point_locked(p) {
                return false;
            }
            let mut tried = sk.clone();
            if let Some(q) = tried.points.get_mut(p) {
                q.pos = to;
            }
            if held(&mut tried, Hold { points: vec![p], radii: Vec::new() }) {
                *sk = tried;
                return true;
            }
            move_point_towards(sk, p, to, step, None, |_, _| true)
        }
        Ent::Curve(c) => {
            let Some(curve) = sk.curves.get(c).cloned() else { return false };
            match curve.kind {
                CurveKind::Circle { c: centre, .. } => {
                    let Some(o) = sk.point(centre).filter(|_| !curve.fixed) else { return false };
                    let radius = o.dist(to);
                    if radius < 1e-3 {
                        return false;
                    }
                    if let Some(CurveKind::Circle { r, .. }) = sk.curves.get_mut(c).map(|c| &mut c.kind) {
                        *r = radius;
                    }
                    held(sk, Hold { points: Vec::new(), radii: vec![c] })
                }
                _ => {
                    let points = curve.kind.point_ids();
                    if points.iter().any(|p| sk.point_locked(*p)) && !matches!(curve.kind, CurveKind::Line { .. }) {
                        return false;
                    }
                    let mut tried = sk.clone();
                    for p in &points {
                        if let Some(q) = tried.points.get_mut(*p) {
                            q.pos += to - from;
                        }
                    }
                    if !points.iter().any(|p| sk.point_locked(*p)) && held(&mut tried, Hold { points, radii: Vec::new() }) {
                        *sk = tried;
                        return true;
                    }
                    let CurveKind::Line { a, b } = curve.kind else { return false };
                    let (Some(pa), Some(pb)) = (sk.point(a), sk.point(b)) else { return false };
                    let d = pb - pa;
                    let l2 = d.len2();
                    if l2 < 1e-12 {
                        return false;
                    }
                    let grab = Vec2::new((from - pa).dot(d) / l2, d.cross(from - pa) / l2);
                    move_line_towards(sk, c, grab, to, step, None, |_, _| true)
                }
            }
        }
    }
}

/// What lies within `tol` of `p`: a point first, then the nearest curve.
#[must_use]
pub fn hit(sk: &Sketch, p: Vec2, tol: f64) -> Option<Ent> {
    let near = |q: Vec2| q.dist(p);
    let point = sk
        .points
        .iter()
        .enumerate()
        .map(|(i, q)| (i, near(q.pos)))
        .filter(|(_, d)| *d <= tol)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
    if let Some((i, _)) = point {
        return Some(Ent::Point(i));
    }
    (0..sk.curves.len())
        .filter_map(|i| Some((i, sk.shape(i)?.dist(p))))
        .filter(|(_, d)| *d <= tol)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| Ent::Curve(i))
}
