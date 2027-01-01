//! The file mirror of a linked SolidCraft sketch's link (`schema::PartSketch`)
//! and its conditional project file step.
//! Provenance: our own project format; the conditional-step pattern of
//! `max_chip_load_version.rs`.

use serde::{Deserialize, Serialize};

use super::file::PROJECT_VERSION;
use super::setup_index_version::SETUP_INDEX_PROJECT_VERSION;
use super::{EntityDto, Location, Point3};
use crate::schema::PartSketch;

/// Conditional: a profile is a linked SolidCraft sketch (`sketch.part`). An
/// older reader ignores the unknown key: it would lay the sketch on the top of
/// the stock and cut it there. It must refuse the file by its version instead.
/// Files without a linked sketch keep the version they had.
pub const PART_SKETCH_PROJECT_VERSION: u32 = 120;
const _: () = assert!(
    PART_SKETCH_PROJECT_VERSION > SETUP_INDEX_PROJECT_VERSION,
    "the step of the linked sketches must stand above every other conditional step"
);
// This is not the next ladder number (see `max_chip_load_version.rs`).
const _: () = assert!(
    PROJECT_VERSION == 88,
    "the step of the linked sketches reads as the v88 shape: map it again when PROJECT_VERSION moves"
);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PartSketchDto {
    pub model: String,
    pub feature: u64,
    pub source_name: String,
    /// The plane in the model's own frame: origin, mm, and rotation.
    pub origin: [f64; 3],
    pub rotation: [f64; 4],
    /// The curve id of the primitives in order, each with its run length: one
    /// spline gives many arcs.
    pub curves: Vec<(String, usize)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost: Option<String>,
}

impl From<&PartSketch> for PartSketchDto {
    fn from(part: &PartSketch) -> Self {
        let mut curves: Vec<(String, usize)> = Vec::new();
        for id in &part.curve_ids {
            match curves.last_mut() {
                Some((last, n)) if last == id => *n += 1,
                _ => curves.push((id.clone(), 1)),
            }
        }
        PartSketchDto {
            model: part.model.clone(),
            feature: part.feature,
            source_name: part.source_name.clone(),
            origin: [part.at.pos.x, part.at.pos.y, part.at.pos.z],
            rotation: part.at.rot,
            curves,
            lost: part.lost.clone(),
        }
    }
}

impl PartSketchDto {
    /// The link for a profile of `primitives` primitives, or why the record
    /// is not usable. The count is checked before anything is expanded.
    pub(super) fn read(&self, primitives: usize) -> Result<PartSketch, String> {
        if self.model.trim().is_empty() {
            return Err("its SolidCraft link names no model".into());
        }
        let count = self.curves.iter().try_fold(0_usize, |n, (_, run)| n.checked_add(*run));
        if count != Some(primitives) {
            return Err("its SolidCraft curve ids do not fit its primitives".into());
        }
        let [x, y, z] = self.origin;
        let at = Location { pos: Point3::new(x, y, z), rot: self.rotation };
        if !at.pos.is_finite() || !crate::geometry::is_unit_quat(at.rot) {
            return Err("its plane on the part is not a placement".into());
        }
        Ok(PartSketch {
            model: self.model.clone(),
            feature: self.feature,
            source_name: self.source_name.clone(),
            at,
            curve_ids: self.curves.iter().flat_map(|(id, n)| std::iter::repeat_n(id.clone(), *n)).collect(),
            lost: self.lost.clone(),
        })
    }
}

/// The newer of `prev` and this step: the last link of `NEWEST_PROJECT_VERSION` (`file.rs`).
pub(super) const fn newest_with(prev: u32) -> u32 {
    if PART_SKETCH_PROJECT_VERSION > prev { PART_SKETCH_PROJECT_VERSION } else { prev }
}

/// The version a save writes: `below` (the version of every other step), or
/// this step when a profile is a linked sketch.
pub(super) fn written(below: u32, entities: &[EntityDto]) -> u32 {
    let linked = entities.iter().filter_map(|e| e.sketch.as_ref()).any(|s| s.part.is_some());
    if linked { below.max(PART_SKETCH_PROJECT_VERSION) } else { below }
}

/// The version a loaded file reads as: this step adds `sketch.part` to the
/// current project shape.
pub(super) fn read_natively(version: u32) -> u32 {
    if version == PART_SKETCH_PROJECT_VERSION && PART_SKETCH_PROJECT_VERSION > PROJECT_VERSION { PROJECT_VERSION } else { version }
}
