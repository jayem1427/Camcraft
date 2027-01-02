//! A sketch is drawn in the view with the mouse and the keys: begun on the
//! Stock page, sized, finished as one undo step, opened again and changed.
//! Structural (labels, world state); no pixels.
//! Provenance: our own view, app commands and egui test harness.
//!
//! Gate map: covers ui::hand_draw, ui::egui_app (hand_draw_view, stock_profiles
//! hand_row), ui::state (run_queued landing a sketch).

use camcraft_app::geo2d::Point2;
use camcraft_app::sketch;
use camcraft_sketcher::{Tool, Vec2 as Place};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, pos2};

use super::dxf_profile::apply_box_stock;
use super::*;
use crate::hand_draw::HandDrawDoor;

type H = Harness<'static, ShellUi>;

fn page() -> H {
    let mut shell = ShellUi::blank();
    apply_box_stock(&mut shell.state);
    shell.state.ui_target = UiTarget::Stock;
    let mut h = Harness::builder().with_size(Vec2::new(1600.0, 1000.0)).build_ui_state(frame, shell);
    h.run();
    h
}

fn press(h: &mut H, label: &str) {
    h.get_by_role_and_label(Role::Button, label).scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::Button, label).click();
    h.run();
}

/// Where the place of the sketch is on the screen.
fn screen(h: &H, x: f64, y: f64) -> egui::Pos2 {
    let st = &h.state().state;
    let d = st.hand_draw.as_ref().expect("a sketch is open");
    let ([x0, y0], [x1, y1]) = st.viewport_rect;
    let uv = crate::interact::project_uv(&st.cam.mvp(f64::from((x1 - x0) / (y1 - y0))), d.world(Place::new(x, y))).expect("in view");
    pos2(x0 + uv[0] * (x1 - x0), y0 + uv[1] * (y1 - y0))
}

fn button(h: &mut H, pos: egui::Pos2, pressed: bool) {
    h.input_mut().events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.step();
}

fn move_to(h: &mut H, x: f64, y: f64) {
    let p = screen(h, x, y);
    h.input_mut().events.push(Event::PointerMoved(p));
    h.step();
    h.step();
}

fn click(h: &mut H, x: f64, y: f64) {
    move_to(h, x, y);
    let p = screen(h, x, y);
    button(h, p, true);
    button(h, p, false);
}

fn key(h: &mut H, key: Key) {
    h.key_press(key);
    h.step();
}

fn type_text(h: &mut H, text: &str) {
    h.input_mut().events.push(Event::Text(text.to_owned()));
    h.step();
}

fn bounds(h: &H, name: &str) -> (Point2, Point2) {
    let (_, s) = sketch::find(&h.state().state.world, name).unwrap_or_else(|| panic!("{name}: {}", h.state().state.status));
    s.data.bounds().expect("lines")
}

#[test]
fn a_rectangle_is_drawn_sized_finished_undone_and_edited() {
    let mut h = page();
    press(&mut h, "New sketch");
    assert!(h.state().state.hand_draw.is_some(), "{}", h.state().state.status);
    key(&mut h, Key::R);
    click(&mut h, 0.0, 0.0);
    move_to(&mut h, 3.0, 2.0);
    type_text(&mut h, "12");
    key(&mut h, Key::Tab);
    type_text(&mut h, "8");
    key(&mut h, Key::Enter);
    {
        let d = h.state().state.hand_draw.as_ref().unwrap();
        assert_eq!((d.session.tool(), d.session.sketch().curves.len()), (Tool::Rectangle, 4), "{:?}", d.session.note());
    }
    assert!(!h.state().state.history.can_undo() || sketch::find(&h.state().state.world, "Sketch").is_none(), "nothing before Finish");
    press(&mut h, "Finish sketch");
    let (lo, hi) = bounds(&h, "Sketch");
    assert!((hi.x - lo.x - 12.0).abs() < 1e-6 && (hi.y - lo.y - 8.0).abs() < 1e-6, "{lo:?} {hi:?}");
    assert!(h.state().state.hand_draw.is_none());

    assert_eq!(h.state().state.selected_names(), ["Sketch"], "the new sketch is the selected thing");

    // The width is changed on its size; the page shows the door.
    press(&mut h, "Edit sketch");
    let at = {
        let s = &h.state().state.hand_draw.as_ref().unwrap().session;
        s.sizes().into_iter().find(|s| s.text == "12").expect("the width is kept").layout.text
    };
    for _ in 0..2 {
        click(&mut h, at.x, at.y);
    }
    type_text(&mut h, "10");
    key(&mut h, Key::Enter);
    // What saves, posts or leaves finishes the sketch first.
    h.state_mut().state.pending.push_back(CommandKind::RegenerateAll);
    h.run();
    let (lo, hi) = bounds(&h, "Sketch");
    assert!((hi.x - lo.x - 10.0).abs() < 1e-6, "{lo:?} {hi:?} {}", h.state().state.status);
    assert!(h.state().state.hand_draw.is_none());
    h.state_mut().state.pending.push_back(CommandKind::Undo);
    h.run();
    let (lo, hi) = bounds(&h, "Sketch");
    assert!((hi.x - lo.x - 12.0).abs() < 1e-6, "one step: {lo:?} {hi:?}");
}

#[test]
fn escape_and_cancel_leave_and_the_view_picks_nothing_else() {
    let mut h = page();
    let view = h.state().state.cam.pitch;
    press(&mut h, "New sketch");
    press(&mut h, "Circle");
    click(&mut h, 2.0, 2.0);
    assert_eq!(h.state().state.hand_draw.as_ref().unwrap().session.places().len(), 1);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().state.hand_draw.as_ref().unwrap().session.places().len(), 0);
    click(&mut h, 2.0, 2.0);
    click(&mut h, 4.0, 2.0);
    press(&mut h, "Cancel sketch");
    assert!(h.state().state.hand_draw.is_none() && sketch::find(&h.state().state.world, "Sketch").is_none());
    assert_eq!(h.state().state.cam.pitch, view, "the view is back");
    // A sketch with nothing in it adds nothing.
    h.state_mut().state.pending.push_back(CommandKind::HandDraw(HandDrawDoor::New));
    h.run();
    press(&mut h, "Finish sketch");
    assert!(sketch::find(&h.state().state.world, "Sketch").is_none());
}

/// A cut made beside a drawing stands at once, on the stock, and takes lines.
#[test]
fn a_new_cut_beside_a_drawing_is_measured_from_the_stock() {
    use camcraft_app::operation::{HeightReference, OpParams};
    let mut h = page();
    h.state_mut().state.pending.push_back(CommandKind::AddTool { name: "Mill".into(), tool: camcraft_app::tools::catalog().into_iter().next().expect("a tool").1 });
    press(&mut h, "New sketch");
    key(&mut h, Key::C);
    click(&mut h, 0.0, 0.0);
    click(&mut h, 8.0, 0.0);
    press(&mut h, "Finish sketch");
    let pocket = camcraft_app::operation::OpType::Pocket.ordinal();
    crate::actions::add_operation(&mut h.state_mut().state, pocket);
    h.run();
    let st = &h.state().state;
    let op = camcraft_app::model::named_entities(&st.world).into_iter().find_map(|(_, e)| camcraft_app::model::operation_of(&st.world, &e)).expect("a pocket");
    let OpParams::Pocket { top_z: top, bottom_z: bottom, .. } = op.params else { panic!("a pocket") };
    assert_eq!((top.reference, bottom.reference), (HeightReference::TopOfStock, HeightReference::TopOfStock));
    assert!(top.offset == 0.0 && bottom.offset < 0.0, "{top:?} {bottom:?}");
    assert_eq!(st.geo_pick, crate::state::GeoPick::Edge);
}

/// The sketch and the Stock page say it when a size is no program coordinate.
#[test]
fn a_zero_that_is_not_the_work_zero_is_said_in_the_sketch_and_on_the_page() {
    use camcraft_app::geometry::Point3;
    use camcraft_app::schema::Location;
    const OFF: &str = "Its zero is not the work zero";
    let zero = |h: &mut H, x: f64| {
        let st = &mut h.state_mut().state;
        let at = Location { pos: Point3::new(x, 0.0, 20.0), ..Location::default() };
        let cmd = camcraft_app::commands::SetWcsOrigin::new(&st.world, at).unwrap();
        st.history.execute(&st.world, cmd);
        st.doc_version += 1;
        h.run();
    };
    let mut h = page();
    zero(&mut h, 0.0);
    press(&mut h, "New sketch");
    assert!(h.query_by_label_contains(OFF).is_none(), "it is the work zero");
    press(&mut h, "Circle");
    click(&mut h, 2.0, 2.0);
    click(&mut h, 4.0, 2.0);
    press(&mut h, "Finish sketch");
    h.get_by_label_contains("Its zero is the work zero.");
    zero(&mut h, 30.0);
    h.get_by_label_contains("the work zero is at X30.000 Y0.000 mm of the sketch");
    press(&mut h, "Edit sketch");
    assert!(h.query_all_by_label_contains(OFF).count() >= 1, "the open sketch says it");
}
