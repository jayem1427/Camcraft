//! One kind's job: its parameters, its run and how two cuts compare. Our
//! own; no vendor material consulted.

use camcraft_app::cl::MoveKind;
use camcraft_app::commands::{CreateOperation, EditOperationParams, GenerateOperation, History};
use camcraft_app::geometry::Point3;
use camcraft_app::operation::{self, Height, HeightReference, OpParams, OpType, SrcRef, seed_params};
use camcraft_app::{model, posting};
use flecs_ecs::prelude::World;

use crate::support::*;

const V_BIT: &str = "CM-0600-90";

/// One kind's parameters: absolute heights along the tool, modest cuts.
pub(crate) fn params(kind: OpType, pick: Pick) -> (OpParams, &'static str) {
    let mut p = seed_params(kind.ordinal());
    assert_eq!(p.kind(), kind);
    let (clear, back, top, floor) = (Height::fixed(40.0), Height::fixed(25.0), Height::fixed(HALF), Height::fixed(FLOOR));
    let tool = match &mut p {
        OpParams::Face { clearance_z, cut_z, .. } => {
            (*clearance_z, *cut_z) = (clear, Height::of(HeightReference::TopOfSelection, 0.0));
            MILL
        }
        OpParams::Pocket { clearance_z, retract_z, top_z, bottom_z, stepdown, stepover, .. }
        | OpParams::Adaptive2D { clearance_z, retract_z, top_z, bottom_z, stepdown, stepover, .. }
        | OpParams::Offset2D { clearance_z, retract_z, top_z, bottom_z, stepdown, stepover, .. } => {
            (*clearance_z, *retract_z, *top_z, *stepdown, *stepover) = (clear, Some(back), top, 5.0, 1.5);
            // An edge pick has no floor to read.
            *bottom_z = if pick == Pick::Rim { floor } else { Height::of(HeightReference::BottomOfSelection, 0.0) };
            MILL
        }
        OpParams::Contour { clearance_z, retract_z, top_z, bottom_z, stepdown, side, lead, .. } => {
            (*clearance_z, *retract_z, *top_z, *bottom_z, *stepdown) = (clear, back, top, floor, 5.0);
            *side = camcraft_app::machining2d::Side::Inside;
            *lead = camcraft_app::machining2d::Lead::None;
            MILL
        }
        OpParams::Drill { clearance_z, retract_z, top_z, bottom_z, feed, plunge_feed, .. } => {
            (*clearance_z, *retract_z, *top_z, *bottom_z) = (clear, Some(back), top, None);
            (*feed, *plunge_feed) = (115.0, 115.0);
            "DR-0600"
        }
        OpParams::Bore { clearance_z, retract_z, top_z, bottom_z, stepdown, .. } => {
            (*clearance_z, *retract_z, *top_z, *bottom_z, *stepdown) = (clear, Some(back), top, None, 1.0);
            MILL
        }
        OpParams::Thread { clearance_z, retract_z, top_z, bottom_z, pitch, feed, .. } => {
            (*clearance_z, *retract_z, *top_z) = (clear, Some(back), top);
            (*bottom_z, *pitch, *feed) = (Some(Height::fixed(FLOOR + 1.5)), Some(1.25), 400.0);
            "TM-0600-P125"
        }
        OpParams::Pocket3D { clearance_z, retract_z, top_z, bottom_z, stepdown, .. } => {
            (*clearance_z, *retract_z, *top_z, *bottom_z, *stepdown) = (clear, Some(back), top, floor, 5.0);
            MILL
        }
        OpParams::Finish3D { clearance_z, top_z, bottom_z, .. } => {
            (*clearance_z, *top_z, *bottom_z) = (clear, top, floor);
            "BN-0600"
        }
        OpParams::Slot { clearance_z, retract_z, top_z, bottom_z, stepdown, stepover, .. } => {
            (*clearance_z, *retract_z, *top_z, *bottom_z) = (clear, Some(back), top, floor);
            (*stepdown, *stepover) = (5.0, 1.5);
            MILL
        }
        OpParams::Circular { clearance_z, retract_z, top_z, bottom_z, stepdown, stepover, .. } => {
            (*clearance_z, *retract_z, *top_z, *bottom_z) = (clear, Some(back), top, floor);
            (*stepdown, *stepover) = (5.0, 1.0);
            MILL
        }
        OpParams::Engrave { clearance_z, retract_z, top_z, bottom_z, .. }
        | OpParams::Trace { clearance_z, retract_z, top_z, bottom_z, .. } => {
            (*clearance_z, *retract_z, *top_z) = (clear, Some(back), top);
            *bottom_z = Height::fixed(HALF - 0.5);
            MILL
        }
        OpParams::VCarve { clearance_z, retract_z, top_z, bottom_z, .. } => {
            (*clearance_z, *retract_z, *top_z) = (clear, Some(back), top);
            *bottom_z = Height::fixed(HALF - 1.5);
            V_BIT
        }
        OpParams::Chamfer2D { clearance_z, retract_z, top_z, width, .. } => {
            (*clearance_z, *retract_z, *top_z, *width) = (clear, Some(back), top, 0.5);
            V_BIT
        }
        other => panic!("not a kind of this file: {:?}", other.kind()),
    };
    (p, tool)
}

pub(crate) struct Cut {
    /// Feed ends in the cutting plane's own coordinates.
    pub(crate) feeds: Vec<Point3>,
    pub(crate) nc: String,
}

pub(crate) fn cut(world: &World, pose: Pose, op: &str) -> Result<Cut, String> {
    let cached = model::toolpath_of(world, &model::find_by_name(world, op).expect("op")).ok_or("no path")?;
    if let Some(w) = cached.warnings.iter().find(|w| w.blocks_post()) {
        return Err(format!("unsafe path: {w:?}"));
    }
    let cuts = cached.path.moves.iter().filter(|m| m.kind != MoveKind::Rapid);
    let feeds: Vec<Point3> = cuts
        .flat_map(|m| match m.arc {
            // A tilted path has chords where the upright one has arcs.
            Some(_) => m.chords(0.01).into_iter().map(|(_, b)| Point3::new(b.x, b.y, m.to.z)).collect(),
            None => vec![to_local(pose, m.to)],
        })
        .collect();
    if feeds.is_empty() {
        return Err("the path cuts nothing".into());
    }
    // The machine turns A only: a plane that needs B has no program here.
    let posts = !matches!(pose, Pose::Indexed(_, b) if b != 0.0);
    let nc = if posts { posting::post_setup_unwritten(world)?.program } else { String::new() };
    Ok(Cut { feeds, nc })
}

pub(crate) fn run(world: &World, h: &mut History, pose: Pose, op: &str, tool: &str, src: SrcRef, p: OpParams) -> Result<(), String> {
    add_tool(world, h, tool);
    let holes = matches!(p, OpParams::Drill { .. } | OpParams::Bore { .. } | OpParams::Thread { .. });
    h.execute(world, CreateOperation::new(world, op, tool, src.clone(), p.clone()).map_err(|e| e.to_string())?);
    if holes {
        let found = operation::detect_holes(world, op, &p, Some("Setup1"), &src)?;
        h.execute(world, EditOperationParams::new(world, op, found.params).map_err(|e| e.to_string())?);
    }
    h.execute(world, GenerateOperation::new(world, op).map_err(|e| format!("{pose:?} {op}: {e}"))?);
    Ok(())
}

/// Put the index on `p`, or say that the kind has no place for one.
pub(crate) fn index(p: &mut OpParams, pose: Pose) -> Result<(), String> {
    let kind = p.kind();
    *p.tilt_slot().ok_or_else(|| format!("{kind:?} carries no tilted plane"))? = Some(tilt(pose));
    Ok(())
}

/// One job: a kind, the part it cuts and the pick it cuts by.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Job {
    pub(crate) kind: OpType,
    pub(crate) opening: Opening,
    pub(crate) pick: Pick,
}

pub(crate) const fn job(kind: OpType, opening: Opening, pick: Pick) -> Job {
    Job { kind, opening, pick }
}

pub(crate) fn made(job: Job, pose: Pose, machine: &str) -> Result<Cut, String> {
    let (world, mut h) = document(job.opening, pose, machine);
    let mut todo = vec![("Cut", job.kind)];
    if job.kind == OpType::Thread {
        todo.insert(0, ("Open", OpType::Bore)); // a thread mill does not cut at its centre
    }
    for (name, kind) in todo {
        let (mut p, tool) = params(kind, job.pick);
        if matches!(pose, Pose::Indexed(..)) {
            index(&mut p, pose)?;
        }
        run(&world, &mut h, pose, name, tool, source(&world, pose, job.pick), p)?;
    }
    cut(&world, pose, "Cut")
}

pub(crate) fn extent(c: &Cut) -> [f64; 6] {
    let mut e = [f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY];
    for p in &c.feeds {
        for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            (e[2 * k], e[2 * k + 1]) = (e[2 * k].min(v), e[2 * k + 1].max(v));
        }
    }
    e
}

/// Both cuts reach the same walls and the same floor. (Arcs become chords
/// under a tilt, so the moves are not compared one by one. The height where
/// the first feed starts is an entry choice, not a cut: it is not compared.)
pub(crate) fn same_cut(job: Job, want: &Cut, got: &Cut) -> Result<(), String> {
    let (w, g) = (extent(want), extent(got));
    let (w, g) = (&w[..5], &g[..5]);
    let same = w.iter().zip(g).all(|(w, g)| (w - g).abs() < 0.05);
    same.then_some(()).ok_or_else(|| format!("{job:?}: the upright cut spans {w:?}, this one {g:?}"))
}

/// A is turned by itself to A90, and no cutting move names A.
pub(crate) fn turns_to_a90(nc: &str) {
    assert!(nc.lines().any(|l| l == "G0 A90"), "the program indexes A:\n{nc}");
    let bad = nc.lines().find(|l| l.starts_with("G1") && l.contains('A'));
    assert!(bad.is_none(), "a cutting move turns A: {bad:?}");
}

/// The job at `pose` cuts as it does upright.
pub(crate) fn cuts_as_upright(job: Job, pose: Pose) -> Result<Cut, String> {
    let want = made(job, Pose::Upright, FOUR_AXIS).map_err(|e| format!("{job:?}, the upright reference: {e}"))?;
    let got = made(job, pose, FOUR_AXIS).map_err(|e| format!("{job:?} at {pose:?}: {e}"))?;
    same_cut(job, &want, &got).map(|()| got)
}

/// Runs `check` on each job, each on its own thread, and names every failure.
pub(crate) fn each(jobs: &[Job], check: impl Fn(Job) -> Result<(), String> + Sync) {
    let bad: Vec<String> = std::thread::scope(|s| {
        let runs: Vec<_> = jobs.iter().map(|&job| {
            let check = &check;
            s.spawn(move || check(job))
        }).collect();
        runs.into_iter().filter_map(|r| r.join().unwrap_or_else(|_| Err("a job panicked".into())).err()).collect()
    });
    assert!(bad.is_empty(), "{} of {} jobs:\n{}", bad.len(), jobs.len(), bad.join("\n"));
}
