//! Indexed (A-tilted) operations on the shipped LinuxCNC 4-axis machine and
//! post: parity rows E9 and E10.
//!
//! - E9 (#5797): a tilted operation takes picked faces and edges. `picks`.
//! - E10: Drill, Bore, Thread and the 3D kinds carry no tilt yet. `gaps`.
//!
//! One method for every kind. A 30 mm cube with one opening in its top is
//! cut upright (the reference). The same cube is then turned so that the
//! opening faces the tool at the tilt, and the same operation runs there.
//! In the plane's own coordinates the two cuts must be the same.
//!
//! The tests of a gap are `#[ignore]`d, so the normal suite stays green:
//! `cargo test -p camcraft-app --test indexed_4axis -- --ignored`
//! Remove the `#[ignore]` of a test when its fix lands.
//!
//! Provenance: our own fixtures and plain rigid-body math; no vendor
//! material consulted.
//!
//! Gate map (M4.4): covers app::operation (job, picks, selection,
//! tilted_picks, slot_pick, open_band, open_edge, material_region,
//! params_tilt), app::setup_align, app::posting, linuxcnc.cps.

#[path = "indexed_4axis/gaps.rs"]
mod gaps;
#[path = "indexed_4axis/jobs.rs"]
mod jobs;
#[path = "indexed_4axis/picks.rs"]
mod picks;
#[path = "indexed_4axis/support.rs"]
mod support;
