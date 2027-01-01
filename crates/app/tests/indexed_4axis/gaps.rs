//! E10: the kinds that carry no tilt, and the way round it that holds today.

use camcraft_app::operation::OpType;

use crate::jobs::*;
use crate::picks::PICKED;
use crate::support::*;

const NO_TILT: [Job; 5] = [
    job(OpType::Drill, Opening::Round, Pick::Part),
    job(OpType::Bore, Opening::Round, Pick::Part),
    job(OpType::Thread, Opening::Round, Pick::Part),
    job(OpType::Pocket3D, Opening::Square, Pick::Part),
    job(OpType::Finish3D, Opening::Square, Pick::Part),
];

/// The reference side of every gap test is sound: each kind cuts upright
/// and posts. Without this, a gap test could fail for a wrong reason.
#[test]
fn every_kind_cuts_and_posts_upright() {
    each(&NO_TILT, |job| {
        let c = made(job, Pose::Upright, FOUR_AXIS).map_err(|e| format!("{job:?}: {e}"))?;
        c.nc.contains("G0 A0").then_some(()).ok_or_else(|| format!("{job:?}: an upright cut states A0"))
    });
}

/// The state of E10 today. This test fails when a fix lands: drop the fixed
/// kind here and the `#[ignore]` on its test below.
#[test]
fn hole_and_3d_kinds_have_no_tilt_today() {
    for job in NO_TILT {
        assert!(params(job.kind, job.pick).0.tilt_slot().is_none(), "{job:?} carries a tilt now");
    }
}

/// E9 and E10 workaround with a setup for each face: turn the part in the
/// setup instead of tilting the operation. Every kind then works, picks and
/// holes included, but not V-Carve. The program names no A, so the operator turns A first.
#[test]
fn a_turned_setup_cuts_every_kind_today_with_the_3_axis_machine_file() {
    let jobs: Vec<Job> = PICKED.into_iter().filter(|j| j.kind != OpType::VCarve).chain(NO_TILT).collect();
    each(&jobs, |job| {
        let want = made(job, Pose::Upright, THREE_AXIS).map_err(|e| format!("{job:?} upright: {e}"))?;
        let got = made(job, Pose::TurnedSetup, THREE_AXIS).map_err(|e| format!("{job:?} turned setup: {e}"))?;
        same_cut(job, &want, &got)?;
        let a = got.nc.lines().find(|l| !l.starts_with('(') && l.contains(" A"));
        a.map_or(Ok(()), |a| Err(format!("{job:?}: no A word: {a:?}")))
    });
}

/// The trap in that workaround: with the 4-axis machine file the turned
/// setup's program turns A to 0, which undoes an A90 set by hand.
#[test]
fn a_turned_setup_on_the_4_axis_machine_file_turns_a_back_to_zero() {
    let c = made(NO_TILT[0], Pose::TurnedSetup, FOUR_AXIS).expect("posts");
    assert!(c.nc.lines().any(|l| l == "G0 A0"), "{}", c.nc);
    assert!(!c.nc.contains("A90") && !c.nc.contains("A-90"), "{}", c.nc);
}

// ---- E10: wanted, fails today ----

macro_rules! wanted {
    ($($name:ident: $at:literal, $row:literal;)*) => {$(
        #[test]
        #[ignore = $row]
        fn $name() {
            turns_to_a90(&cuts_as_upright(NO_TILT[$at], A90).expect("cuts as upright").nc);
        }
    )*};
}

wanted! {
    drill_at_a90: 0, "gap E10: Drill carries no tilt";
    bore_at_a90: 1, "gap E10: Bore carries no tilt";
    thread_at_a90: 2, "gap E10: Thread carries no tilt";
    pocket_3d_at_a90: 3, "gap E10: 3D Pocket carries no tilt";
    finish_3d_at_a90: 4, "gap E10: 3D Finish carries no tilt";
}
