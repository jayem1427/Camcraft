//! Parity row A10: a program that cuts what it must not cut passes Verify and posts.
//! One module for each open upstream (NeoTech/Camcraft) P1. Each repro states the correct
//! behaviour, so it is red until its issue is repaired, and is `#[ignore]`d with the issue number
//! so that the normal run stays green. The controls are not ignored: they are right jobs that must
//! post (or wrong ones that are held today), before and after a repair.
//!
//! Run the repros: `cargo test -p camcraft-app --test parity_a10 -- --ignored`
//! Run the controls: `cargo test -p camcraft-app --test parity_a10`
//! When an issue is repaired, take the `#[ignore]` off its repros.
//!
//! The fix map is `docs/parity-a10-fix-map.md`.
//! Provenance: jobs rebuilt from the text of the issues, our own geometry; no vendor material.
//!
//! Gate map: covers app::posting (the gate), app::operation (rapid_stack, thread_rims,
//! generate::path_warnings), app::fixture_carried, sim::stock_sim (carry_tilt, side_feature),
//! sim::verify (thread_bore, warning).

mod area_support;
mod common;
#[path = "parity_a10/adaptive_full_width_7377.rs"]
mod adaptive_full_width_7377;
#[path = "parity_a10/fixture_in_turned_block_10286.rs"]
mod fixture_in_turned_block_10286;
#[path = "parity_a10/thin_skin_turned_setup_10273.rs"]
mod thin_skin_turned_setup_10273;
#[path = "parity_a10/thread_cone_10239_10288.rs"]
mod thread_cone_10239_10288;

use camcraft_app::model;
use camcraft_app::posting;
use flecs_ecs::prelude::World;

/// The warnings of the path of `op` that hold the post.
fn blocking(w: &World, op: &str) -> Vec<String> {
    let e = model::find_by_name(w, op).expect("the operation");
    let path = model::toolpath_of(w, &e).expect("the operation has a path");
    path.warnings.iter().filter(|w| w.blocks_post()).map(ToString::to_string).collect()
}

/// The whole post with nothing written: `Err` is a refusal.
fn post(w: &World) -> Result<(), String> {
    posting::post_setup_unwritten(w).map(|_| ())
}
