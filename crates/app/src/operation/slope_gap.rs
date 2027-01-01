//! B16: the note about slopes that no pass cuts. Two 3D Finish operations of a
//! setup each cut a slope range, and the part has ground between the ranges.
//! Each pass is right by itself, so no law of one operation can see this.
//!
//! Only a gap between two ranges is told. Ground under the lowest or over the
//! highest limit is often the work of a different kind of operation.
//!
//! Provenance: our own design (`docs/decisions/b16-finish3d-slope-range.md`);
//! no vendor material consulted.

use flecs_ecs::prelude::{Entity, World};

use super::{OpParams, SrcRef, stock_to_leave_of};
use crate::finishing3d::FinishPattern;
use crate::geometry::Triangle;
use crate::model;
use crate::posting::GateWarning;

/// The kind of the note, as a client reads it.
pub const SLOPE_GAP: &str = "slope_gap";

/// Slopes this close (degrees) are one limit.
const LIMIT_EPS: f64 = 0.01;
/// The part has ground in a gap from this area (mm2) on.
const GROUND: f64 = 0.01;

/// One finishing pass over a part: the slopes that it cuts and the stock that it leaves.
struct Pass {
    op: String,
    setup: Option<String>,
    src: SrcRef,
    from: f64,
    to: f64,
    leave: f64,
}

impl Pass {
    fn of(world: &World, name: &str, e: &Entity) -> Option<Self> {
        let op = model::operation_of(world, e)?;
        let OpParams::Finish3D { pattern, slope_from, slope_to, .. } = &op.params else { return None };
        // These cut corners, flats or a projected curve, not each face.
        if matches!(pattern, FinishPattern::Pencil | FinishPattern::Corner | FinishPattern::Flat | FinishPattern::Project) {
            return None;
        }
        let setup = crate::program_entry::effective_setup(world, e);
        Some(Self { op: name.to_owned(), setup, from: *slope_from, to: *slope_to, leave: stock_to_leave_of(&op.params), src: op.src })
    }

    fn limited(&self) -> bool {
        self.from > 0.0 || self.to < 90.0
    }
}

/// The models that `src` names, in order of name.
fn models(src: &SrcRef) -> Vec<&str> {
    let mut out: Vec<&str> = match src {
        SrcRef::Stock => Vec::new(),
        SrcRef::Entity(name) => vec![name],
        SrcRef::Selection(items) => items.iter().map(|i| i.entity.as_str()).collect(),
    };
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether a pass on `a` can cut the ground of a pass on `b`: the same picks,
/// or a whole model. Two lists of picks can be two different places.
fn same_ground(a: &SrcRef, b: &SrcRef) -> bool {
    a == b || (models(a) == models(b) && (matches!(a, SrcRef::Entity(_)) || matches!(b, SrcRef::Entity(_))))
}

/// Whether `facets` have ground that looks up at more than `lo` and less than `hi` degrees.
fn has_ground(facets: &[Triangle], lo: f64, hi: f64) -> bool {
    let area = |t: &Triangle| {
        let wide = (t.b - t.a).cross(t.c - t.a);
        let n = t.normal();
        let deg = n.z.clamp(-1.0, 1.0).acos().to_degrees();
        let on = n.z > 0.0 && deg > lo + LIMIT_EPS && deg < hi - LIMIT_EPS;
        if on { 0.5 * wide.dot(wide).sqrt() } else { 0.0 }
    };
    facets.iter().map(area).sum::<f64>() >= GROUND
}

/// The notes of the program: one for each gap, on the pass over it.
#[must_use]
pub fn warnings(world: &World) -> Vec<GateWarning> {
    let passes: Vec<Pass> = crate::active_program::active(world).iter().filter_map(|(name, e)| Pass::of(world, name, e)).collect();
    let mut out = Vec::new();
    for over in passes.iter().filter(|p| p.limited()) {
        // What the other passes of the setup cut of this ground, as fine as this pass does.
        let beside = passes.iter().filter(|p| p.setup == over.setup && p.leave <= over.leave + 1e-9 && same_ground(&p.src, &over.src));
        let (mut under, mut covered): (Option<&Pass>, bool) = (None, false);
        for p in beside {
            covered |= p.from < over.from - LIMIT_EPS && p.to >= over.from - LIMIT_EPS;
            if p.to < over.from - LIMIT_EPS && under.is_none_or(|u| p.to > u.to) {
                under = Some(p);
            }
        }
        let Some(under) = under.filter(|_| !covered) else { continue };
        let Ok(facets) = super::material::source_facets(world, over.setup.as_deref(), &over.src) else { continue };
        if has_ground(&facets, under.to, over.from) {
            let message = format!(
                "no 3D Finish of this setup cuts the ground at {} to {} degrees from horizontal: '{}' ends at {} and this pass starts at {} - make the two limits equal, or cut that ground with another operation",
                under.to, over.from, under.op, under.to, over.from
            );
            out.push(GateWarning { op: over.op.clone(), kind: SLOPE_GAP, message });
        }
    }
    out
}

/// [`warnings`] as lines, of the operations `ops` or of all.
#[must_use]
pub fn texts(world: &World, ops: Option<&[String]>) -> Vec<String> {
    let of = |w: &GateWarning| ops.is_none_or(|o| o.contains(&w.op));
    warnings(world).into_iter().filter(of).map(|w| format!("{}: {}", w.op, w.message)).collect()
}
