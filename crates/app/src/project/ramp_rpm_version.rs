//! The conditional project file step of an entry ramp's own spindle speed
//! (`links.approach.ramp_rpm`). The conditional-step pattern of
//! `max_chip_load_version.rs`.

use super::ParamsDto;
use super::file::PROJECT_VERSION;

/// Conditional: an operation states an entry ramp rpm. An older reader drops
/// the unknown key, and the next generation would run the ramp at the
/// operation's speed; it must refuse the file by its version instead. It is
/// this copy's own number: map it again when upstream takes it.
pub const RAMP_RPM_PROJECT_VERSION: u32 = 125;
/// The number that an earlier local build gave this step. Its files hold no
/// other step of this copy, and open here; a save writes the number above.
const FIRST_RAMP_RPM_VERSION: u32 = 900;
const _: () = assert!(
    RAMP_RPM_PROJECT_VERSION > super::hand_sketch_dto::HAND_SKETCH_PROJECT_VERSION,
    "the ramp rpm step must stand above every other conditional step"
);

/// The newer of `prev` and this step: the last link of
/// `NEWEST_PROJECT_VERSION` (`file.rs`).
pub(super) const fn newest_with(prev: u32) -> u32 {
    if RAMP_RPM_PROJECT_VERSION > prev { RAMP_RPM_PROJECT_VERSION } else { prev }
}

/// The version a loaded file reads as: this step adds one key to the
/// current project shape, so it reads natively.
pub(super) fn read_natively(version: u32) -> u32 {
    if matches!(version, RAMP_RPM_PROJECT_VERSION | FIRST_RAMP_RPM_VERSION) { PROJECT_VERSION } else { version }
}

// This is not the next ladder number (see `max_chip_load_version.rs`).
const _: () = assert!(
    PROJECT_VERSION == 88,
    "the ramp rpm step reads as the v88 shape: map it again when PROJECT_VERSION moves"
);

/// Does the stored form state an entry ramp rpm? The other kinds refuse one.
pub(super) fn needs(params: &ParamsDto) -> bool {
    matches!(
        params,
        ParamsDto::Pocket { links: Some(l), .. } | ParamsDto::Adaptive2D { links: Some(l), .. } | ParamsDto::Pocket3D { links: Some(l), .. }
            if l.approach.as_ref().is_some_and(|a| a.ramp_rpm.is_some())
    )
}
