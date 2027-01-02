//! The sketch that is being drawn in the view: it begins and ends here, and
//! the mouse and the keys reach it from here.
//!
//! Provenance: our own view state over `camcraft_sketcher::Session` and the
//! commands of `camcraft_app::hand_sketch` (docs/decisions/10497-hand-sketch.md). No
//! vendor material consulted.
//!
//! ## The laws here
//!
//! - **Nothing reaches the document before Finish.** Then it is one command,
//!   one undo step. Undo in the sketch is the sketch's own.
//! - **No drawn line is lost in silence**: what saves, posts or leaves the
//!   document finishes the sketch first ([`land`]).

use camcraft_app::commands::{AddHandSketch, CommandError, EditHandSketch};
use camcraft_app::geometry::{Point3, transform_inverse_point, transform_point};
use camcraft_app::schema::Location;
use camcraft_app::units::{MM_PER_INCH, Unit};
use camcraft_app::{hand_sketch, setup, setup_align, sketch};
use camcraft_sketcher::math::*;
use camcraft_sketcher::{Session, Sketch, Tool, Vec2};

use crate::state::{ErrorScope, State};
use crate::viewport::{Camera, ProjectionMode};

/// What the buttons outside the sketch ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandDrawDoor {
    New,
    Edit(String),
    Finish,
    Cancel,
}

pub(crate) struct HandDraw {
    pub(crate) session: Session,
    /// The profile that is edited; `None` for a new one.
    pub(crate) name: Option<String>,
    setup: Option<String>,
    /// The sketch on the face of the stock, and in the view.
    at: Location,
    pub(crate) pose: Location,
    was: Sketch,
    view: Camera,
    /// Where the button went down, and whether the pointer went further than a
    /// click does.
    down: Option<([f32; 2], bool)>,
}

impl HandDraw {
    fn changed(&self) -> bool {
        *self.session.sketch() != self.was
    }

    /// A place of the sketch in the world of the view.
    pub(crate) fn world(&self, p: Vec2) -> [f64; 3] {
        let q = transform_point(Point3::new(p.x, p.y, 0.0), self.pose.pos, self.pose.rot);
        [q.x, q.y, q.z]
    }
}

/// The profile that is open in the sketch: its stored lines are not drawn.
pub(crate) fn edited(state: &State) -> Option<&str> {
    state.hand_draw.as_ref()?.name.as_deref()
}

/// Why a size in the open sketch is not a coordinate in the program.
pub(crate) fn zero_note(state: &State) -> Option<String> {
    let d = state.hand_draw.as_ref()?;
    hand_sketch::zero_note(&state.world, d.setup.as_deref(), d.at, state.units())
}

const fn unit_mm(unit: Unit) -> f64 {
    match unit {
        Unit::Inches => MM_PER_INCH,
        Unit::Millimeters => 1.0,
    }
}

pub(crate) fn run(state: &mut State, door: HandDrawDoor) {
    match door {
        HandDrawDoor::New => begin(state, None),
        HandDrawDoor::Edit(name) => begin(state, Some(name)),
        HandDrawDoor::Finish => {
            finish(state);
        }
        HandDrawDoor::Cancel => {
            if let Some(d) = state.hand_draw.take() {
                state.cam = d.view;
                *state.status = "left the sketch as it was".into();
            }
        }
    }
}

fn begin(state: &mut State, name: Option<String>) {
    if state.hand_draw.is_some() && !finish(state) {
        return;
    }
    match open(state, name) {
        Ok(d) => {
            let status = d.name.as_ref().map_or_else(|| "drawing a new sketch on the stock top".to_owned(), |n| format!("editing {n}"));
            // Clicks in the view are the sketch's alone.
            crate::axis_pick::disarm_all(state);
            state.sim = None;
            state.cam = looking_at(state, &d);
            // The lines are read on the plain stock, not on a selected one.
            let of = d.setup.clone().unwrap_or_default();
            state.show_in(&of, crate::state::UiTarget::SetupNode(of.clone(), crate::state::SetupPage::Settings));
            state.hand_draw = Some(Box::new(d));
            *state.status = status;
        }
        // It stands on the Stock page, beside what mends it.
        Err(why) => {
            crate::actions::target(state, crate::state::UiTarget::Stock);
            state.refuse(ErrorScope::Setup, why);
        }
    }
}

fn open(state: &State, name: Option<String>) -> Result<HandDraw, String> {
    let world = &state.world;
    let (drawn, setup, at, pose) = match &name {
        Some(name) => {
            let (entity, profile) = sketch::find(world, name).ok_or_else(|| format!("'{name}' is not there any more"))?;
            let hand = profile.hand.as_ref().ok_or_else(|| format!("'{name}' was not drawn here as a sketch"))?;
            let pose = sketch::world_pose(world, &entity).ok_or("the sketch has no stock to lie on - set up stock first")?;
            let at = camcraft_app::model::transform_of(world, &entity).unwrap_or_default();
            (hand.sketch.clone(), profile.setup.clone(), at, pose)
        }
        None => {
            let setup = setup::active(world);
            let at = hand_sketch::place(world, setup.as_deref())?;
            let face = sketch::face_frame(world, setup.as_deref()).ok_or("there is no stock to draw on - set up stock first")?;
            (Sketch::new(), setup, at, setup_align::compose(face, at))
        }
    };
    let part = hand_sketch::reference(world, setup.as_deref(), pose);
    let session = Session::new(drawn, part, unit_mm(state.units()));
    // As the session solved it, so that looking at a sketch is no change.
    let was = session.sketch().clone();
    Ok(HandDraw { session, name, setup, at, pose, was, view: state.cam, down: None })
}

/// The camera straight above the sketch, its X to the right, with the stock in
/// the view.
fn looking_at(state: &State, d: &HandDraw) -> Camera {
    let (o, x, z) = (d.world(Vec2::new(0.0, 0.0)), d.world(Vec2::new(1.0, 0.0)), {
        let q = transform_point(Point3::new(0.0, 0.0, 1.0), d.pose.pos, d.pose.rot);
        [q.x, q.y, q.z]
    });
    let less = |a: [f64; 3]| [a[0] - o[0], a[1] - o[1], a[2] - o[2]];
    let (right, up) = (less(x), less(z));
    let (mut lo, mut hi) = (Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0));
    let drawn = d.session.sketch();
    let shapes = (0..drawn.curves.len()).filter_map(|i| drawn.shape(i));
    for p in d.session.part().edges.iter().copied().chain(shapes).flat_map(|e| camcraft_sketcher::polyline_of(&e, 1.0)) {
        lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
    }
    let reach = (hi - lo).len().clamp(20.0, 20_000.0);
    let quarter = std::f64::consts::FRAC_PI_2;
    let facing = |k: i32| Camera { yaw: f64::from(k) * quarter, ..state.cam }.toward(up);
    let along = |c: &Camera| {
        let (r, _, _) = c.view_basis();
        r.0 * right[0] + r.1 * right[1] + r.2 * right[2]
    };
    let mut cam = (0..4).map(facing).max_by(|a, b| along(a).total_cmp(&along(b))).unwrap_or(state.cam);
    cam.projection = ProjectionMode::Orthographic;
    cam.target = d.world((lo + hi) * 0.5);
    cam.dist = reach;
    cam
}

/// Put the sketch in the document. False, with the reason on the status line
/// and the sketch still open, when it cannot be.
pub(crate) fn finish(state: &mut State) -> bool {
    let Some(d) = state.hand_draw.take() else { return true };
    let empty = d.session.sketch().curves.is_empty();
    if !d.changed() || (d.name.is_none() && empty) {
        state.cam = d.view;
        *state.status = if empty { "nothing was drawn" } else { "the sketch is as it was" }.into();
        return true;
    }
    let drawn = d.session.sketch().clone();
    let done = match &d.name {
        None => AddHandSketch::new(&state.world, d.setup.as_deref(), d.at, drawn, None).map(|cmd| {
            let name = cmd.name().to_owned();
            state.history.execute(&state.world, cmd);
            (name, Vec::new(), Vec::new())
        }),
        Some(name) => EditHandSketch::new(&state.world, name, drawn).map(|cmd| {
            let (lost, other_side) = (cmd.lost().to_vec(), cmd.other_side().to_vec());
            state.history.execute(&state.world, cmd);
            (name.clone(), lost, other_side)
        }),
    };
    match done {
        Ok((name, lost, other_side)) => {
            state.cam = d.view;
            state.doc_version += 1;
            state.show_profile(d.setup.as_deref().unwrap_or_default(), &name);
            *state.status = words(state, &name, d.name.is_none(), &lost, &other_side);
            true
        }
        Err(why) => {
            let why = match why {
                CommandError::Needs(why) => why,
                why => why.to_string(),
            };
            state.hand_draw = Some(d);
            state.refuse(ErrorScope::Setup, why);
            false
        }
    }
}

fn words(state: &State, name: &str, new: bool, lost: &[String], other_side: &[String]) -> String {
    let mut out = format!("{} {name}", if new { "added" } else { "changed" });
    if let Some((_, profile)) = sketch::find(&state.world, name) {
        let (closed, open) = (profile.data.chains().closed.len(), profile.data.chains().open.len());
        out.push_str(&format!(": {closed} closed and {open} open outline{}", if closed + open == 1 { "" } else { "s" }));
    }
    if !lost.is_empty() {
        out.push_str(&format!(" - pick the lines again in {}: theirs are gone", lost.join(", ")));
    }
    if !other_side.is_empty() {
        out.push_str(&format!(" - check the Side of {}: on Auto it now cuts on the other side of a line", other_side.join(", ")));
    }
    out
}

/// Before a command that reads or leaves the document: the sketch goes in
/// first. False when it cannot; `what` is not done then.
pub(crate) fn land(state: &mut State, what: &str) -> bool {
    if state.hand_draw.is_none() || finish(state) {
        return true;
    }
    let why = state.status.to_string();
    *state.status = format!("{what}: {why}");
    false
}

/// The pointer on the plane of the sketch, and the size of a pixel there.
fn on_plane(state: &State, pose: Location, p: [f32; 2]) -> Option<(Vec2, f64)> {
    let hit = |p: [f32; 2]| {
        let (o, d) = crate::interact::ray_at(state, p)?;
        let at = |q: [f64; 3]| transform_inverse_point(Point3::new(q[0], q[1], q[2]), pose.pos, pose.rot);
        let (a, b) = (at(o), at([o[0] + d[0], o[1] + d[1], o[2] + d[2]]));
        let fall = a.z - b.z;
        // Seen from its edge the plane has no place under the pointer.
        (fall.abs() > 0.05).then(|| {
            let t = a.z / fall;
            Vec2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
        })
    };
    let here = hit(p)?;
    let px = hit([p[0] + 1.0, p[1]])?.dist(here).max(hit([p[0], p[1] + 1.0])?.dist(here));
    (px.is_finite() && px > 0.0).then_some((here, px))
}

/// The mouse of one frame.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Mouse {
    pub(crate) at: Option<[f32; 2]>,
    /// Over the view, and over nothing that lies on it.
    pub(crate) hot: bool,
    pub(crate) pressed: bool,
    pub(crate) released: bool,
    pub(crate) double: bool,
    /// Ctrl or Shift: add to the picks.
    pub(crate) add: bool,
}

pub(crate) fn mouse(state: &mut State, m: Mouse) {
    let unit = unit_mm(state.units());
    let Some((pose, name, setup, at)) = state.hand_draw.as_ref().map(|d| (d.pose, d.name.clone(), d.setup.clone(), d.at)) else { return };
    // An agent can move the stock while the sketch is open.
    let now = match name {
        Some(name) => sketch::find(&state.world, &name).and_then(|(e, _)| sketch::world_pose(&state.world, &e)),
        None => sketch::face_frame(&state.world, setup.as_deref()).map(|f| setup_align::compose(f, at)),
    };
    let pose = now.unwrap_or(pose);
    let place = m.at.and_then(|p| on_plane(state, pose, p));
    let Some(d) = state.hand_draw.as_mut() else { return };
    d.pose = pose;
    d.session.set_unit(unit);
    let (Some(p), Some((place, px))) = (m.at, place) else { return };
    if m.hot || d.down.is_some() {
        d.session.hover(place, px);
    }
    if m.pressed && m.hot {
        d.down = Some((p, false));
        d.session.press(m.add);
    }
    if let Some((from, gone)) = &mut d.down {
        *gone |= (p[0] - from[0]).hypot(p[1] - from[1]) > crate::interact::CLICK_TRAVEL_PX;
        if *gone && d.session.pressing() {
            d.session.drag();
        }
    }
    if m.released && d.down.take().is_some() {
        d.session.release();
        if m.double {
            d.session.double();
        }
    }
}

/// The keys of one frame that the sketch takes; the others stay in `events`.
pub(crate) fn keys(state: &mut State, events: &mut Vec<egui::Event>) {
    use egui::{Event, Key};
    let Some(d) = state.hand_draw.as_mut() else { return };
    let s = &mut d.session;
    events.retain(|e| {
        match e {
            Event::Text(text) => {
                for c in text.chars() {
                    s.type_char(c);
                }
                return false;
            }
            Event::Key { key, pressed, modifiers: m, .. } => {
                let (key, pressed) = (*key, *pressed);
                if m.command {
                    if !matches!(key, Key::Z | Key::Y) {
                        return true;
                    }
                    if pressed && (key == Key::Y || m.shift) {
                        s.redo();
                    } else if pressed {
                        s.undo();
                    }
                    return false;
                }
                if m.alt {
                    return true;
                }
                if !pressed {
                    return !is_ours(key);
                }
                match key {
                    Key::Escape => {
                        s.escape();
                    }
                    Key::Enter => s.enter(),
                    Key::Tab => s.next_field(),
                    Key::Delete => s.delete(),
                    Key::Backspace => {
                        if !s.backspace() {
                            s.delete();
                        }
                    }
                    Key::G => s.grid = !s.grid,
                    Key::X => s.construction(),
                    _ => {
                        let letter = Some(key.name()).filter(|n| n.len() == 1).and_then(|n| n.chars().next());
                        if let Some(tool) = Tool::ALL.into_iter().find(|t| t.key().is_some() && t.key() == letter) {
                            s.take(tool);
                        } else {
                            // The other letters act on the document: not now.
                            return !is_ours(key);
                        }
                    }
                }
                return false;
            }
            _ => {}
        }
        true
    });
}

fn is_ours(key: egui::Key) -> bool {
    use egui::Key;
    key.name().len() == 1 || matches!(key, Key::Escape | Key::Enter | Key::Tab | Key::Delete | Key::Backspace | Key::Minus | Key::Plus | Key::Slash | Key::Period | Key::Comma)
}
