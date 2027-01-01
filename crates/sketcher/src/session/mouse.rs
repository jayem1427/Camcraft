//! What the mouse does in a sketch: press, drag, release, and the click of each tool.
//! Provenance: see the crate root.

use super::*;

impl Session {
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

    pub(super) fn click(&mut self) {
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

    pub(super) fn click_dimension(&mut self) {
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
    pub(super) fn place(&mut self) {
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
