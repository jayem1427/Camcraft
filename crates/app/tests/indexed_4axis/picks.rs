//! #5797: picked faces and edges under a tilt, one job for each kind
//! that reads them on its plane.

use camcraft_app::commands::{CreateOperation, EditOperationParams, GenerateOperation};
use camcraft_app::operation::{
    self, AreaControls, ChainSide, Height, HeightReference, OpParams, OpType, OpenBoundary, SrcRef, Tilt,
};
use camcraft_app::geo2d::{Point2, Region};
use camcraft_app::model;

use crate::jobs::*;
use crate::support::*;

const POCKET_FLOOR: Job = job(OpType::Pocket, Opening::Square, Pick::Floor);

pub(crate) const PICKED: [Job; 17] = [
    job(OpType::Face, Opening::Square, Pick::Top),
    job(OpType::Contour, Opening::Square, Pick::Rim),
    POCKET_FLOOR,
    job(OpType::Adaptive2D, Opening::Square, Pick::Floor),
    job(OpType::Offset2D, Opening::Square, Pick::Floor),
    // A floor open at both ends: the cutter passes the open edges.
    job(OpType::Pocket, Opening::Channel, Pick::Floor),
    // The two edges of a channel: the stock closes the band between them.
    job(OpType::Pocket, Opening::Channel, Pick::Rim),
    job(OpType::Slot, Opening::Channel, Pick::Floor),
    job(OpType::Slot, Opening::Channel, Pick::Rim),
    job(OpType::Contour, Opening::Channel, Pick::Rim),
    job(OpType::Chamfer2D, Opening::Square, Pick::Rim),
    job(OpType::Chamfer2D, Opening::Channel, Pick::Rim),
    job(OpType::Contour, Opening::Round, Pick::Wall),
    job(OpType::Circular, Opening::Round, Pick::Floor),
    job(OpType::Engrave, Opening::Square, Pick::Rim),
    job(OpType::Trace, Opening::Square, Pick::Rim),
    job(OpType::VCarve, Opening::Square, Pick::Rim),
];

#[test]
fn every_kind_cuts_its_picks_at_a90_as_upright() {
    each(&PICKED, |job| cuts_as_upright(job, A90).map(|c| turns_to_a90(&c.nc)));
}

/// Planes that are not square to the machine, and the other side of A.
#[test]
fn every_kind_cuts_its_picks_on_other_planes() {
    let poses = [Pose::Indexed(-90.0, 0.0), Pose::Indexed(35.0, 0.0), Pose::Indexed(40.0, 25.0)];
    each(&PICKED, |job| {
        let bad: Vec<String> = poses.iter().filter_map(|&pose| cuts_as_upright(job, pose).err()).collect();
        bad.is_empty().then_some(()).ok_or_else(|| bad.join("\n"))
    });
}

/// The region that the viewport draws on the plane is that of the upright
/// cut, at 90 degrees too. Its world shadow is that region cast down.
#[test]
fn the_preview_draws_the_picked_region_on_the_plane() {
    let drawn = |job: Job, pose: Pose| {
        let (world, mut h) = document(job.opening, pose, FOUR_AXIS);
        let (mut p, tool) = params(job.kind, job.pick);
        if pose != Pose::Upright {
            index(&mut p, pose).expect("the kind tilts");
        }
        add_tool(&world, &mut h, tool);
        h.execute(&world, CreateOperation::new(&world, "Cut", tool, source(&world, pose, job.pick), p).expect("create"));
        let op = model::find_by_name(&world, "Cut").and_then(|e| model::operation_of(&world, &e)).expect("op");
        let length = |run: &[Point2]| run.windows(2).map(|s| (s[1].x - s[0].x).hypot(s[1].y - s[0].y)).sum::<f64>();
        let runs: f64 = operation::chains_of(&world, &op).iter().map(|c| length(c)).sum();
        let area = |r: Option<Region>| r.map_or(0.0, |r| r.area().abs());
        [area(operation::plane_region_of(&world, &op)), runs, area(operation::region_of(&world, &op))]
    };
    each(&PICKED, |job| {
        let want = drawn(job, Pose::Upright);
        for (deg, cast) in [(35.0_f64, 35.0_f64.to_radians().cos()), (90.0, 0.0)] {
            let got = drawn(job, Pose::Indexed(deg, 0.0));
            let want = [want[0], want[1], want[0] * cast];
            if want[0] + want[1] < 1.0 || want.iter().zip(&got).any(|(w, g)| (w - g).abs() > 0.01 * want[0].max(1.0)) {
                return Err(format!("{job:?} at A{deg}: region, runs and shadow {got:?}, want {want:?}"));
            }
        }
        Ok(())
    });
}

/// The world shadow stands where the region does, whichever way the height
/// is stated: a number, the top of the part or the top of the picks.
#[test]
fn a_height_from_the_geometry_casts_the_same_shadow() {
    let pose = Pose::Indexed(35.0, 0.0);
    let shadow = |top: Height| {
        let (world, mut h) = document(Opening::Square, pose, FOUR_AXIS);
        let (mut p, tool) = params(OpType::Contour, Pick::Rim);
        index(&mut p, pose).expect("the kind tilts");
        if let OpParams::Contour { top_z, .. } = &mut p {
            *top_z = top;
        }
        add_tool(&world, &mut h, tool);
        h.execute(&world, CreateOperation::new(&world, "Cut", tool, source(&world, pose, Pick::Rim), p).expect("create"));
        let op = model::find_by_name(&world, "Cut").and_then(|e| model::operation_of(&world, &e)).expect("op");
        let (lo, hi) = operation::region_of(&world, &op).expect("a shadow").bounds().expect("bounds");
        [lo.x, lo.y, hi.x, hi.y]
    };
    let want = shadow(Height::fixed(HALF));
    for reference in [HeightReference::TopOfModel, HeightReference::TopOfSelection] {
        let got = shadow(Height::of(reference, 0.0));
        assert!(want.iter().zip(&got).all(|(w, g)| (w - g).abs() < 1e-4), "{reference:?}: {got:?}, want {want:?}");
    }
}

/// The other way to say it: the stock is the source, and the pocket floor is
/// picked as the operation's Boundary.
#[test]
fn a_boundary_pick_pockets_an_indexed_face() {
    let want = made(POCKET_FLOOR, Pose::Upright, FOUR_AXIS).expect("the upright reference");
    let (world, mut h) = document(Opening::Square, A90, FOUR_AXIS);
    let (mut p, tool) = params(OpType::Pocket, Pick::Floor);
    index(&mut p, A90).expect("a pocket tilts");
    if let OpParams::Pocket { bottom_z, .. } = &mut p {
        *bottom_z = Height::fixed(FLOOR); // no source pick to read a height from
    }
    add_tool(&world, &mut h, tool);
    h.execute(&world, CreateOperation::new(&world, "Cut", tool, SrcRef::Stock, p.clone()).expect("create"));
    let floor = face_at(&world, A90, FLOOR);
    let area = AreaControls {
        open: Some(OpenBoundary { picks: vec![floor], side: ChainSide::Inside }),
        ..Default::default()
    };
    h.execute(&world, EditOperationParams::with_area(&world, "Cut", p, area).expect("the boundary"));
    h.execute(&world, GenerateOperation::new(&world, "Cut").expect("generate"));
    let got = cut(&world, A90, "Cut").expect("the pocket is safe and posts");
    same_cut(POCKET_FLOOR, &want, &got).expect("the same cut");
    turns_to_a90(&got.nc);
}

/// The A90 pocket on its picked floor, with the plane anchored at `origin`
/// and every height read from the model and the pick, `over` mm too deep.
fn picked_pocket(origin: [f64; 3], over: f64) -> Result<Cut, String> {
    let (world, mut h) = document(Opening::Square, A90, FOUR_AXIS);
    let (mut p, tool) = params(OpType::Pocket, Pick::Floor);
    *p.tilt_slot().expect("a pocket tilts") = Some(Tilt { origin, ..tilt(A90) });
    if let OpParams::Pocket { clearance_z, retract_z, top_z, bottom_z, .. } = &mut p {
        let top = |up: f64| Height::of(HeightReference::TopOfModel, up);
        (*clearance_z, *retract_z, *top_z) = (top(25.0), Some(top(10.0)), top(0.0));
        *bottom_z = Height::of(HeightReference::BottomOfSelection, -over);
    }
    let src = source(&world, A90, Pick::Floor);
    run(&world, &mut h, A90, "Cut", tool, src, p)?;
    cut(&world, A90, "Cut")
}

/// The plane origin is the user's choice (the guide puts it on the face):
/// it must not move the cut.
#[test]
fn the_plane_origin_does_not_move_a_picked_pocket() {
    let want = made(POCKET_FLOOR, Pose::Upright, FOUR_AXIS).expect("the upright reference");
    for origin in [[0.0; 3], [4.0, -HALF, 3.0]] {
        let got = picked_pocket(origin, 0.0).unwrap_or_else(|e| panic!("origin {origin:?}: {e}"));
        same_cut(POCKET_FLOOR, &want, &got).expect("the same cut");
    }
}

/// The stock simulation does not judge a tilted program, so the operation
/// itself must keep out of the finished part. Upright, a Pocket set under
/// its floor is refused and a Contour stops at the floor; so at A90.
#[test]
fn a_cut_set_under_the_picked_floor_at_a90_stays_out_of_the_part() {
    let why = picked_pocket([0.0; 3], 1.0).err().unwrap_or_default();
    assert!(why.contains("below the selected pocket's floor"), "pocket 1 mm too deep: {why:?}");
    let (world, mut h) = document(Opening::Square, A90, FOUR_AXIS);
    let (mut p, tool) = params(OpType::Contour, Pick::Rim);
    index(&mut p, A90).expect("a contour tilts");
    if let OpParams::Contour { bottom_z, .. } = &mut p {
        *bottom_z = Height::fixed(FLOOR - 1.0);
    }
    let src = source(&world, A90, Pick::Rim);
    run(&world, &mut h, A90, "Cut", tool, src, p).expect("the contour generates");
    let low = extent(&cut(&world, A90, "Cut").expect("a safe contour"))[4];
    assert!(low >= FLOOR - 1e-6, "the contour cuts {} mm into the floor", FLOOR - low);
}
