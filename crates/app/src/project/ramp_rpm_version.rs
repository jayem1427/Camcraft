//! The conditional project file step of an entry ramp's own spindle speed
//! (`links.approach.ramp_rpm`). The conditional-step pattern of
//! `max_chip_load_version.rs`.

use super::file::PROJECT_VERSION;

/// Conditional: an operation states an entry ramp rpm. An older reader drops
/// the unknown key, and the next generation would run the ramp at the
/// operation's speed; it must refuse the file by its version instead. The
/// number is far above the ladder: this step is a local build's, and a
/// released version must never read it as a step of its own.
pub const RAMP_RPM_PROJECT_VERSION: u32 = 900;
const _: () = assert!(RAMP_RPM_PROJECT_VERSION > super::proposed_stock_version::PROPOSED_STOCK_PROJECT_VERSION, "the ramp rpm step must stand above every other conditional step");

/// The newer of `prev` and this step: the last link of
/// `NEWEST_PROJECT_VERSION` (`file.rs`).
pub(super) const fn newest_with(prev: u32) -> u32 {
    if RAMP_RPM_PROJECT_VERSION > prev { RAMP_RPM_PROJECT_VERSION } else { prev }
}

/// The version a save writes: `below` (the version of every other step), or
/// this step when an operation states a ramp rpm.
pub(super) fn written(below: u32, holds_ramp_rpm: bool) -> u32 {
    if holds_ramp_rpm { below.max(RAMP_RPM_PROJECT_VERSION) } else { below }
}

/// The version a loaded file reads as: this step adds one key to the
/// current project shape, so it reads natively.
pub(super) fn read_natively(version: u32) -> u32 {
    if version == RAMP_RPM_PROJECT_VERSION && RAMP_RPM_PROJECT_VERSION > PROJECT_VERSION {
        PROJECT_VERSION
    } else {
        version
    }
}

// This is not the next ladder number (see `max_chip_load_version.rs`).
const _: () = assert!(
    PROJECT_VERSION == 88,
    "the ramp rpm step reads as the v88 shape: map it again when PROJECT_VERSION moves"
);

/// Does an operation of any kind state an entry ramp rpm?
pub(super) fn holds(entities: &[super::EntityDto]) -> bool {
    entities.iter().filter_map(|e| e.operation.as_ref()).any(|op| {
        // A record that does not serialize steps the file too.
        serde_json::to_value(&op.params).map_or(true, |v| {
            let states = |v: &serde_json::Value| v.pointer("/links/approach/ramp_rpm").is_some_and(|r| !r.is_null());
            states(&v) || v.as_object().is_some_and(|kinds| kinds.values().any(states))
        })
    })
}
