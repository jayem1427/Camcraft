//! A job grouped by tool comes back to an angle: what was cut there before
//! the other angles counts as if it was cut in the same setup.

use camcraft_app::commands::{CreateSetup, SetSetupIndex};
use camcraft_app::operation::OpType;

use super::jobs::*;
use super::support::*;

/// The hole is bored at A90, the part turns through `between`, and the thread
/// is cut at A90 in a setup of its own. Each turn of the stock makes it a
/// little thicker, so the turned stock alone shows this hole closed.
fn thread_after(between: &[f64], opened: bool) -> Result<Cut, String> {
    let (world, mut h) = document(Opening::Round, Pose::Turned(Rotary::A, 90.0));
    if opened {
        make(&world, &mut h, "Setup2", "Open", OpType::Bore)?;
    }
    let mut last = String::from("Setup2");
    for (i, &angle) in between.iter().chain(&[90.0]).enumerate() {
        last = format!("Setup{}", i + 3);
        run(&world, &mut h, CreateSetup::new(&world, None, Some("Setup1")).map_err(|e| e.to_string())?);
        run(&world, &mut h, SetSetupIndex::new(&world, &last, "Setup1", "A", angle).map_err(|e| e.to_string())?);
    }
    make(&world, &mut h, &last, "Cut", OpType::Thread)?;
    cut(&world, "Cut")
}

#[test]
fn a_hole_that_was_bored_at_this_angle_before_other_angles_is_open() {
    let want = made((OpType::Thread, Opening::Round), Pose::Turned(Rotary::A, 90.0)).expect("the thread in the setup of the bore");
    each(&[&[][..], &[-90.0][..], &[135.0, 180.0, -135.0, -45.0, 0.0, 45.0][..]], |between| {
        let got = thread_after(between, true)?;
        let off = off(&want, &got).max(off(&got, &want));
        if off < 1e-6 { Ok(()) } else { Err(format!("a feed stands {off} mm off")) }
    });
}

#[test]
fn a_hole_that_no_setup_opened_stays_refused() {
    let why = thread_after(&[-90.0], false).map(|_| ()).expect_err("no hole stands open");
    assert!(why.contains("is not drilled yet"), "{why}");
}
