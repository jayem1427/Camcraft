//! The index angle of a setup: the same clamping, turned by a rotary. Each
//! kind that carries no tilt of its own cuts at the angle, on each way a
//! machine file can state its one rotary table.
//!
//! Gate map (M4.4): covers app::setup_index, app::commands, app::setup, app::setup_align, app::posting, app::project, post::post.
//! Provenance: our own parts and numbers; no vendor material consulted.

#[path = "setup_index/cuts.rs"]
mod cuts;
#[path = "setup_index/file_steps.rs"]
mod file_steps;
#[path = "setup_index/grouped.rs"]
mod grouped;
#[path = "setup_index/hold.rs"]
mod hold;
#[path = "setup_index/jobs.rs"]
mod jobs;
#[path = "setup_index/refusals.rs"]
mod refusals;
#[path = "setup_index/support.rs"]
mod support;
