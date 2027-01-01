//! The conditional project file step of the floor stock of a 2D Adaptive.
//! Own design note: the conditional-step pattern of `max_chip_load_version.rs`.

use super::ParamsDto;
use super::file::PROJECT_VERSION;
use super::skipped_hatch_version::SKIPPED_HATCH_PROJECT_VERSION;

/// Conditional: a 2D Adaptive has a nonzero floor stock. The readers of v98 (#4718) to v118 know the
/// key on Face, 2D Contour and 2D Pocket only. They drop it from a 2D Adaptive without a word, and
/// the operation then cuts down to Bottom Z. They must refuse the file by its version instead.
pub const ADAPTIVE_FLOOR_PROJECT_VERSION: u32 = 120;
const _: () = assert!(
    ADAPTIVE_FLOOR_PROJECT_VERSION > SKIPPED_HATCH_PROJECT_VERSION,
    "the step of the 2D Adaptive floor stock must stand above every other conditional step"
);

/// The newer of `prev` and this step: the last link of `NEWEST_PROJECT_VERSION` (`file.rs`).
pub(super) const fn newest_with(prev: u32) -> u32 {
    if ADAPTIVE_FLOOR_PROJECT_VERSION > prev { ADAPTIVE_FLOOR_PROJECT_VERSION } else { prev }
}

/// Does the stored form need a reader that supports floor stock on a 2D Adaptive?
pub(super) fn needs(params: &ParamsDto) -> bool {
    matches!(params, ParamsDto::Adaptive2D { floor_stock, .. } if *floor_stock != 0.0)
}

/// The version a loaded file reads as: the key reads natively.
pub(super) fn read_natively(version: u32) -> u32 {
    if version == ADAPTIVE_FLOOR_PROJECT_VERSION && ADAPTIVE_FLOOR_PROJECT_VERSION > PROJECT_VERSION { PROJECT_VERSION } else { version }
}

// This is not the next ladder number (see `max_chip_load_version.rs`).
const _: () = assert!(
    PROJECT_VERSION == 88,
    "the step of the 2D Adaptive floor stock reads as the v88 shape: map it again when PROJECT_VERSION moves"
);
