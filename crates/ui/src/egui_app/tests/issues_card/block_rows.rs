//! #9357: an operation that comes in under the block of an earlier setup with no
//! operation has one row in Issues. The row is a note: it does not stop the post,
//! and it goes when the block goes. B16: so has a slope that no finishing pass cuts.
//! Gate map: covers ui::egui_app::issues_card (block_rows, rows).
//! Provenance: our own tests over our own UI; no HSMWorks material.

use camcraft_app::commands::{
    ActivateSetup, AddTool, CreateOperation, CreateSetup, GenerateOperation, ImportModel, SetStock,
};
use camcraft_app::geometry::{Point3, cube};
use camcraft_app::operation::{Height, OpParams, SrcRef};
use camcraft_app::schema::Location;
use camcraft_app::stock::StockShape;

use crate::egui_app::issues_card::rows::{self, Fix, IssueRow, Level};
use crate::state::State;

const TOOL: &str = "EM-1000-4FL";

fn face() -> OpParams {
    OpParams::Face {
        floor_stock: 0.0,
        holes: Default::default(),
        blend_turns: false,
        blend_radius: None,
        tilt: None,
        stepover: 6.0,
        clearance_z: Height::fixed(25.0),
        cut_z: Height::fixed(14.0),
        top_z: None,
        stepdown: None,
        feed: 1200.0,
        plunge_feed: 300.0,
        climb: true,
        picks: Default::default(),
    }
}

fn block(st: &mut State, side: f64, high: f64) {
    let cmd = SetStock::new(&st.world, StockShape::Box { dx: side, dy: side, dz: high }, Location::default()).expect("stock");
    st.history.execute(&st.world, cmd);
}

/// Setup1 has a block of 60 and no operation. Setup2 faces its own block of 15.
fn job() -> State {
    let mut st = State::new();
    st.history.execute(&st.world, ImportModel::from_mesh("part", cube(Point3::new(-20.0, -20.0, 0.0), Point3::new(20.0, 20.0, 14.0))));
    let tool = camcraft_app::tools::catalog().into_iter().find(|(n, _)| *n == TOOL).map(|(_, t)| t).expect("tool");
    st.history.execute(&st.world, AddTool::new(&st.world, TOOL, tool).expect("tool"));
    st.history.execute(&st.world, CreateSetup::new(&st.world, Some("Setup1"), None).expect("Setup1"));
    block(&mut st, 60.0, 60.0);
    st.history.execute(&st.world, CreateSetup::new(&st.world, Some("Setup2"), Some("Setup1")).expect("Setup2"));
    st.history.execute(&st.world, ActivateSetup::new(&st.world, Some("Setup2")).expect("activate"));
    block(&mut st, 40.0, 15.0);
    st.history.execute(&st.world, CreateOperation::new(&st.world, "Face2", TOOL, SrcRef::Stock, face()).expect("op"));
    st.history.execute(&st.world, GenerateOperation::new(&st.world, "Face2").expect("generate"));
    st.doc_version += 1;
    st
}

fn about(st: &State) -> Vec<IssueRow> {
    rows::collect(st).into_iter().filter(|r| r.cause.contains("has a stock block and no operation")).collect()
}

#[test]
fn the_block_of_an_empty_setup_has_a_note_that_does_not_stop_the_post() {
    let mut st = job();
    let found = about(&st);
    assert_eq!(found.len(), 1, "{found:?}");
    let row = &found[0];
    assert!(row.level == Level::Note && !row.say.stops, "{row:?}");
    assert!(row.cause.starts_with("Face2: setup 'Setup1'") && row.cause.contains("Z 60 mm") && row.cause.contains("Z 25 mm"), "{row:?}");
    assert_eq!(row.fix, Fix::Open("Face2".into()));

    st.history.execute(&st.world, ActivateSetup::new(&st.world, Some("Setup1")).expect("activate"));
    block(&mut st, 60.0, 15.0);
    st.doc_version += 1;
    assert!(about(&st).is_empty(), "{:?}", about(&st));
}

/// Two finishing passes with limits that do not meet, over a part with ground between them.
#[test]
fn slopes_that_no_finishing_pass_cuts_have_a_note() {
    use camcraft_app::geometry::{Mesh, Triangle};
    use camcraft_app::operation::{OpType, seed_params};

    let p = Point3::new;
    let corners = [p(0.0, 0.0, 0.0), p(20.0, 0.0, 0.0), p(0.0, 20.0, 0.0), p(0.0, 0.0, 15.0)];
    let facets = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]].map(|[a, b, c]| Triangle::new(corners[a], corners[b], corners[c]));
    let mut st = State::new();
    st.history.execute(&st.world, ImportModel::from_mesh("part", Mesh::from_facets(facets.to_vec())));
    let ball = camcraft_app::tools::catalog().into_iter().find(|(n, _)| *n == "BN-0600").map(|(_, t)| t).expect("tool");
    st.history.execute(&st.world, AddTool::new(&st.world, "BN-0600", ball).expect("tool"));
    // The slope of the long face is atan(15 / 14.1), 47 degrees.
    for (name, patch) in [("Low", serde_json::json!({ "slope_to": 30.0 })), ("High", serde_json::json!({ "slope_from": 60.0 }))] {
        let cmd = CreateOperation::with_params_patch(&st.world, name, "BN-0600", SrcRef::Entity("part".into()), seed_params(OpType::Finish3D.ordinal()), Some(&patch));
        st.history.execute(&st.world, cmd.expect("op"));
    }
    st.doc_version += 1;
    let found: Vec<IssueRow> = rows::collect(&st).into_iter().filter(|r| r.cause.contains("30 to 60 degrees")).collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].level == Level::Note && !found[0].say.stops && found[0].cause.starts_with("High: "), "{found:?}");
    assert_eq!(found[0].fix, Fix::Open("High".into()));
}
