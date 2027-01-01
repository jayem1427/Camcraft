//! The solved sketches of a Solidcraft design: each sketch's name, its plane
//! in the design's frame and its curves, read from the final state of the same
//! model cache as the body. Nothing is solved here: the cache keeps each
//! sketch as SolidCraft last solved it, in millimetres.
//!
//! Provenance: SolidCraft's published source (tangency-labs/solidcraft,
//! Apache-2.0) at commit 3cec21f4. crates/doc/src/model_cache.rs writes a
//! sketch record `{feature, name, plane, sketch, report}` and lists a state's
//! sketches as runs `[first, count]`; crates/sketch/src/model.rs gives the
//! points and curves (a curve names its points by index; an arc runs
//! counterclockwise from `a` to `b`); crates/sketch/src/link.rs
//! (`cut_sources`) the linked curves that are hidden behind a cut piece;
//! crates/sketch/src/curves.rs the tangent handles (`handle_unit`,
//! `fit_beziers_with_handles`), the clamped uniform knots of a control spline
//! and the weight of a conic; crates/sketch/src/nurbs.rs
//! (`closed_control_beziers`) the knots of a closed control spline. The
//! interpolation through fit points is solidcore's own (`fit_projection`), as
//! SolidCraft calls it. No HSMWorks material consulted.
//!
//! The laws here:
//! - A sketch is read whole or not at all. One curve that cannot be read
//!   leaves out its sketch, with the reason ([`SkippedSketch`]): an outline
//!   with a curve missing would cut another shape.
//! - Construction geometry is no outline. It is counted, not returned.
//! - A sketch of a component is left out by name: its placement in the
//!   design is not read, as for a body (#6707).

use std::collections::{BTreeSet, HashMap};

use serde_json::Value;

use super::{
    CONTAINER_FORMAT, MAX_CONTAINER_BYTES, MAX_COORD_MM, MAX_MANIFEST_BYTES, MAX_PART_BYTES,
    MAX_SC_BYTES, cache, json, refused, zip,
};
use crate::KernelError;

#[path = "sketch_curves.rs"]
mod curves;
use curves::shape;

/// The most sketches, and curves or points of one sketch, read (our bounds).
const MAX_SKETCHES: usize = 10_000;
const MAX_ENTITIES: usize = 100_000;
/// How far the plane's directions may be from unit length and square.
const FRAME_TOLERANCE: f64 = 1e-9;

/// The plane of a sketch in the design's frame, mm: a sketch point `(x, y)`
/// is `origin + x_dir x + y_dir y`. The directions are unit and square.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SketchPlane {
    pub origin: [f64; 3],
    pub x_dir: [f64; 3],
    pub y_dir: [f64; 3],
}

/// The shape of a curve, in its sketch's plane, mm.
#[derive(Debug, Clone, PartialEq)]
pub enum SketchShape {
    Line { a: [f64; 2], b: [f64; 2] },
    Circle { c: [f64; 2], r: f64 },
    /// Counterclockwise from `a` to `b` about `c`.
    Arc { c: [f64; 2], a: [f64; 2], b: [f64; 2] },
    /// `major` is the vector from the centre to the end of the major axis.
    Ellipse { c: [f64; 2], major: [f64; 2], minor: f64 },
    /// Each spline and conic, as an exact B-spline. `weights` empty: all 1.
    Spline { degree: usize, knots: Vec<f64>, points: Vec<[f64; 2]>, weights: Vec<f64> },
}

/// One curve and the id SolidCraft gave it ("l4"). SolidCraft never uses an
/// id of a sketch again, so the id still names the curve after an edit.
#[derive(Debug, Clone, PartialEq)]
pub struct SketchCurve {
    pub id: String,
    pub shape: SketchShape,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DesignSketch {
    /// The timeline feature's id: stays when the sketch is renamed.
    pub feature: u64,
    pub name: String,
    pub plane: SketchPlane,
    pub curves: Vec<SketchCurve>,
    /// The construction curves left out.
    pub construction: usize,
}

/// A sketch of the design that was not read, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedSketch {
    pub feature: Option<u64>,
    pub name: String,
    pub why: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DesignSketches {
    pub sketches: Vec<DesignSketch>,
    pub skipped: Vec<SkippedSketch>,
}

/// The sketches of a design's final state, in timeline order. The container,
/// the cache's format and its document digest pass the same checks as the
/// body import; the bodies are not read, so a design whose body is refused
/// still gives its sketches.
pub fn import_sketches(bytes: &[u8]) -> Result<DesignSketches, KernelError> {
    if bytes.is_empty() {
        return Err(refused("empty file"));
    }
    if bytes.len() > MAX_SC_BYTES {
        return Err(refused(format!("{} bytes is past the {MAX_SC_BYTES}-byte limit", bytes.len())));
    }
    let archive = zip::Archive::open(bytes).map_err(refused)?;
    let container = json(
        &archive.read("container.json", MAX_CONTAINER_BYTES).map_err(refused)?,
        "container.json",
    )?;
    if container.get("format").and_then(Value::as_str) != Some(CONTAINER_FORMAT) {
        return Err(refused(format!("container format is not {CONTAINER_FORMAT}")));
    }
    let document_bytes = archive.read("document.json", MAX_PART_BYTES).map_err(refused)?;
    if !archive.has(cache::MANIFEST) {
        return Err(refused(
            "the design keeps no model cache (cache/model.json): finish any open sketch, then \
             save it in Solidcraft with the model cache on",
        ));
    }
    let manifest = json(
        &archive.read(cache::MANIFEST, MAX_MANIFEST_BYTES).map_err(refused)?,
        cache::MANIFEST,
    )?;
    cache::check_key(&manifest, &document_bytes)?;
    let document = json(&document_bytes, "document.json")?;
    read(&document, &manifest)
}

fn read(document: &Value, manifest: &Value) -> Result<DesignSketches, KernelError> {
    let model = manifest.get("model").ok_or_else(|| refused("model cache: no model records"))?;
    let records = cache::list(model, "sketches", MAX_SKETCHES)?;
    let held = match cache::final_state(model)?.get("sketches") {
        Some(runs) => cache::runs(runs, records.len(), "sketch")?,
        None => Vec::new(),
    };
    // The component of each feature; a feature that names none is the root's.
    let components: HashMap<u64, u64> = document
        .get("features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let id = f.get("id")?.as_u64()?;
            Some((id, f.get("component").map_or(0, |c| c.as_u64().unwrap_or(u64::MAX))))
        })
        .collect();
    let mut out = DesignSketches::default();
    for record in held.iter().filter_map(|i| records.get(*i)) {
        let feature = record.get("feature").and_then(Value::as_u64);
        let name = record.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
        let sketch = feature
            .ok_or_else(|| "its record names no feature".to_owned())
            .and_then(|id| match components.get(&id) {
                Some(0) => one(record, id, &name),
                Some(_) => Err("it belongs to a component, whose placement is not read yet".into()),
                None => Err("its feature is not in the design".into()),
            });
        match sketch {
            Ok(sketch) => out.sketches.push(sketch),
            Err(why) => out.skipped.push(SkippedSketch { feature, name, why }),
        }
    }
    Ok(out)
}

fn one(record: &Value, feature: u64, name: &str) -> Result<DesignSketch, String> {
    let plane = plane(record.get("plane").ok_or("it has no plane")?)?;
    let sketch = record.get("sketch").ok_or("it has no geometry")?;
    let items = |key: &str| {
        sketch
            .get(key)
            .and_then(Value::as_array)
            .filter(|l| l.len() <= MAX_ENTITIES)
            .ok_or_else(|| format!("its {key} are missing or too many"))
    };
    let points = items("points")?
        .iter()
        .map(|p| p.get("pos").and_then(xy))
        .collect::<Option<Vec<_>>>()
        .ok_or("a point has no usable position")?;
    let curves = items("curves")?;
    let cut: BTreeSet<&str> =
        curves.iter().filter_map(|c| c.get("cut_from").and_then(Value::as_str)).collect();
    let mut out = Vec::new();
    let mut construction = 0;
    let mut ids = BTreeSet::new();
    for curve in curves {
        let id = curve
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or("a curve has no id")?;
        if !ids.insert(id) {
            return Err(format!("two curves have the id '{id}'"));
        }
        if ["construction", "centerline", "infinite"].iter().any(|k| flag(curve, k))
            || text(curve, "spline_handle_of").is_some()
            || text(curve, "spline_control_polygon_of").is_some()
        {
            construction += 1;
            continue;
        }
        // The linked curve a piece was cut from is hidden behind its pieces.
        if text(curve, "link").is_some() && cut.contains(id) {
            continue;
        }
        let shape = shape(curve, &points).map_err(|why| format!("curve '{id}': {why}"))?;
        out.push(SketchCurve { id: id.to_owned(), shape });
    }
    Ok(DesignSketch { feature, name: name.to_owned(), plane, curves: out, construction })
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool) == Some(true)
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn numbers<const N: usize>(v: &Value) -> Option<[f64; N]> {
    let list = v.as_array().filter(|l| l.len() == N)?;
    let mut out = [0.0; N];
    for (slot, item) in out.iter_mut().zip(list) {
        *slot = item.as_f64().filter(|x| x.is_finite() && x.abs() <= MAX_COORD_MM)?;
    }
    Some(out)
}

fn xy(v: &Value) -> Option<[f64; 2]> {
    numbers::<2>(v)
}

fn plane(v: &Value) -> Result<SketchPlane, String> {
    let at = |key: &str| {
        v.get(key).and_then(numbers::<3>).ok_or_else(|| format!("its plane has no usable {key}"))
    };
    let plane = SketchPlane { origin: at("origin")?, x_dir: at("x_dir")?, y_dir: at("y_dir")? };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |d: [f64; 3]| (dot(d, d) - 1.0).abs() <= FRAME_TOLERANCE;
    if unit(plane.x_dir)
        && unit(plane.y_dir)
        && dot(plane.x_dir, plane.y_dir).abs() <= FRAME_TOLERANCE
    {
        Ok(plane)
    } else {
        Err("its plane's directions are not unit and square".into())
    }
}
