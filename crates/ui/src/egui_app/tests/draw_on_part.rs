//! The Stock page draws a clearing spiral with its cut and a part's outline,
//! says when a drawing is out of date, and draws it again.
//! Structural (labels, world state); no pixels.
//! Provenance: our own Stock page, app commands and egui test harness.
//!
//! Gate map: covers ui::egui_app (stock_draw_on_part, stock_profiles view_row),
//! ui::state (state_sketch draw_on_part, redraw_on_part).

use camcraft_app::drawn::{DrawShape, DrawSpec};
use camcraft_app::geometry::{Point3, cube};
use camcraft_app::sketch;
use egui::accesskit::Role;
use egui_kittest::kittest::NodeT;

use super::dxf_profile::apply_box_stock;
use super::*;

const TOOL: &str = "EM-0400-2FL";
type H = Harness<'static, ShellUi>;

fn page() -> H {
    let mut shell = ShellUi::blank();
    apply_box_stock(&mut shell.state);
    shell.state.ui_target = UiTarget::Stock;
    Harness::builder().with_size(Vec2::new(1280.0, 2400.0)).build_ui_state(frame, shell)
}

fn put_part(h: &mut H, side: f64) {
    let world = &h.state().state.world;
    let e = model::find_by_name(world, "block").unwrap_or_else(|| model::spawn(world, "block"));
    let half = side / 2.0;
    let solid = cube(Point3::new(-half, -half, 0.0), Point3::new(half, half, 10.0));
    model::set_facets(world, &e, solid.facets);
    h.state_mut().state.doc_version += 1;
    h.run();
}

fn press(h: &mut H, label: &str) {
    h.get_by_role_and_label(Role::Button, label).scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::Button, label).click();
    h.run();
}

fn spec_of(h: &H, name: &str) -> Option<DrawSpec> {
    sketch::find(&h.state().state.world, name).and_then(|(_, s)| s.drawn.as_deref().map(|d| d.spec.clone()))
}

fn type_number(h: &mut H, label: &str, text: &str) {
    h.get_by_role_and_label(Role::SpinButton, label).scroll_to_me();
    h.run_steps(4);
    h.get_by_role_and_label(Role::SpinButton, label).click();
    h.run();
    h.get_by_role_and_label(Role::SpinButton, label).type_text(text);
    h.run_steps(2);
}

#[test]
fn a_spiral_with_its_cut_is_drawn_held_when_the_part_changes_and_drawn_again() {
    let mut h = page();
    h.run();
    assert!(h.get_by_role_and_label(Role::Button, "Add spiral and its cut").accesskit_node().is_disabled());
    put_part(&mut h, 10.0);
    rack(&mut h.state_mut().state, &[TOOL]);
    h.run();
    type_number(&mut h, "Depth below stock top", "18");
    press(&mut h, "Add spiral and its cut");
    let spec = spec_of(&h, "Clearing spiral").unwrap_or_else(|| panic!("drawn: {}", h.state().state.status));
    assert_eq!(spec.depth, 18.0);
    let DrawShape::Spiral { tool, stepover, climb, .. } = &spec.shape else { panic!("{spec:?}") };
    assert!(tool == TOOL && *climb && (stepover - 0.4).abs() < 1e-9, "a tenth of the tool: {spec:?}");
    assert!(model::find_by_name(&h.state().state.world, "Contour1").is_some());
    assert!(h.get_by_role_and_label(Role::Button, "Draw again").accesskit_node().is_disabled(), "nothing changed yet");

    put_part(&mut h, 12.0);
    let held = |h: &H| {
        let (_, s) = sketch::find(&h.state().state.world, "Clearing spiral").expect("profile");
        camcraft_app::drawn::problem(&h.state().state.world, "Clearing spiral", &s)
    };
    let why = held(&h).expect("out of date");
    assert!(h.query_by_label(&why).is_some(), "the row says so");
    press(&mut h, "Draw again");
    assert_eq!(held(&h), None, "{}", h.state().state.status);
    assert!(h.query_by_label(&why).is_none());
}

#[test]
fn an_outline_is_drawn_and_takes_new_numbers_on_its_row() {
    let mut h = page();
    put_part(&mut h, 10.0);
    h.get_by_role_and_label(Role::ComboBox, "Shape to draw").scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, "Shape to draw").click();
    h.run();
    h.get_by_label("Part outline").click();
    h.run();
    assert!(h.query_by_label("Add spiral and its cut").is_none());
    type_number(&mut h, "Depth below stock top", "18");
    press(&mut h, "Draw only");
    let row = spec_of(&h, "Part outline").unwrap_or_else(|| panic!("drawn: {}", h.state().state.status));
    assert_eq!(row, DrawSpec { model: "block".into(), depth: 18.0, shape: DrawShape::Outline { distance: 0.0 } });
    // The row's own field; the group's field of the same name is another one.
    let st = &mut h.state_mut().state;
    let wider = DrawSpec { shape: DrawShape::Outline { distance: 2.0 }, ..row };
    st.pending.push_back(CommandKind::RedrawOnPart { name: "Part outline".into(), spec: wider.clone() });
    h.run();
    assert_eq!(spec_of(&h, "Part outline"), Some(wider));
}
