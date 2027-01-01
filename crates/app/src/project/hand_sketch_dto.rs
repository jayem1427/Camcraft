//! The file mirror of a sketch drawn by hand (`schema::HandSketch`) and its
//! conditional project file step. The sketch is stored as SolidCraft stores
//! one: its own serde form.
//! Provenance: our own project format; the conditional-step pattern of
//! `max_chip_load_version.rs`.

use serde::{Deserialize, Serialize};

use super::EntityDto;
use super::drawn_dto::DRAWN_PROJECT_VERSION;
use super::file::PROJECT_VERSION;
use crate::drawing::{Entity2D, LayeredEntity};
use crate::geo2d::Point2;
use crate::schema::HandSketch;

/// Conditional: a profile is a sketch drawn by hand (`sketch.hand`). An older
/// reader ignores the unknown key: it would cut the same lines, and a save
/// would then drop the sketch without a word. It must refuse the file by its
/// version instead. Files without such a sketch keep the version they had. It
/// is this copy's own number: map it again when upstream takes it.
pub const HAND_SKETCH_PROJECT_VERSION: u32 = 124;
const _: () = assert!(
    HAND_SKETCH_PROJECT_VERSION > DRAWN_PROJECT_VERSION,
    "the step of the sketches drawn by hand must stand above every other conditional step"
);
// This is not the next ladder number (see `max_chip_load_version.rs`).
const _: () = assert!(
    PROJECT_VERSION == 88,
    "the step of the sketches drawn by hand reads as the v88 shape: map it again when PROJECT_VERSION moves"
);

/// How far the stored lines may be from the stored sketch's, mm.
const MATCH_MM: f64 = 1e-3;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HandSketchDto {
    pub sketch: camcraft_sketcher::Sketch,
}

impl From<&HandSketch> for HandSketchDto {
    fn from(hand: &HandSketch) -> Self {
        HandSketchDto { sketch: hand.sketch.clone() }
    }
}

impl HandSketchDto {
    /// The sketch, when it is whole and the stored lines are its lines.
    pub(super) fn read(&self, stored: &[LayeredEntity]) -> Result<HandSketch, String> {
        camcraft_sketcher::check(&self.sketch).map_err(|why| format!("its sketch cannot be read: {why}"))?;
        let (own, curve_ids) = crate::hand_sketch::primitives(&self.sketch);
        if own.len() != stored.len() || !own.iter().zip(stored).all(|(a, b)| same(a, &b.primitive)) {
            return Err("its lines are not the lines of its sketch".into());
        }
        Ok(HandSketch { sketch: self.sketch.clone(), curve_ids })
    }
}

fn same(a: &Entity2D, b: &Entity2D) -> bool {
    let near = |p: Point2, q: Point2| (p.x - q.x).hypot(p.y - q.y) <= MATCH_MM;
    match (a.clone(), b.clone()) {
        (Entity2D::Line { start, end }, Entity2D::Line { start: s, end: e }) => near(start, s) && near(end, e),
        (Entity2D::Circle { center, radius }, Entity2D::Circle { center: c, radius: r }) => near(center, c) && (radius - r).abs() <= MATCH_MM,
        (
            Entity2D::Arc { center, radius, start_angle, sweep_angle },
            Entity2D::Arc { center: c, radius: r, start_angle: s, sweep_angle: w },
        ) => near(center, c) && (radius - r).abs() <= MATCH_MM && ((start_angle - s).abs() + (sweep_angle - w).abs()) * radius <= MATCH_MM,
        _ => false,
    }
}

/// The newer of `prev` and this step: the last link of `NEWEST_PROJECT_VERSION` (`file.rs`).
pub(super) const fn newest_with(prev: u32) -> u32 {
    if HAND_SKETCH_PROJECT_VERSION > prev { HAND_SKETCH_PROJECT_VERSION } else { prev }
}

/// The version a save writes: `below` (the version of every other step), or
/// this step when a profile is a sketch drawn by hand.
pub(super) fn written(below: u32, entities: &[EntityDto]) -> u32 {
    let hand = entities.iter().filter_map(|e| e.sketch.as_ref()).any(|s| s.hand.is_some());
    if hand { below.max(HAND_SKETCH_PROJECT_VERSION) } else { below }
}

/// The version a loaded file reads as: this step adds `sketch.hand` to the
/// current project shape.
pub(super) fn read_natively(version: u32) -> u32 {
    if version == HAND_SKETCH_PROJECT_VERSION { PROJECT_VERSION } else { version }
}
