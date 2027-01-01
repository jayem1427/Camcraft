//! The stock of each setup of a job with many angles goes on from the setup before it: each operation is cut one
//! time, and not one time for each setup after it. The stock is the same one as from the raw block.
//! Provenance: our own fixtures.

use super::*;

use camcraft_app::held_stock::{ALL, clear, swept};

const LATER: [&str; 4] = ["Setup2", "Setup3", "Setup4", "Setup5"];

/// Five setups with a cut in each of the first four.
fn many() -> (World, History) {
    let (world, mut h) = job(false, Some(AlignPreset::FlipX));
    op(&world, &mut h, "Cut2", part(), contour(27.0, 15.0));
    for (n, before, turn) in [(3, "Setup2", AlignPreset::AsModelled), (4, "Setup3", AlignPreset::FlipY), (5, "Setup4", AlignPreset::TurnZ90)] {
        let name = format!("Setup{n}");
        h.execute(&world, CreateSetup::new(&world, Some(&name), Some(before)).expect("setup"));
        h.execute(&world, AlignPartToSetup::preset(&world, &name, turn).expect("turn"));
        activate(&world, &mut h, &name);
        if n < 5 {
            op(&world, &mut h, &format!("Cut{n}"), part(), contour(27.0, 27.0 - f64::from(n)));
        }
    }
    (world, h)
}

/// The paths of what is not up to date, as the window makes them after an edit.
fn again(world: &World, h: &mut History) {
    for name in ["Top", "Cut2", "Cut3", "Cut4"] {
        h.execute(world, GenerateOperation::new(world, name).expect(name));
    }
}

/// The material of each column of the stock that `setup` takes over, its box and its words.
fn stock(world: &World, setup: &str) -> String {
    let held = held_stock::rough(world, Some(setup)).expect(setup).expect("taken over");
    let plan = held_stock::Plan::of(&Location::default()).expect("plan");
    let tops: Vec<_> = (-34..34).map(|x| held.heights(&plan, ((f64::from(x), f64::from(x) + 1.0), ALL))).collect();
    format!("{:?} {} {} {:?} {tops:?}", held.whole(), held.words(), held.pieces, held.lows((ALL, ALL)))
}

/// Each stock as the kept ones bring it, against the one that is cut from the raw block. The count is of the kept ones.
fn same_as_from_the_raw_block(world: &World, what: &str) -> u64 {
    let before = swept();
    let kept = LATER.map(|s| stock(world, s));
    let cut = swept() - before;
    for (setup, kept) in LATER.iter().zip(kept) {
        clear();
        assert!(kept == stock(world, setup), "{what}: {setup} is not the stock that the cuts from the raw block leave");
    }
    // Fill it again, in order.
    clear();
    LATER.map(|s| stock(world, s));
    cut
}

#[test]
fn each_operation_is_cut_one_time_for_all_the_setups_after_it() {
    let (world, mut h) = many();
    clear();
    assert_eq!(same_as_from_the_raw_block(&world, "first"), 4, "four operations, each cut once, not 1 + 2 + 3 + 4");
    assert_eq!(same_as_from_the_raw_block(&world, "again"), 0, "the same document cuts nothing");
    // An edit cuts again what comes after it, and no more.
    for (name, bottom, cut) in [("Cut4", 21.0, 1), ("Cut3", 20.0, 2), ("Cut2", 12.0, 3)] {
        h.execute(&world, EditOperationParams::new(&world, name, contour(27.0, bottom)).expect("edit"));
        again(&world, &mut h);
        assert_eq!(same_as_from_the_raw_block(&world, name), cut, "{name} changed");
    }
    // A setup that turns another way, and back.
    h.execute(&world, AlignPartToSetup::preset(&world, "Setup4", AlignPreset::FlipX).expect("turn"));
    again(&world, &mut h);
    assert_eq!(same_as_from_the_raw_block(&world, "turned"), 2, "the way into Setup4, and its cut");
}
