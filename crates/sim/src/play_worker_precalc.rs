//! The playback worker's side of the calculation before playback
//! (#2181): thread bindings only. The mailbox (progress, cancel, a lost
//! state by name), the loop, its ends and the keyframe store are
//! `play_precalc_mailbox`, `play_precalc` and `play_keys`; here the
//! worker binds its stop flag, its clock, its wakeup and its frame
//! publication (#2192 review; moved from app, #2268). Provenance: the
//! worker's own latest-wins mailbox (`play_worker`); nothing from
//! vendor binaries.
//!
//! A worker started with `spawn_precalc` cuts the whole program once,
//! ahead of the playhead, keeping keyframes; its progress is `precalc()`
//! and the UI may `cancel_precalc()`. It is cut on a thread of its own
//! while the worker serves the pictures, so playback starts at once and no
//! picture waits for a long move ahead of it. A request past what
//! is calculated shows the stock as far as it is, and lands when the
//! calculation has passed it. A cancel or a stop leaves
//! `Precalc::Incomplete` by name, and the moves past the last keyframe
//! are cut live, within the same byte budget.

use super::{lock, publish, PlayWorker, Shared, CHUNK_MAX};
use crate::play::{AheadCut, Clock, FieldPlay, PlayInputs, Precalc, MAX_KEYFRAMES};
use crate::play_precalc::{tick, PrecalcCut, PrecalcEnd};
use crate::play_precalc_mailbox::MailboxOwner;
use crate::stock_sim::LayerCutter;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

impl PlayWorker {
    /// Where the calculation before playback stands (`Off` when the
    /// worker was spawned without one; a lost state reads incomplete).
    #[must_use]
    pub fn precalc(&self) -> Precalc {
        self.shared.precalc.read(self.index.total())
    }

    /// Whether the picture waits for the calculation: the move that was
    /// asked for last is not calculated yet.
    #[must_use]
    pub fn waits_for_calculation(&self) -> bool {
        let Precalc::Running { done, .. } = self.precalc() else { return false };
        lock(&self.shared.req).is_some_and(|g| g.target >= done)
    }

    /// Stop the calculation where it stands; playback goes on, cutting
    /// live past the last keyframe.
    pub fn cancel_precalc(&self) {
        self.shared.precalc.cancel();
        self.shared.wake.notify_all();
    }

    /// `spawn`, but the worker first calculates the whole removal with
    /// keyframes held to `budget` bytes (the sim crate's law).
    pub fn spawn_precalc(seed: impl Into<PlayInputs>, budget: usize) -> Result<Self, String> {
        Self::start(seed, Some(budget), None)
    }

    /// `spawn_precalc` in the layer mode (`spawn_layered`; #3336, GPU
    /// stock sim S3c): the calculation before playback cuts the field's
    /// own ops, and `cutter` cuts the layer ops for each picture. For an
    /// eye that reads the packed frame alone.
    pub fn spawn_layered_precalc(seed: impl Into<PlayInputs>, budget: usize, cutter: Arc<LayerCutter>) -> Result<Self, String> {
        Self::start(seed, Some(budget), Some(cutter))
    }
}

/// A playback that would not build: with a calculation asked, that is
/// an incomplete calculation by name; then the refusal is published.
pub(super) fn refuse(shared: &Shared, budget: Option<usize>, e: String) {
    if budget.is_some() {
        shared.precalc.set(Precalc::Incomplete { done: 0, total: 0, why: e.clone() });
    }
    publish(shared, Err(e));
}

/// The calculation ahead of the playhead, as the worker runs it: turns on
/// a thread of its own, each one started when the one before is taken
/// back. A move can take longer than a picture may wait.
pub(super) struct AheadRun {
    now: Clock,
    t0: Duration,
    /// Moves for the next turn: it grows and shrinks to `TURN`.
    moves: usize,
    /// `None` only while it is dropped.
    work: Option<Sender<(AheadCut, usize)>>,
    landed: Receiver<Landed>,
    thread: Option<JoinHandle<()>>,
}

/// One turn that ended: the cut, whether it refused, and how long it took.
struct Landed {
    cut: AheadCut,
    cutting: Result<(), String>,
    took: Duration,
}

/// What the calculation is doing.
pub(super) enum Turn {
    /// A turn runs.
    Running,
    /// Calculated or cancelled: the worker only plays from here on.
    Done,
    /// The worker must end (stopped, or a refusal published).
    End,
}

/// The time one turn aims for: the longest a stop, a cancel and a picture
/// past the calculation wait for it. No other picture does.
const TURN: Duration = Duration::from_millis(80);

/// The smallest keyframe stride of the calculation, in moves: a seek cuts
/// at most this many. The byte budget widens it for a large program.
const AHEAD_STRIDE: usize = 16;

/// Threads the calculation leaves to the window and to the picture.
const SPARE_THREADS: usize = 2;

impl AheadRun {
    /// Start it; `None` when it refused at once (published).
    pub(super) fn begin(shared: &Arc<Shared>, play: &mut FieldPlay, budget: usize, now: Clock) -> Option<Self> {
        let started = play.begin_ahead(MAX_KEYFRAMES, AHEAD_STRIDE, budget).and_then(|()| thread(Arc::clone(shared), now));
        match started {
            Ok((work, landed, thread)) => {
                let mut run = AheadRun { now, t0: now(), moves: 1, work: Some(work), landed, thread: Some(thread) };
                run.next(play);
                Some(run)
            }
            Err(e) => {
                shared.precalc.set(Precalc::Incomplete { done: 0, total: play.total(), why: e.clone() });
                publish(shared, Err(e));
                None
            }
        }
    }

    /// Start the next turn.
    fn next(&mut self, play: &mut FieldPlay) {
        if let (Some(work), Some(cut)) = (&self.work, play.ahead_take()) {
            // A thread that is gone is met at the next `turn`.
            let _ = work.send((cut, self.moves));
        }
    }

    /// Take back a turn that ended and let `see` look at the playback, whose
    /// stock ahead is at home then; start the next one. Never waits.
    pub(super) fn turn(&mut self, shared: &Shared, play: &mut FieldPlay, see: impl FnOnce(&mut FieldPlay)) -> Turn {
        let step = match self.landed.try_recv() {
            Err(TryRecvError::Empty) => return Turn::Running,
            Err(TryRecvError::Disconnected) => Err("the stock calculation stopped".to_string()),
            Ok(Landed { cut, cutting, took }) => {
                if took > TURN {
                    self.moves = (self.moves / 2).max(1);
                } else if took < TURN / 2 {
                    self.moves = self.moves.saturating_mul(2).min(CHUNK_MAX);
                }
                cutting.map(|()| cut)
            }
        };
        let (now, t0, total) = (self.now, self.t0, play.total());
        let Some(before) = play.ahead_at() else {
            // The layer gave up and the field started again without keyframes.
            shared.precalc.set(Precalc::Incomplete { done: 0, total, why: "the graphics cut stopped".into() });
            return Turn::Done;
        };
        let owner = MailboxOwner {
            mailbox: &shared.precalc,
            stopped: || lock(&shared.req).is_none_or(|g| g.stop),
            elapsed: || now().saturating_sub(t0).as_secs_f64(),
        };
        match tick(&mut Back { play: &mut *play, step: Some(step), before }, &owner) {
            None => {
                see(play);
                self.next(play);
                return Turn::Running;
            }
            Some(PrecalcEnd::Play) => {}
            Some(PrecalcEnd::Stopped) => return Turn::End,
            Some(PrecalcEnd::Refused(e)) => {
                publish(shared, Err(e));
                return Turn::End;
            }
        }
        let p = shared.precalc.read(total);
        if matches!(p, Precalc::Ready { .. }) {
            tracing::info!("playback precalculated: {p:?}");
        }
        play.end_ahead();
        Turn::Done
    }
}

impl Drop for AheadRun {
    fn drop(&mut self) {
        self.work = None; // the thread ends after its turn
        if let Some(t) = self.thread.take()
            && t.join().is_err()
        {
            tracing::error!("stock calculation: the thread ended abnormally");
        }
    }
}

type Started = (Sender<(AheadCut, usize)>, Receiver<Landed>, JoinHandle<()>);

/// The thread that cuts the turns; it wakes the worker after each.
fn thread(shared: Arc<Shared>, now: Clock) -> Result<Started, String> {
    let ((work, turns), (done, landed)) = (mpsc::channel::<(AheadCut, usize)>(), mpsc::channel());
    let run = move || {
        let pool = pool();
        while let Ok((mut cut, moves)) = turns.recv() {
            let start = now();
            let cutting = match &pool {
                Some(pool) => pool.install(|| cut.cut(moves)),
                None => cut.cut(moves),
            };
            if done.send(Landed { cut, cutting, took: now().saturating_sub(start) }).is_err() {
                return;
            }
            shared.wake.notify_all();
        }
    };
    let thread = std::thread::Builder::new().name("camcraft-stock".into()).spawn(run).map_err(|e| format!("the stock calculation would not start: {e}"))?;
    Ok((work, landed, thread))
}

/// The calculation's own threads, fewer than the machine has, so the
/// window stays smooth while it runs; `None` runs it on the shared ones.
fn pool() -> Option<rayon::ThreadPool> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(SPARE_THREADS).max(1));
    rayon::ThreadPoolBuilder::new().num_threads(threads).thread_name(|i| format!("camcraft-stock-{i}")).build().ok()
}

/// A turn that ended, as the calculation's cut.
struct Back<'a> {
    play: &'a mut FieldPlay,
    step: Option<Result<AheadCut, String>>,
    before: usize,
}

impl PrecalcCut for Back<'_> {
    fn total(&self) -> usize {
        self.play.total()
    }

    fn done(&self) -> usize {
        self.play.ahead_at().unwrap_or(self.before)
    }

    fn begin(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn step(&mut self) -> Result<bool, String> {
        self.step.take().ok_or("a turn is taken back one time")?.map(|cut| self.play.ahead_put(cut))
    }

    fn ready(&self, secs: f64) -> Precalc {
        let k = self.play.keyframes();
        Precalc::Ready { keys: k.len(), bytes: k.bytes(), stride: k.stride(), secs }
    }
}
