//! The sketches of a SolidCraft design as profiles an operation can read:
//! each sketch's plane in the design's frame and its curves as the lines,
//! arcs and circles every 2D cut already takes, with the SolidCraft curve id
//! of each one, so a pick can follow its curve through an edit.
//!
//! Lines, arcs and circles are exact. A spline, conic or ellipse is laid as
//! tangent arcs within [`crate::dxf::CURVE_TOLERANCE_MM`] by the one fit this
//! crate has (`dxf::Fitter`).
//! Provenance: our own glue over camcraft-kernel's `import_sketches` (which
//! states its sources); no HSMWorks material consulted.

use crate::sketch_data::SketchData;
use crate::solidcraft::SolidcraftError;

/// The one layer a linked sketch's curves are on. It is the same in every
/// sketch and every revision, so a pick of the layer is the whole sketch.
pub const LAYER: &str = "sketch";

/// A sketch's plane in the design's frame, mm. The directions are unit and
/// square; the sketch point `(x, y)` is `origin + x_dir x + y_dir y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub origin: [f64; 3],
    pub x_dir: [f64; 3],
    pub y_dir: [f64; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct DesignSketch {
    /// SolidCraft's timeline id of the sketch: it stays through a rename.
    pub feature: u64,
    pub name: String,
    pub plane: Plane,
    pub data: SketchData,
    /// The SolidCraft curve id of each of `data`'s primitives, in order.
    pub curve_ids: Vec<String>,
    /// The construction curves left out.
    pub construction: usize,
}

/// A sketch that cannot be used, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unusable {
    pub feature: Option<u64>,
    pub name: String,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesignSketches {
    pub sketches: Vec<DesignSketch>,
    pub unusable: Vec<Unusable>,
}

/// The sketches of the design in `data` (a `.sc` file), in timeline order.
#[cfg(not(target_arch = "wasm32"))]
pub fn parse(data: &[u8]) -> Result<DesignSketches, SolidcraftError> {
    let read = camcraft_kernel::solidcraft::import_sketches(data)
        .map_err(|e| SolidcraftError::Refused(e.to_string()))?;
    let mut out = DesignSketches {
        sketches: Vec::new(),
        unusable: read
            .skipped
            .into_iter()
            .map(|s| Unusable { feature: s.feature, name: s.name, why: s.why })
            .collect(),
    };
    // One budget for the whole design: a hostile file cannot buy more work
    // with more sketches.
    let mut fitter = crate::dxf::Fitter::new();
    for sketch in read.sketches {
        let (feature, name) = (sketch.feature, sketch.name.clone());
        match convert::sketch(sketch, &mut fitter) {
            Ok(sketch) => out.sketches.push(sketch),
            Err(why) => out.unusable.push(Unusable { feature: Some(feature), name, why }),
        }
    }
    Ok(out)
}

/// The browser build keeps the kernel out of its wasm, as for the body.
#[cfg(target_arch = "wasm32")]
pub fn parse(_data: &[u8]) -> Result<DesignSketches, SolidcraftError> {
    Err(SolidcraftError::Refused(
        "Solidcraft designs open in the desktop app only, not in the browser build".into(),
    ))
}

#[cfg(not(target_arch = "wasm32"))]
mod convert {
    use std::f64::consts::TAU;

    use camcraft_kernel::solidcraft::{DesignSketch as Read, SketchShape};

    use super::{DesignSketch, LAYER, Plane};
    use crate::drawing::{Entity2D, ImportSummary, LayeredEntity, Unit, Units};
    use crate::dxf::Fitter;
    use crate::geo2d::Point2;
    use crate::sketch_data::{SketchData, SourceUnits};

    pub(super) fn sketch(read: Read, fitter: &mut Fitter) -> Result<DesignSketch, String> {
        let entities = read.curves.len();
        let mut primitives = Vec::with_capacity(entities);
        let mut curve_ids = Vec::with_capacity(entities);
        for curve in read.curves {
            let laid =
                curve_of(curve.shape, fitter).map_err(|why| format!("curve '{}': {why}", curve.id))?;
            for primitive in laid {
                primitives.push(LayeredEntity { layer: LAYER.to_owned(), primitive });
                curve_ids.push(curve.id.clone());
            }
        }
        if primitives.is_empty() {
            return Err(if read.construction > 0 {
                "it has construction geometry only".into()
            } else {
                "it is empty".into()
            });
        }
        let units = SourceUnits {
            stated: Units::Known(Unit::Millimeters),
            applied: Unit::Millimeters,
        };
        let summary = ImportSummary { entities, ..ImportSummary::default() };
        let data = SketchData::from_parts(primitives, Vec::new(), units, None, summary)
            .map_err(|e| e.to_string())?;
        let p = read.plane;
        Ok(DesignSketch {
            feature: read.feature,
            name: read.name,
            plane: Plane { origin: p.origin, x_dir: p.x_dir, y_dir: p.y_dir },
            data,
            curve_ids,
            construction: read.construction,
        })
    }

    fn at(p: [f64; 2]) -> Point2 {
        Point2::new(p[0], p[1])
    }

    fn curve_of(shape: SketchShape, fitter: &mut Fitter) -> Result<Vec<Entity2D>, String> {
        match shape {
            SketchShape::Line { a, b } => Ok(vec![Entity2D::Line { start: at(a), end: at(b) }]),
            SketchShape::Circle { c, r } => Ok(vec![Entity2D::Circle { center: at(c), radius: r }]),
            SketchShape::Arc { c, a, b } => {
                let (ax, ay) = (a[0] - c[0], a[1] - c[1]);
                let (bx, by) = (b[0] - c[0], b[1] - c[1]);
                let start_angle = ay.atan2(ax);
                let sweep_angle = (by.atan2(bx) - start_angle).rem_euclid(TAU);
                if sweep_angle == 0.0 {
                    return Err("the arc has no length".into());
                }
                let radius = (ax.hypot(ay) + bx.hypot(by)) / 2.0;
                Ok(vec![Entity2D::Arc { center: at(c), radius, start_angle, sweep_angle }])
            }
            SketchShape::Ellipse { c, major, minor } => {
                let long = major[0].hypot(major[1]);
                if minor == long {
                    return Ok(vec![Entity2D::Circle { center: at(c), radius: long }]);
                }
                let k = minor / long;
                let (m, n) = ((major[0], major[1]), (-major[1] * k, major[0] * k));
                // SolidCraft lets either axis be the longer one; the fit
                // wants the longer one first.
                let (m, n) = if k <= 1.0 { (m, n) } else { (n, (-m.0, -m.1)) };
                fitter.ellipse(at(c), m, n).map_err(|e| e.to_string())
            }
            SketchShape::Spline { degree, knots, points, weights } => fitter
                .spline(degree, knots, points.into_iter().map(at).collect(), weights)
                .map_err(|e| e.to_string()),
        }
    }
}
