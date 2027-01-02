//! The bar over the view while a sketch is drawn: the tools, the constraints,
//! what to do next, and the way out.
//!
//! Provenance: our own panel and icons over `camcraft_sketcher::Session`; no
//! SolidCraft icon and no vendor material is copied.

use camcraft_sketcher::{Relation, Tool};
use egui::{Align2, Color32, FontId, Painter, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::hand_draw::{HandDraw, HandDrawDoor};
use crate::state::{CommandKind, State};

use super::hand_draw_view::{KEYS, has_keys};
use super::theme;

pub(crate) const FINISH: &str = "Finish sketch";
pub(crate) const CANCEL: &str = "Cancel sketch";

/// The bar over the view with the tools, the constraints and what to do next.
pub(super) fn bar(ui: &Ui, state: &mut State, pane: Rect) {
    if state.hand_draw.is_none() {
        return;
    }
    let ctx = ui.ctx().clone();
    let zero = crate::hand_draw::zero_note(state);
    let keys = egui::Id::unique(KEYS);
    ui.interact(pane, keys, Sense::focusable_noninteractive());
    if has_keys(&ctx, state) {
        ctx.memory_mut(|m| {
            m.request_focus(keys);
            m.set_focus_lock_filter(keys, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true });
        });
    }
    let mut door = None;
    egui::Area::new(egui::Id::unique("hand-draw-bar"))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(pane.center_top() + vec2(0.0, 8.0))
        .constrain_to(pane)
        .show(&ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width((pane.width() - 24.0).max(200.0));
                if let Some(d) = state.hand_draw.as_deref_mut() {
                    door = content(ui, d, zero.as_deref());
                }
            });
        });
    if let Some(door) = door {
        state.pending.push_back(CommandKind::HandDraw(door));
    }
}

fn content(ui: &mut Ui, d: &mut HandDraw, zero: Option<&str>) -> Option<HandDrawDoor> {
    let mut door = None;
    let s = &mut d.session;
    ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
    ui.horizontal_wrapped(|ui| {
        for tool in Tool::ALL {
            let key = tool.key().map_or_else(String::new, |k| format!(" ({k})"));
            if tool_button(ui, tool, s.tool() == tool).on_hover_text(format!("{}{key}", tool.about())).clicked() {
                s.take(tool);
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        for r in Relation::ALL {
            let resp = ui.small_button(r.label()).on_hover_text(format!("{}: {}", r.label(), r.needs()));
            if resp.clicked() {
                s.relate(r);
            }
        }
        let guide = ui.small_button("Construction").on_hover_text("Turn the picked lines into guides that are not cut, or back (X)");
        if guide.clicked() {
            s.construction();
        }
    });
    ui.separator();
    ui.horizontal(|ui| {
        let pal = theme::current();
        match s.note() {
            Some(why) => ui.colored_label(pal.warn_ink, sentence(why)),
            None => ui.label(s.prompt()),
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(CANCEL).on_hover_text("Leave the sketch as it was before").clicked() {
                door = Some(HandDrawDoor::Cancel);
            }
            if super::layout::kit_button(ui, true, false, FINISH).on_hover_text("Put the sketch in the job, as one undo step").clicked() {
                door = Some(HandDrawDoor::Finish);
            }
            if ui.add_enabled(s.editor().can_redo(), egui::Button::new("Redo")).clicked() {
                s.redo();
            }
            if ui.add_enabled(s.editor().can_undo(), egui::Button::new("Undo")).clicked() {
                s.undo();
            }
            ui.checkbox(&mut s.grid, "Grid").on_hover_text("Snap to round numbers (G)");
            let report = s.editor().report();
            if !s.sketch().curves.is_empty() {
                ui.label(match report.dof {
                    0 => "Fully constrained".to_owned(),
                    1 => "1 free".to_owned(),
                    n => format!("{n} free"),
                })
                .on_hover_text("How many sizes or constraints the sketch can still take. White lines are held, the others can move.");
            }
        });
    });
    if let Some(why) = zero {
        ui.colored_label(theme::current().warn_ink, why);
    }
    door
}

/// A reason as a sentence of its own.
fn sentence(why: &str) -> String {
    let mut all = why.chars();
    all.next().map_or_else(String::new, |c| c.to_uppercase().chain(all).collect())
}

fn tool_button(ui: &mut Ui, tool: Tool, on: bool) -> egui::Response {
    let words = ui.painter().layout_no_wrap(tool.label().to_owned(), FontId::proportional(10.5), Color32::PLACEHOLDER);
    let size = vec2(words.size().x.max(30.0) + 8.0, 40.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tool.label()));
    let look = ui.style().interact_selectable(&resp, on);
    if on || resp.hovered() {
        ui.painter().rect(rect, 3.0, look.bg_fill, look.bg_stroke, StrokeKind::Inside);
    }
    let ink = look.text_color();
    icon(ui.painter(), Rect::from_center_size(pos2(rect.center().x, rect.min.y + 14.0), vec2(20.0, 20.0)), tool, ink);
    ui.painter().galley(pos2(rect.center().x - words.size().x / 2.0, rect.max.y - words.size().y - 1.0), words, ink);
    resp
}

/// Our own icon of a tool, in a square of 20 points.
fn icon(paint: &Painter, r: Rect, tool: Tool, ink: Color32) {
    let at = |x: f32, y: f32| r.min + vec2(x, y);
    let stroke = Stroke::new(1.5, ink);
    let line = |p: &[(f32, f32)]| {
        paint.add(egui::Shape::line(p.iter().map(|(x, y)| at(*x, *y)).collect(), stroke));
    };
    let dot = |x: f32, y: f32| {
        paint.circle_filled(at(x, y), 2.2, ink);
    };
    let arc = |x: f32, y: f32, radius: f32, from: f32, to: f32| {
        let p = (0..=16).map(|i| (from + (to - from) * i as f32 / 16.0).to_radians()).map(|a| at(x + radius * a.cos(), y - radius * a.sin())).collect();
        paint.add(egui::Shape::line(p, stroke));
    };
    match tool {
        Tool::Select => line(&[(5.0, 2.0), (5.0, 16.0), (8.5, 12.5), (11.0, 18.0), (13.0, 17.0), (10.5, 11.5), (15.0, 11.5), (5.0, 2.0)]),
        Tool::Line => {
            line(&[(3.0, 17.0), (17.0, 3.0)]);
            dot(3.0, 17.0);
            dot(17.0, 3.0);
        }
        Tool::Rectangle => {
            line(&[(3.0, 5.0), (17.0, 5.0), (17.0, 16.0), (3.0, 16.0), (3.0, 5.0)]);
            dot(3.0, 16.0);
            dot(17.0, 5.0);
        }
        Tool::CentreRectangle => {
            line(&[(3.0, 5.0), (17.0, 5.0), (17.0, 16.0), (3.0, 16.0), (3.0, 5.0)]);
            dot(10.0, 10.5);
        }
        Tool::Circle => {
            paint.circle_stroke(at(10.0, 10.0), 8.0, stroke);
            dot(10.0, 10.0);
        }
        Tool::Arc => {
            arc(10.0, 15.0, 8.0, 0.0, 180.0);
            dot(2.0, 15.0);
            dot(18.0, 15.0);
            dot(10.0, 7.0);
        }
        Tool::CentreArc => {
            arc(4.0, 16.0, 13.0, 0.0, 90.0);
            dot(4.0, 16.0);
            dot(17.0, 16.0);
        }
        Tool::Slot => {
            arc(5.5, 10.0, 4.0, 90.0, 270.0);
            arc(14.5, 10.0, 4.0, -90.0, 90.0);
            line(&[(5.5, 6.0), (14.5, 6.0)]);
            line(&[(5.5, 14.0), (14.5, 14.0)]);
        }
        Tool::Dimension => {
            line(&[(3.0, 4.0), (3.0, 16.0)]);
            line(&[(17.0, 4.0), (17.0, 16.0)]);
            line(&[(3.0, 10.0), (17.0, 10.0)]);
            line(&[(6.5, 7.5), (3.0, 10.0), (6.5, 12.5)]);
            line(&[(13.5, 7.5), (17.0, 10.0), (13.5, 12.5)]);
        }
        Tool::Trim => {
            line(&[(4.0, 16.0), (14.0, 3.0)]);
            line(&[(16.0, 16.0), (6.0, 3.0)]);
            paint.circle_stroke(at(4.0, 16.0), 2.3, stroke);
            paint.circle_stroke(at(16.0, 16.0), 2.3, stroke);
        }
        Tool::Offset => {
            line(&[(2.0, 18.0), (2.0, 2.0), (18.0, 2.0)]);
            line(&[(8.0, 18.0), (8.0, 8.0), (18.0, 8.0)]);
        }
        Tool::Fillet => {
            line(&[(3.0, 18.0), (3.0, 13.0)]);
            arc(13.0, 13.0, 10.0, 90.0, 180.0);
            line(&[(13.0, 3.0), (18.0, 3.0)]);
        }
        Tool::PartEdge => {
            line(&[(2.0, 7.0), (10.0, 3.0), (18.0, 7.0), (10.0, 11.0), (2.0, 7.0)]);
            line(&[(2.0, 14.0), (10.0, 18.0), (18.0, 14.0)]);
        }
    }
}
