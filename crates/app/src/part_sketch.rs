//! Linked SolidCraft sketches: a profile that lies on the part, in the plane
//! it was drawn in, instead of on the top of the stock.
//!
//! Provenance: our own design (docs/decisions/9234-linked-sketches.md) over this
//! repo's profile entities (#1862) and `geometry::design_sketches`. No
//! HSMWorks material consulted.
//!
//! ## The laws here
//!
//! - **A linked sketch is a profile.** It is a `Sketch` entity of one setup,
//!   so every operation that cuts a profile cuts it, by the same code.
//! - **It lies on its part** ([`pose`]): the sketch's plane in the design's
//!   frame, moved as the setup holds the part. The stock does not move it.
//! - **Only a level plane is cut.** A profile is read in XY, so a sketch whose
//!   plane is not square to the tool axis in its setup has no cutting pose
//!   ([`problem`] names it). It is drawn where it is all the same.
//! - **Left and Right are the drawing's own** ([`faces_down`]): they are read
//!   on the sketch's front, so turning the part over does not move a cut to
//!   the other side of its line.
//! - **It is SolidCraft's drawing.** CamCraft does not move or edit it. It
//!   follows the design file with its model (`commands::UpdateModel`). When
//!   its sketch is gone from the design it has no pose, so nothing cuts the
//!   old shape by mistake.

use flecs_ecs::prelude::World;

use crate::geometry::{Point3, quat_rotate_point};
use crate::geometry::design_sketches::{DesignSketch, DesignSketches, Plane};
use crate::model;
use crate::schema::{Location, PartSketch, Sketch};
use crate::setup_align::{compose, pose_in};

/// The most the plane may lean from square to the tool axis, radians: the
/// profile's height then differs by a micrometre over a metre.
const LEVEL: f64 = 1e-6;

/// The plane as a placement in the design's frame; `None` when its directions
/// are not finite, unit and square.
#[must_use]
pub fn placement(plane: &Plane) -> Option<Location> {
    let (x, y) = (plane.x_dir, plane.y_dir);
    let z = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    let [px, py, pz] = plane.origin;
    let pos = Point3::new(px, py, pz);
    let rot = crate::pick::align::quat_from_axes(x, y, z)?;
    pos.is_finite().then_some(Location { pos, rot })
}

/// A sketch of the design as a linked profile of `setup`; `None` when its
/// plane is unusable.
#[must_use]
pub fn linked(model: &str, setup: Option<String>, from: &DesignSketch) -> Option<Sketch> {
    Some(Sketch {
        setup,
        data: std::sync::Arc::new(from.data.clone()),
        recipe: None,
        part: Some(std::sync::Arc::new(PartSketch {
            model: model.to_owned(),
            feature: from.feature,
            source_name: from.name.clone(),
            at: placement(&from.plane)?,
            curve_ids: from.curve_ids.clone(),
            lost: None,
        })),
        drawn: None, hand: None,
    })
}

/// Where the sketch lies in the frame of its setup, at any tilt: for the
/// view. `None` when its model is gone or its sketch is gone from the design.
#[must_use]
pub fn pose(world: &World, setup: Option<&str>, part: &PartSketch) -> Option<Location> {
    if part.lost.is_some() {
        return None;
    }
    let entity = model::find_by_name(world, &part.model)?;
    Some(compose(pose_in(world, &entity, setup)?, part.at))
}

/// Is the plane square to the tool axis, facing up or down?
#[must_use]
pub fn is_level(at: Location) -> bool {
    let n = quat_rotate_point(at.rot, Point3::new(0.0, 0.0, 1.0));
    n.x.hypot(n.y) <= LEVEL
}

/// Does a level sketch placed at `at` show its back to the tool? Its drawing
/// is then mirrored in plan, so a stated Left or Right, which is read on the
/// drawing's front as SolidCraft shows it, is the other hand from above. Read
/// so, a cut stays on its side of the metal when the part or the plane is
/// turned over.
#[must_use]
pub fn faces_down(at: Location) -> bool {
    quat_rotate_point(at.rot, Point3::new(0.0, 0.0, 1.0)).z < 0.0
}

/// Why the linked sketch `name` has no place to be cut at, in words; `None`
/// when it has one.
#[must_use]
pub fn problem(world: &World, name: &str, sketch: &Sketch) -> Option<String> {
    let part = sketch.part.as_deref()?;
    let who = format!("'{name}' is a SolidCraft sketch of '{}'", part.model);
    if let Some(why) = &part.lost {
        return Some(format!("{who}, and {why} - pick other geometry, or delete the sketch here"));
    }
    match pose(world, sketch.setup.as_deref(), part) {
        None => Some(format!("{who}, which is not in this document")),
        Some(at) if !is_level(at) => {
            let setup = crate::setup::effective(world, sketch.setup.as_deref());
            Some(format!(
                "{who}, and its plane is not square to the tool axis{} - turn the part in the setup so that the sketch lies flat, or pick another sketch",
                setup.map_or_else(String::new, |s| format!(" in setup '{s}'"))
            ))
        }
        Some(_) => None,
    }
}

/// The refusal for an edit that would part the profile from its design.
#[must_use]
pub fn edit_refusal(name: &str, sketch: &Sketch) -> Option<String> {
    if let Some(drawn) = sketch.drawn.as_deref() {
        return Some(crate::drawn::edit_refusal(name, drawn));
    }
    if sketch.hand.is_some() {
        return Some(crate::hand_sketch::edit_refusal(name));
    }
    sketch.part.as_deref().map(|part| {
        format!(
            "'{name}' is a SolidCraft sketch of '{}': it lies on the part and follows the design - change it in SolidCraft and save",
            part.model
        )
    })
}

/// The linked sketches of the model `model`, by name.
#[must_use]
pub fn of_model(world: &World, model: &str) -> Vec<(String, Sketch)> {
    crate::sketch::sketches(world)
        .into_iter()
        .filter_map(|(name, e)| Some((name, crate::sketch::sketch_of(world, &e)?)))
        .filter(|(_, s)| s.part.as_deref().is_some_and(|p| p.model == model))
        .collect()
}

/// The sketches that the design file of the linked model `name` holds. The
/// file must be the very file the model was read from, or a sketch could be
/// placed on a part it does not belong to.
///
/// # Errors
/// A model that is not linked to a SolidCraft design, a file that cannot be
/// read, and a file that was saved again since the model was read.
pub fn read(world: &World, name: &str, project: Option<&std::path::Path>) -> Result<DesignSketches, String> {
    let entity = model::find_by_name(world, name).ok_or_else(|| format!("no model named '{name}'"))?;
    let link = crate::model_source::of(world, &entity).filter(|l| is_design(&l.path)).ok_or_else(|| {
        format!("'{name}' is not linked to a SolidCraft design (.sc) - import the design file to use its sketches")
    })?;
    let path = crate::model_source::resolve(&link, project);
    let data = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if crate::model_source::of_bytes(&path, &data).is_none_or(|now| now.sha256 != link.sha256) {
        return Err(format!("{} changed since '{name}' was read from it - import it again first", path.display()));
    }
    crate::geometry::design_sketches::parse(&data).map_err(|e| e.to_string())
}

/// Is `path` a SolidCraft design by its extension?
#[must_use]
pub fn is_design(path: &str) -> bool {
    std::path::Path::new(path).extension().is_some_and(|e| {
        e.eq_ignore_ascii_case("sc") || e.eq_ignore_ascii_case("solidcraft")
    })
}
