//! #7377: a 2D Adaptive whose plan falls back to Offset rings cuts a full-width slot, and only an
//! advisory warning says so. The law here does not choose the repair: a path that cuts with
//! stock on both flanks must hold the post.
//!
//! The job is a closed pocket round an island. The T pocket of the issue falls back only where its
//! star cell is not found (#7376); a pocket round an island falls back with no switch.
//! Gate map: covers sim::verify::warning, app::posting.
//! Provenance: our own geometry; no vendor material.

mod area_support;
mod common;

use area_support::*;
use common::solid_part::{cap, rect, walls};
use camcraft_app::commands::GenerateOperation;
use camcraft_app::geometry::{Mesh, Triangle};

/// The whole post with nothing written: `Err` is a refusal.
fn post(w: &World) -> Result<(), String> {
    camcraft_app::posting::post_setup_unwritten(w).map(|_| ())
}

const DIAMETER: f64 = 10.0;
const TOP: f64 = 10.0;
const FLOOR: f64 = 5.0;
/// Half the sides of the block, the pocket and the island.
const BLOCK: f64 = 65.0;
const POCKET: f64 = 55.0;
const ISLAND: f64 = 25.0;

fn square(half: f64) -> Vec<(f64, f64)> {
    rect(-half, -half, half, half)
}

fn part() -> Mesh {
    let (block, pocket, island) = (square(BLOCK), square(POCKET), square(ISLAND));
    let mut f: Vec<Triangle> = Vec::new();
    cap(&block, None, 0.0, false, &mut f);
    walls(&block, 0.0, TOP, true, &mut f);
    cap(&block, Some(&pocket), TOP, true, &mut f);
    walls(&pocket, FLOOR, TOP, false, &mut f);
    cap(&pocket, Some(&island), FLOOR, true, &mut f);
    walls(&island, FLOOR, TOP, true, &mut f);
    cap(&island, None, TOP, true, &mut f);
    Mesh::from_facets(f)
}

/// The job: one Adaptive, `A`, at 20 % load in the pocket.
fn adaptive() -> World {
    let world = new_world();
    let mut h = History::default();
    h.execute(&world, ImportModel::from_mesh("part", part()));
    h.execute(&world, SetStock::new(&world, StockShape::Box { dx: 2.0 * BLOCK, dy: 2.0 * BLOCK, dz: TOP }, Location::default()).expect("stock"));
    let tool = catalog().into_iter().find(|(n, _)| *n == TOOL).map(|(_, t)| t).expect("catalog");
    assert_eq!(tool.diameter, DIAMETER);
    h.execute(&world, AddTool::new(&world, TOOL, tool).expect("tool"));
    let mut p = operation::retype_params(&pocket(TOP, FLOOR), OpType::Adaptive2D.ordinal());
    let OpParams::Adaptive2D { optimal_load, entry, helix_radius, .. } = &mut p else { panic!("adaptive") };
    (*optimal_load, *entry, *helix_radius) = (0.2, Entry3D::Helix, 3.0);
    let src = sel("part", top_face(&world, "part", FLOOR));
    h.execute(&world, CreateOperation::new(&world, "A", TOOL, src, p).expect("create"));
    h.execute(&world, GenerateOperation::new(&world, "A").expect("generate"));
    world
}

/// The longest run of straight feed at the floor with stock on both flanks, 0.9 of the radius to
/// each side, in mm. The grid is the pocket less the island: a flank over a wall is not stock.
fn longest_slot(moves: &[camcraft_app::cl::Move]) -> f64 {
    const H: f64 = 0.25;
    let r = DIAMETER * 0.5;
    let n = (2.0 * POCKET / H) as i64;
    let middle = |i: i64| (i as f64 + 0.5) * H - POCKET;
    let mut stock: Vec<bool> = (0..n * n).map(|k| middle(k % n).abs() > ISLAND || middle(k / n).abs() > ISLAND).collect();
    let cell = |x: f64, y: f64| {
        let (i, j) = (((x + POCKET) / H).floor() as i64, ((y + POCKET) / H).floor() as i64);
        ((0..n).contains(&i) && (0..n).contains(&j)).then_some((j * n + i) as usize)
    };
    let k = (r / H).ceil() as i64;
    let low = |z: f64| z < FLOOR + 0.1;
    let (mut run, mut longest) = (0.0_f64, 0.0_f64);
    for m in moves.iter().filter(|m| m.kind != MoveKind::Rapid && low(m.to.z)) {
        let (dx, dy) = (m.to.x - m.from.x, m.to.y - m.from.y);
        let len = dx.hypot(dy);
        let steps = (len / H).ceil().max(1.0) as usize;
        let along: Vec<(f64, f64)> = (1..=steps).map(|s| s as f64 / steps as f64).map(|f| (m.from.x + dx * f, m.from.y + dy * f)).collect();
        // The flanks are read as the move starts: its own first half clears them for the second.
        // An arc is read along its chord, only to clear the stock, and never counts as a slot.
        let straight = m.arc.is_none() && len > H && low(m.from.z);
        for &(x, y) in &along {
            let slot = straight && {
                let (ux, uy) = (-dy / len * 0.9 * r, dx / len * 0.9 * r);
                [(x + ux, y + uy), (x - ux, y - uy)].iter().all(|q| cell(q.0, q.1).is_some_and(|c| stock[c]))
            };
            run = if slot { run + len / steps as f64 } else { 0.0 };
            longest = longest.max(run);
        }
        for &(x, y) in &along {
            for (i, j) in (-k..=k).flat_map(|i| (-k..=k).map(move |j| (i as f64 * H, j as f64 * H))) {
                if i.hypot(j) <= r && let Some(c) = cell(x + i, y + j) {
                    stock[c] = false;
                }
            }
        }
    }
    longest
}

#[test]
fn an_adaptive_that_cuts_a_full_width_slot_holds_the_post() {
    let w = adaptive();
    let t = model::toolpath_of(&w, &model::find_by_name(&w, "A").expect("op")).expect("path");
    let slot = longest_slot(&t.path.moves);
    let posted = post(&w);
    assert!(
        slot < DIAMETER || posted.is_err(),
        "{slot:.1} mm of full-width slot at 20 % load, and the program posts. Warnings: {:?}", t.warnings
    );
}
