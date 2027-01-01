//! Sketches that are drawn by hand in CamCraft: where the pointer snaps, what
//! each drawing tool adds, trim, offset and fillet, and the constraints and
//! dimensions that hold the drawing.
//!
//! The sketch, its constraints and its solver are SolidCraft's own crate
//! (`solidcraft-sketch`, MIT OR Apache-2.0), so a sketch behaves here as it
//! does in SolidCraft. This crate has no window and no document: `camcraft-app`
//! stores the sketch in a job and `camcraft-ui` draws it.
//!
//! Provenance: our own code over the public API of `solidcraft-sketch`; its
//! trim, offset and fillet commands were read for how they keep dimensions
//! (MIT OR Apache-2.0). No HSMWorks material consulted.
//!
//! ## The laws here
//!
//! - **An edit holds or nothing changes** ([`Editor::edit`]): each edit is made
//!   on a copy and solved; when the solver refuses it the sketch stays as it
//!   was and the reason is given in words.
//! - **A guess never stands in the way**: a constraint that a tool adds by
//!   itself (level, upright) is left out when it does not hold
//!   ([`guess`]); one that the user asks for is refused by name.
//! - **Curve ids stay** through every edit that keeps the curve, because the
//!   picks of the operations follow them.

pub use cad_values::Vec2;
pub use solidcraft_geom::prelude as math;
pub use solidcraft_sketch::{Constraint, ConstraintKind, Curve, CurveKind, DimLayout, Shape, Sketch, SolveReport};

mod dimension;
mod draw;
mod edit;
mod modify;
mod offset;
mod resize;
mod session;
mod snap;
mod typed;

pub use dimension::{Relation, angle_of, dimension, layout, relate, text_of, value_of};
pub use draw::{Axis, arc_three, arc_centre, axis_of, circle, copy_edge, line, polyline_of, rectangle, slot};
pub use edit::{Editor, Ent, guess, hit};
pub use modify::{fillet, toggle_construction, trim, trim_piece};
pub use offset::{offset, offset_side};
pub use session::{Field, Mark, Session, Size, Tool};
pub use typed::number as typed_number;
pub use snap::{Reference, Snap, SnapKind, snap};

/// Two places closer than this are one, mm.
pub const SAME_MM: f64 = 1e-6;

/// A curve that is cut: no construction line, and of a size.
pub struct Cut<'a> {
    pub id: &'a str,
    pub shape: Shape,
}

/// The curves of the sketch that an operation reads, in drawing order.
#[must_use]
pub fn cuts(sk: &Sketch) -> Vec<Cut<'_>> {
    sk.curves
        .iter()
        .enumerate()
        .filter(|(_, c)| !(c.construction || c.centerline || c.infinite))
        .filter_map(|(i, c)| Some(Cut { id: &c.id, shape: sk.shape(i)? }))
        .collect()
}

/// The ids of the points that the line or the arc `curve` runs from and to. An
/// arc runs counter-clockwise, as its [`Shape`] does.
#[must_use]
pub fn ends<'a>(sk: &'a Sketch, curve: &str) -> Option<(&'a str, &'a str)> {
    let (CurveKind::Line { a, b } | CurveKind::Arc { a, b, .. }) = sk.curves.iter().find(|c| c.id == curve)?.kind else { return None };
    Some((&sk.points.get(a)?.id, &sk.points.get(b)?.id))
}

/// Is a sketch that was read from a file whole: each curve on points it has,
/// each constraint on things it has, each place a number?
///
/// # Errors
/// What is not, in words.
pub fn check(sk: &Sketch) -> Result<(), String> {
    if sk.points.first().is_none_or(|p| p.id != "origin") {
        return Err("it has no origin".into());
    }
    if let Some(p) = sk.points.iter().find(|p| !p.pos.is_finite()) {
        return Err(format!("the point {} has no place", p.id));
    }
    let mut ids: Vec<&str> = sk.curves.iter().map(|c| c.id.as_str()).collect();
    ids.sort_unstable();
    if ids.windows(2).any(|w| w[0] == w[1]) {
        return Err("two curves have one id".into());
    }
    for c in &*sk.curves {
        if c.kind.point_ids().iter().any(|p| *p >= sk.points.len()) {
            return Err(format!("the curve {} has lost a point", c.id));
        }
        if matches!(c.kind, CurveKind::Circle { r, .. } if !(r.is_finite() && r > 0.0)) {
            return Err(format!("the circle {} has no radius", c.id));
        }
    }
    for k in &sk.constraints {
        sk.validate(&k.kind).map_err(|e| format!("{}: {e}", k.id))?;
    }
    Ok(())
}
