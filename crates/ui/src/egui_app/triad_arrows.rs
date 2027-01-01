//! The origin triads' ink: thin shafts, slim arrowheads and a dot at the
//! origin, in pixels, so the size on screen does not change with zoom.
//!
//! Provenance: our own paint code.

use crate::interact::{GIZMO_OUTLINE_PX, GIZMO_STROKE_PX};
use egui::{Color32, Painter, Pos2, Shape, Stroke};

/// Arrowhead length and half width, px.
const HEAD_LEN: f32 = 11.0;
const HEAD_HALF: f32 = 3.5;
/// The head never takes more than this share of a foreshortened axis.
const HEAD_SHARE: f32 = 0.45;
/// The origin dot's radius, px.
const DOT: f32 = 3.0;

/// The head of the arrow `a` to `b`: tip, then the two base corners. None
/// for an axis seen end on, which has no direction on screen.
fn head(a: Pos2, b: Pos2) -> Option<[Pos2; 3]> {
    let d = b - a;
    let len = d.length();
    if !len.is_finite() || len < 1.0 {
        return None;
    }
    let u = d / len;
    let size = HEAD_LEN.min(len * HEAD_SHARE);
    let side = u.rot90() * (HEAD_HALF * size / HEAD_LEN);
    let base = b - u * size;
    Some([b, base + side, base - side])
}

/// Strokes every axis `(origin, tip, colour)`; `shade` is the thin outline.
pub(super) fn draw(painter: &Painter, axes: &[(Pos2, Pos2, Color32)], shade: Color32) {
    for (a, b, _) in axes {
        painter.line_segment([*a, *b], Stroke::new(GIZMO_OUTLINE_PX, shade));
    }
    for (a, b, colour) in axes {
        painter.line_segment([*a, *b], Stroke::new(GIZMO_STROKE_PX, *colour));
        if let Some(corners) = head(*a, *b) {
            painter.add(Shape::convex_polygon(corners.to_vec(), *colour, Stroke::NONE));
        }
    }
    for (k, (a, _, _)) in axes.iter().enumerate() {
        if !axes[..k].iter().any(|(o, _, _)| o == a) {
            painter.circle(*a, DOT, Color32::from_gray(200), Stroke::new(1.0, shade));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn a_head_ends_on_the_tip_and_shrinks_with_a_short_axis() {
        let [tip, l, r] = head(pos2(0.0, 0.0), pos2(80.0, 0.0)).expect("a long axis has a head");
        assert_eq!((tip, l.x, (l.y - r.y).abs()), (pos2(80.0, 0.0), 69.0, 7.0));
        let [_, l, _] = head(pos2(0.0, 0.0), pos2(10.0, 0.0)).expect("a short axis has a head");
        assert!((l.x - 5.5).abs() < 1e-4, "{l:?}");
        assert!(head(pos2(3.0, 3.0), pos2(3.0, 3.0)).is_none(), "an axis end on has none");
    }
}
