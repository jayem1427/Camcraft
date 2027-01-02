//! The sketch that is being drawn, over the 3D view: its lines, sizes and
//! marks, what the pointer would add, and the bar with the tools.
//!
//! Provenance: our own panel, marks and icons over `camcraft_sketcher::Session`;
//! no SolidCraft icon and no vendor material is copied.

use camcraft_sketcher::math::*;
use camcraft_sketcher::{Ent, Relation, Session, Shape, Snap, SnapKind, Tool, Vec2, polyline_of};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::hand_draw::{HandDraw, HandDrawDoor, Mouse};
use crate::interact;
use crate::state::{CommandKind, State};

use super::theme;

pub(crate) const FINISH: &str = "Finish sketch";
pub(crate) const CANCEL: &str = "Cancel sketch";
/// The widget that has the keys while a sketch is open.
const KEYS: &str = "hand-draw-keys";

/// Before anything else reads the keys of the frame.
pub(super) fn keys(ctx: &egui::Context, state: &mut State) {
    if state.hand_draw.is_none() || !has_keys(ctx, state) {
        return;
    }
    let mut events = ctx.input_mut(|i| std::mem::take(&mut i.events));
    crate::hand_draw::keys(state, &mut events);
    ctx.input_mut(|i| i.events = events);
}

fn has_keys(ctx: &egui::Context, state: &State) -> bool {
    let ours = egui::Id::unique(KEYS);
    ctx.memory(|m| m.focused().is_none_or(|f| f == ours) && m.top_modal_layer().is_none())
        && !egui::Popup::is_any_open(ctx)
        && super::panes::window_on_top(state).is_none()
}

/// The mouse of the frame, for the sketch.
pub(super) fn mouse(ui: &Ui, state: &mut State, pos: Option<Pos2>, hot: bool) {
    let m = ui.input(|i| Mouse {
        at: pos.map(|p| [p.x, p.y]),
        hot,
        pressed: i.pointer.button_pressed(egui::PointerButton::Primary),
        released: i.pointer.button_released(egui::PointerButton::Primary),
        double: i.pointer.button_double_clicked(egui::PointerButton::Primary),
        add: i.modifiers.command || i.modifiers.shift,
    });
    crate::hand_draw::mouse(state, m);
}

struct Inks {
    /// What can still move, and what is held.
    free: Color32,
    held: Color32,
    guide: Color32,
    pick: Color32,
    hover: Color32,
    size: Color32,
    ground: Color32,
    grid: Color32,
    axes: [Color32; 2],
}

fn inks() -> Inks {
    let pal = theme::current();
    let light = super::ground_ink::light_ground(pal.viewport);
    let rgb = |c: [f32; 3]| {
        let b = |v: f32| (v * 255.0).clamp(0.0, 255.0) as u8;
        Color32::from_rgb(b(c[0]), b(c[1]), b(c[2]))
    };
    let lines = theme::LineInks::for_ground(light);
    use super::ground_ink::{Overlay, overlay};
    Inks {
        free: rgb(lines.sketch),
        held: if light { Color32::BLACK } else { Color32::WHITE },
        guide: rgb(super::ground_ink::wire_ink(light)),
        pick: rgb(overlay(Overlay::RowHover)),
        hover: pal.viewport_hover,
        size: pal.accent_hover,
        ground: pal.viewport.gamma_multiply(0.85),
        grid: rgb(lines.grid_minor).gamma_multiply(if light { 0.5 } else { 0.35 }),
        axes: { let [x, y, _] = super::ground_ink::cube().triad; [x, y] },
    }
}

/// From the sketch to the screen.
struct Screen<'a> {
    d: &'a HandDraw,
    mvp: [[f32; 4]; 4],
    rect: Rect,
}

impl Screen<'_> {
    fn at(&self, p: Vec2) -> Option<Pos2> {
        let uv = interact::project_uv(&self.mvp, self.d.world(p))?;
        Some(pos2(self.rect.min.x + uv[0] * self.rect.width(), self.rect.min.y + uv[1] * self.rect.height()))
    }

    fn line(&self, paint: &Painter, all: &[Vec2], stroke: Stroke, dashed: bool) {
        let points: Vec<Pos2> = all.iter().filter_map(|p| self.at(*p)).collect();
        if points.len() < 2 || points.len() != all.len() {
            return;
        }
        if dashed {
            paint.extend(egui::Shape::dashed_line(&points, stroke, 7.0, 4.0));
        } else {
            paint.add(egui::Shape::line(points, stroke));
        }
    }

    fn shape(&self, paint: &Painter, s: &Shape, px: f64, stroke: Stroke, dashed: bool) {
        self.line(paint, &polyline_of(s, px * 0.2), stroke, dashed);
    }
}

/// Draw the sketch over the view.
pub(super) fn paint(ui: &Ui, state: &State, rect: Rect) {
    let Some(d) = state.hand_draw.as_deref() else { return };
    let _span = crate::frame_cost::span("ui/viewport.hand_draw");
    let paint = ui.painter().with_clip_rect(rect);
    let screen = Screen { d, mvp: state.cam.mvp(f64::from(rect.width() / rect.height())), rect };
    let (s, ink) = (&d.session, inks());
    let px = s.pixel();
    if s.grid {
        grid(&paint, &screen, s, &ink);
    }
    for (i, way) in [Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)].into_iter().enumerate() {
        screen.line(&paint, &[Vec2::new(0.0, 0.0), way * (60.0 * px)], Stroke::new(2.0, ink.axes[i]), false);
    }
    let sk = s.sketch();
    let report = s.editor().report();
    let under = s.under();
    for (i, c) in sk.curves.iter().enumerate() {
        let Some(shape) = sk.shape(i) else { continue };
        let held = report.curve_determined.get(i).copied().unwrap_or(false);
        let guide = c.construction || c.centerline;
        let color = match Ent::Curve(i) {
            e if s.picks().contains(&e) => ink.pick,
            e if under == Some(e) => ink.hover,
            _ if guide => ink.guide,
            _ if held => ink.held,
            _ => ink.free,
        };
        screen.shape(&paint, &shape, px, Stroke::new(if guide { 1.5 } else { 2.5 }, color), guide);
    }
    for (i, p) in sk.points.iter().enumerate() {
        let Some(at) = screen.at(p.pos) else { continue };
        let e = Ent::Point(i);
        let (color, r) = if s.picks().contains(&e) {
            (ink.pick, 4.5)
        } else if under == Some(e) {
            (ink.hover, 4.5)
        } else if report.point_determined.get(i).copied().unwrap_or(false) {
            (ink.held, 3.0)
        } else {
            (ink.free, 3.0)
        };
        paint.circle(at, r, if i == 0 { Color32::TRANSPARENT } else { color }, Stroke::new(1.5, color));
    }
    for shape in s.preview() {
        screen.shape(&paint, &shape, px, Stroke::new(if s.tool() == Tool::Trim { 4.0 } else { 2.0 }, ink.hover), false);
    }
    for m in s.marks() {
        let Some(at) = screen.at(m.at) else { continue };
        let picked = s.held().contains(&m.id);
        paint.rect_filled(Rect::from_center_size(at, vec2(13.0, 13.0)), 2.0, ink.ground);
        paint.text(at, Align2::CENTER_CENTER, m.sign, FontId::monospace(10.0), if picked { ink.pick } else { ink.guide });
    }
    let typing = s.sizing_at();
    for size in s.sizes().iter().chain(s.next_size().as_ref()) {
        let color = if s.held().contains(&size.id) { ink.pick } else if size.id.is_empty() { ink.hover } else { ink.size };
        for line in &size.layout.lines {
            screen.line(&paint, line, Stroke::new(1.0, color), false);
        }
        for (tip, way) in &size.layout.arrows {
            let side = way.perp() * (3.0 * px);
            let corners: Vec<Pos2> = [*tip, *tip - *way * (9.0 * px) + side, *tip - *way * (9.0 * px) - side].into_iter().filter_map(|p| screen.at(p)).collect();
            if corners.len() == 3 {
                paint.add(egui::Shape::convex_polygon(corners, color, Stroke::NONE));
            }
        }
        if typing.is_some_and(|t| t.dist(size.layout.text) < 1e-9) {
            continue;
        }
        if let Some(at) = screen.at(size.layout.text) {
            label(&paint, at, &size.text, color, ink.ground);
        }
    }
    if let Some((a, b)) = s.pick_box() {
        let c = [a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y), a];
        screen.line(&paint, &c, Stroke::new(1.0, ink.hover), false);
    }
    for p in s.places() {
        if let Some(at) = screen.at(p.at) {
            paint.circle_filled(at, 3.5, ink.hover);
        }
    }
    if let Some(snap) = s.snapped() {
        snap_mark(&paint, &screen, &snap, &ink);
    }
    numbers(&paint, &screen, s, &ink);
}

fn label(paint: &Painter, at: Pos2, text: &str, color: Color32, ground: Color32) -> Rect {
    let galley = paint.layout_no_wrap(text.to_owned(), FontId::proportional(13.0), color);
    let rect = Rect::from_center_size(at, galley.size()).expand2(vec2(4.0, 1.0));
    paint.rect_filled(rect, 3.0, ground);
    paint.galley(rect.min + vec2(4.0, 1.0), galley, color);
    rect
}

fn grid(paint: &Painter, screen: &Screen<'_>, s: &Session, ink: &Inks) {
    /// More lines than this are no help, and a tilted view asks for them.
    const MOST: f64 = 300.0;
    let (step, px) = (s.grid_step(), s.pixel());
    // The view around the pointer's last place would jump: count from the middle.
    let Some(mid) = screen.at(Vec2::new(0.0, 0.0)) else { return };
    let reach = [screen.rect.left_top(), screen.rect.right_top(), screen.rect.left_bottom(), screen.rect.right_bottom()]
        .into_iter()
        .map(|c| f64::from(c.distance(mid)) * px)
        .fold(0.0, f64::max);
    let n = (reach / step).ceil();
    if !(1.0..=MOST).contains(&n) {
        return;
    }
    let far = n * step;
    let n = n as i32;
    for i in -n..=n {
        let at = f64::from(i) * step;
        let stroke = Stroke::new(if i % 10 == 0 { 1.0 } else { 0.5 }, ink.grid);
        screen.line(paint, &[Vec2::new(at, -far), Vec2::new(at, far)], stroke, false);
        screen.line(paint, &[Vec2::new(-far, at), Vec2::new(far, at)], stroke, false);
    }
}

fn snap_mark(paint: &Painter, screen: &Screen<'_>, snap: &Snap, ink: &Inks) {
    let Some(at) = screen.at(snap.at) else { return };
    let stroke = Stroke::new(1.5, ink.hover);
    match snap.kind {
        SnapKind::Free | SnapKind::Grid => {
            paint.line_segment([at - vec2(5.0, 0.0), at + vec2(5.0, 0.0)], stroke);
            paint.line_segment([at - vec2(0.0, 5.0), at + vec2(0.0, 5.0)], stroke);
        }
        SnapKind::Middle => {
            let p = [at + vec2(0.0, -7.0), at + vec2(7.0, 5.0), at + vec2(-7.0, 5.0)];
            paint.add(egui::Shape::closed_line(p.to_vec(), stroke));
        }
        SnapKind::PartCentre => {
            paint.circle_stroke(at, 7.0, stroke);
        }
        SnapKind::Crossing | SnapKind::Curve | SnapKind::PartEdge => {
            paint.line_segment([at - vec2(5.0, 5.0), at + vec2(5.0, 5.0)], stroke);
            paint.line_segment([at - vec2(5.0, -5.0), at + vec2(5.0, -5.0)], stroke);
        }
        SnapKind::Point | SnapKind::Origin | SnapKind::PartPoint => {
            paint.rect_stroke(Rect::from_center_size(at, vec2(12.0, 12.0)), 0.0, stroke, StrokeKind::Middle);
        }
    }
    if !snap.kind.label().is_empty() {
        label(paint, at + vec2(0.0, 20.0), snap.kind.label(), ink.hover, ink.ground);
    }
}

/// The numbers that can be typed, beside the pointer or at the size itself.
fn numbers(paint: &Painter, screen: &Screen<'_>, s: &Session, ink: &Inks) {
    let fields = s.fields();
    let at = match (s.sizing_at(), s.snapped()) {
        (Some(at), _) => screen.at(at),
        (None, Some(snap)) => screen.at(snap.at).map(|p| p + vec2(18.0, -22.0 * fields.len() as f32 - 6.0)),
        (None, None) => screen.at(s.pointer()).map(|p| p + vec2(18.0, -28.0)),
    };
    let Some(mut at) = at else { return };
    let (sizing, pal) = (s.sizing_at().is_some(), theme::current());
    for f in fields {
        let caret = if f.active && f.typed { "|" } else { "" };
        let text = if sizing { format!("{}{caret}", f.text) } else { format!("{} {}{caret}", f.label, f.text) };
        let galley = paint.layout_no_wrap(text, FontId::proportional(13.0), if f.typed || f.active { pal.text } else { ink.guide });
        let size = galley.size() + vec2(10.0, 4.0);
        let rect = if sizing { Rect::from_center_size(at, size) } else { Rect::from_min_size(at, size) };
        let edge = if f.active { Stroke::new(1.5, pal.accent) } else { Stroke::new(1.0, ink.guide) };
        paint.rect(rect, 3.0, pal.viewport, edge, StrokeKind::Middle);
        paint.galley(rect.min + vec2(5.0, 2.0), galley, pal.text);
        at.y += 22.0;
    }
}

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
