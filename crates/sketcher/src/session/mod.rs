//! A sketch being drawn: which tool is in hand, what was clicked, what was
//! typed, and what a click or Enter does next. The window feeds it places in
//! the sketch's plane and draws what it says; it knows no window.
//! Provenance: see the crate root. The tools and their order of clicks are the
//! ones every sketcher has; none was copied.

use std::f64::consts::TAU;

use solidcraft_geom::prelude::*;

use crate::{
    Axis, ConstraintKind, CurveKind, DimLayout, Editor, Ent, Reference, Relation, Shape, Sketch, Snap, SnapKind, Vec2, angle_of, arc_centre, arc_three, axis_of,
    circle, copy_edge, dimension, fillet, guess, hit, layout, line, offset, offset_side, rectangle, relate, slot, snap, text_of, toggle_construction, trim,
    trim_piece, typed, value_of,
};

mod keys;
mod look;
mod mouse;
mod tool;

pub use tool::Tool;

/// How near the pointer must be to a thing, in screen pixels.
const REACH_PX: f64 = 9.0;
/// Half the height of a size's text, and half the width of one of its letters.
const TEXT_PX: (f64, f64) = (8.0, 3.8);
/// How far a mark stands off its curve, and the next mark off it.
const MARK_PX: f64 = 14.0;

/// A number that can be typed for what is being drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub label: &'static str,
    /// What was typed, or the number as the pointer has it.
    pub text: String,
    pub typed: bool,
    /// Typing goes into it.
    pub active: bool,
}

/// A size as it is drawn.
#[derive(Clone, Debug)]
pub struct Size {
    pub id: String,
    pub text: String,
    pub half: Vec2,
    pub layout: DimLayout,
}

/// The mark of a constraint beside what it holds.
#[derive(Clone, Debug)]
pub struct Mark {
    pub id: String,
    pub at: Vec2,
    pub sign: &'static str,
    pub name: &'static str,
}

enum Press {
    Ent(Ent, Vec2),
    Size(String),
    Box(Vec2),
}

pub struct Session {
    ed: Editor,
    part: Reference,
    tool: Tool,
    places: Vec<Snap>,
    picks: Vec<Ent>,
    /// Picked sizes and constraints, by id.
    held: Vec<String>,
    typed: [String; 2],
    field: usize,
    /// What was typed for the place before, for the sizes of the whole.
    early: Option<[String; 2]>,
    /// The size whose number is being typed.
    sizing: Option<String>,
    press: Option<(Press, bool, bool)>,
    at: Vec2,
    px: f64,
    now: Option<Snap>,
    /// How far the pointer went round the centre of a centre arc.
    turn: f64,
    radius: f64,
    note: Option<String>,
    /// The millimetres in one shown unit.
    unit: f64,
    pub grid: bool,
}

impl Session {
    /// `unit`: the millimetres in the unit that sizes are shown and typed in.
    #[must_use]
    pub fn new(sketch: Sketch, part: Reference, unit: f64) -> Self {
        let tool = if sketch.curves.is_empty() { Tool::Line } else { Tool::Select };
        Session {
            ed: Editor::new(sketch),
            part,
            tool,
            places: Vec::new(),
            picks: Vec::new(),
            held: Vec::new(),
            typed: Default::default(),
            field: 0,
            early: None,
            sizing: None,
            press: None,
            at: Vec2::new(0.0, 0.0),
            px: 0.1,
            now: None,
            turn: 0.0,
            radius: if unit > 20.0 { unit / 8.0 } else { 3.0 },
            note: None,
            unit,
            grid: true,
        }
    }

    #[must_use]
    pub fn sketch(&self) -> &Sketch {
        self.ed.sketch()
    }
    #[must_use]
    pub fn editor(&self) -> &Editor {
        &self.ed
    }
    #[must_use]
    pub fn part(&self) -> &Reference {
        &self.part
    }
    #[must_use]
    pub fn tool(&self) -> Tool {
        self.tool
    }
    #[must_use]
    pub fn picks(&self) -> &[Ent] {
        &self.picks
    }
    #[must_use]
    pub fn held(&self) -> &[String] {
        &self.held
    }
    /// Why the last click or key did nothing.
    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }
    /// How wide one screen pixel is, mm.
    #[must_use]
    pub fn pixel(&self) -> f64 {
        self.px
    }
    #[must_use]
    pub fn pointer(&self) -> Vec2 {
        self.at
    }
    /// Where the pointer snapped.
    #[must_use]
    pub fn snapped(&self) -> Option<Snap> {
        self.now
    }
    #[must_use]
    pub fn places(&self) -> &[Snap] {
        &self.places
    }
    /// Is a button held on something of the sketch?
    #[must_use]
    pub fn pressing(&self) -> bool {
        self.press.is_some()
    }
    /// The unit that sizes are shown in changed.
    pub fn set_unit(&mut self, unit: f64) {
        self.unit = unit;
    }

    fn say<T>(&mut self, r: Result<T, String>) -> Option<T> {
        match r {
            Ok(t) => {
                self.note = None;
                Some(t)
            }
            Err(why) => {
                self.note = Some(why);
                None
            }
        }
    }

    fn start_again(&mut self) {
        self.places.clear();
        self.picks.clear();
        self.held.clear();
        self.untype();
        self.early = None;
        self.sizing = None;
        self.press = None;
        self.turn = 0.0;
    }

    fn untype(&mut self) {
        self.typed = Default::default();
        self.field = 0;
    }

    pub fn take(&mut self, tool: Tool) {
        // A line or a circle that is picked is sized at once.
        let keep = if tool == Tool::Dimension { std::mem::take(&mut self.picks) } else { Vec::new() };
        self.start_again();
        self.picks = if keep.len() <= 2 && dimension(self.sketch(), &keep, self.at).is_some() { keep } else { Vec::new() };
        self.tool = tool;
        self.note = None;
    }
}

fn toggle<T: PartialEq>(all: &mut Vec<T>, one: T, add: bool) {
    match all.iter().position(|x| *x == one) {
        Some(i) if add => {
            all.remove(i);
        }
        Some(_) => {}
        None => all.push(one),
    }
}

/// The place for the text of a size beside the line `l`, `off` to its left.
fn beside(sk: &Sketch, l: usize, off: f64) -> Vec2 {
    let Some(Shape::Line { a, b }) = sk.shape(l) else { return Vec2::new(0.0, 0.0) };
    (a + b) * 0.5 + (b - a).normalized().unwrap_or(Vec2::X).perp() * off
}

/// [`beside`] on the side away from the other lines.
fn outside(sk: &Sketch, l: usize, all: &[usize], off: f64) -> Vec2 {
    let mid = |l: usize| beside(sk, l, 0.0);
    let centre = all.iter().fold(Vec2::new(0.0, 0.0), |s, l| s + mid(*l)) * (1.0 / all.len() as f64);
    let (p, q) = (beside(sk, l, off), beside(sk, l, -off));
    if p.dist(centre) > q.dist(centre) { p } else { q }
}

/// The top of the arc of radius `r` from `a` to `b` that bulges to `to`.
fn bulge(a: Vec2, b: Vec2, to: Vec2, r: f64) -> Option<Vec2> {
    let (m, half) = ((a + b) * 0.5, a.dist(b) / 2.0);
    let n = (b - a).normalized()?.perp();
    let d = (to - m).dot(n);
    let root = (r >= half).then(|| (r * r - half * half).sqrt())?;
    // Past the half circle the pointer asks for the long way round.
    let high = if d.abs() > half { r + root } else { r - root };
    Some(m + n * (high * if d < 0.0 { -1.0 } else { 1.0 }))
}
