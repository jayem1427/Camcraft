//! Sketches drawn by hand in CamCraft: how one becomes a profile, where it
//! lies, and what of the part can be seen from it.
//!
//! Provenance: our own design (docs/decisions/10497-hand-sketch.md) over this repo's
//! profile entities (#1862) and `camcraft-sketcher`, which holds SolidCraft's
//! sketch model and solver (MIT OR Apache-2.0). No HSMWorks material consulted.
//!
//! ## The laws here
//!
//! - **A sketch is a profile.** It is a `Sketch` entity on the top of its
//!   setup's stock, so each operation and boundary that takes a profile takes
//!   it, by the same code. Its `data` is always the cut curves of its `hand`
//!   sketch ([`profile`]): no construction line is ever cut.
//! - **Its origin is the work origin** ([`place`]) as it is when the sketch is
//!   made, so a size in the sketch is a size in the program. It rides the
//!   stock from then on, as every profile does. Where the two are apart,
//!   [`zero_note`] says so wherever the sketch is shown.
//! - **Picks follow the curves** by their ids through an edit
//!   (`commands::EditHandSketch`).

use std::f64::consts::TAU;
use std::sync::Arc;

use camcraft_sketcher::{Reference, Shape, Vec2, cuts};
use flecs_ecs::prelude::World;

use crate::drawing::{Entity2D, ImportSummary, LayeredEntity, Unit, Units};
use crate::geo2d::Point2;
use crate::geometry::{Point3, transform_inverse_point, transform_point};
use crate::model;
use crate::schema::{Location, Sketch};
use crate::setup_align::{compose, inverse};
use crate::sketch_data::{SketchData, SourceUnits};

/// A sketch drawn by hand, with its constraints and sizes. Written only by
/// `AddHandSketch`, `EditHandSketch` and the project loader.
#[derive(Debug, Clone, PartialEq)]
pub struct HandSketch {
    pub sketch: camcraft_sketcher::Sketch,
    /// The curve id of each primitive of the profile, in order.
    pub curve_ids: Vec<String>,
}

/// The one layer of a sketch's curves: a pick of the layer is the whole sketch.
pub const LAYER: &str = "Sketch";

/// The most edges of the parts that a sketch shows.
const MAX_EDGES: usize = 6000;

fn point(p: Vec2) -> Point2 {
    Point2::new(p.x, p.y)
}

/// The cut curves of `sketch` as the primitives an operation reads, and the
/// curve id of each.
#[must_use]
pub fn primitives(sketch: &camcraft_sketcher::Sketch) -> (Vec<Entity2D>, Vec<String>) {
    cuts(sketch)
        .into_iter()
        .map(|cut| {
            let primitive = match cut.shape {
                Shape::Line { a, b } => Entity2D::Line { start: point(a), end: point(b) },
                Shape::Round { c, r, sweep, .. } if sweep >= TAU - 1e-9 => Entity2D::Circle { center: point(c), radius: r },
                Shape::Round { c, r, start, sweep } => Entity2D::Arc { center: point(c), radius: r, start_angle: start, sweep_angle: sweep },
            };
            (primitive, cut.id.to_owned())
        })
        .unzip()
}

/// The profile of `setup` that `sketch` is.
///
/// # Errors
/// A sketch with nothing to cut.
pub fn profile(setup: Option<String>, sketch: camcraft_sketcher::Sketch) -> Result<Sketch, String> {
    let (shapes, curve_ids) = primitives(&sketch);
    if shapes.is_empty() {
        return Err("the sketch has nothing to cut yet: draw a line, an arc or a circle that is not a construction line".into());
    }
    let summary = ImportSummary { entities: shapes.len(), ..ImportSummary::default() };
    let items = shapes.into_iter().map(|primitive| LayeredEntity { layer: LAYER.to_owned(), primitive }).collect();
    let units = SourceUnits { stated: Units::Known(Unit::Millimeters), applied: Unit::Millimeters };
    let data = SketchData::from_parts(items, Vec::new(), units, None, summary).map_err(|e| e.to_string())?;
    Ok(Sketch { setup, data: Arc::new(data), recipe: None, hand: Some(Arc::new(HandSketch { sketch, curve_ids })) })
}

/// Where a new sketch of `setup` lies on the face of its stock: its origin is
/// under the work origin, turned with it. The stock's own origin while there is
/// no work origin that looks straight down on the stock.
///
/// # Errors
/// When the setup has no stock with a flat top.
pub fn place(world: &World, setup: Option<&str>) -> Result<Location, String> {
    Ok(work_zero(world, setup)?.unwrap_or_default())
}

/// The work origin on the face of the stock, where it looks straight down on it.
fn work_zero(world: &World, setup: Option<&str>) -> Result<Option<Location>, String> {
    let face = crate::sketch::stock_face(world, setup)?.ok_or("there is no stock to draw on - set up stock first")?;
    let work = crate::setup::wcs_entity(world, setup).and_then(|e| model::transform_of(world, &e));
    Ok(work
        .map(|w| {
            let mut at = compose(inverse(face), w);
            at.pos.z = 0.0;
            at
        })
        .and_then(|at| crate::sketch::face_placement(at).map(|(x, y, turn)| crate::sketch::on_face(x, y, turn))))
}

/// Why a size in a sketch that lies at `at` is not a coordinate in the program,
/// in `unit`. `None`: its zero is the work zero.
#[must_use]
pub fn zero_note(world: &World, setup: Option<&str>, at: Location, unit: crate::units::Unit) -> Option<String> {
    let Some(work) = work_zero(world, setup).ok().flatten() else {
        return Some("Its zero is not the work zero: no work zero looks straight down on this stock.".into());
    };
    let (x, y, turn) = crate::sketch::face_placement(compose(inverse(at), work))?;
    if x.hypot(y) < 1e-4 && turn.abs() < 1e-4 {
        return None;
    }
    let (mm, decimals, word) = match unit {
        crate::units::Unit::Inches => (crate::units::MM_PER_INCH, 4, "in"),
        crate::units::Unit::Millimeters => (1.0, 3, "mm"),
    };
    let turned = if turn.abs() < 1e-4 { String::new() } else { format!(", turned {turn:.3} deg") };
    Some(format!("Its zero is not the work zero: the work zero is at X{:.decimals$} Y{:.decimals$} {word} of the sketch{turned}.", x / mm, y / mm))
}

/// The refusal for an edit that is not made in the sketch.
#[must_use]
pub fn edit_refusal(name: &str) -> String {
    format!("'{name}' is a sketch drawn here, so its lines are moved and changed in the sketch - open it with Edit sketch on the Stock page")
}

/// The curves and sizes of a sketch by id, for an agent.
pub(crate) fn view(sketch: &camcraft_sketcher::Sketch) -> serde_json::Value {
    use serde_json::json;
    let xy = |p: Vec2| [p.x, p.y].map(|v| (v * 1e6).round() / 1e6);
    let curves: Vec<serde_json::Value> = sketch
        .curves
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let shape = match sketch.shape(i)? {
                Shape::Line { a, b } => json!({ "kind": "line", "from": xy(a), "to": xy(b) }),
                s @ Shape::Round { c, r, .. } if s.is_full() => json!({ "kind": "circle", "center": xy(c), "diameter": r * 2.0 }),
                s @ Shape::Round { c, r, sweep, .. } => {
                    json!({ "kind": "arc", "center": xy(c), "radius": r, "from": xy(s.point(0.0)), "to": xy(s.point(sweep)) })
                }
            };
            Some(json!({ "id": c.id, "construction": c.construction, "shape": shape }))
        })
        .collect();
    let sizes: Vec<serde_json::Value> = sketch
        .constraints
        .iter()
        .filter_map(|k| Some(json!({ "id": k.id, "kind": k.kind.name(), "value": camcraft_sketcher::value_of(&k.kind)? })))
        .collect();
    json!({ "curves": curves, "sizes": sizes })
}

/// What can be seen from above through the plane at `at`: the edges of the
/// parts of the setup and the outline of its stock, in the sketch's own frame.
#[must_use]
pub fn reference(world: &World, setup: Option<&str>, at: Location) -> Reference {
    let flat = |p: Point3| {
        let q = transform_inverse_point(p, at.pos, at.rot);
        Vec2::new(q.x, q.y)
    };
    let mut edges = Vec::new();
    for (name, entity) in model::model_entities(world) {
        if model::is_fixture(world, &entity) {
            continue;
        }
        let Some(pose) = crate::setup_align::pose_in(world, &entity, setup) else { continue };
        let Some(graph) = crate::pick::graph_of(world, &name) else { continue };
        let here = |p: [f64; 3]| transform_point(Point3::new(p[0], p[1], p[2]), pose.pos, pose.rot);
        let mut round = std::collections::HashSet::new();
        for arc in &graph.arcs {
            let n = crate::geometry::quat_rotate_point(pose.rot, Point3::new(arc.normal[0], arc.normal[1], arc.normal[2]));
            if n.x.hypot(n.y) > 1e-4 {
                continue;
            }
            round.extend(arc.edges.iter().copied());
            let c = flat(here(arc.centre));
            let ends = arc.edges.iter().filter_map(|e| graph.edge_ends(*e)).map(|(a, b)| (flat(here(a)), flat(here(b))));
            edges.push(round_of(c, arc.radius, arc.closed, ends));
        }
        let straight = graph
            .edges
            .iter()
            .filter(|e| !round.contains(*e))
            .filter_map(|e| graph.edge_ends(*e))
            .map(|(a, b)| (flat(here(a)), flat(here(b))));
        edges.extend(joined(straight));
    }
    if let Some(corners) = crate::sketch_bounds::stock_corners(world, setup)
        && let Some(face) = crate::sketch::face_frame(world, setup)
    {
        let corners = corners.map(|p| flat(transform_point(Point3::new(p.x, p.y, 0.0), face.pos, face.rot)));
        edges.extend((0..4).map(|i| Shape::Line { a: corners[i], b: corners[(i + 1) % 4] }));
    }
    let mut kept: Vec<Shape> = Vec::new();
    edges.truncate(MAX_EDGES);
    for e in edges {
        if !kept.iter().any(|k| same(k, &e)) {
            kept.push(e);
        }
    }
    Reference { edges: kept }
}

fn same(a: &Shape, b: &Shape) -> bool {
    const TOL: f64 = 1e-4;
    let near = |p: Vec2, q: Vec2| (p.x - q.x).abs() < TOL && (p.y - q.y).abs() < TOL;
    match (*a, *b) {
        (Shape::Line { a, b }, Shape::Line { a: c, b: d }) => (near(a, c) && near(b, d)) || (near(a, d) && near(b, c)),
        (Shape::Round { c, r, start, sweep }, Shape::Round { c: d, r: s, start: t, sweep: w }) => {
            near(c, d) && (r - s).abs() < TOL && (sweep - w).abs() < 1e-4 && (sweep > TAU - 1e-6 || (start - t).abs() < 1e-4)
        }
        _ => false,
    }
}

/// A round edge from the chords it was given as.
fn round_of(c: Vec2, r: f64, closed: bool, chords: impl Iterator<Item = (Vec2, Vec2)>) -> Shape {
    if closed {
        return Shape::Round { c, r, start: 0.0, sweep: TAU };
    }
    let angle = |p: Vec2| (p.y - c.y).atan2(p.x - c.x).rem_euclid(TAU);
    let mut at: Vec<f64> = chords.flat_map(|(a, b)| [angle(a), angle(b)]).collect();
    at.sort_by(f64::total_cmp);
    // The arc is all but the widest gap between its points.
    let gap = |i: usize| (at[(i + 1) % at.len()] - at[i]).rem_euclid(TAU);
    let Some(widest) = (0..at.len()).max_by(|a, b| gap(*a).total_cmp(&gap(*b))) else {
        return Shape::Round { c, r, start: 0.0, sweep: TAU };
    };
    let start = at[(widest + 1) % at.len()];
    Shape::Round { c, r, start, sweep: TAU - gap(widest) }
}

/// Straight pieces end to end on one line, as one line each. An upright edge
/// has no length from above and is left out.
fn joined(pieces: impl Iterator<Item = (Vec2, Vec2)>) -> Vec<Shape> {
    // Keyed by the line they lie on: its direction and its distance from 0.
    /// A point and the direction of one line, and the spans on it.
    type Spans = (Vec2, Vec2, Vec<(f64, f64)>);
    let mut lines: std::collections::BTreeMap<(i64, i64), Spans> = std::collections::BTreeMap::new();
    for (a, b) in pieces {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len = dx.hypot(dy);
        if !len.is_finite() || len < 1e-3 {
            continue;
        }
        let mut d = Vec2::new(dx / len, dy / len);
        if d.x < -1e-9 || (d.x.abs() <= 1e-9 && d.y < 0.0) {
            d = -d;
        }
        let key = (((d.y.atan2(d.x)) * 1e5).round() as i64, ((a.y * d.x - a.x * d.y) * 1e3).round() as i64);
        let run = |p: Vec2| p.x * d.x + p.y * d.y;
        let (s, t) = (run(a).min(run(b)), run(a).max(run(b)));
        let foot = a - d * run(a);
        lines.entry(key).or_insert_with(|| (d, foot, Vec::new())).2.push((s, t));
    }
    let mut out = Vec::new();
    for (d, foot, mut runs) in lines.into_values() {
        runs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut now = runs[0];
        for r in runs.into_iter().skip(1) {
            if r.0 <= now.1 + 1e-3 {
                now.1 = now.1.max(r.1);
            } else {
                out.push(Shape::Line { a: foot + d * now.0, b: foot + d * now.1 });
                now = r;
            }
        }
        out.push(Shape::Line { a: foot + d * now.0, b: foot + d * now.1 });
    }
    out
}
