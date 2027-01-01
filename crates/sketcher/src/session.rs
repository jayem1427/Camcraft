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

/// How near the pointer must be to a thing, in screen pixels.
const REACH_PX: f64 = 9.0;
/// Half the height of a size's text, and half the width of one of its letters.
const TEXT_PX: (f64, f64) = (8.0, 3.8);
/// How far a mark stands off its curve, and the next mark off it.
const MARK_PX: f64 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Line,
    Rectangle,
    CentreRectangle,
    Circle,
    Arc,
    CentreArc,
    Slot,
    Dimension,
    Trim,
    Offset,
    Fillet,
    PartEdge,
}

impl Tool {
    pub const ALL: [Tool; 13] = [
        Tool::Select,
        Tool::Line,
        Tool::Rectangle,
        Tool::CentreRectangle,
        Tool::Circle,
        Tool::Arc,
        Tool::CentreArc,
        Tool::Slot,
        Tool::Dimension,
        Tool::Trim,
        Tool::Offset,
        Tool::Fillet,
        Tool::PartEdge,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Line => "Line",
            Tool::Rectangle => "Rectangle",
            Tool::CentreRectangle => "Centre rectangle",
            Tool::Circle => "Circle",
            Tool::Arc => "Arc",
            Tool::CentreArc => "Centre arc",
            Tool::Slot => "Slot",
            Tool::Dimension => "Dimension",
            Tool::Trim => "Trim",
            Tool::Offset => "Offset",
            Tool::Fillet => "Fillet",
            Tool::PartEdge => "Part edge",
        }
    }

    /// The letter that takes the tool.
    #[must_use]
    pub fn key(self) -> Option<char> {
        Some(match self {
            Tool::Select => 'S',
            Tool::Line => 'L',
            Tool::Rectangle => 'R',
            Tool::Circle => 'C',
            Tool::Arc => 'A',
            Tool::Dimension => 'D',
            Tool::Trim => 'T',
            Tool::Offset => 'O',
            Tool::Fillet => 'F',
            Tool::PartEdge => 'P',
            Tool::CentreRectangle | Tool::CentreArc | Tool::Slot => return None,
        })
    }

    /// What the tool does, in a line.
    #[must_use]
    pub fn about(self) -> &'static str {
        match self {
            Tool::Select => "Pick lines, points and sizes, or drag them",
            Tool::Line => "Draw lines end to end",
            Tool::Rectangle => "Draw a rectangle from corner to corner",
            Tool::CentreRectangle => "Draw a rectangle from its centre",
            Tool::Circle => "Draw a circle from its centre",
            Tool::Arc => "Draw an arc from its two ends and a point on it",
            Tool::CentreArc => "Draw an arc from its centre and its two ends",
            Tool::Slot => "Draw a slot from the centres of its two round ends",
            Tool::Dimension => "Set the size of a line or circle, or a distance or angle between two things",
            Tool::Trim => "Cut a curve off at its nearest crossings",
            Tool::Offset => "Draw a copy of connected curves at a distance from them",
            Tool::Fillet => "Round a corner",
            Tool::PartEdge => "Copy an edge of the part into the sketch",
        }
    }
}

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

    /// The step of the grid: a round number of the shown unit that is wide
    /// enough to aim at.
    #[must_use]
    pub fn grid_step(&self) -> f64 {
        let least = 9.0 * self.px / self.unit;
        let ten = 10f64.powf(least.max(1e-9).log10().floor());
        let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * ten).find(|s| *s >= least).unwrap_or(ten * 10.0);
        step * self.unit
    }

    fn reach(&self) -> f64 {
        REACH_PX * self.px
    }

    /// The pointer is at `p`, and one screen pixel is `px` mm wide.
    pub fn hover(&mut self, p: Vec2, px: f64) {
        if !(p.is_finite() && px.is_finite() && px > 0.0) {
            return;
        }
        self.px = px;
        if self.tool == Tool::CentreArc && self.places.len() == 2 {
            let (c, a) = (self.places[0].at, self.places[1].at);
            let way = |q: Vec2| (q - c).y.atan2((q - c).x);
            let old = if self.turn == 0.0 { way(a) } else { way(self.at) };
            let step = (way(p) - old + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
            self.turn = (self.turn + step).clamp(-TAU, TAU);
        }
        self.at = p;
        let drawing = matches!(
            self.tool,
            Tool::Line | Tool::Rectangle | Tool::CentreRectangle | Tool::Circle | Tool::Arc | Tool::CentreArc | Tool::Slot
        );
        self.now = (drawing && self.sizing.is_none()).then(|| self.aim());
    }

    /// Where the next place goes: the snap under the pointer, moved to what
    /// was typed.
    fn aim(&self) -> Snap {
        let grid = self.grid.then(|| self.grid_step());
        let mut s = snap(self.sketch(), &self.part, self.at, self.reach(), grid, None);
        let Some(a) = self.places.last().map(|p| p.at) else { return s };
        let size = |i: usize| self.typed.get(i).and_then(|t| typed::number(t, self.unit, i == 1 && self.tool != Tool::Rectangle && self.tool != Tool::CentreRectangle));
        match (self.tool, self.places.len()) {
            (Tool::Line, _) | (Tool::Slot, 1) => {
                if s.kind == SnapKind::Free || s.kind == SnapKind::Grid {
                    match axis_of(a, self.at) {
                        Some(Axis::Level) => s.at.y = a.y,
                        Some(Axis::Upright) => s.at.x = a.x,
                        None => {}
                    }
                }
                let d = s.at - a;
                let way = size(1).map_or_else(|| d.normalized().unwrap_or(Vec2::X), |t| Vec2::from_angle(t.to_radians()));
                let long = size(0).unwrap_or_else(|| if size(1).is_some() { d.dot(way).abs() } else { d.len() });
                if size(0).is_some() || size(1).is_some() { s.moved(a + way * long) } else { s }
            }
            (Tool::Rectangle | Tool::CentreRectangle, _) => {
                let k = if self.tool == Tool::CentreRectangle { 0.5 } else { 1.0 };
                let d = s.at - a;
                let side = |v: f64, t: Option<f64>| t.map_or(v, |t| t * k * if v < 0.0 { -1.0 } else { 1.0 });
                s.moved(a + Vec2::new(side(d.x, size(0)), side(d.y, size(1))))
            }
            (Tool::Circle, _) => match size(0) {
                Some(d) => s.moved(a + (s.at - a).normalized().unwrap_or(Vec2::X) * (d / 2.0)),
                None => s,
            },
            (Tool::CentreArc, 1) => match size(0) {
                Some(r) => s.moved(a + (s.at - a).normalized().unwrap_or(Vec2::X) * r),
                None => s,
            },
            (Tool::CentreArc, 2) => {
                let c = self.places[0].at;
                let r = c.dist(a);
                match typed::number(&self.typed[0], self.unit, true) {
                    Some(t) => {
                        let sign = if self.turn < 0.0 { -1.0 } else { 1.0 };
                        s.moved(c + Vec2::from_angle((a - c).y.atan2((a - c).x) + sign * t.to_radians()) * r)
                    }
                    None => s.moved(c + (s.at - c).normalized().unwrap_or(Vec2::X) * r),
                }
            }
            (Tool::Arc, 2) => match size(0) {
                Some(r) => Snap::free(bulge(self.places[0].at, self.places[1].at, s.at, r).unwrap_or(s.at)),
                None => s,
            },
            _ => s,
        }
    }

    fn slot_width(&self) -> f64 {
        typed::number(&self.typed[0], self.unit, false).unwrap_or_else(|| {
            let (a, b) = (self.places[0].at, self.places[1].at);
            let n = (b - a).normalized().unwrap_or(Vec2::X).perp();
            let s = self.now.map_or(self.at, |s| s.at);
            (s - a).dot(n).abs() * 2.0
        })
    }

    /// The signed distance of the offset that the pointer and the typed number
    /// ask for.
    fn offset_by(&self) -> Option<(usize, f64)> {
        let Some(Ent::Curve(c)) = self.picks.first().copied() else { return None };
        let d = offset_side(self.sketch(), c, self.at)?;
        let size = typed::number(&self.typed[0], self.unit, false).unwrap_or_else(|| match self.grid {
            true => (d.abs() / self.grid_step()).round() * self.grid_step(),
            false => d.abs(),
        });
        Some((c, size * if d < 0.0 { -1.0 } else { 1.0 }))
    }

    fn corner(&self) -> Option<usize> {
        match hit(self.sketch(), self.at, self.reach() * 1.5) {
            Some(Ent::Point(p)) => Some(p),
            _ => None,
        }
    }

    fn fillet_radius(&self) -> f64 {
        typed::number(&self.typed[0], self.unit, false).unwrap_or(self.radius)
    }

    fn edge(&self) -> Option<Shape> {
        let near = |e: &&Shape| e.dist(self.at);
        self.part.edges.iter().filter(|e| near(e) <= self.reach()).min_by(|a, b| near(a).total_cmp(&near(b))).copied()
    }

    /// What is under the pointer that a click would take.
    #[must_use]
    pub fn under(&self) -> Option<Ent> {
        let e = hit(self.sketch(), self.at, self.reach());
        match self.tool {
            Tool::Select | Tool::Dimension => e,
            Tool::Trim | Tool::Offset if self.picks.is_empty() => match e {
                Some(Ent::Curve(_)) => e,
                // A point lies on curves: the nearest one.
                Some(Ent::Point(_)) => self.curve_near().map(Ent::Curve),
                None => None,
            },
            Tool::Fillet => self.corner().map(Ent::Point),
            _ => None,
        }
    }

    fn curve_near(&self) -> Option<usize> {
        let sk = self.sketch();
        (0..sk.curves.len())
            .filter_map(|i| Some((i, sk.shape(i)?.dist(self.at))))
            .filter(|(_, d)| *d <= self.reach())
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    // ---- what is drawn -----------------------------------------------------

    /// What a click now would add, as curves.
    #[must_use]
    pub fn preview(&self) -> Vec<Shape> {
        let mut sk = Sketch::new();
        let made = match (self.tool, self.places.as_slice(), self.now) {
            (Tool::Line, [a], Some(b)) => return vec![Shape::Line { a: a.at, b: b.at }],
            (Tool::Rectangle | Tool::CentreRectangle, [a], Some(b)) => {
                let a = if self.tool == Tool::CentreRectangle { a.at * 2.0 - b.at } else { a.at };
                let c = [a, Vec2::new(b.at.x, a.y), b.at, Vec2::new(a.x, b.at.y)];
                return (0..4).map(|i| Shape::Line { a: c[i], b: c[(i + 1) % 4] }).collect();
            }
            (Tool::Circle, [a], Some(b)) => return vec![Shape::Round { c: a.at, r: a.at.dist(b.at).max(1e-9), start: 0.0, sweep: TAU }],
            (Tool::Arc, [a], Some(b)) => return vec![Shape::Line { a: a.at, b: b.at }],
            (Tool::Arc, [a, b], Some(s)) => arc_three(&mut sk, &Snap::free(a.at), &Snap::free(b.at), s.at).map(|_| ()),
            (Tool::CentreArc, [a], Some(b)) => return vec![Shape::Line { a: a.at, b: b.at }],
            (Tool::CentreArc, [c, a], Some(b)) => {
                arc_centre(&mut sk, &Snap::free(c.at), &Snap::free(a.at), &Snap::free(b.at), self.turn >= 0.0).map(|_| ())
            }
            (Tool::Slot, [a], Some(b)) => return vec![Shape::Line { a: a.at, b: b.at }],
            (Tool::Slot, [a, b], Some(_)) => slot(&mut sk, &Snap::free(a.at), &Snap::free(b.at), self.slot_width()).map(|_| ()),
            (Tool::Trim, ..) => return self.curve_near().and_then(|c| trim_piece(self.sketch(), c, self.at)).into_iter().collect(),
            (Tool::PartEdge, ..) => return self.edge().into_iter().collect(),
            (Tool::Offset, ..) => {
                let Some((c, d)) = self.offset_by() else { return Vec::new() };
                let mut sk = self.sketch().clone();
                let Ok(new) = offset(&mut sk, c, d) else { return Vec::new() };
                return new.into_iter().filter_map(|i| sk.shape(i)).collect();
            }
            (Tool::Fillet, ..) => {
                let mut sk = self.sketch().clone();
                let Some(Ok(arc)) = self.corner().map(|p| fillet(&mut sk, p, self.fillet_radius())) else { return Vec::new() };
                return sk.shape(arc).into_iter().collect();
            }
            _ => return Vec::new(),
        };
        if made.is_err() {
            return Vec::new();
        }
        (0..sk.curves.len()).filter_map(|i| sk.shape(i)).collect()
    }

    /// The rubber band of a pick box.
    #[must_use]
    pub fn pick_box(&self) -> Option<(Vec2, Vec2)> {
        match &self.press {
            Some((Press::Box(a), true, _)) => Some((*a, self.at)),
            _ => None,
        }
    }

    /// The size that a click would place, or the one being dragged.
    #[must_use]
    pub fn next_size(&self) -> Option<Size> {
        if self.tool != Tool::Dimension || self.sizing.is_some() {
            return None;
        }
        let kind = dimension(self.sketch(), &self.picks, self.at)?;
        self.size_of("", &kind, text_of(self.sketch(), &kind, self.at))
    }

    fn size_of(&self, id: &str, kind: &ConstraintKind, text: Option<Vec2>) -> Option<Size> {
        let words = self.words(kind)?;
        let half = Vec2::new((words.chars().count() as f64 * TEXT_PX.1 + 4.0) * self.px, TEXT_PX.0 * self.px);
        let layout = layout(self.sketch(), kind, text, self.px, half)?;
        Some(Size { id: id.to_owned(), text: words, half, layout })
    }

    /// A size as it is written.
    fn words(&self, kind: &ConstraintKind) -> Option<String> {
        let v = value_of(kind)?;
        Some(match kind {
            k if k.is_angle() => format!("{}\u{b0}", typed::shown(v, 2)),
            ConstraintKind::Radius { .. } => format!("R{}", self.shown(v)),
            ConstraintKind::Diameter { .. } => format!("\u{d8}{}", self.shown(v)),
            _ => self.shown(v.abs()),
        })
    }

    fn shown(&self, mm: f64) -> String {
        typed::shown(mm / self.unit, if self.unit > 20.0 { 4 } else { 3 })
    }

    /// The sizes of the sketch as they are drawn.
    #[must_use]
    pub fn sizes(&self) -> Vec<Size> {
        self.sketch().constraints.iter().filter_map(|k| self.size_of(&k.id, &k.kind, k.text)).collect()
    }

    fn size_under(&self) -> Option<String> {
        self.sizes()
            .into_iter()
            .find(|s| {
                let d = self.at - s.layout.text;
                d.x.abs() <= s.half.x && d.y.abs() <= s.half.y
            })
            .map(|s| s.id)
    }

    /// The marks of the constraints, side by side along what they hold.
    #[must_use]
    pub fn marks(&self) -> Vec<Mark> {
        let sk = self.sketch();
        let mut taken: std::collections::HashMap<Ent, usize> = std::collections::HashMap::new();
        let mut out = Vec::new();
        for k in &sk.constraints {
            let Some(sign) = Relation::mark(&k.kind) else { continue };
            for e in holds(&k.kind) {
                let n = taken.entry(e).or_default();
                let step = *n as f64 * MARK_PX * self.px;
                *n += 1;
                let at = match e {
                    Ent::Point(p) => sk.point(p).map(|p| p + Vec2::new(0.8 * MARK_PX * self.px + step, -0.8 * MARK_PX * self.px)),
                    Ent::Curve(c) => sk.shape(c).map(|s| {
                        let (t0, t1) = s.range();
                        let m = s.point((t0 + t1) / 2.0);
                        let along = match s {
                            Shape::Line { a, b } => (b - a).normalized().unwrap_or(Vec2::X),
                            Shape::Round { c, .. } => (m - c).normalized().unwrap_or(Vec2::X).perp(),
                        };
                        m + along.perp() * (MARK_PX * self.px) + along * step
                    }),
                };
                if let Some(at) = at {
                    out.push(Mark { id: k.id.clone(), at, sign, name: k.kind.name() });
                }
            }
        }
        out
    }

    fn mark_under(&self) -> Option<String> {
        let marks = self.marks();
        marks.into_iter().find(|m| m.at.dist(self.at) <= 0.5 * MARK_PX * self.px).map(|m| m.id)
    }

    /// The numbers that can be typed now, with the pointer's own.
    #[must_use]
    pub fn fields(&self) -> Vec<Field> {
        let now = self.now.map(|s| s.at);
        let live: Vec<(&'static str, String)> = if let Some(kind) = self.sizing.as_ref().and_then(|id| self.sketch().constraints.iter().find(|k| k.id == *id)) {
            let v = value_of(&kind.kind).unwrap_or(0.0);
            vec![("Size", if kind.kind.is_angle() { typed::shown(v, 2) } else { self.shown(v.abs()) })]
        } else {
            match (self.tool, self.places.as_slice(), now) {
                (Tool::Line, [a], Some(b)) | (Tool::Slot, [a], Some(b)) => {
                    let d = b - a.at;
                    vec![("Length", self.shown(d.len())), ("Angle", typed::shown(d.y.atan2(d.x).to_degrees(), 2))]
                }
                (Tool::Rectangle | Tool::CentreRectangle, [a], Some(b)) => {
                    let k = if self.tool == Tool::CentreRectangle { 2.0 } else { 1.0 };
                    vec![("Width", self.shown((b.x - a.at.x).abs() * k)), ("Height", self.shown((b.y - a.at.y).abs() * k))]
                }
                (Tool::Circle, [a], Some(b)) => vec![("Diameter", self.shown(a.at.dist(b) * 2.0))],
                (Tool::CentreArc, [a], Some(b)) => vec![("Radius", self.shown(a.at.dist(b)))],
                (Tool::CentreArc, [..], Some(_)) if self.places.len() == 2 => vec![("Angle", typed::shown(self.turn.abs().to_degrees(), 2))],
                (Tool::Arc, [_, _], Some(_)) => {
                    let r = self.preview().first().and_then(|s| if let Shape::Round { r, .. } = s { Some(*r) } else { None });
                    vec![("Radius", r.map_or_else(String::new, |r| self.shown(r)))]
                }
                (Tool::Slot, [_, _], Some(_)) => vec![("Width", self.shown(self.slot_width()))],
                (Tool::Offset, ..) if !self.picks.is_empty() => vec![("Distance", self.offset_by().map_or_else(String::new, |(_, d)| self.shown(d.abs())))],
                (Tool::Fillet, ..) => vec![("Radius", self.shown(self.radius))],
                _ => Vec::new(),
            }
        };
        live.into_iter()
            .enumerate()
            .map(|(i, (label, text))| {
                let t = &self.typed[i];
                Field { label, typed: !t.is_empty(), text: if t.is_empty() { text } else { t.clone() }, active: i == self.field }
            })
            .collect()
    }

    /// Where the typed numbers stand: at the size that is being typed, else at
    /// the pointer (`None`).
    #[must_use]
    pub fn sizing_at(&self) -> Option<Vec2> {
        let id = self.sizing.as_ref()?;
        self.sizes().into_iter().find(|s| s.id == *id).map(|s| s.layout.text)
    }

    /// What to do next, in a line.
    #[must_use]
    pub fn prompt(&self) -> String {
        if self.sizing.is_some() {
            return "Type the size and press Enter, or click to keep it".into();
        }
        match (self.tool, self.places.len()) {
            (Tool::Select, _) if self.picks.len() + self.held.len() > 0 => "Delete removes the picks; a constraint below holds them".into(),
            (Tool::Select, _) => "Click to pick, drag to move; double-click a size to change it".into(),
            (Tool::Line, 0) => "Click where the line starts".into(),
            (Tool::Line, _) => "Click where it ends, or type its length; Esc ends the run".into(),
            (Tool::Rectangle, 0) => "Click the first corner".into(),
            (Tool::CentreRectangle, 0) => "Click the centre".into(),
            (Tool::Rectangle | Tool::CentreRectangle, _) => "Click the corner, or type the width, Tab, the height and Enter".into(),
            (Tool::Circle, 0) => "Click the centre".into(),
            (Tool::Circle, _) => "Click for its size, or type the diameter and Enter".into(),
            (Tool::Arc, 0) => "Click one end".into(),
            (Tool::Arc, 1) => "Click the other end".into(),
            (Tool::Arc, _) => "Click a point on the arc, or type the radius and Enter".into(),
            (Tool::CentreArc, 0) => "Click the centre".into(),
            (Tool::CentreArc, 1) => "Click where the arc starts".into(),
            (Tool::CentreArc, _) => "Click where it ends, or type the angle and Enter".into(),
            (Tool::Slot, 0) => "Click the centre of one round end".into(),
            (Tool::Slot, 1) => "Click the centre of the other round end".into(),
            (Tool::Slot, _) => "Click for its width, or type it and Enter".into(),
            (Tool::Dimension, _) if self.picks.is_empty() => "Click a line, an arc, a circle or a point".into(),
            (Tool::Dimension, _) => "Click where the size goes, or a second thing to measure to".into(),
            (Tool::Trim, _) => "Click the piece to cut off".into(),
            (Tool::Offset, _) if self.picks.is_empty() => "Click a curve: what is connected to it comes along".into(),
            (Tool::Offset, _) => "Click the side, or type the distance and Enter".into(),
            (Tool::Fillet, _) => "Type the radius, then click the corners".into(),
            (Tool::PartEdge, _) => "Click an edge of the part or the stock".into(),
        }
    }

    // ---- the mouse ---------------------------------------------------------

    /// The button went down at the pointer.
    pub fn press(&mut self, add: bool) {
        if self.sizing.is_some() {
            self.finish_size();
        }
        if self.tool != Tool::Select {
            return;
        }
        let what = if let Some(id) = self.size_under() {
            Press::Size(id)
        } else if let Some(e) = hit(self.sketch(), self.at, self.reach()) {
            Press::Ent(e, self.at)
        } else {
            Press::Box(self.at)
        };
        self.press = Some((what, false, add));
    }

    /// The pointer moved with the button down, further than a click does.
    pub fn drag(&mut self) {
        let Some((what, moved, _)) = &mut self.press else { return };
        let first = !std::mem::replace(moved, true);
        match what {
            Press::Ent(e, from) => {
                let (e, from) = (*e, *from);
                if first {
                    self.ed.begin_drag();
                }
                let skip = if let Ent::Point(p) = e { Some(p) } else { None };
                let to = if skip.is_some() {
                    snap(self.ed.sketch(), &self.part, self.at, REACH_PX * self.px, self.grid.then(|| self.grid_step()), skip).at
                } else {
                    self.at
                };
                self.ed.drag(e, from, to);
                if !matches!(e, Ent::Point(_)) {
                    self.press = Some((Press::Ent(e, self.at), true, false));
                }
            }
            Press::Size(id) => {
                let id = id.clone();
                if first {
                    self.ed.begin_drag();
                }
                let at = self.at;
                self.ed.place_text(&id, at);
            }
            Press::Box(_) => {}
        }
    }

    /// The button came up.
    pub fn release(&mut self) {
        if self.tool != Tool::Select {
            self.click();
            return;
        }
        let Some((what, moved, add)) = self.press.take() else { return };
        match (what, moved) {
            (Press::Ent(..) | Press::Size(_), true) => self.ed.end_drag(),
            (Press::Ent(e, _), false) => {
                if !add {
                    self.held.clear();
                    self.picks.retain(|p| *p == e);
                }
                toggle(&mut self.picks, e, add);
            }
            (Press::Size(id), false) => {
                if !add {
                    self.picks.clear();
                    self.held.retain(|h| *h == id);
                }
                toggle(&mut self.held, id, add);
            }
            (Press::Box(_), false) => {
                let mark = self.mark_under();
                if !add {
                    self.picks.clear();
                    self.held.clear();
                }
                if let Some(id) = mark {
                    toggle(&mut self.held, id, add);
                }
            }
            (Press::Box(a), true) => {
                if !add {
                    self.picks.clear();
                    self.held.clear();
                }
                let (lo, hi) = (Vec2::new(a.x.min(self.at.x), a.y.min(self.at.y)), Vec2::new(a.x.max(self.at.x), a.y.max(self.at.y)));
                let inside = |p: Vec2| p.x >= lo.x && p.x <= hi.x && p.y >= lo.y && p.y <= hi.y;
                let sk = self.ed.sketch();
                for i in 0..sk.curves.len() {
                    let whole = sk.shape(i).is_some_and(|s| crate::polyline_of(&s, 0.1).into_iter().all(inside));
                    if whole && !self.picks.contains(&Ent::Curve(i)) {
                        self.picks.push(Ent::Curve(i));
                    }
                }
            }
        }
        self.note = None;
    }

    /// A second click at the same place.
    pub fn double(&mut self) {
        match self.tool {
            Tool::Select => {
                if let Some(id) = self.size_under() {
                    self.change_size(id);
                }
            }
            // The run of lines ends where it was clicked twice.
            Tool::Line => self.start_again(),
            _ => {}
        }
    }

    /// Type a new number for the size `id`.
    pub fn change_size(&mut self, id: String) {
        self.start_again();
        self.sizing = Some(id);
    }

    fn click(&mut self) {
        self.now = self.now.map(|_| self.aim());
        match self.tool {
            Tool::Select => {}
            Tool::Line | Tool::Rectangle | Tool::CentreRectangle | Tool::Circle | Tool::Arc | Tool::CentreArc | Tool::Slot => self.place(),
            Tool::Trim => {
                let Some(c) = self.curve_near() else { return };
                let at = self.at;
                let r = self.ed.edit(|sk| trim(sk, c, at));
                self.say(r);
            }
            Tool::Fillet => {
                let Some(p) = self.corner() else {
                    self.note = Some("there is no corner here to round".into());
                    return;
                };
                let r = self.fillet_radius();
                let made = self.ed.edit(|sk| fillet(sk, p, r).map(|_| ()));
                if self.say(made).is_some() {
                    self.radius = r;
                    self.untype();
                }
            }
            Tool::PartEdge => {
                let Some(e) = self.edge() else { return };
                let r = self.ed.edit(|sk| copy_edge(sk, &e).map(|_| ()));
                self.say(r);
            }
            Tool::Offset => {
                if self.picks.is_empty() {
                    self.picks.extend(self.curve_near().map(Ent::Curve));
                    return;
                }
                let Some((c, d)) = self.offset_by() else { return };
                let r = self.ed.edit(|sk| offset(sk, c, d).map(|_| ()));
                if self.say(r).is_some() {
                    self.start_again();
                }
            }
            Tool::Dimension => self.click_dimension(),
        }
    }

    fn click_dimension(&mut self) {
        if self.picks.is_empty()
            && let Some(id) = self.size_under()
        {
            self.change_size(id);
            return;
        }
        if self.picks.len() < 2
            && let Some(e) = hit(self.sketch(), self.at, self.reach()).filter(|e| !self.picks.contains(e))
        {
            let mut two = self.picks.clone();
            two.push(e);
            if two.len() == 1 || dimension(self.sketch(), &two, self.at).is_some() {
                self.picks = two;
                self.note = None;
                return;
            }
        }
        let at = self.at;
        let Some(kind) = dimension(self.sketch(), &self.picks, at) else {
            if !self.picks.is_empty() {
                self.note = Some("click a second thing to measure to".into());
            }
            return;
        };
        let r = self.ed.edit(|sk| {
            let text = text_of(sk, &kind, at);
            let id = sk.add_constraint(kind, None).map_err(|e| e.to_string())?;
            if let Some(k) = sk.constraints.iter_mut().find(|k| k.id == id) {
                k.text = text;
            }
            Ok(id)
        });
        let id = self.say(r);
        self.picks.clear();
        self.untype();
        self.sizing = id;
    }

    /// The next place of a drawing tool.
    fn place(&mut self) {
        let Some(s) = self.now else { return };
        let needed = match self.tool {
            Tool::Arc | Tool::CentreArc | Tool::Slot => 3,
            _ => 2,
        };
        if self.places.len() + 1 < needed {
            // The sizes typed on the way are kept for the slot and the arc.
            self.places.push(s);
            if self.places.len() == 1 || !(self.tool == Tool::Slot || self.tool == Tool::CentreArc) {
                self.untype();
            } else {
                let kept = std::mem::take(&mut self.typed);
                self.early = Some(kept);
                self.untype();
            }
            self.turn = 0.0;
            self.note = None;
            return;
        }
        let p = self.places.clone();
        // A second click on the start of a line ends the run.
        if self.tool == Tool::Line && p[0].at.dist(s.at) < 1e-4 {
            self.start_again();
            return;
        }
        let sized = |i: usize| !self.typed[i].trim().is_empty();
        let (sized, off) = ([sized(0), sized(1)], 24.0 * self.px);
        let early = self.early.clone().unwrap_or_default().map(|t| !t.trim().is_empty());
        let (tool, width, ccw) = (self.tool, if self.tool == Tool::Slot { self.slot_width() } else { 0.0 }, self.turn >= 0.0);
        let r = self.ed.edit(|sk| {
            let mut next = None;
            match tool {
                Tool::Line => {
                    let (l, q) = line(sk, &p[0], &s, !sized[1])?;
                    if sized[0] {
                        keep_size(sk, &[Ent::Curve(l)], beside(sk, l, off));
                    }
                    if sized[1] {
                        keep_angle(sk, l);
                    }
                    // The run goes on, unless it came to a curve that is there.
                    if s.point.is_none() && s.on[0].is_none() {
                        next = Some(q);
                    }
                }
                Tool::Rectangle | Tool::CentreRectangle => {
                    let l = rectangle(sk, &p[0], &s, tool == Tool::CentreRectangle)?;
                    for i in [0, 1] {
                        if sized[i] {
                            keep_size(sk, &[Ent::Curve(l[i])], outside(sk, l[i], &l, off));
                        }
                    }
                }
                Tool::Circle => {
                    let c = circle(sk, &p[0], &s)?;
                    if sized[0] {
                        let (o, r) = (p[0].at, p[0].at.dist(s.at));
                        keep_size(sk, &[Ent::Curve(c)], o + Vec2::from_angle(0.8) * (r + off));
                    }
                }
                Tool::Arc => {
                    let c = arc_three(sk, &p[0], &p[1], s.at)?;
                    if sized[0] {
                        keep_size(sk, &[Ent::Curve(c)], s.at + (s.at - (p[0].at + p[1].at) * 0.5).normalized().unwrap_or(Vec2::X) * off);
                    }
                }
                Tool::CentreArc => {
                    let c = arc_centre(sk, &p[0], &p[1], &s, ccw)?;
                    if early[0] {
                        let m = (p[1].at + s.at) * 0.5 - p[0].at;
                        keep_size(sk, &[Ent::Curve(c)], p[0].at + m.normalized().unwrap_or(Vec2::X) * (p[0].at.dist(p[1].at) + off));
                    }
                }
                Tool::Slot => {
                    let [low, _, far, _] = slot(sk, &p[0], &p[1], width)?;
                    if early[0] {
                        keep_size(sk, &[Ent::Curve(low)], beside(sk, low, -off));
                    }
                    if early[1] {
                        keep_angle(sk, low);
                    }
                    if sized[0] {
                        let way = (p[1].at - p[0].at).normalized().unwrap_or(Vec2::X);
                        keep_size(sk, &[Ent::Curve(far)], p[1].at + way * (width / 2.0 + off));
                    }
                }
                _ => {}
            }
            Ok(next.and_then(|q| sk.points.get(q)).map(|q| q.id.clone()))
        });
        let Some(next) = self.say(r) else { return };
        self.start_again();
        // An edit can renumber the points; the id stays.
        if let Some(q) = next.and_then(|id| self.sketch().point_index(&id))
            && let Some(at) = self.sketch().point(q)
        {
            self.places = vec![Snap { at, kind: SnapKind::Point, point: Some(q), on: [None, None] }];
        }
    }

    // ---- the keys ----------------------------------------------------------

    /// A letter of a number. False when no number can be typed now.
    pub fn type_char(&mut self, c: char) -> bool {
        if self.sizing.is_none() && self.tool == Tool::Select && self.held.len() == 1 && c.is_ascii_digit() {
            let id = self.held[0].clone();
            if self.sketch().constraints.iter().any(|k| k.id == id && k.kind.is_dimension()) {
                self.change_size(id);
            }
        }
        if !typed::allowed(c) || self.fields().is_empty() {
            return false;
        }
        self.typed[self.field].push(c);
        self.again();
        true
    }

    fn again(&mut self) {
        self.note = None;
        if self.now.is_some() {
            self.now = Some(self.aim());
        }
    }

    pub fn backspace(&mut self) -> bool {
        let some = self.typed[self.field].pop().is_some();
        self.again();
        some
    }

    /// Tab: the next number.
    pub fn next_field(&mut self) {
        let n = self.fields().len();
        if n > 0 {
            self.field = (self.field + 1) % n;
        }
    }

    /// Enter: what a click would do with the typed numbers, or the end of a run.
    pub fn enter(&mut self) {
        if self.sizing.is_some() {
            self.finish_size();
        } else if self.typed.iter().all(String::is_empty) {
            if self.tool == Tool::Line {
                self.start_again();
            }
        } else if self.tool == Tool::Fillet {
            self.radius = self.fillet_radius();
            self.untype();
        } else {
            self.click();
        }
    }

    fn finish_size(&mut self) {
        let Some(id) = self.sizing.take() else { return };
        let text = std::mem::take(&mut self.typed[0]);
        self.untype();
        if text.trim().is_empty() {
            return;
        }
        let Some(kind) = self.sketch().constraints.iter().find(|k| k.id == id).map(|k| k.kind.clone()) else { return };
        let r = match typed::number(&text, self.unit, kind.is_angle()) {
            Some(v) if v > 0.0 || kind.is_angle() => self.ed.set_size(&id, angle_of(&kind, v)),
            Some(_) => Err("a size is larger than 0".into()),
            None => Err(format!("'{text}' is not a number")),
        };
        self.say(r);
    }

    /// Escape: leave the innermost thing. False when there was nothing to leave.
    pub fn escape(&mut self) -> bool {
        self.note = None;
        if let Some((what, true, _)) = self.press.take() {
            if !matches!(what, Press::Box(_)) {
                self.ed.cancel_drag();
            }
            return true;
        }
        if self.sizing.is_some() || self.typed.iter().any(|t| !t.is_empty()) {
            self.sizing = None;
            self.untype();
            self.again();
            return true;
        }
        if !self.places.is_empty() || !self.picks.is_empty() || !self.held.is_empty() {
            self.start_again();
            return true;
        }
        if self.tool != Tool::Select {
            self.take(Tool::Select);
            return true;
        }
        false
    }

    pub fn delete(&mut self) {
        if self.tool != Tool::Select || (self.picks.is_empty() && self.held.is_empty()) {
            return;
        }
        let r = self.ed.delete(&self.picks, &self.held);
        self.say(r);
        self.start_again();
    }

    pub fn undo(&mut self) {
        self.start_again();
        self.note = None;
        self.ed.undo();
    }

    pub fn redo(&mut self) {
        self.start_again();
        self.note = None;
        self.ed.redo();
    }

    /// Hold the picks so.
    pub fn relate(&mut self, relation: Relation) {
        if self.tool != Tool::Select {
            self.take(Tool::Select);
        }
        let picks = self.picks.clone();
        let r = self.ed.edit(|sk| relate(sk, relation, &picks));
        if self.say(r).is_some() {
            self.start_again();
        }
    }

    /// Turn the picked curves into construction lines, or back.
    pub fn construction(&mut self) {
        let curves: Vec<usize> = self.picks.iter().filter_map(|e| if let Ent::Curve(c) = e { Some(*c) } else { None }).collect();
        if self.tool != Tool::Select || curves.is_empty() {
            self.take(Tool::Select);
            self.note = Some("Construction: pick the lines first - they guide the sketch and are not cut".into());
            return;
        }
        let r = self.ed.edit(|sk| {
            toggle_construction(sk, &curves);
            Ok(())
        });
        self.say(r);
        self.start_again();
    }
}

/// What a constraint's marks stand beside.
fn holds(k: &ConstraintKind) -> Vec<Ent> {
    use ConstraintKind::*;
    match *k {
        Horizontal { l } | Vertical { l } => vec![Ent::Curve(l)],
        HorizontalPoints { p, q } | VerticalPoints { p, q } => vec![Ent::Point(p), Ent::Point(q)],
        Parallel { a, b } | Perpendicular { a, b } | Collinear { a, b } | Tangent { a, b } | Equal { a, b } | Concentric { a, b } => {
            vec![Ent::Curve(a), Ent::Curve(b)]
        }
        Midpoint { p, .. } | Fix { p } => vec![Ent::Point(p)],
        Symmetric { p, q, .. } => vec![Ent::Point(p), Ent::Point(q)],
        SymmetricLines { a, b, .. } => vec![Ent::Curve(a), Ent::Curve(b)],
        _ => Vec::new(),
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

/// Keep a size that was typed, unless the sketch says it already.
fn keep_size(sk: &mut Sketch, picks: &[Ent], text: Vec2) {
    let Some(kind) = dimension(sk, picks, text) else { return };
    let before = sk.constraints.len();
    let place = text_of(sk, &kind, text);
    guess(sk, kind);
    if sk.constraints.len() > before
        && let Some(k) = sk.constraints.last_mut()
    {
        k.text = place;
    }
}

/// Keep the angle that was typed for the line `l`.
fn keep_angle(sk: &mut Sketch, l: usize) {
    let Some(CurveKind::Line { a, b }) = sk.curves.get(l).map(|c| c.kind.clone()) else { return };
    let (Some(a), Some(b)) = (sk.point(a), sk.point(b)) else { return };
    let d = b - a;
    guess(
        sk,
        match axis_of(a, b) {
            Some(Axis::Level) if d.y.abs() < 1e-6 => ConstraintKind::Horizontal { l },
            Some(Axis::Upright) if d.x.abs() < 1e-6 => ConstraintKind::Vertical { l },
            _ => ConstraintKind::LineAngle { l, value: d.y.atan2(d.x) },
        },
    );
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
