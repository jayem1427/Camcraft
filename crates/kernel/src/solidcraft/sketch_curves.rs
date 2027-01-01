//! One curve of a SolidCraft sketch as exact geometry: a line, an arc, a
//! circle, or Bezier pieces for the curves that have no simpler form.
//!
//! Provenance: as `sketches.rs` states it, from SolidCraft's published source
//! (Apache-2.0). No HSMWorks material consulted.

use serde_json::Value;
use solidcore::curve::fit_projection::fit_beziers;
use solidcore::math::Vec2 as KVec2;

use super::super::MAX_COORD_MM;
use super::{SketchShape, flag, text};

/// The most points of one spline (SolidCraft's own bound is 500).
const MAX_SPLINE_POINTS: usize = 16_384;
/// How far an arc's two ends may differ in radius, mm: above the residual of
/// SolidCraft's solver, far below a cut.
const ARC_TOLERANCE_MM: f64 = 1e-4;

pub(super) fn shape(curve: &Value, points: &[[f64; 2]]) -> Result<SketchShape, String> {
    let point = |v: Option<&Value>| {
        v.and_then(Value::as_u64)
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| points.get(i).copied())
            .ok_or_else(|| "it names a point the sketch does not have".to_owned())
    };
    let at = |key: &str| point(curve.get(key));
    let radius = || {
        curve
            .get("r")
            .and_then(Value::as_f64)
            .filter(|r| r.is_finite() && *r > 0.0 && *r <= MAX_COORD_MM)
            .ok_or("it has no usable radius")
    };
    match text(curve, "type").unwrap_or("") {
        "line" => Ok(SketchShape::Line { a: at("a")?, b: at("b")? }),
        "circle" => Ok(SketchShape::Circle { c: at("c")?, r: radius()? }),
        "arc" => {
            let (c, a, b) = (at("c")?, at("a")?, at("b")?);
            let (ra, rb) = (dist(c, a), dist(c, b));
            if ra <= 0.0 || (ra - rb).abs() > ARC_TOLERANCE_MM {
                return Err(format!("its ends are {ra} and {rb} mm from its centre"));
            }
            Ok(SketchShape::Arc { c, a, b })
        }
        "ellipse" => {
            let (c, m) = (at("c")?, at("m")?);
            let major = [m[0] - c[0], m[1] - c[1]];
            if major == [0.0, 0.0] {
                return Err("its major axis has no length".into());
            }
            Ok(SketchShape::Ellipse { c, major, minor: radius()? })
        }
        "conic" => {
            let rho = curve
                .get("rho")
                .and_then(Value::as_f64)
                .filter(|r| *r > 0.0 && *r < 1.0)
                .ok_or("its rho is not between 0 and 1")?;
            Ok(SketchShape::Spline {
                degree: 2,
                knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                points: vec![at("a")?, at("apex")?, at("b")?],
                weights: vec![1.0, rho / (1.0 - rho), 1.0],
            })
        }
        "spline" => {
            let list = |key: &str| match curve.get(key) {
                None => Ok(Vec::new()),
                Some(v) => v
                    .as_array()
                    .filter(|l| l.len() <= MAX_SPLINE_POINTS)
                    .ok_or_else(|| format!("its {key} are not a usable list"))?
                    .iter()
                    .map(|p| point(Some(p)))
                    .collect::<Result<Vec<_>, _>>(),
            };
            let pts = list("pts")?;
            if pts.len() < 2 {
                return Err("it has fewer than two points".into());
            }
            let degree = match curve.get("degree") {
                None => 3,
                Some(d) => d
                    .as_u64()
                    .and_then(|d| usize::try_from(d).ok())
                    .ok_or("its degree is not a number")?,
            };
            let periodic = flag(curve, "periodic");
            if flag(curve, "control") {
                control(curve, pts, degree, periodic)
            } else {
                fitted(&pts, &list("handles")?, periodic)
            }
        }
        other => Err(format!("its type '{other}' is not one this reader knows")),
    }
}

/// A control spline: its own knots and weights, else uniform knots, clamped
/// for an open spline and wrapped for a closed one.
fn control(
    curve: &Value,
    mut points: Vec<[f64; 2]>,
    degree: usize,
    periodic: bool,
) -> Result<SketchShape, String> {
    if let Some(own) = curve.get("nurbs").filter(|v| !v.is_null()) {
        let list = |key: &str| match own.get(key) {
            None => Some(Vec::new()),
            Some(v) => v
                .as_array()
                .filter(|l| l.len() <= 2 * MAX_SPLINE_POINTS)?
                .iter()
                .map(|x| x.as_f64().filter(|x| x.is_finite()))
                .collect(),
        };
        let knots = list("knots").ok_or("its knots are not numbers")?;
        let weights = list("weights").ok_or("its weights are not numbers")?;
        if knots.len() != points.len() + degree + 1
            || !(weights.is_empty() || weights.len() == points.len())
        {
            return Err("its knots or weights do not fit its points".into());
        }
        return Ok(SketchShape::Spline { degree, knots, points, weights });
    }
    let n = points.len();
    if periodic {
        if degree == 0 || n < degree + 1 {
            return Err("a closed control spline has too few points for its degree".into());
        }
        points.extend_from_within(..degree);
        let knots = (0..=n + 2 * degree).map(|i| i as f64).collect();
        return Ok(SketchShape::Spline { degree, knots, points, weights: Vec::new() });
    }
    let degree = degree.min(n - 1).max(1);
    let spans = n - degree;
    let mut knots = vec![0.0; degree + 1];
    knots.extend((1..spans).map(|i| i as f64));
    knots.extend(std::iter::repeat_n(spans as f64, degree + 1));
    Ok(SketchShape::Spline { degree, knots, points, weights: Vec::new() })
}

/// A spline through its points, as the exact cubic pieces of SolidCraft's own
/// interpolation in one B-spline (each joint a triple knot).
fn fitted(points: &[[f64; 2]], handles: &[[f64; 2]], periodic: bool) -> Result<SketchShape, String> {
    let pieces = if handles.is_empty() {
        let p: Vec<KVec2> = points.iter().map(|p| KVec2::new(p[0], p[1])).collect();
        fit_beziers(&p, periodic)
            .map_err(|e| format!("it cannot be interpolated: {e}"))?
            .into_iter()
            .map(|piece| piece.map(|q| [q.x, q.y]))
            .collect()
    } else {
        handled(points, handles, periodic)?
    };
    let mut knots = vec![0.0; 4];
    let mut controls: Vec<[f64; 2]> = Vec::new();
    for (i, [a, b, c, d]) in pieces.iter().enumerate() {
        if controls.is_empty() {
            controls.push(*a);
        }
        controls.extend([*b, *c, *d]);
        let last = i + 1 == pieces.len();
        knots.extend(std::iter::repeat_n((i + 1) as f64, if last { 4 } else { 3 }));
    }
    if controls.is_empty() || controls.iter().flatten().any(|x| !x.is_finite()) {
        return Err("its interpolation is not finite".into());
    }
    Ok(SketchShape::Spline { degree: 3, knots, points: controls, weights: Vec::new() })
}

/// The cubic pieces of a fit spline shaped by tangent handles: a handle holds
/// the derivative per unit chord times `unit` of its point.
fn handled(
    p: &[[f64; 2]],
    handles: &[[f64; 2]],
    periodic: bool,
) -> Result<Vec<[[f64; 2]; 4]>, String> {
    let count = if periodic { p.len() - 1 } else { p.len() };
    if handles.len() != count || (periodic && (count < 3 || p.first() != p.last())) {
        return Err("its tangent handles do not fit its points".into());
    }
    let unit = |i: usize| {
        let chord = |a: usize, b: usize| p.get(a).zip(p.get(b)).map(|(x, y)| dist(*x, *y));
        let before = match i {
            0 if periodic => chord(count - 1, count),
            0 => None,
            _ => chord(i - 1, i),
        };
        let mean = match (before, chord(i, i + 1)) {
            (Some(a), Some(b)) => (a + b) / 2.0,
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => 1.0,
        };
        (mean / 3.0).max(1e-9)
    };
    let slopes: Vec<[f64; 2]> = handles
        .iter()
        .zip(p)
        .enumerate()
        .map(|(i, (h, q))| {
            let sign = if periodic || i + 1 < p.len() { 1.0 } else { -1.0 };
            let k = sign / unit(i);
            [(h[0] - q[0]) * k, (h[1] - q[1]) * k]
        })
        .collect();
    let next = slopes.iter().cycle().skip(1);
    Ok(p.windows(2)
        .zip(slopes.iter().zip(next))
        .filter_map(|(w, (d0, d1))| {
            let [a, b] = *w else { return None };
            let third = dist(a, b).max(1e-9) / 3.0;
            Some([
                a,
                [a[0] + d0[0] * third, a[1] + d0[1] * third],
                [b[0] - d1[0] * third, b[1] - d1[1] * third],
                b,
            ])
        })
        .collect())
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
