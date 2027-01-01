//! The other angles on a hole operation's page: offered with a rotary only,
//! one undo step for a click, and a line that names its first operation.
//! Provenance: our own page law; no vendor material consulted.

use camcraft_app::commands::{CreateOperation, ImportModel, LoadMachine};
use camcraft_app::geometry::{Mesh, Point3, Triangle};
use camcraft_app::hole_angles;
use camcraft_app::operation::{OpParams, OpType, SrcRef, detect_holes, seed_params};
use egui::Vec2;
use egui_kittest::kittest::Queryable;

use super::hole_angles_row::{AGAIN, DRILL, TAKE_OUT, row};
use super::op_tabs::SEC_GEO;
use crate::egui_app::test_harness::Harness;
use crate::state::{CommandKind, State};

fn run(state: &mut State, k: CommandKind) {
    state.pending.push_back(k);
    state.drain_actions();
}

/// A 30 mm cube with a blind hole, 6 mm wide, in its top and its -Y side.
fn cube() -> Mesh {
    const N: usize = 48;
    let mut t = Vec::new();
    for side in 0..4 {
        // Quarter turns about X take the top to each side.
        let at = |x: f64, w: f64, z: f64| match side {
            0 => Point3::new(x, w, z),
            1 => Point3::new(x, -z, w),
            2 => Point3::new(x, -w, -z),
            _ => Point3::new(x, z, -w),
        };
        let c = [(15.0, 15.0), (-15.0, 15.0), (-15.0, -15.0), (15.0, -15.0)].map(|(x, w)| at(x, w, 15.0));
        for (x, flip) in [(15.0, true), (-15.0, false)] {
            let (a, p, q) = (at(x, 0.0, 0.0), at(x, 15.0, 15.0), at(x, -15.0, 15.0));
            t.push(if flip { Triangle::new(a, q, p) } else { Triangle::new(a, p, q) });
        }
        if side > 1 {
            t.extend([Triangle::new(c[0], c[1], c[2]), Triangle::new(c[0], c[2], c[3])]);
            continue;
        }
        let ring = |i: usize, z: f64| {
            let a = std::f64::consts::TAU * (i % N) as f64 / N as f64;
            at(3.0 * a.cos(), 3.0 * a.sin(), z)
        };
        for i in 0..N {
            let (a, b, e, f) = (ring(i, 15.0), ring(i + 1, 15.0), ring(i, 7.0), ring(i + 1, 7.0));
            t.extend([Triangle::new(a, c[i * 4 / N], b), Triangle::new(a, b, f), Triangle::new(a, f, e), Triangle::new(at(0.0, 0.0, 7.0), e, f)]);
        }
        for q in 0..4 {
            t.push(Triangle::new(ring((q + 1) * N / 4, 15.0), c[q], c[(q + 1) % 4]));
        }
    }
    Mesh::from_facets(t)
}

fn job(machine: &str) -> State {
    let mut state = State::new();
    state.history.execute(&state.world, ImportModel::from_mesh("part", cube()));
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/machines").join(machine);
    let mount = LoadMachine::from_file(&state.world, &file).expect("the shipped machine");
    state.history.execute(&state.world, mount);
    run(&mut state, CommandKind::CreateSetup { name: None, datum_from: None });
    let drill = camcraft_app::tools::catalog().into_iter().find(|(n, _)| *n == "DR-0600").map(|(_, t)| t).expect("a drill");
    let add = camcraft_app::commands::AddTool::new(&state.world, "D6", drill).expect("tool");
    state.history.execute(&state.world, add);
    let (src, p) = (SrcRef::Entity("part".into()), seed_params(OpType::Drill.ordinal()));
    let p: OpParams = detect_holes(&state.world, "Cross", &p, Some("Setup1"), &src).expect("holes").params;
    let made = CreateOperation::new(&state.world, "Cross", "D6", src, p).expect("the operation");
    state.history.execute(&state.world, made);
    state.op_ui.params = camcraft_app::model::operation_of(&state.world, &camcraft_app::model::find_by_name(&state.world, "Cross").expect("op")).expect("op").params;
    state
}

fn harness(state: State, name: &'static str) -> Harness<'static, State> {
    let mut h = Harness::builder().with_size(Vec2::new(500.0, 300.0)).build_ui_state(
        move |ui: &mut egui::Ui, st: &mut State| {
            st.drain_actions();
            row(ui, st, SEC_GEO, name);
        },
        state,
    );
    h.run();
    h
}

#[test]
fn one_click_drills_the_other_angle_and_one_takes_it_out() {
    let mut h = harness(job("linuxcnc-4axis.mch"), "Cross");
    h.get_by_label(DRILL).click();
    h.run();
    assert_eq!(hole_angles::describe(&h.state().world, "Cross"), "A90 (1)", "{}", h.state().status);
    assert_eq!(h.state().status, "Cross also drills A90 (1)");
    assert!(h.query_by_label(AGAIN).is_some() && h.query_by_label(DRILL).is_none());
    h.get_by_label(TAKE_OUT).click();
    h.run();
    assert!(hole_angles::lines_of(&h.state().world, "Cross").is_empty());
    run(h.state_mut(), CommandKind::Undo);
    assert_eq!(hole_angles::lines_of(&h.state().world, "Cross").len(), 1);
    run(h.state_mut(), CommandKind::Undo);
    assert!(hole_angles::lines_of(&h.state().world, "Cross").is_empty());
}

#[test]
fn a_line_names_its_first_operation_and_a_mill_with_no_rotary_offers_nothing() {
    let mut state = job("linuxcnc-4axis.mch");
    run(&mut state, CommandKind::DrillAngles { name: "Cross".into(), clear: false });
    let line: &'static str = hole_angles::lines_of(&state.world, "Cross")[0].0.clone().leak();
    let h = harness(state, line);
    assert!(h.query_by_label_contains("those of Cross").is_some());
    assert!(h.query_by_label(DRILL).is_none());
    let h = harness(job("linuxcnc-3axis.mch"), "Cross");
    assert!(h.query_by_label(DRILL).is_none());
}
