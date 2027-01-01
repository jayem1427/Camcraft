//! The re-import report of the follow (#3915): the picks that
//! followed, each pick that could not, the window's phrase, the import
//! answer's `picks` key, and the `needs_review` line of an operation.
//! Provenance: our own wording and format (#4213, D5, D6, D10).

use serde_json::{Value, json};

use camcraft_geometry::source_follow::PickKind;

/// The longest `needs_review` line a project file holds
/// (`project::validate` refuses a longer one as corrupt).
const NOTE_MAX: usize = 240;
/// The longest SolidCraft name the window and a review line show, bytes.
const NAME_SHOWN: usize = 60;
/// How many lost picks the window's phrase names; the import answer
/// names them all.
const STATUS_LOST: usize = 8;
/// The longest phrase the window's status gets from the follow, bytes.
const STATUS_MAX: usize = 900;

/// One pick of the follow, for the re-import report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickNote {
    /// The operation's stable key (MCP and scripts address it by this).
    pub operation: String,
    /// The operation's label, as people see it.
    pub label: String,
    /// `"face"`, `"curved face"`, `"edge"` (#4215) or `"vertex"`.
    pub kind: &'static str,
    /// The face's SolidCraft names before the import, sorted; for an
    /// edge, the names of the two faces at each of its edges, as `a | b`.
    /// Empty on a model without names (STEP, STL, OBJ).
    pub names: Vec<String>,
    /// Why it did not follow; `None` for a followed pick.
    pub why: Option<String>,
}

/// What the follow did, for the re-import report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FollowReport {
    pub followed: Vec<PickNote>,
    pub lost: Vec<PickNote>,
    /// The picks followed by surface (two STEP files), not by name.
    pub by_surface: Option<BySurface>,
    /// The linked SolidCraft sketches that took a new drawing or plane.
    pub sketches: Vec<String>,
    /// The linked sketches the design no longer gives, and why.
    pub sketches_lost: Vec<(String, String)>,
}

/// A follow by surface, and the move of the whole part in words
/// (`X 1.000 Y 0.000 Z 0.000`), when it moved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BySurface {
    pub moved: Option<String>,
}

impl FollowReport {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.followed.is_empty()
            && self.lost.is_empty()
            && self.sketches.is_empty()
            && self.sketches_lost.is_empty()
    }

    fn moved(&self) -> Option<&str> {
        self.by_surface.as_ref()?.moved.as_deref()
    }

    /// The window's phrase: how many picks followed, and each pick that
    /// could not (the first [`STATUS_LOST`], then a count). `None` when
    /// the follow did nothing.
    #[must_use]
    pub fn describe(&self) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let mut parts: Vec<String> = Vec::new();
        if let Some(by) = self.moved() {
            parts.push(format!("the part moved by {by} mm in its file"));
        }
        let quoted = |name: &String| format!("'{}'", clamp(&clean(name), NAME_SHOWN));
        let n = self.sketches.len();
        if n > 0 {
            let mut each: Vec<String> = self.sketches.iter().take(STATUS_LOST).map(quoted).collect();
            if n > STATUS_LOST {
                each.push(format!("and {} more", n - STATUS_LOST));
            }
            parts.push(format!("sketch{} updated: {}", if n == 1 { "" } else { "es" }, each.join(", ")));
        }
        for (name, why) in self.sketches_lost.iter().take(STATUS_LOST) {
            parts.push(format!("sketch {} lost its place: {}", quoted(name), clean(why)));
        }
        let n = self.followed.len();
        if n > 0 {
            let by = if self.by_surface.is_some() { "to the same surface" } else { "by SolidCraft name" };
            parts.push(format!("{n} pick{} followed {by}", plural(n)));
        }
        let n = self.lost.len();
        if n > 0 {
            let mut each: Vec<String> = self
                .lost
                .iter()
                .take(STATUS_LOST)
                .map(|p| {
                    format!(
                        "{} in '{}' ({})",
                        shown(p),
                        clean(&p.label),
                        p.why.as_deref().unwrap_or("")
                    )
                })
                .collect();
            if n > STATUS_LOST {
                each.push(format!("and {} more", n - STATUS_LOST));
            }
            parts.push(format!(
                "{n} pick{} could not follow: {}",
                plural(n),
                each.join("; ")
            ));
        }
        Some(clamp(&parts.join("; "), STATUS_MAX))
    }

    /// The `picks` key of the import answer: every followed and every
    /// lost pick, by operation key, with its names. `None` when the
    /// follow did nothing, so the answer is as before.
    #[must_use]
    pub fn to_json(&self) -> Option<Value> {
        if self.is_empty() {
            return None;
        }
        let row = |p: &PickNote| {
            let mut r = json!({ "operation": p.operation, "pick": p.kind, "names": p.names });
            if let Some(why) = &p.why {
                r["why"] = json!(why);
            }
            r
        };
        let mut out = json!({
            "followed": self.followed.iter().map(row).collect::<Vec<_>>(),
            "lost": self.lost.iter().map(row).collect::<Vec<_>>(),
        });
        if let Some(by) = self.moved() {
            out["moved"] = json!(by);
        }
        if !self.sketches.is_empty() {
            out["sketches"] = json!(self.sketches);
        }
        if !self.sketches_lost.is_empty() {
            let lost = self.sketches_lost.iter();
            out["sketches_lost"] = lost.map(|(name, why)| json!({ "sketch": name, "why": why })).collect();
        }
        Some(out)
    }
}

pub(super) fn noun(kind: PickKind) -> &'static str {
    match kind {
        PickKind::Face => "face",
        PickKind::Patch => "curved face",
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// A pick in words: `face 'F2:side:b'`, `curved face 'a + b'`,
/// `edge 'F2:bottom | F2:side:a'`, or the
/// bare kind when it had no names.
fn shown(p: &PickNote) -> String {
    if p.names.is_empty() {
        return p.kind.to_owned();
    }
    let names: Vec<String> = p
        .names
        .iter()
        .map(|n| clamp(&clean(n), NAME_SHOWN))
        .collect();
    format!("{} '{}'", p.kind, names.join(" + "))
}

/// The `needs_review` line of one operation: which picks of model `name`
/// followed their names or, with `by_surface`, their surfaces. At most [`NOTE_MAX`] bytes, no control
/// characters - the project loader refuses anything else as corrupt.
pub(super) fn review_line(name: &str, followed: &[PickNote], by_surface: Option<&BySurface>) -> String {
    if let Some(how) = by_surface {
        let model = clamp(&clean(name), NAME_SHOWN);
        let (what, whose) = match followed {
            [one] => (format!("the {} pick", one.kind), "its surface"),
            many => (format!("{} picks", many.len()), "their surfaces"),
        };
        let check = match &how.moved {
            Some(by) => format!("the part moved by {by} mm: check the geometry and the work offset"),
            None => "check the geometry".to_owned(),
        };
        return clamp(&format!("{what} of '{model}' followed {whose} in the new file - {check}"), NOTE_MAX);
    }
    let mut each: Vec<String> = followed.iter().map(shown).collect();
    each.dedup();
    let model = clamp(&clean(name), NAME_SHOWN);
    let line = match each.as_slice() {
        [one] => format!(
            "{one} of '{model}' followed by its SolidCraft name after the model was imported again"
        ),
        many => format!(
            "{} picks of '{model}' followed by their SolidCraft names after the model was imported again: {}",
            many.len(),
            many.join(", ")
        ),
    };
    clamp(&line, NOTE_MAX)
}

/// The `needs_review` line of an operation with `n` lost picks of model
/// `name` that still name something: what lies where their feature was.
pub(super) fn false_stand_line(name: &str, n: usize) -> String {
    let model = clamp(&clean(name), NAME_SHOWN);
    clamp(
        &format!("the part '{model}' moved, and {n} lost pick{} may name another feature now - pick again", plural(n)),
        NOTE_MAX,
    )
}

/// `s` with each control character (a newline, a tab) as a space.
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// `s` cut to at most `max` bytes on a character boundary, with `...`
/// when it was cut and there is room for it. Never panics.
fn clamp(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let dots = if max >= 3 { "..." } else { "" };
    let room = max.saturating_sub(dots.len());
    let mut end = 0;
    for (i, c) in s.char_indices() {
        let next = i.saturating_add(c.len_utf8());
        if next > room {
            break;
        }
        end = next;
    }
    format!("{}{dots}", s.get(..end).unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(names: &[&str]) -> PickNote {
        PickNote {
            operation: "op1".into(),
            label: "Face1".into(),
            kind: "face",
            names: names.iter().map(|n| (*n).to_owned()).collect(),
            why: None,
        }
    }

    #[test]
    fn a_review_line_is_short_and_clean_whatever_the_names() {
        let long = "x".repeat(300);
        let hostile = ["F2:side:b\nnext line", long.as_str(), "\u{e9}\u{e9}\u{e9}"];
        for names in [
            vec![hostile[0]],
            vec![hostile[1]],
            vec![hostile[0], hostile[1], hostile[2]],
        ] {
            let line = review_line("part\tname", &[note(&names), note(&["top"])], None);
            assert!(line.len() <= NOTE_MAX, "{} bytes: {line}", line.len());
            assert!(!line.chars().any(char::is_control), "{line:?}");
            assert!(!line.trim().is_empty());
        }
        let one = review_line("part", &[note(&["F2:side:b"])], None);
        assert_eq!(
            one,
            "face 'F2:side:b' of 'part' followed by its SolidCraft name after the model was imported again"
        );
    }

    #[test]
    fn a_review_line_by_surface_counts_picks_that_have_no_names() {
        let one = review_line("part", &[note(&[])], Some(&BySurface::default()));
        assert!(one.starts_with("the face pick of 'part' followed its surface"), "{one}");
        let two = review_line(&"p".repeat(300), &[note(&[]), note(&[])], Some(&BySurface { moved: Some("X -1000.000 Y 1000.000 Z 1000.000".into()) }));
        assert!(two.ends_with("work offset"), "{two}");
        assert!(two.starts_with("2 picks of 'ppp") && two.len() <= NOTE_MAX, "{two}");
    }

    #[test]
    fn clamp_cuts_on_a_character_boundary() {
        let s = "\u{e9}".repeat(200); // two bytes each
        let c = clamp(&s, 11);
        assert!(c.len() <= 11 && c.ends_with("..."), "{c}");
        assert_eq!(clamp("short", 11), "short");
        assert_eq!(clamp("", 0), "");
        assert_eq!(clamp("abcdef", 2), "ab");
        assert!(clamp(&"x".repeat(300), NOTE_MAX).len() <= NOTE_MAX);
    }

    #[test]
    fn the_report_names_each_lost_pick_and_counts_the_rest() {
        let mut r = FollowReport::default();
        assert_eq!(r.describe(), None);
        assert_eq!(r.to_json(), None);
        r.followed.push(note(&["front"]));
        for i in 0..10 {
            let name = format!("lost{i}");
            let mut n = note(&[name.as_str()]);
            n.why = Some("no face has these names now".into());
            r.lost.push(n);
        }
        let said = r.describe().expect("a phrase");
        assert!(said.starts_with("1 pick followed by SolidCraft name; 10 picks could not follow: face 'lost0' in 'Face1'"), "{said}");
        assert!(said.contains("and 2 more"), "{said}");
        let j = r.to_json().expect("json");
        assert_eq!(j["lost"].as_array().map(Vec::len), Some(10));
        assert_eq!(j["followed"][0]["names"][0], "front");
        assert_eq!(j["lost"][9]["why"], "no face has these names now");
    }
}
