//! The file mirror of what CamCraft drew a profile from (`schema::Drawn`) and
//! its conditional project file step.
//! Provenance: our own project format; the conditional-step pattern of
//! `max_chip_load_version.rs`.

use serde::{Deserialize, Serialize};

use super::EntityDto;
use super::file::PROJECT_VERSION;
use super::part_sketch_dto::PART_SKETCH_PROJECT_VERSION;
use crate::drawn::{DrawShape, DrawSpec};
use crate::schema::Drawn;

/// Conditional: a profile is drawn from a part (`sketch.drawn`). An older
/// reader ignores the unknown key: it would cut the old lines after the part
/// changed, without a word. It must refuse the file by its version instead.
/// Files without such a profile keep the version they had. 121 and 122 are
/// taken by other steps in review (the adaptive floor stock, the slope range).
pub const DRAWN_PROJECT_VERSION: u32 = 123;
const _: () = assert!(
    DRAWN_PROJECT_VERSION > PART_SKETCH_PROJECT_VERSION,
    "the step of the drawn profiles must stand above every other conditional step"
);
// This is not the next ladder number (see `max_chip_load_version.rs`).
const _: () = assert!(
    PROJECT_VERSION == 88,
    "the step of the drawn profiles reads as the v88 shape: map it again when PROJECT_VERSION moves"
);

/// What to draw, in the file and in the MCP tools. All sizes are mm.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum DrawSpecDto {
    Spiral {
        model: String,
        depth: f64,
        tool: String,
        stepover: f64,
        #[serde(default)]
        stock_to_leave: f64,
        #[serde(default = "yes")]
        climb: bool,
    },
    Outline { model: String, depth: f64, distance: f64 },
}

fn yes() -> bool {
    true
}

impl From<DrawSpec> for DrawSpecDto {
    fn from(spec: DrawSpec) -> Self {
        let DrawSpec { model, depth, shape } = spec;
        match shape {
            DrawShape::Spiral { tool, stepover, leave, climb } => {
                DrawSpecDto::Spiral { model, depth, tool, stepover, stock_to_leave: leave, climb }
            }
            DrawShape::Outline { distance } => DrawSpecDto::Outline { model, depth, distance },
        }
    }
}

impl From<DrawSpecDto> for DrawSpec {
    fn from(dto: DrawSpecDto) -> Self {
        match dto {
            DrawSpecDto::Spiral { model, depth, tool, stepover, stock_to_leave, climb } => {
                DrawSpec { model, depth, shape: DrawShape::Spiral { tool, stepover, leave: stock_to_leave, climb } }
            }
            DrawSpecDto::Outline { model, depth, distance } => DrawSpec { model, depth, shape: DrawShape::Outline { distance } },
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DrawnDto {
    pub spec: DrawSpecDto,
    /// `Drawn::inputs` in hexadecimal: a JSON number does not hold 64 bits
    /// everywhere. One that does not match just asks for a new drawing.
    pub inputs: String,
    /// `Drawn::bridged`, mm^2.
    #[serde(default)]
    pub bridged: f64,
}

impl From<&Drawn> for DrawnDto {
    fn from(drawn: &Drawn) -> Self {
        DrawnDto { spec: drawn.spec.clone().into(), inputs: format!("{:016x}", drawn.inputs), bridged: drawn.bridged }
    }
}

impl DrawnDto {
    pub(super) fn read(&self) -> Result<Drawn, String> {
        let inputs = u64::from_str_radix(&self.inputs, 16).map_err(|_| "the digest it was drawn from cannot be read".to_owned())?;
        Ok(Drawn { spec: self.spec.clone().into(), inputs, bridged: self.bridged })
    }
}

/// The newer of `prev` and this step: the last link of `NEWEST_PROJECT_VERSION` (`file.rs`).
pub(super) const fn newest_with(prev: u32) -> u32 {
    if DRAWN_PROJECT_VERSION > prev { DRAWN_PROJECT_VERSION } else { prev }
}

/// The version a save writes: `below` (the version of every other step), or
/// this step when a profile is drawn from a part.
pub(super) fn written(below: u32, entities: &[EntityDto]) -> u32 {
    let drawn = entities.iter().filter_map(|e| e.sketch.as_ref()).any(|s| s.drawn.is_some());
    if drawn { below.max(DRAWN_PROJECT_VERSION) } else { below }
}

/// The version a loaded file reads as: this step adds `sketch.drawn` to the
/// current project shape.
pub(super) fn read_natively(version: u32) -> u32 {
    if version == DRAWN_PROJECT_VERSION { PROJECT_VERSION } else { version }
}
