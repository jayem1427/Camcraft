//! Profiles that CamCraft draws from a part: a clearing spiral round it and its
//! outline at a distance, read from what of the part stands above a depth.
//!
//! Provenance: our own design (docs/decisions/drawn-on-part.md) over this
//! repo's profile entities (#1862) and `geometry::part_paths`. No HSMWorks
//! material consulted.
//!
//! ## The laws here
//!
//! - **A drawn profile is a profile.** It is a `Sketch` entity that lies on the
//!   top of its setup's stock, so each operation and boundary that takes a
//!   profile takes it, by the same code.
//! - **It is drawn from the document, not by hand.** `Drawn::spec` is all the
//!   user said; the lines are always that spec's lines ([`draw`]).
//! - **Out of date cuts nothing.** When the part, the stock or the tool is not
//!   what it was drawn from ([`inputs`]), it has no cutting pose, so an
//!   operation on it reads stale and is refused by name until it is drawn again
//!   (`commands::RedrawOnPart`). The view still shows the old lines.
//! - **Nothing redraws by itself**: an undo step is one thing the user did.

use std::hash::{DefaultHasher, Hash, Hasher};

use flecs_ecs::prelude::World;

use crate::geo2d::{Loop, Point2, Region};
use crate::geometry::{Point3, transform_inverse_point};
use crate::model;
use crate::part_paths::{self, Spiral};
use crate::schema::{Drawn, Sketch};
use crate::sketch_data::SketchData;

/// How far above the depth the part is read, mm: a floor at the depth itself
/// is not in the cutter's way.
const ABOVE_MM: f64 = 0.01;
/// A bridged hollow smaller than this is the facets of a round, mm^2.
const HOLLOW_MM2: f64 = 1.0;

/// What a drawn profile is.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawSpec {
    /// The part it is drawn from.
    pub model: String,
    /// How deep under the top of the stock the part is read, mm: what stands
    /// above that is what the cutter has to go round.
    pub depth: f64,
    pub shape: DrawShape,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DrawShape {
    /// The path of a tool's centre, from off the stock in to the part.
    Spiral {
        /// The document tool it is drawn for: its diameter is read from it.
        tool: String,
        stepover: f64,
        leave: f64,
        climb: bool,
    },
    /// The part's outer outline, `distance` outside it.
    Outline { distance: f64 },
}

impl DrawSpec {
    /// The shape's plain name.
    #[must_use]
    pub fn noun(&self) -> &'static str {
        match self.shape {
            DrawShape::Spiral { .. } => "spiral",
            DrawShape::Outline { .. } => "outline",
        }
    }
}

/// The lines of a spec, and what the user has to know of them.
#[derive(Clone, Debug)]
pub struct Drawing {
    pub data: SketchData,
    /// The area of the part's hollows that a spiral bridges and leaves uncut,
    /// mm^2; 0 when it follows the whole outline.
    pub bridged: f64,
}

/// The area that the spiral of `spec` leaves standing in hollows, in words.
#[must_use]
pub fn bridged_note(bridged: f64) -> Option<String> {
    (bridged > 0.0).then(|| {
        format!(
            "the spiral goes straight past the hollows of the part's outline: {bridged:.0} mm2 stays uncut there - clear it with another operation"
        )
    })
}

/// The part of `spec` above its depth, in the frame of the stock's top face:
/// the corners of its facets, each clipped at the depth.
fn facets_above(world: &World, setup: Option<&str>, spec: &DrawSpec) -> Result<Vec<Vec<Point2>>, String> {
    let name = &spec.model;
    if !(spec.depth.is_finite() && spec.depth > 0.0) {
        return Err(format!("the depth must be more than 0 mm under the top of the stock, not {}", spec.depth));
    }
    let entity = model::find_by_name(world, name)
        .filter(|e| model::is_model(world, e))
        .ok_or_else(|| format!("the part '{name}' is not in this document"))?;
    let face = crate::sketch::stock_face(world, setup)?.ok_or("there is no stock to draw on - set up stock first")?;
    let facets = crate::setup_align::facets_in(world, &entity, setup).unwrap_or_default();
    let low = ABOVE_MM - spec.depth;
    let out: Vec<Vec<Point2>> = facets
        .iter()
        .map(|t| [t.a, t.b, t.c].map(|p| transform_inverse_point(p, face.pos, face.rot)))
        .filter_map(|t| clip(&t, low))
        .collect();
    if out.is_empty() {
        return Err(format!("nothing of '{name}' stands above {} mm under the top of the stock - give a larger depth", spec.depth));
    }
    Ok(out)
}

/// What of a triangle lies above `low`, seen from above.
fn clip(t: &[Point3; 3], low: f64) -> Option<Vec<Point2>> {
    let mut out = Vec::with_capacity(4);
    for i in 0..3 {
        let (a, b) = (t[i], t[(i + 1) % 3]);
        if a.z >= low {
            out.push(Point2::new(a.x, a.y));
        }
        if (a.z >= low) != (b.z >= low) {
            let s = (low - a.z) / (b.z - a.z);
            out.push(Point2::new(a.x + (b.x - a.x) * s, a.y + (b.y - a.y) * s));
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The shadow of the clipped facets: the union of them all, each material
/// whichever way it faces. A wall has no shadow of its own.
fn shadow(facets: &[Vec<Point2>]) -> Result<Region, String> {
    let loops: Vec<Loop> = facets
        .iter()
        .filter_map(|f| {
            let ring = Loop::new(f.clone()).ok()?;
            if ring.area().abs() <= 1e-9 {
                return None;
            }
            if ring.is_ccw() { Some(ring) } else { Loop::new(f.iter().rev().copied().collect()).ok() }
        })
        .collect();
    if loops.is_empty() {
        return Err("the part has no outline seen from above".into());
    }
    Region::union_all(loops).map_err(|e| e.to_string())
}

/// Draw `spec` on the stock of `setup`.
///
/// # Errors
/// What is missing or wrong, in words.
pub fn draw(world: &World, setup: Option<&str>, spec: &DrawSpec) -> Result<Drawing, String> {
    let facets = facets_above(world, setup, spec)?;
    match &spec.shape {
        DrawShape::Spiral { tool, stepover, leave, climb } => {
            let cutter = model::find_by_name(world, tool)
                .and_then(|e| model::tool_of(world, &e))
                .ok_or_else(|| format!("the tool '{tool}' is not in this document"))?;
            let stock = crate::sketch_bounds::stock_corners(world, setup).ok_or("the stock has no outline to clear")?;
            let corners: Vec<Point2> = facets.iter().flatten().copied().collect();
            let spiral = Spiral { diameter: cutter.diameter, stepover: *stepover, leave: *leave, climb: *climb };
            let path = spiral.path(&corners, &stock).map_err(|e| e.to_string())?;
            let hull = Loop::convex_hull(&corners).ok().flatten().map_or(0.0, |l| l.area());
            let solid: f64 = shadow(&facets)?.loops().iter().filter(|l| l.is_ccw()).map(Loop::area).sum();
            let bridged = if hull - solid > HOLLOW_MM2 { hull - solid } else { 0.0 };
            Ok(Drawing { data: part_paths::sketch(&[path], false).map_err(|e| e.to_string())?, bridged })
        }
        DrawShape::Outline { distance } => {
            let runs = part_paths::outline(&shadow(&facets)?, *distance).map_err(|e| e.to_string())?;
            Ok(Drawing { data: part_paths::sketch(&runs, true).map_err(|e| e.to_string())?, bridged: 0.0 })
        }
    }
}

/// The digest of everything outside `spec` that its lines are made from: the
/// part and how the setup holds it, the stock, and the tool's diameter. `None`
/// when one of them is gone.
#[must_use]
pub fn inputs(world: &World, setup: Option<&str>, spec: &DrawSpec) -> Option<u64> {
    let mut h = DefaultHasher::new();
    let part = model::find_by_name(world, &spec.model).filter(|e| model::is_model(world, e))?;
    model::geometry_signature(world, &part)?.hash(&mut h);
    let stock = crate::setup::stock_entity(world, setup)?;
    let shape = model::stock_def_of(world, &stock)?;
    format!("{shape:?}").hash(&mut h);
    if matches!(shape, crate::stock::StockShape::FromModel { .. }) {
        model::geometry_signature(world, &stock)?.hash(&mut h);
    }
    for at in [crate::setup_align::pose_in(world, &part, setup)?, crate::sketch::face_frame(world, setup)?] {
        for v in [at.pos.x, at.pos.y, at.pos.z, at.rot[0], at.rot[1], at.rot[2], at.rot[3]] {
            // 0 and -0 are one place.
            (v + 0.0).to_bits().hash(&mut h);
        }
    }
    if let DrawShape::Spiral { tool, .. } = &spec.shape {
        let tool = model::find_by_name(world, tool).and_then(|e| model::tool_of(world, &e))?;
        tool.diameter.to_bits().hash(&mut h);
    }
    Some(h.finish())
}

/// Is `sketch` drawn from a part, a stock or a tool that is not so any more?
#[must_use]
pub fn is_out_of_date(world: &World, sketch: &Sketch) -> bool {
    sketch.drawn.as_deref().is_some_and(|d| inputs(world, sketch.setup.as_deref(), &d.spec) != Some(d.inputs))
}

/// Why the drawn profile `name` cannot be cut now, in words; `None` when it
/// can, and for every other profile.
#[must_use]
pub fn problem(world: &World, name: &str, sketch: &Sketch) -> Option<String> {
    let drawn = sketch.drawn.as_deref().filter(|_| is_out_of_date(world, sketch))?;
    let gone = |what: &str| Some(format!("'{name}' cannot be cut: {what} it was drawn from is gone - delete it and draw a new one"));
    if model::find_by_name(world, &drawn.spec.model).is_none() {
        return gone(&format!("the part '{}'", drawn.spec.model));
    }
    if let DrawShape::Spiral { tool, .. } = &drawn.spec.shape
        && model::find_by_name(world, tool).is_none()
    {
        return gone(&format!("the tool '{tool}'"));
    }
    Some(format!("the part, the stock or the tool changed since '{name}' was drawn - draw it again (Stock page, Draw again)"))
}

/// The refusal for an edit of the lines of a drawn profile.
#[must_use]
pub fn edit_refusal(name: &str, drawn: &Drawn) -> String {
    format!(
        "'{name}' is drawn from the part '{}', so its lines are not moved or edited - change its numbers on the Stock page, and they are drawn again",
        drawn.spec.model
    )
}

/// The first profile drawn from the part `model`, by name.
#[must_use]
pub fn of_model(world: &World, model: &str) -> Option<String> {
    crate::sketch::sketches(world)
        .into_iter()
        .find(|(_, e)| crate::sketch::sketch_of(world, e).is_some_and(|s| s.drawn.is_some_and(|d| d.spec.model == model)))
        .map(|(name, _)| name)
}
