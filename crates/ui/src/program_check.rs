//! The check of the whole program after each change, off the window's thread
//! (`camcraft_app::program_check`), so that a job of many setups opens at once
//! and an edit of it does not hold the window. Until the answer is there, an
//! operation whose path is current reads `Word::Checking`, which is no pass,
//! and the Issues card says that the check runs.
//!
//! A document that is checked in less than `LIGHT` is read in the window as
//! before: a copy of it would cost more than the check. What the worker cannot
//! take (background off, a document that does not copy) is read there too. The
//! post gate reads none of this.
//! Provenance: our own code over std's threads and mpsc, the pattern of `post_job::hold`.

use std::cell::Cell;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::{self, Receiver, RecvTimeoutError}};
use std::time::Duration;

use camcraft_app::clock::Instant;
use camcraft_app::document_copy::Staged;
use camcraft_app::posting::SimClause;
use camcraft_app::stock_play::PlaySeed;
use camcraft_app::{model, program_check};
use flecs_ecs::prelude::Entity;

use crate::post_job::Stamp;
use crate::state::State;

/// A check that is done by then shows no "Checking" at all.
const GRACE: Duration = Duration::from_millis(30);
/// The time of one frame that goes into the verdicts after the check.
const SHARE: Duration = Duration::from_millis(12);
/// A check that takes less than this runs in the window the next time.
const LIGHT: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(crate) struct ProgramCheck {
    running: Option<Running>,
    /// The stock is there; these operations' verdicts are still to be read.
    /// All of them in one frame would hold the window for seconds.
    verdicts: Option<(u64, Vec<Entity>)>,
    /// The edit revision whose stock is in the window's cache.
    done: Option<u64>,
    /// The program simulation's clause at that revision.
    sim: Option<Arc<SimClause>>,
    /// What a playback starts from, of revision `done`.
    seed: Option<PlaySeed>,
    /// The last check was short.
    light: bool,
    /// A read in the window took long after all.
    slow: Cell<bool>,
}

struct Running {
    doc: u64,
    stamp: Stamp,
    rx: Receiver<Option<program_check::Checked>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl ProgramCheck {
    /// A check runs: the window keeps drawing until it answers.
    pub(crate) fn busy(&self) -> bool {
        self.running.is_some() || self.verdicts.is_some()
    }

    /// The clause of the program simulation at revision `doc`, when a check brought one.
    pub(crate) fn sim_at(&self, doc: u64) -> Option<Arc<SimClause>> {
        self.sim.clone().filter(|_| self.done == Some(doc))
    }

    /// What a playback of revision `doc` starts from, when a check brought it.
    pub(crate) fn seed_at(&self, doc: u64) -> Option<PlaySeed> {
        self.seed.clone().filter(|_| self.done == Some(doc))
    }

    /// A read in the window took `took`.
    pub(crate) fn took(&self, took: Duration) {
        if took > LIGHT {
            self.slow.set(true);
        }
    }
}

#[cfg(test)]
impl State {
    /// A check of the document as it stands that runs until the sender goes.
    pub(crate) fn hold_program_check(&mut self) -> mpsc::Sender<Option<program_check::Checked>> {
        let (tx, rx) = mpsc::channel();
        self.gen_jobs.background = true;
        let held = Running { doc: self.doc_version, stamp: self.post_stamp(), rx, stop: Arc::default() };
        let check = &mut self.checks_cache.program;
        (check.verdicts, check.done, check.light) = (None, None, false);
        check.running = Some(held);
        tx
    }
}

impl State {
    /// The program as it stands waits for its check.
    pub(crate) fn program_waits(&self) -> bool {
        let check = &self.checks_cache.program;
        self.gen_jobs.background && !check.light && check.done != Some(self.doc_version)
    }

    /// Take the answer of a check, and start one for a changed document.
    /// Returns whether what the window says changed.
    pub(crate) fn advance_program_check(&mut self) -> bool {
        let doc = self.doc_version;
        if self.checks_cache.program.slow.take() {
            self.checks_cache.program.light = false;
            // This revision was read in the window.
            self.checks_cache.program.done = Some(doc);
        }
        if self.checks_cache.program.running.is_some() {
            return self.land_program_check(Duration::ZERO);
        }
        if self.checks_cache.program.verdicts.is_some() {
            self.read_verdicts(doc);
            return true;
        }
        if !self.program_waits() || !self.pending.is_empty() {
            return false;
        }
        let staged = model::named_entities(&self.world).iter().any(|(_, e)| model::is_operation(&self.world, e)).then(|| Staged::of(&self.world));
        let Some(Ok(staged)) = staged else {
            // Nothing to check, or the window checks it.
            self.checks_cache.program.done = Some(doc);
            return true;
        };
        let (tx, rx) = mpsc::channel();
        let (stop, kept) = (Arc::new(AtomicBool::new(false)), program_check::kept());
        let stopped = Arc::clone(&stop);
        // A send with no listener (an older document) is dropped, by design.
        let work = move || drop(tx.send(program_check::run(staged, kept, &stopped)));
        if let Err(e) = std::thread::Builder::new().name("program-check".into()).spawn(work) {
            diag_warn!("the program check runs in the window: no worker could start: {e}");
            self.checks_cache.program.done = Some(doc);
            return true;
        }
        self.checks_cache.program.running = Some(Running { doc, stamp: self.post_stamp(), rx, stop });
        self.land_program_check(GRACE)
    }

    /// One frame's share of the verdicts; after the last one the window says them.
    fn read_verdicts(&mut self, doc: u64) {
        let Some((at, mut left)) = self.checks_cache.program.verdicts.take() else { return };
        if at != doc {
            return; // an edit: its own check starts
        }
        let start = Instant::now();
        while let Some(e) = left.pop() {
            self.checks_cache.holds.get(&self.world, &e, doc);
            if start.elapsed() > SHARE {
                break;
            }
        }
        if left.is_empty() {
            self.checks_cache.program.done = Some(doc);
        } else {
            self.checks_cache.program.verdicts = Some((at, left));
        }
    }

    fn land_program_check(&mut self, wait: Duration) -> bool {
        let Some(run) = &self.checks_cache.program.running else { return false };
        let current = run.doc == self.doc_version && run.stamp == self.post_stamp();
        if !current {
            run.stop.store(true, Ordering::Relaxed);
        }
        let checked = match run.rx.recv_timeout(wait) {
            Ok(checked) => checked,
            Err(RecvTimeoutError::Timeout) => return false,
            Err(RecvTimeoutError::Disconnected) => None,
        };
        let doc = run.doc;
        let check = &mut self.checks_cache.program;
        check.running = None;
        if let Some(checked) = checked {
            // The stock is keyed by what it was cut from: also of use to a later document.
            program_check::adopt(checked.warm);
            if current {
                (check.light, check.sim, check.seed) = (checked.took < LIGHT, checked.sim.map(Arc::new), checked.seed);
                let ops = model::named_entities(&self.world).into_iter().map(|(_, e)| e).filter(|e| model::is_operation(&self.world, e));
                check.verdicts = Some((doc, ops.collect()));
                self.read_verdicts(doc);
            }
        } else if current {
            // No answer: the window reads it.
            (check.sim, check.seed) = (None, None);
            check.done = Some(doc);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operation_state::{OperationState, Word};
    use crate::play_precalc_tests::faced_state;

    fn word(state: &State) -> Word {
        let e = model::find_by_name(&state.world, "Face1").expect("the operation");
        OperationState::read(state, &e).word
    }

    /// While the check runs the operation is not said to be good, and the
    /// answer is the one that the window works out alone.
    #[test]
    fn an_operation_reads_checking_until_the_answer_and_then_as_the_window_reads_it() {
        let mut state = faced_state();
        assert!(!state.program_waits(), "no background, no wait");
        let alone = word(&state);
        assert!(matches!(alone, Word::UpToDate | Word::Review), "{alone:?}");
        state.gen_jobs.background = true;
        assert!(state.program_waits());
        assert_eq!(word(&state), Word::Checking);
        let says = |state: &State| crate::egui_app::issues_card::rows::Counts::of(state).text();
        assert!(says(&state).starts_with("Still checking"), "the folded card says it: {}", says(&state));
        let from = std::time::Instant::now();
        while state.program_waits() {
            state.advance_program_check();
            assert!(from.elapsed().as_secs() < 60, "the check answers");
        }
        assert!(!state.checks_cache.program.busy());
        assert_eq!(word(&state), alone);
        assert!(!says(&state).contains("checking"), "{}", says(&state));
        assert!(state.checks_cache.program.sim_at(state.doc_version).is_some(), "the clause came with it");
        let seed = state.checks_cache.program.seed_at(state.doc_version).expect("and what a playback starts from");
        let own = PlaySeed::gather(&state.world, false, camcraft_app::stock_view::DEFAULT_TEXELS).expect("the window's own");
        assert_eq!(format!("{seed:?}"), format!("{own:?}"), "the copy's program is the window's");
        assert!(state.checks_cache.program.seed_at(state.doc_version + 1).is_none(), "never for a changed document");
    }

    /// The answer about a document that changed meanwhile is no verdict on the new one.
    #[test]
    fn an_edit_during_the_check_drops_its_answer() {
        let mut state = faced_state();
        state.gen_jobs.background = true;
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        state.checks_cache.program.running = Some(Running { doc: state.doc_version, stamp: state.post_stamp(), rx, stop: Arc::clone(&stop) });
        state.doc_version += 1;
        assert!(!state.advance_program_check(), "nothing landed yet");
        assert!(stop.load(Ordering::Relaxed), "the old check is told to stop");
        tx.send(Some(program_check::Checked { warm: program_check::Warm::default(), sim: None, seed: None, took: Duration::ZERO })).expect("the window listens");
        state.land_program_check(Duration::ZERO);
        assert!(!state.checks_cache.program.busy() && state.program_waits(), "the changed document still waits for its own check");
        assert_eq!(word(&state), Word::Checking);
    }

    #[test]
    fn a_stopped_check_gives_no_answer() {
        let state = faced_state();
        let staged = Staged::of(&state.world).expect("it copies");
        assert!(program_check::run(staged, program_check::kept(), &Arc::new(AtomicBool::new(true))).is_none());
    }
}
