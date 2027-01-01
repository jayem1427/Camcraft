//! The arc fit of [`super::curves`] for curves that come from no DXF file:
//! a linked SolidCraft sketch (`crate::design_sketches`) is laid within the
//! same bound, by the same code. Provenance: our own glue; no vendor code.
use super::curves::{EVALUATION_BUDGET, ellipse_arcs, spline_arcs};
use super::nurbs::Nurbs;
use super::types::{DxfError, Primitive, State};
use crate::drawing::{Drawing, ImportLimits, Unit, Units};
use crate::geo2d::Point2;
use std::f64::consts::TAU;

/// Lays curves in millimetres as tangent arcs and lines within
/// [`super::CURVE_TOLERANCE_MM`], all from one evaluation budget.
pub(crate) struct Fitter(State);

impl Fitter {
    pub fn new() -> Self {
        Fitter(State {
            doc: Drawing { units: Units::Known(Unit::Millimeters), ..Drawing::default() },
            limits: ImportLimits::default(),
            curve_work: EVALUATION_BUDGET,
            inserts: Vec::new(),
            defer_curves: false,
            curves: Vec::new(),
            // These curves come with no HATCH.
            hatch_room: 0,
            hatch_over: None,
        })
    }

    /// A B-spline; `weights` empty means a non-rational one.
    pub fn spline(
        &mut self,
        degree: usize,
        knots: Vec<f64>,
        points: Vec<Point2>,
        weights: Vec<f64>,
    ) -> Result<Vec<Primitive>, DxfError> {
        spline_arcs(&mut self.0, &Nurbs::new(degree, knots, points, weights)?)
    }

    /// A whole ellipse; `minor` is square to `major` and not longer.
    pub fn ellipse(
        &mut self,
        c: Point2,
        major: (f64, f64),
        minor: (f64, f64),
    ) -> Result<Vec<Primitive>, DxfError> {
        ellipse_arcs(&mut self.0, "ellipse", (c, major, minor), (0.0, TAU, true))
    }
}
