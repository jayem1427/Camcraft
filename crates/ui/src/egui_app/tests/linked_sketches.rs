//! Linked SolidCraft sketches in the window: an import of a design that has
//! sketches offers them, the ticked ones are linked and drawn on the part in
//! one undo step, the Stock page says what they are, and the link check brings
//! a saved design's new sketches in with its body.
//! Structural (labels, world state, overlay vertices); no pixels.
//! Provenance: our own tests over our own shell and the script-made plate of
//! testdata/models/linked_sketches.py.
//!
//! Gate map: covers ui::state (state_link_sketches, state_import), ui::egui_app
//! (sketch_chooser, stock_profiles linked_row, fixture_menu), ui::sketch_overlay,
//! ui::model_link_watch.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::*;
use camcraft_app::sketch;

const LINKED: &[u8] = include_bytes!("../../../../../testdata/models/linked_sketches.sc");
const EDITED: &[u8] = include_bytes!("../../../../../testdata/models/linked_sketches_edited.sc");

fn imported(tag: &str) -> (Harness<'static, ShellUi>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("camcraft-ui-linked-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let design = dir.join("plate.sc");
    std::fs::write(&design, LINKED).expect("write");
    let mut h = Harness::builder().with_size(Vec2::new(1280.0, 1400.0)).build_ui_state(frame, ShellUi::blank());
    let st = &mut h.state_mut().state;
    st.pending.push_back(CommandKind::ImportFile(design.clone()));
    st.settle();
    h.run();
    (h, design)
}

fn linked(h: &Harness<'static, ShellUi>) -> Vec<String> {
    sketch::sketches(&h.state().state.world).into_iter().map(|(name, _)| name).collect()
}

/// The heights of the drawn sketch lines.
fn heights(h: &Harness<'static, ShellUi>) -> Vec<f32> {
    let mut z: Vec<f32> = crate::sketch_overlay::sketch_lines(&h.state().state).iter().map(|v| (v[2] * 1e3).round() / 1e3).collect();
    z.sort_by(f32::total_cmp);
    z.dedup();
    z
}

#[test]
fn an_import_offers_the_sketches_and_links_the_ticked_ones() {
    let (mut h, _) = imported("choose");
    assert!(h.query_by_label("SpiralSketch").is_some(), "the chooser lists the sketches: {}", h.state().state.status);
    let side = h.state().state.sketch_chooser.as_ref().and_then(|c| c.rows.iter().find(|r| r.name == "SideSketch").cloned());
    assert!(side.and_then(|r| r.note).is_some_and(|n| n.contains("not square to the tool")), "a side view says so");
    h.get_by_label("SpiralSketch").click();
    h.run();
    h.get_by_label("PocketSketch").click();
    h.run();
    h.get_by_label("Link sketches").click();
    h.run();
    assert_eq!(linked(&h), ["PocketSketch", "SpiralSketch"], "{}", h.state().state.status);
    assert!(h.state().state.sketch_chooser.is_none(), "the chooser closes");
    assert_eq!(heights(&h), [11.0, 15.0], "each is drawn at its own height");
    h.state_mut().state.ui_target = UiTarget::Stock;
    h.run();
    assert!(h.query_by_label_contains("SolidCraft sketch SpiralSketch of plate").is_some(), "the Stock page names the source");
    assert!(h.query_by_label("Place profile").is_none(), "a linked sketch has no placement to edit");
    h.state_mut().state.pending.push_back(CommandKind::Undo);
    h.run();
    assert!(linked(&h).is_empty(), "one undo takes both away");
}

#[test]
fn cancel_links_nothing_and_the_browser_row_asks_again() {
    let (mut h, _) = imported("cancel");
    h.get_by_label("Cancel").click();
    h.run();
    assert!(linked(&h).is_empty() && h.state().state.sketch_chooser.is_none());
    let st = &mut h.state_mut().state;
    let rows = crate::egui_app::fixture_menu::menu_rows(st, &crate::state::TreeMenuTarget::Model { name: "plate".into(), row: 0 });
    assert!(rows.iter().any(|(label, act)| label == "Link sketches…" && matches!(act, Some(CommandKind::ChooseSketches(n)) if n == "plate")));
    st.pending.push_back(CommandKind::ChooseSketches("plate".into()));
    h.run();
    assert!(h.state().state.sketch_chooser.is_some(), "{}", h.state().state.status);
}

#[test]
fn a_saved_design_brings_its_new_sketch_in_with_its_body() {
    let (mut h, design) = imported("watch");
    h.get_by_label("SpiralSketch").click();
    h.run();
    h.get_by_label("Link sketches").click();
    h.run();
    let ends = |h: &Harness<'static, ShellUi>| {
        sketch::find(&h.state().state.world, "SpiralSketch").map(|(_, s)| s.data.bounds()).expect("linked")
    };
    let before = ends(&h);
    std::fs::write(&design, EDITED).expect("write");
    let st = &mut h.state_mut().state;
    let start = Instant::now();
    for k in 1..4 {
        crate::model_link_watch::check(st, start + Duration::from_secs(k * 2));
        st.settle();
    }
    h.run();
    assert!(h.state().state.status.contains("updated plate"), "{}", h.state().state.status);
    assert_ne!(ends(&h), before, "the spiral is the saved one");
    assert!(h.state().state.sketch_chooser.is_none(), "an update asks nothing");
    h.state_mut().state.pending.push_back(CommandKind::Undo);
    h.run();
    assert_eq!(ends(&h), before, "one undo brings the body and the sketch back");
}

/// Pictures of the chooser and of the linked sketches on the part, for a
/// person to look at; asserts nothing.
#[test]
#[ignore = "evidence generator: opt-in with CAMCRAFT_LINKED_SHOTS_OUT"]
fn render_linked_sketches() {
    let _gpu = crate::headless_gpu::gpu_guard();
    let Some(out) = std::env::var_os("CAMCRAFT_LINKED_SHOTS_OUT").map(PathBuf::from) else { return };
    let _ = std::fs::create_dir_all(&out);
    let (mut h, _) = imported("shots");
    h.set_size(Vec2::new(1366.0, 800.0));
    for name in ["SpiralSketch", "PocketSketch", "GrooveSketch", "SideSketch"] {
        h.get_by_label(name).click();
        h.run();
    }
    h.render().expect("render").save(out.join("chooser.png")).expect("save image");
    h.get_by_label("Link sketches").click();
    h.run();
    h.state_mut().state.pending.push_back(CommandKind::FrameAll);
    h.state_mut().state.ui_target = UiTarget::Stock;
    h.run();
    h.render().expect("render").save(out.join("linked.png")).expect("save image");
}
