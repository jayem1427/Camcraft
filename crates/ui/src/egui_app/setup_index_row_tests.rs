//! The setup page's rotary angle: shown only with a machine that has one
//! rotary under the part, one undo step for each change, and a refusal that
//! changes nothing.
//! Provenance: our own page law; no vendor material consulted.

use camcraft_app::commands::{ImportModel, LoadMachine};
use camcraft_app::geometry::{Point3, cube};
use camcraft_app::{setup, setup_index};
use egui::Vec2;
use egui_kittest::kittest::Queryable;

use super::setup_index_row::{CLEAR, TURN, field_name};
use crate::egui_app::test_harness::Harness;
use crate::state::{CommandKind, State};

fn run(state: &mut State, k: CommandKind) {
    state.pending.push_back(k);
    state.drain_actions();
}

fn two_setups(machine: &str) -> State {
    let mut state = State::new();
    let part = ImportModel::from_mesh("part", cube(Point3::new(-20.0, -10.0, -5.0), Point3::new(20.0, 10.0, 5.0)));
    state.history.execute(&state.world, part);
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/machines").join(machine);
    let mount = LoadMachine::from_file(&state.world, &file).expect("the shipped machine");
    state.history.execute(&state.world, mount);
    run(&mut state, CommandKind::CreateSetup { name: None, datum_from: None });
    run(&mut state, CommandKind::CreateSetup { name: None, datum_from: Some("Setup1".into()) });
    state
}

fn frame(ui: &mut egui::Ui, st: &mut State) {
    st.drain_actions();
    for name in ["Setup1", "Setup2"] {
        super::setup_index_row::row(ui, st, name);
    }
}

fn harness(state: State) -> Harness<'static, State> {
    let mut h = Harness::builder().with_size(Vec2::new(700.0, 300.0)).build_ui_state(frame, state);
    h.run();
    h
}

fn stated(state: &State) -> Option<(String, f64)> {
    setup_index::of(&state.world, Some("Setup2")).map(|t| (t.rotary, t.angle_deg))
}

#[test]
fn the_row_turns_the_setup_and_clears_it() {
    let mut h = harness(two_setups("linuxcnc-4axis.mch"));
    assert!(h.state().pending.is_empty(), "drawing the row queues nothing");
    assert_eq!(h.query_all_by_label(TURN).count(), 1, "the first setup shares no clamping");
    assert!(h.query_by_label(CLEAR).is_none());
    let field = field_name("A");
    h.get_by_label(&field).click();
    h.run();
    h.get_by_label(&field).type_text("90");
    h.run();
    h.get_by_label(TURN).click();
    h.run();
    assert_eq!(stated(h.state()), Some(("A".into(), 90.0)), "{}", h.state().status);
    assert_eq!(h.state().status, "Setup2: clamped as Setup1, A at 90\u{b0}");
    h.get_by_label(CLEAR).click();
    h.run();
    assert_eq!(stated(h.state()), None);
    run(h.state_mut(), CommandKind::Undo);
    assert_eq!(stated(h.state()), Some(("A".into(), 90.0)));
    run(h.state_mut(), CommandKind::Undo);
    assert_eq!(stated(h.state()), None);
    assert_eq!(setup::def_of(&h.state().world, "Setup2").expect("the setup").part_alignment, None);
}

#[test]
fn a_mill_with_no_lone_rotary_has_no_row() {
    let h = harness(two_setups("linuxcnc-3axis.mch"));
    assert!(h.query_by_label(TURN).is_none());
}

#[test]
fn a_refused_angle_changes_nothing() {
    let mut state = two_setups("linuxcnc-4axis.mch");
    run(&mut state, CommandKind::SetupIndex { setup: "Setup2".into(), turn: Some(("Setup1".into(), "A".into(), 9000.0)) });
    assert!(state.status.contains("rotary angle not changed") && state.status.contains("outside the travel"), "{}", state.status);
    assert_eq!(stated(&state), None);
}
