//! What the window asks a sketch while the pointer moves: where it snaps, what a
//! click would add, the sizes, the marks and the prompt.
//! Provenance: see the crate root.

use super::*;

impl Session {
    /// The step of the grid: a round number of the shown unit that is wide
    /// enough to aim at.
    #[must_use]
    pub fn grid_step(&self) -> f64 {
        let least = 9.0 * self.px / self.unit;
        let ten = 10f64.powf(least.max(1e-9).log10().floor());
        let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * ten).find(|s| *s >= least).unwrap_or(ten * 10.0);
        step * self.unit
    }

    pub(super) fn reach(&self) -> f64 {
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
    pub(super) fn aim(&self) -> Snap {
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

    pub(super) fn slot_width(&self) -> f64 {
        typed::number(&self.typed[0], self.unit, false).unwrap_or_else(|| {
            let (a, b) = (self.places[0].at, self.places[1].at);
            let n = (b - a).normalized().unwrap_or(Vec2::X).perp();
            let s = self.now.map_or(self.at, |s| s.at);
            (s - a).dot(n).abs() * 2.0
        })
    }

    /// The signed distance of the offset that the pointer and the typed number
    /// ask for.
    pub(super) fn offset_by(&self) -> Option<(usize, f64)> {
        let Some(Ent::Curve(c)) = self.picks.first().copied() else { return None };
        let d = offset_side(self.sketch(), c, self.at)?;
        let size = typed::number(&self.typed[0], self.unit, false).unwrap_or_else(|| match self.grid {
            true => (d.abs() / self.grid_step()).round() * self.grid_step(),
            false => d.abs(),
        });
        Some((c, size * if d < 0.0 { -1.0 } else { 1.0 }))
    }

    pub(super) fn corner(&self) -> Option<usize> {
        match hit(self.sketch(), self.at, self.reach() * 1.5) {
            Some(Ent::Point(p)) => Some(p),
            _ => None,
        }
    }

    pub(super) fn fillet_radius(&self) -> f64 {
        typed::number(&self.typed[0], self.unit, false).unwrap_or(self.radius)
    }

    pub(super) fn edge(&self) -> Option<Shape> {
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

    pub(super) fn curve_near(&self) -> Option<usize> {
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

    pub(super) fn size_of(&self, id: &str, kind: &ConstraintKind, text: Option<Vec2>) -> Option<Size> {
        let words = self.words(kind)?;
        let half = Vec2::new((words.chars().count() as f64 * TEXT_PX.1 + 4.0) * self.px, TEXT_PX.0 * self.px);
        let layout = layout(self.sketch(), kind, text, self.px, half)?;
        Some(Size { id: id.to_owned(), text: words, half, layout })
    }

    /// A size as it is written.
    pub(super) fn words(&self, kind: &ConstraintKind) -> Option<String> {
        let v = value_of(kind)?;
        Some(match kind {
            k if k.is_angle() => format!("{}\u{b0}", typed::shown(v, 2)),
            ConstraintKind::Radius { .. } => format!("R{}", self.shown(v)),
            ConstraintKind::Diameter { .. } => format!("\u{d8}{}", self.shown(v)),
            _ => self.shown(v.abs()),
        })
    }

    pub(super) fn shown(&self, mm: f64) -> String {
        typed::shown(mm / self.unit, if self.unit > 20.0 { 4 } else { 3 })
    }

    /// The sizes of the sketch as they are drawn.
    #[must_use]
    pub fn sizes(&self) -> Vec<Size> {
        self.sketch().constraints.iter().filter_map(|k| self.size_of(&k.id, &k.kind, k.text)).collect()
    }

    pub(super) fn size_under(&self) -> Option<String> {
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

    pub(super) fn mark_under(&self) -> Option<String> {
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
