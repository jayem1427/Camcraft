//! One kind's job: its parameters, its run and how two cuts compare. Our
//! own; no vendor material consulted.

use camcraft_app::cl::MoveKind;
use camcraft_app::commands::{CreateOperation, EditOperationParams, GenerateOperation, History, SetOperationSetup};
use camcraft_app::geometry::Point3;
use camcraft_app::operation::{self, Height, OpParams, OpType, SrcRef, seed_params};
use camcraft_app::{model, posting};
use flecs_ecs::prelude::World;

use super::support::*;

/// One kind's parameters: absolute heights along the tool, modest cuts.
pub(crate) fn params(kind: OpType) -> (OpParams, &'static str) {
    let mut p = seed_params(kind.ordinal());
    assert_eq!(p.kind(), kind);
    let (clear, back, top, floor) = (Height::fixed(40.0), Height::fixed(25.0), Height::fixed(HALF), Height::fixed(FLOOR));
    let tool = match &mut p {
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
            // Under the flat top face: a pass that lies on it cuts nothing, and
            // the last bits of the mesh choose where it turns round.
            (*clearance_z, *top_z, *bottom_z) = (clear, Height { offset: HALF - 0.5, ..top }, floor);
            "BN-0600"
        }
        other => panic!("not a kind of this file: {:?}", other.kind()),
    };
    (p, tool)
}

pub(crate) struct Cut {
    /// Each feed end, in the coordinates of the setup that cuts.
    pub(crate) feeds: Vec<Point3>,
    /// The line of each feed.
    pub(crate) lines: Vec<[Point3; 2]>,
    pub(crate) nc: String,
}

pub(crate) fn cut(world: &World, op: &str) -> Result<Cut, String> {
    let cached = model::toolpath_of(world, &model::find_by_name(world, op).expect("op")).ok_or("no path")?;
    if let Some(w) = cached.warnings.iter().find(|w| w.blocks_post()) {
        return Err(format!("unsafe path: {w:?}"));
    }
    let feeds: Vec<Point3> = cached.path.moves.iter().filter(|m| m.kind != MoveKind::Rapid).map(|m| m.to).collect();
    let moves = &cached.path.moves;
    let lines = moves.windows(2).filter(|w| w[1].kind != MoveKind::Rapid).map(|w| [w[0].to, w[1].to]).collect();
    if feeds.is_empty() {
        return Err("the path cuts nothing".into());
    }
    Ok(Cut { feeds, lines, nc: posting::post_setup_unwritten(world)?.program })
}

/// Makes the operation `op` in `setup` and its path.
pub(crate) fn make(world: &World, h: &mut History, setup: &str, op: &str, kind: OpType) -> Result<(), String> {
    add(world, h, setup, op, kind)?;
    h.execute(world, GenerateOperation::new(world, op).map_err(|e| format!("{op}: {e}"))?);
    Ok(())
}

pub(crate) fn add(world: &World, h: &mut History, setup: &str, op: &str, kind: OpType) -> Result<(), String> {
    let (p, tool) = params(kind);
    add_tool(world, h, tool);
    let src = SrcRef::Entity("part".into());
    let holes = matches!(p, OpParams::Drill { .. } | OpParams::Bore { .. } | OpParams::Thread { .. });
    h.execute(world, CreateOperation::new(world, op, tool, src.clone(), p.clone()).map_err(|e| e.to_string())?);
    if model::operation_of(world, &model::find_by_name(world, op).expect("op")).and_then(|o| o.setup).as_deref() != Some(setup) {
        h.execute(world, SetOperationSetup::new(world, op, Some(setup)).map_err(|e| e.to_string())?);
    }
    if holes {
        let found = operation::detect_holes(world, op, &p, Some(setup), &src)?;
        h.execute(world, EditOperationParams::new(world, op, found.params).map_err(|e| e.to_string())?);
    }
    Ok(())
}

/// The five kinds that carry no tilt of their own.
pub(crate) const KINDS: [(OpType, Opening); 5] = [
    (OpType::Drill, Opening::Round),
    (OpType::Bore, Opening::Round),
    (OpType::Thread, Opening::Round),
    (OpType::Pocket3D, Opening::Square),
    (OpType::Finish3D, Opening::Square),
];

pub(crate) fn made((kind, opening): (OpType, Opening), pose: Pose) -> Result<Cut, String> {
    let (world, mut h) = document(opening, pose);
    if kind == OpType::Thread {
        make(&world, &mut h, cuts_in(pose), "Open", OpType::Bore)?; // a thread mill does not cut at its centre
    }
    make(&world, &mut h, cuts_in(pose), "Cut", kind)?;
    cut(&world, "Cut")
}

/// How far the feed ends of `a` stand from the feeds of `b`, mm.
pub(crate) fn off(a: &Cut, b: &Cut) -> f64 {
    let to_line = |p: Point3, [from, to]: [Point3; 2]| {
        let (d, v) = (to - from, p - from);
        let t = if d.dot(d) > 0.0 { (v.dot(d) / d.dot(d)).clamp(0.0, 1.0) } else { 0.0 };
        let r = v - Point3::new(d.x * t, d.y * t, d.z * t);
        r.dot(r).sqrt()
    };
    a.feeds.iter().map(|&p| b.lines.iter().map(|&l| to_line(p, l)).fold(f64::MAX, f64::min)).fold(0.0, f64::max)
}

/// Runs `check` on each job, each on its own thread, and names every failure.
pub(crate) fn each<J: Copy + Sync + Send + std::fmt::Debug>(jobs: &[J], check: impl Fn(J) -> Result<(), String> + Sync) {
    let bad: Vec<String> = std::thread::scope(|s| {
        let runs: Vec<_> = jobs
            .iter()
            .map(|&job| {
                let check = &check;
                s.spawn(move || check(job).map_err(|e| format!("{job:?}: {e}")))
            })
            .collect();
        runs.into_iter().filter_map(|r| r.join().unwrap_or_else(|_| Err("a job panicked".into())).err()).collect()
    });
    assert!(bad.is_empty(), "{} of {} jobs:\n{}", bad.len(), jobs.len(), bad.join("\n"));
}
