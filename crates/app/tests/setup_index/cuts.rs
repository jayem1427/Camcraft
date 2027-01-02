//! What a setup angle cuts and posts.

use camcraft_app::commands::{EditOperationParams, GenerateOperation};
use camcraft_app::model;
use camcraft_app::operation::{Height, OpParams, OpType};
use camcraft_app::posting::sim_clause;

use super::jobs::*;
use super::support::*;

/// A setup turned by the rotary feeds where the same cut does on a part that
/// is modelled with the opening up, and its program turns the rotary.
fn same_as_upright(job: (OpType, Opening), rotary: Rotary, lean: f64) -> Result<(), String> {
    let want = made(job, Pose::Upright).map_err(|e| format!("the upright reference: {e}"))?;
    let got = made(job, Pose::Turned(rotary, lean))?;
    let word = format!("G0 {}{}", rotary.letter(), rotary.word(lean));
    if !got.nc.lines().any(|l| l == word) {
        return Err(format!("no {word} in\n{}", got.nc));
    }
    if got.nc.contains("M0\n") {
        return Err("the program stops for a re-clamp".into());
    }
    // Both ways, so neither cuts where the other does not. The last bits of
    // the turned mesh may split one straight feed in two: lines, not counts.
    let off = off(&want, &got).max(off(&got, &want));
    if off > 1e-3 {
        return Err(format!("a feed stands {off} mm off the upright one"));
    }
    Ok(())
}

#[test]
fn each_kind_cuts_at_90_degrees_as_upright() {
    each(&KINDS, |job| same_as_upright(job, Rotary::A, 90.0));
}

#[test]
fn a_drill_cuts_as_upright_on_each_way_to_state_a_rotary() {
    for lean in [90.0, -90.0] {
        each(&Rotary::ALL, |r| same_as_upright(KINDS[0], r, lean));
    }
}

#[test]
fn a_drill_keeps_its_canned_cycle_in_a_turned_setup() {
    let nc = made(KINDS[0], Pose::Turned(Rotary::A, 90.0)).expect("the drill").nc;
    let at = |w: &str| nc.lines().position(|l| l.starts_with(w)).unwrap_or_else(|| panic!("no {w}:\n{nc}"));
    assert!(at("G0 A90") < at("G73"), "{nc}");
    assert!(nc.lines().take(at("G0 A90")).any(|l| l.contains("G53") && l.contains('Z')), "Z goes up first:\n{nc}");
}

/// Two setups of one clamping: no stop between them, and each section states
/// its own angle - back to zero too.
#[test]
fn a_program_turns_the_rotary_and_does_not_stop() {
    for rotary in [Rotary::A, Rotary::B] {
        let (world, mut h) = document(Opening::Round, Pose::Turned(rotary, 90.0));
        make(&world, &mut h, "Setup1", "Top", OpType::Finish3D).expect("the top");
        make(&world, &mut h, "Setup2", "Hole", OpType::Drill).expect("the hole");
        let nc = cut(&world, "Hole").expect("the program").nc;
        let l = rotary.letter();
        let turns: Vec<&str> = nc.lines().filter(|b| b.starts_with(&format!("G0 {l}"))).collect();
        assert_eq!(turns, [format!("G0 {l}0"), format!("G0 {l}90")], "{nc}");
        assert!(!nc.lines().any(|b| b == "M0" || b == "M1"), "{nc}");
    }
}

/// The simulation cuts the turned part: a hole at the angle is clean, and
/// the same hole 2 mm too deep is a gouge - after a cut in the base setup
/// too, so the stock that the base leaves is carried round with the part.
#[test]
fn the_simulation_reads_the_part_at_the_angle() {
    each(&[(Rotary::A, 90.0), (Rotary::AReversed, -90.0), (Rotary::B, 30.0)], |(rotary, lean)| {
        let (world, mut h) = document(Opening::Round, Pose::Turned(rotary, lean));
        make(&world, &mut h, "Setup1", "Top", OpType::Finish3D)?;
        add(&world, &mut h, "Setup2", "Hole", OpType::Drill)?;
        let hole = model::find_by_name(&world, "Hole").ok_or("no hole")?;
        let mut judged = |deeper: f64| -> Result<Option<String>, String> {
            let mut p = model::operation_of(&world, &hole).ok_or("no operation")?.params;
            let OpParams::Drill { top_z, bottom_z, .. } = &mut p else { return Err("not a drill".into()) };
            // At an odd angle the stock stands over the face: start above it.
            (*top_z, *bottom_z) = (Height::fixed(24.0), Some(Height::fixed(FLOOR - deeper)));
            h.execute(&world, EditOperationParams::new(&world, "Hole", p).map_err(|e| e.to_string())?);
            h.execute(&world, GenerateOperation::new(&world, "Hole").map_err(|e| e.to_string())?);
            Ok(sim_clause(&world).problem)
        };
        if let Some(gouge) = judged(0.0)? {
            return Err(format!("the good hole: {gouge}"));
        }
        judged(2.0)?.map(|_| ()).ok_or_else(|| "no gouge for the deep hole".into())
    });
}

/// The zero of a turned setup is the one of its clamping: nobody touches it
/// off again, so metal that is gone there asks for no check.
#[test]
fn a_turned_setup_has_no_zero_to_check_on_the_stock_that_is_left() {
    use camcraft_app::geometry::{Aabb, Point3};
    use camcraft_app::setup_stock::{StockSource, effective};
    use camcraft_app::stock_corner::{Read, off_line};
    let (world, _) = document(Opening::Round, Pose::Turned(Rotary::A, 90.0));
    assert_eq!(effective(&world, "Setup2"), Some(StockSource::FromPrevious));
    let left = Read::Box(Aabb { min: Point3::new(0.2, -HALF, -HALF), max: Point3::new(HALF, HALF, HALF) });
    assert_eq!(off_line(&world, "Setup2", &left), None);
}
