//! What the keys do in a sketch: typed numbers, Enter, Esc, Delete, undo, and the
//! constraint buttons.
//! Provenance: see the crate root.

use super::*;

impl Session {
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

    pub(super) fn again(&mut self) {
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

    pub(super) fn finish_size(&mut self) {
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
