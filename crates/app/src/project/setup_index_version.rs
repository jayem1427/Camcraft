//! The conditional project file step of the index angle of a setup (`setup_index`).
//! Own design note: the conditional-step pattern of `skipped_hatch_version.rs`.

use super::file::PROJECT_VERSION;
use super::skipped_hatch_version::SKIPPED_HATCH_PROJECT_VERSION;
use super::EntityDto;

/// Conditional: a setup states the angle of a rotary. An older reader drops the key without a word
/// and posts the turned setup at angle 0. It must refuse the file by its version instead.
pub const SETUP_INDEX_PROJECT_VERSION: u32 = 119;
const _: () = assert!(
    SETUP_INDEX_PROJECT_VERSION > SKIPPED_HATCH_PROJECT_VERSION,
    "the step of the setup angle must stand above every other conditional step"
);

/// The newer of `prev` and this step: the last link of `NEWEST_PROJECT_VERSION` (`file.rs`).
pub(super) const fn newest_with(prev: u32) -> u32 {
    if SETUP_INDEX_PROJECT_VERSION > prev { SETUP_INDEX_PROJECT_VERSION } else { prev }
}

/// The version a save writes: `below` (the version of every other step), or this step when a
/// setup needs it.
pub(super) fn written(below: u32, entities: &[EntityDto]) -> u32 {
    let needs = entities.iter().filter_map(|e| e.setup.as_ref()).any(|s| !s.index.is_empty());
    if needs { below.max(SETUP_INDEX_PROJECT_VERSION) } else { below }
}

/// The version a loaded file reads as: the key reads natively.
pub(super) fn read_natively(version: u32) -> u32 {
    if version == SETUP_INDEX_PROJECT_VERSION && SETUP_INDEX_PROJECT_VERSION > PROJECT_VERSION { PROJECT_VERSION } else { version }
}

// This is not the next ladder number (see `max_chip_load_version.rs`).
const _: () = assert!(
    PROJECT_VERSION == 88,
    "the step of the setup angle reads as the v88 shape: map it again when PROJECT_VERSION moves"
);
