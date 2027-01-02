//! What the surfaces read of each operation, computed once per change and not
//! per frame: the post hold, the whole state and the time text.
//! Provenance: our own design (#6123, #2201).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use camcraft_app::operation::{self, HoldInputs, PostHold};
use flecs_ecs::prelude::{Entity, World};

use super::{estimate_text, OperationState};

/// One cached hold: its key, the hold and the chip-pair phrase (#8143).
type HoldEntry = (HoldInputs, PostHold, Option<String>);

/// The post hold of each operation, computed once per change, not per
/// frame (#6123): `operation::post_hold` clones the path and runs the live
/// first-traverse recheck. `State` owns it (in the Issues card's caches);
/// the post gate never reads it.
#[derive(Default)]
pub(crate) struct PostHoldCache {
    holds: RefCell<HashMap<Entity, HoldEntry>>,
    /// The edit revision the entries were computed at. A new revision
    /// clears them all (every entry is stale then), so deleted operations
    /// and earlier documents leave nothing behind.
    at: Cell<Option<u64>>,
    computed: Cell<usize>,
    /// Each operation's whole reading and its time text, under the same key: a
    /// stamp walks the stock through the setups before its own, and several
    /// readers ask for it in each frame.
    reads: RefCell<HashMap<Entity, Read>>,
    /// The planner choice of `reads`: a stamp digests it, and it is no edit.
    planner: Cell<Option<operation::planner_choice::Planner>>,
}

/// One cached reading: its key, the state, and the time once asked for.
struct Read {
    inputs: HoldInputs,
    state: OperationState,
    time: Option<Option<String>>,
    /// Read while the check of the program ran ([`OperationState::waiting`]).
    waits: bool,
}

impl PostHoldCache {
    /// The state of `e`, read again only when one of its inputs changed.
    /// `waits`: the check of the program runs, so no hold is read.
    pub(super) fn state_of(&self, w: &World, e: &Entity, doc: u64, waits: bool) -> OperationState {
        let hold = (!waits).then(|| self.get(w, e, doc));
        if waits {
            self.at_revision(doc);
        }
        let planner = Some(operation::planner_choice::Planner::of(w));
        if self.planner.replace(planner) != planner {
            self.reads.borrow_mut().clear();
        }
        let inputs = operation::hold_inputs(w, e);
        if let Some(r) = self.reads.borrow().get(e).filter(|r| r.inputs == inputs && r.waits == waits) {
            return r.state.clone();
        }
        #[cfg(test)]
        STATE_READS.with(|n| n.set(n.get() + 1));
        let state = hold.map_or_else(|| OperationState::waiting(w, e), |hold| OperationState::with_hold(w, e, hold));
        self.reads.borrow_mut().insert(*e, Read { inputs, state: state.clone(), time: None, waits });
        state
    }

    /// [`estimate_text`] of `e` in its current state, computed once per change.
    pub(crate) fn time_of(&self, w: &World, e: &Entity, doc: u64, waits: bool) -> Option<String> {
        let word = self.state_of(w, e, doc, waits).word;
        if let Some(time) = self.reads.borrow().get(e).and_then(|r| r.time.clone()) {
            return time;
        }
        let time = estimate_text(w, e, word);
        if let Some(r) = self.reads.borrow_mut().get_mut(e) {
            r.time = Some(time.clone());
        }
        time
    }

    fn at_revision(&self, doc: u64) {
        if self.at.get() != Some(doc) {
            self.holds.borrow_mut().clear();
            self.reads.borrow_mut().clear();
            self.at.set(Some(doc));
        }
    }

    /// The hold of `e`, from the cache while its key is unchanged.
    pub(crate) fn get(&self, w: &World, e: &Entity, doc: u64) -> PostHold {
        // The document edit revision bounds the cache. `hold_inputs` also
        // tracks direct world edits and the selected post file.
        self.at_revision(doc);
        let inputs = operation::hold_inputs(w, e);
        if let Some((i, hold, _)) = self.holds.borrow().get(e)
            && *i == inputs
        {
            return *hold;
        }
        // #8143: the chip pair clones the operation and the tool, so it is judged here, on a miss
        // only: the edit revision above is its key (every edit of its inputs is a command).
        let hold = operation::post_hold_shown(w, e);
        let mut phrase = camcraft_app::chip_pair::of_entity(w, e).map(|f| f.phrase);
        if camcraft_app::tool_body::drill_chuck::side_load(w, e) {
            let warning = camcraft_app::tool_body::drill_chuck::SIDE_LOAD;
            phrase = Some(phrase.map_or_else(|| warning.to_owned(), |chip| format!("{chip}. {warning}")));
        }
        self.computed.set(self.computed.get() + 1);
        self.holds.borrow_mut().insert(*e, (inputs, hold, phrase));
        hold
    }

    /// #8143: the chip-pair phrase of `e` as of its last hold, with no new judgement.
    pub(crate) fn chip_phrase(&self, e: &Entity) -> Option<String> {
        self.holds.borrow().get(e).and_then(|(_, _, p)| p.clone())
    }

    /// How many holds were computed (the frame-cost test reads it).
    #[cfg(test)]
    pub(crate) fn computed(&self) -> usize {
        self.computed.get()
    }

    /// How many operations hold an entry (the leak test reads it).
    #[cfg(test)]
    pub(crate) fn entries(&self) -> usize {
        self.holds.borrow().len()
    }
}

#[cfg(test)]
thread_local! {
    /// States that [`OperationState::read`] computed (the frame-cost pin).
    pub(crate) static STATE_READS: Cell<u64> = const { Cell::new(0) };
}
