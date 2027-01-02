//! What a window reads of the whole program after each change, worked out on a
//! copy of the document off the window's thread: the stock that each setup of a
//! job takes over, and the program simulation's clause. On a job of thirty
//! setups the two take many seconds.
//!
//! - **The stock comes back as cache entries** ([`Warm`]). Each is keyed by all
//!   that its sweep reads (`rest::carried_cache`'s law), never by a document,
//!   so the window's own reads meet it or work it out themselves. No verdict
//!   on an operation is taken from the copy.
//! - **The clause is the copy's** ([`posting::sim_clause`]), as the post's is
//!   when it runs on a job. The caller asks if it is still about the document.
//! - **A stop, a panic and a document that does not copy give no answer**, and
//!   the window then reads as it did before.
//!
//! Provenance: our own design over `document_copy` and the carried-body cache.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use flecs_ecs::prelude::World;

use crate::document_copy::Staged;
use crate::operation::{self, OpStatus};
use crate::posting::{self, SimClause};
use crate::stock_play::PlaySeed;
use crate::stock_view::DEFAULT_TEXELS;
use crate::{active_program, model, program_entry};

pub use crate::rest::CarriedKept as Warm;

/// What one check brings back.
pub struct Checked {
    pub warm: Warm,
    /// `None` where an operation is not current or is refused: the simulation
    /// has nothing to add then.
    pub sim: Option<SimClause>,
    /// What a playback of the program starts from; `None` where it is refused
    /// (the window then reads the refusal itself).
    pub seed: Option<PlaySeed>,
    /// How long the reads took, without the copy.
    pub took: Duration,
}

/// The stock that this thread has kept, for a check to go on from.
#[must_use]
pub fn kept() -> Warm {
    crate::rest::carried_kept()
}

/// Put what a check brought back into this thread's cache.
pub fn adopt(warm: Warm) {
    crate::rest::carried_adopt(warm);
}

/// Check the staged copy. Call it on the worker.
#[must_use]
pub fn run(staged: Staged, warm: Warm, stop: &Arc<AtomicBool>) -> Option<Checked> {
    catch_unwind(AssertUnwindSafe(|| {
        // The copy's new world clears this thread's cache, so the kept stock comes after it.
        let copy = staged.into_world().map_err(|why| tracing::warn!("the program check runs in the window: {}", why.cause)).ok()?;
        adopt(warm);
        let start = crate::clock::Instant::now();
        let sim = copy.run(|world| read(world, stop))?;
        let took = start.elapsed();
        let seed = copy.run(|world| PlaySeed::gather(world, false, DEFAULT_TEXELS)).ok();
        Some(Checked { sim, seed, took, warm: crate::rest::carried_take() })
    }))
    .ok()
    .flatten()
}

/// The reads themselves. `None`: stopped.
fn read(world: &World, stop: &AtomicBool) -> Option<Option<SimClause>> {
    let mut clean = true;
    for (_, e) in program_entry::sequence(world) {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        if !model::is_operation(world, &e) || program_entry::is_entry(world, &e) {
            continue;
        }
        let refused = operation::first_traverse_entity_warnings(world, &e).iter().any(crate::verify::Warning::blocks_post);
        clean &= active_program::is_suppressed(world, &e) || (operation::status_of(world, &e) == OpStatus::Ok && !refused);
    }
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    Some(clean.then(|| posting::sim_clause(world)))
}
