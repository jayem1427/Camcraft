//! What a setup angle refuses, by name, and how the document keeps it.

use camcraft_app::commands::{
    Command, CommandError, GenerateOperation, History, ImportModel, LoadMachine, SetSetupIndex, SetSetupMachine, SetSetupPost,
    SetSetupRelative, SetSetupWorkOffset, SetSetupWcsFromPivot, SetWcsOrigin, TagFixture, TurnFixture,
};
use camcraft_app::geometry::{Mesh, Point3, Triangle};
use camcraft_app::operation::OpType;
use camcraft_app::post_source::PostRef;
use camcraft_app::schema::{Location, SetupDef};
use camcraft_app::{model, operation, project, setup, setup_align, world::new_world};
use flecs_ecs::prelude::*;

use super::jobs::*;
use super::support::*;

const TURNED: Pose = Pose::Turned(Rotary::A, 90.0);

fn why<T>(r: Result<T, CommandError>) -> String {
    r.err().expect("refused").to_string()
}

fn def(world: &World, name: &str) -> SetupDef {
    setup::def_of(world, name).expect("the setup")
}

/// Posts the drilled hole of Setup2 after `change`, and gives the refusal.
fn held_after(change: impl Fn(&World, &mut History)) -> String {
    let (world, mut h) = document(Opening::Round, TURNED);
    make(&world, &mut h, "Setup2", "Hole", OpType::Drill).expect("the hole");
    cut(&world, "Hole").expect("it posts before the change");
    change(&world, &mut h);
    match GenerateOperation::new(&world, "Hole") {
        Err(e) => e.to_string(),
        Ok(g) => {
            h.execute(&world, g);
            cut(&world, "Hole").err().expect("the program is held")
        }
    }
}

#[test]
fn a_bad_angle_is_refused_at_the_door() {
    let (world, mut h) = document(Opening::Round, TURNED);
    let new = |name: &str, base: &str, letter: &str, deg: f64| why(SetSetupIndex::new(&world, name, base, letter, deg));
    assert!(new("Setup2", "Setup2", "A", 90.0).contains("its own clamping"));
    assert!(new("Setup1", "Setup2", "A", 90.0).contains("turned by a rotary itself"));
    assert!(new("Setup2", "Setup1", "B", 90.0).contains("states no rotary B"));
    assert!(new("Setup2", "Setup1", "A", f64::NAN).contains("not an angle"));
    assert!(new("Setup2", "Setup1", "A", 3601.0).contains("outside the travel"));
    assert!(new("Setup2", "Setup1", "A", 90.0).contains("already stands"));
    assert!(matches!(SetSetupIndex::new(&world, "Setup9", "Setup1", "A", 1.0), Err(CommandError::NotFound(_))));
    assert!(why(SetSetupIndex::clear(&world, "Setup1")).contains("states no rotary angle"));
    // No other door turns the part while the angle states where it is.
    assert!(why(SetSetupRelative::link(&world, "Setup2", "Setup1", [0.0; 3])).contains("clear the angle first"));
    assert!(why(SetSetupRelative::unlink(&world, "Setup2")).contains("clear the angle first"));
    run(&world, &mut h, camcraft_app::commands::CreateSetup::new(&world, None, Some("Setup1")).expect("a third"));
    assert!(SetSetupIndex::new(&world, "Setup3", "Setup1", "A", 180.0).is_ok(), "a second side of one clamping");
    assert!(why(SetSetupIndex::new(&world, "Setup1", "Setup3", "A", 45.0)).contains("clamps the part for 'Setup2'"));
}

/// A document that moved on after the angle was stated is refused: the
/// angle word and the cut part may not disagree.
#[test]
fn a_change_under_a_turned_setup_holds_the_program() {
    let moved = Location { pos: Point3::new(0.0, 3.0, 0.0), ..Default::default() };
    for side in ["Setup1", "Setup2"] {
        let said = held_after(|w, h| run(w, h, SetWcsOrigin::for_setup(w, Some(side), moved).expect("the origin moves")));
        assert!(said.contains("different WCS origins"), "{side}: {said}");
    }
    let said = held_after(|w, h| run(w, h, SetSetupWorkOffset::new(w, "Setup2", Some(3)).expect("G56")));
    assert!(said.contains("different work offsets"), "{said}");
    let said = held_after(|w, h| {
        let file = Rotary::AReversed.machine(3600.0);
        run(w, h, LoadMachine::from_file(w, &file).expect("the other machine"));
        std::fs::remove_file(file).expect("the copy goes");
    });
    assert!(said.contains("does not sit at that angle any more"), "a reversed rotary: {said}");
    let said = held_after(|w, h| {
        let file = Rotary::A.machine(60.0);
        run(w, h, LoadMachine::from_file(w, &file).expect("the other machine"));
        std::fs::remove_file(file).expect("the copy goes");
    });
    assert!(said.contains("outside the travel"), "{said}");
    let said = held_after(|w, h| {
        let file = Rotary::A.machine(3600.0);
        run(w, h, SetSetupMachine::from_file(w, "Setup2", &file).expect("its own machine"));
        std::fs::remove_file(file).expect("the copy goes");
    });
    assert!(said.contains("different machines"), "{said}");
    for side in ["Setup1", "Setup2"] {
        let off = Some([0.0, 4.0, 0.0]);
        let said = held_after(|w, h| run(w, h, SetSetupWcsFromPivot::new(w, side, off).expect("off the line")));
        assert!(said.contains("different WCS origins from the rotary pivot"), "{side}: {said}");
    }
    let said = held_after(|w, h| {
        for side in ["Setup1", "Setup2"] {
            run(w, h, SetSetupWcsFromPivot::new(w, side, Some([0.0, 4.0, 0.0])).expect("off the line"));
        }
    });
    assert!(said.contains("4.000 mm from the line of A"), "{said}");
}

/// A block `size` times the part, `dx` along X, as a fixture of `side`.
fn clamp(world: &World, h: &mut History, name: &str, side: &str, dx: f64, size: f64) {
    let at = |p: Point3| Point3::new(size * p.x + dx, size * p.y, size * p.z);
    let far = cube_with(Opening::Round).into_iter().map(|t| Triangle::new(at(t.a), at(t.b), at(t.c))).collect();
    run(world, h, ImportModel::from_mesh(name, Mesh::from_facets(far)));
    run(world, h, TagFixture::new(world, name, Some(side)).expect("a fixture"));
}

/// Each fixture, not only the first: a clamp that is not in the turned
/// setup is steel that no check sees.
#[test]
fn each_fixture_of_the_clamping_must_stand_in_the_turned_setup() {
    let both = |w: &World, h: &mut History| {
        clamp(w, h, "left", "Setup1", -40.0, 1.0);
        clamp(w, h, "right", "Setup1", 40.0, 1.0);
    };
    let said = held_after(both);
    assert!(said.contains("'Setup2' has no copy of 'left', 'right'"), "{said}");
    let said = held_after(|w, h| {
        both(w, h);
        clamp(w, h, "left2", "Setup2", -40.0, 1.0);
    });
    assert!(said.contains("has no copy of 'right'"), "one of two equal clamps: {said}");
    let said = held_after(|w, h| {
        both(w, h);
        clamp(w, h, "left2", "Setup2", -40.0, 1.0);
        clamp(w, h, "other", "Setup2", 40.0, 0.9);
    });
    assert!(said.contains("has no copy of 'right'"), "a clamp of another size: {said}");

    // Both there, one turned with the part: the program posts.
    let (world, mut h) = document(Opening::Round, TURNED);
    make(&world, &mut h, "Setup2", "Hole", OpType::Drill).expect("the hole");
    both(&world, &mut h);
    clamp(&world, &mut h, "left2", "Setup2", -40.0, 1.0);
    clamp(&world, &mut h, "right2", "Setup2", 40.0, 1.0);
    run(&world, &mut h, TurnFixture::new(&world, "right2", 0, -90.0).expect("the turn"));
    h.execute(&world, GenerateOperation::new(&world, "Hole").expect("a path"));
    cut(&world, "Hole").expect("it posts with both clamps");
}

/// A post that does not read the angle would cut the turned part at zero.
#[test]
fn a_post_that_does_not_read_the_angle_is_refused() {
    let said = held_after(|w, h| {
        for side in ["Setup1", "Setup2"] {
            run(w, h, SetSetupPost::new(w, side, Some(PostRef::Named("grblHAL".into()))).expect("a post"));
        }
    });
    assert!(said.contains("does not declare setupIndex"), "{said}");
}

#[test]
fn an_operation_with_its_own_tilt_is_refused_in_a_turned_setup() {
    let (world, mut h) = document(Opening::Square, TURNED);
    make(&world, &mut h, "Setup2", "Open", OpType::Pocket3D).expect("the pocket");
    let mut p = operation::seed_params(OpType::Pocket.ordinal());
    *p.tilt_slot().expect("a 2D pocket carries a tilt") =
        Some(operation::Tilt { basis_version: 1, a_deg: 30.0, b_deg: 0.0, origin: [0.0; 3] });
    let src = operation::SrcRef::Entity("part".into());
    let made = camcraft_app::commands::CreateOperation::new(&world, "Lean", MILL, src, p).expect("the operation");
    h.execute(&world, made);
    assert!(why(GenerateOperation::new(&world, "Lean")).contains("tilted plane is not supported yet"));
}

/// Undo takes the angle, the turn and the link away together.
#[test]
fn an_angle_is_one_undo_step() {
    let (world, mut h) = document(Opening::Round, TURNED);
    let turned = def(&world, "Setup2");
    assert_eq!(turned.relative_to.as_deref(), Some("Setup1"));
    assert_eq!((turned.index[0].rotary.as_str(), turned.index[0].angle_deg), ("A", 90.0));
    assert_eq!(turned.wcs_from_pivot, Some([0.0; 3]));
    h.undo(&world);
    let plain = def(&world, "Setup2");
    assert!(plain.index.is_empty() && plain.part_alignment.is_none() && plain.relative_to.is_none());
    h.redo(&world);
    assert_eq!(def(&world, "Setup2"), turned);
    // Cleared, the part stays where it is, and the program stops for a hand.
    let clear = SetSetupIndex::clear(&world, "Setup2").expect("clear");
    clear.apply(&world);
    assert!(def(&world, "Setup2").index.is_empty());
    assert_eq!(setup_align::stored(&world, "Setup2"), turned.part_alignment);
    clear.invert(&world);
    assert_eq!(def(&world, "Setup2"), turned);
}

/// The file keeps the angle, and an older version refuses the file: it would
/// post the turned setup at zero.
#[test]
fn a_project_file_keeps_the_angle() {
    let (world, mut h) = document(Opening::Round, TURNED);
    make(&world, &mut h, "Setup2", "Hole", OpType::Drill).expect("the hole");
    let nc = cut(&world, "Hole").expect("the program").nc;
    let path = std::env::temp_dir().join(format!("camcraft_setup_index_{}.camcraft", std::process::id()));
    project::save(&world, &path).expect("save");
    let text = std::fs::read_to_string(&path).expect("the file");
    let version = |t: &str| serde_json::from_str::<serde_json::Value>(t).expect("json")["version"].as_u64();
    assert_eq!(version(&text), Some(119));
    let back = new_world();
    project::load(&back, &path).expect("load");
    assert_eq!(def(&back, "Setup2"), def(&world, "Setup2"));
    let mut again = History::default();
    again.execute(&back, GenerateOperation::new(&back, "Hole").expect("generate"));
    let cuts = |t: &str| t.lines().filter(|l| !l.starts_with('(')).map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(cuts(&cut(&back, "Hole").expect("the loaded program").nc), cuts(&nc));

    // A file that states no angle has no reason for the step.
    run(&world, &mut h, SetSetupIndex::clear(&world, "Setup2").expect("clear"));
    project::save(&world, &path).expect("save");
    assert!(version(&std::fs::read_to_string(&path).expect("the file")) < Some(119));
    // A broken angle does not land.
    let bad = text.replacen("\"angle_deg\": 90.0", "\"angle_deg\": 1e9", 1);
    assert_ne!(bad, text);
    std::fs::write(&path, bad).expect("write");
    assert!(project::load(&new_world(), &path).map(|_| ()).expect_err("refused").to_string().contains("not an angle"));
    std::fs::remove_file(path).expect("clean up");
    assert!(model::find_by_name(&back, "Hole").is_some());
}
