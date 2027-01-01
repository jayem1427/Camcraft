//! The conditional project file step of the slope range of a 3D Finish.
//! Own design note: the conditional-step pattern of `max_chip_load_version.rs`.

use super::ParamsDto;
use super::file::PROJECT_VERSION;
use super::adaptive_floor_version::ADAPTIVE_FLOOR_PROJECT_VERSION;

/// Conditional: a 3D Finish has a slope range short of 0 to 90 degrees. An older reader drops the
/// keys without a word, and the operation then cuts every slope: a pass for the shallow ground
/// would cut the steep ground too. It must refuse the file by its version instead.
pub const FINISH_SLOPE_PROJECT_VERSION: u32 = 122;
const _: () = assert!(
    FINISH_SLOPE_PROJECT_VERSION > ADAPTIVE_FLOOR_PROJECT_VERSION,
    "the step of the 3D Finish slope range must stand above every other conditional step"
);

/// The newer of `prev` and this step: the last link of `NEWEST_PROJECT_VERSION` (`file.rs`).
pub(super) const fn newest_with(prev: u32) -> u32 {
    if FINISH_SLOPE_PROJECT_VERSION > prev { FINISH_SLOPE_PROJECT_VERSION } else { prev }
}

/// Does the stored form need a reader that supports the slope range?
pub(super) fn needs(params: &ParamsDto) -> bool {
    matches!(params, ParamsDto::Finish3D { slope_from, slope_to, .. } if (*slope_from, *slope_to) != (0.0, 90.0))
}

/// The version a loaded file reads as: the key reads natively.
pub(super) fn read_natively(version: u32) -> u32 {
    if version == FINISH_SLOPE_PROJECT_VERSION && FINISH_SLOPE_PROJECT_VERSION > PROJECT_VERSION { PROJECT_VERSION } else { version }
}

// This is not the next ladder number (see `max_chip_load_version.rs`).
const _: () = assert!(
    PROJECT_VERSION == 88,
    "the step of the 3D Finish slope range reads as the v88 shape: map it again when PROJECT_VERSION moves"
);
