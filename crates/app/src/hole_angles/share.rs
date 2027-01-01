//! Which angle drills which hole, when several angles see the same one. The
//! laws are in the parent module.
//!
//! Provenance: our own rule. No vendor implementation inspected.

use super::side::Side;
use super::{Plan, Turn};
use crate::drilling::Hole;
use crate::geometry::Point3;
use crate::setup_index::IndexTurn;

/// Two readings of one hole, mm.
const SAME_MM: f64 = 0.05;

/// A hole as one angle sees it.
pub(super) struct Seen {
    pub(super) hole: Hole,
    /// The middle of its axis in the setup that clamps the part: what two
    /// angles that see one hole share.
    pub(super) mid: Point3,
    pub(super) side: Side,
}

impl Seen {
    fn is(&self, other: &Seen) -> bool {
        same(self.mid, self.hole.radius, other.mid, other.hole.radius)
    }

    /// Is this the hole `h` of a list in the setup that sees it?
    fn lists(&self, h: &Hole) -> bool {
        let mid = |h: &Hole| Point3::new(h.xy.x, h.xy.y, 0.5 * (h.entry_z + h.floor_z));
        same(mid(&self.hole), self.hole.radius, mid(h), h.radius)
    }
}

fn same(a: Point3, ra: f64, b: Point3, rb: f64) -> bool {
    let d = a - b;
    d.dot(d).sqrt() <= SAME_MM && (ra - rb).abs() <= SAME_MM
}

/// Gives each hole that `turns` (angle word, holes) see to one angle. `own`
/// is the list of the first operation `name`, `first` what its angle sees.
pub(super) fn share(own: &[Hole], first: &[Seen], turns: Vec<(f64, Vec<Seen>)>, rotary: &str, name: &str, out: &mut Plan) {
    let listed = |s: &Seen| own.iter().any(|h| s.lists(h));
    // The first operation gives holes up only if it has one left.
    let gives = own.iter().any(|h| !first.iter().any(|s| s.side.is_other() && s.lists(h)));
    // The user chose among the holes that open at the first operation's own
    // angle. One that starts inside the part was no choice for this side.
    let stays = |s: &Seen| !s.side.inside || (listed(s) && !(gives && s.side.is_other()));
    // The angle that has each hole; `None`: the first operation.
    let mut taken: Vec<(&Seen, Option<usize>)> = first.iter().filter(|s| stays(s)).map(|s| (s, None)).collect();
    let all = || turns.iter().enumerate().flat_map(|(k, (_, found))| found.iter().map(move |s| (k, s)));
    // Each hole from where it opens, the smaller angle first.
    for (k, s) in all().filter(|(_, s)| !s.side.inside) {
        if !taken.iter().any(|(t, _)| t.is(s)) {
            taken.push((s, Some(k)));
        }
    }
    // Then a hole that opens at no angle in the travel, through the part.
    let gone = |s: &Seen, taken: &[(&Seen, Option<usize>)]| first.iter().any(|f| f.is(s)) || taken.iter().any(|(t, _)| t.is(s));
    for (k, s) in all().filter(|(_, s)| !s.side.covered) {
        if !gone(s, &taken) {
            taken.push((s, Some(k)));
        }
    }
    let word = |k: usize| turns.get(k).map_or(0.0, |t| t.0);
    let at = |h: &Hole| format!("the {:.3} mm hole at ({:.3}, {:.3}) that starts at Z{:.3}", 2.0 * h.radius, h.xy.x, h.xy.y, h.entry_z);
    for h in own {
        let Some(s) = first.iter().find(|s| s.side.inside && s.lists(h)) else { continue };
        if let Some(k) = taken.iter().find(|(t, _)| t.is(s)).and_then(|(_, k)| *k) {
            out.notes.push(format!("{} left '{name}': it opens on the side of {rotary}{} and is drilled there", at(h), word(k)));
            out.moved.push(*h);
        } else if let Some((k, _)) = all().find(|(_, o)| !o.side.inside && o.is(s)) {
            out.notes.push(if s.side.covered {
                format!("'{name}' cannot reach {}: material stands over it, and it opens on the side of {rotary}{} - drill it with an operation there", at(h), word(k))
            } else {
                format!("'{name}' drills {} from inside the part; to drill it from {rotary}{}, take it out of the hole list and find the other angles again", at(h), word(k))
            });
        }
    }
    let mut lost: Vec<&Seen> = Vec::new();
    for (k, s) in all() {
        if !gone(s, &taken) && !lost.iter().any(|l| l.is(s)) {
            out.notes.push(format!("no angle in the travel reaches {} at {rotary}{}", at(&s.hole), word(k)));
            lost.push(s);
        }
    }
    for (k, (angle_deg, _)) in turns.iter().enumerate() {
        let holes: Vec<Hole> = taken.iter().filter(|(_, at)| *at == Some(k)).map(|(s, _)| s.hole).collect();
        if !holes.is_empty() {
            out.turns.push(Turn { at: IndexTurn { rotary: rotary.to_owned(), angle_deg: *angle_deg }, holes });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo2d::Point2;

    const OPEN: Side = Side { inside: false, covered: false, far_pocket: false };
    const INSIDE: Side = Side { inside: true, ..OPEN };
    const COVERED: Side = Side { covered: true, ..INSIDE };

    /// The hole whose middle is at `x` in the clamping setup.
    fn seen(x: f64, side: Side) -> Seen {
        let hole = Hole { xy: Point2::new(x, 0.0), radius: 1.5, entry_z: 5.0, floor_z: -5.0, through: false, stepped: false };
        Seen { hole, mid: Point3::new(x, 0.0, 0.0), side }
    }

    fn plan(own: &[f64], first: &[Seen], turns: Vec<(f64, Vec<Seen>)>) -> (Vec<(f64, Vec<f64>)>, Plan) {
        let mut out = Plan { base: String::new(), turns: Vec::new(), skipped: Vec::new(), moved: Vec::new(), notes: Vec::new() };
        let own: Vec<Hole> = own.iter().map(|x| seen(*x, OPEN).hole).collect();
        share(&own, first, turns, "A", "Drill", &mut out);
        (out.turns.iter().map(|t| (t.at.angle_deg, t.holes.iter().map(|h| h.xy.x).collect())).collect(), out)
    }

    /// Two walls in line at 90 and -90, and the first operation at neither.
    #[test]
    fn two_other_angles_take_the_hole_that_opens_at_each() {
        let turns = vec![(90.0, vec![seen(1.0, OPEN), seen(2.0, INSIDE)]), (-90.0, vec![seen(2.0, OPEN), seen(1.0, INSIDE)])];
        let (got, out) = plan(&[0.0], &[seen(0.0, OPEN)], turns);
        assert_eq!(got, [(90.0, vec![1.0]), (-90.0, vec![2.0])]);
        assert!(out.notes.is_empty(), "{:?}", out.notes);
    }

    /// -90 is outside the travel: 90 drills the far wall through the near
    /// one, but no hole that has material over it.
    #[test]
    fn a_hole_that_opens_at_no_angle_in_the_travel_is_drilled_through_or_named() {
        let turns = vec![(90.0, vec![seen(1.0, OPEN), seen(2.0, INSIDE), seen(3.0, COVERED)])];
        let (got, out) = plan(&[0.0], &[seen(0.0, OPEN)], turns);
        assert_eq!(got, [(90.0, vec![1.0, 2.0])]);
        assert!(matches!(out.notes.as_slice(), [n] if n.contains("no angle in the travel reaches") && n.contains("(3.000")), "{:?}", out.notes);
    }

    /// A hole that the user left out at the first angle stays out.
    #[test]
    fn a_hole_that_was_left_out_of_the_list_comes_back_only_if_it_opens_elsewhere() {
        let first = [seen(0.0, OPEN), seen(1.0, OPEN), seen(2.0, INSIDE), seen(3.0, INSIDE)];
        let turns = vec![(180.0, vec![seen(1.0, OPEN), seen(2.0, OPEN), seen(3.0, INSIDE)])];
        assert_eq!(plan(&[0.0], &first, turns).0, [(180.0, vec![2.0])]);
    }
}
