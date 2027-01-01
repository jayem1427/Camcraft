//! The slope range of a 3D Finish: the finished path of the whole pattern is
//! cut to the moves whose ball touches ground in the range. It reads the
//! contact, not the XY of the tool's centre: beside a limit a centre stands
//! a part of a radius over the ground of the other side.
//!
//! Nothing is planned again, as in `finish_clip`: a kept point is one that
//! the pattern certified, and the tool leaves and enters by the same links.
//! A move in the air (an entry, a link) goes with the cut that it serves.
//!
//! Provenance: our own design notes. No vendor material consulted.

use super::finish_clip::arcs::Way;
use super::*;
use crate::cl::{Move, MoveKind};
use crate::finishing3d::{SlopeGround, SlopeRange, SlopeTouch, WATERLINES_OFF_NOTE};
use crate::geo2d::Loop;

/// The slope limit of `params`; `None` with no limit, and for each other kind.
pub(super) fn of(params: &OpParams) -> Option<SlopeRange> {
    let OpParams::Finish3D { slope_from, slope_to, .. } = params else { return None };
    Some(SlopeRange { from: *slope_from, to: *slope_to }).filter(|r| !r.is_all())
}

/// Two parameters this close (mm along the move) are one border.
const BORDER_EPS: f64 = 1e-3;

/// A piece of a path, and the ground that it touches; `None` for a rapid.
struct Piece {
    m: Move,
    touch: Option<SlopeTouch>,
}

/// The pieces of the cut move `m`, each on one kind of ground.
/// Ground that the pass runs on over is as good as the range's; `met` tells
/// whether any is the range's own.
fn pieces(m: &Move, ground: &SlopeGround, step: f64, tol: f64, met: &mut bool, out: &mut Vec<Piece>) {
    let mut touch = |at: Point3| match ground.touch(at) {
        SlopeTouch::Beside => SlopeTouch::Inside,
        t => {
            *met |= t == SlopeTouch::Inside;
            t
        }
    };
    for way in Way::of(m, tol) {
        let len = way.len();
        let n = (len / step).ceil().clamp(1.0, 1e6) as usize;
        let (mut u0, mut prev) = (0.0, (0.0, touch(way.at(0.0))));
        for k in 1..=n {
            let u = k as f64 / n as f64;
            let on = touch(way.at(u));
            if on != prev.1 {
                let (mut lo, mut hi) = (prev.0, u);
                while (hi - lo) * len > BORDER_EPS {
                    let mid = 0.5 * (lo + hi);
                    if touch(way.at(mid)) == prev.1 { lo = mid } else { hi = mid }
                }
                // A change at the very end of the move belongs to the next one.
                if lo > u0 && (1.0 - lo) * len > BORDER_EPS {
                    out.push(Piece { m: way.piece(u0, lo), touch: Some(prev.1) });
                    u0 = lo;
                } else if lo > u0 {
                    continue;
                }
            }
            prev = (u, on);
        }
        out.push(Piece { m: way.piece(u0, 1.0), touch: Some(prev.1) });
    }
}

/// Which pieces stay: the ground in the range, each move in the air whose
/// neighbours in its stroke are not outside it, and the rapids.
fn kept(pieces: &[Piece]) -> Vec<bool> {
    let joined = |a: usize, b: usize| pieces[a].m.to == pieces[b].m.from && pieces[a].touch.is_some() && pieces[b].touch.is_some();
    let mut keep: Vec<bool> = pieces.iter().map(|p| p.touch != Some(SlopeTouch::Outside)).collect();
    let air = |i: usize| pieces[i].touch == Some(SlopeTouch::Air);
    for i in 1..pieces.len() {
        keep[i] &= !(air(i) && joined(i - 1, i) && !keep[i - 1]);
    }
    for i in (1..pieces.len()).rev() {
        keep[i - 1] &= !(air(i - 1) && joined(i - 1, i) && !keep[i]);
    }
    keep
}

/// `path` cut to the ground of `range`. `facets` is the surface that `fp`
/// (the ball as planned) rode; `ramp_top` is [`super::finish_clip::clip_path`]'s.
pub(super) fn cut(path: Toolpath, facets: &[crate::geometry::Triangle], fp: &Finish3DParams, range: SlopeRange, ramp_top: f64) -> Result<Toolpath, GenError> {
    // The cut can take away the moves that the speed changes stand on (#6684).
    if !path.spindle.is_empty() {
        return Err(GenError::Invalid("3D Finish: a slope range and a boundary pass rpm do not go together - clear the boundary rpm, or cut the boundary pass in an operation of its own".into()));
    }
    let ground = SlopeGround::new(facets, fp, range);
    // The chord of the ball that is the cusp height deep: a narrower face shows no cusp of its own.
    let step = (fp.tool_diameter * fp.tolerance).sqrt().clamp(0.05, 0.25);
    let (mut all, mut met) = (Vec::new(), false);
    for (i, m) in path.moves.iter().enumerate() {
        if i % 256 == 0 {
            camcraft_motion::cancel::check()?; // #3035: a cancel point
        }
        if m.kind == MoveKind::Rapid {
            all.push(Piece { m: *m, touch: None });
        } else {
            pieces(m, &ground, step, fp.tolerance, &mut met, &mut all);
        }
    }
    let keep = kept(&all);
    let mut runs: Vec<Vec<Move>> = Vec::new();
    let mut pos: Option<Point3> = None;
    for (p, _) in all.iter().zip(keep).filter(|(_, k)| *k) {
        match runs.last_mut() {
            Some(r) if pos == Some(p.m.from) => r.push(p.m),
            _ if p.touch.is_none() => continue, // a rapid from a cut that is gone
            _ => runs.push(vec![p.m]),
        }
        pos = Some(p.m.to);
    }
    for r in &mut runs {
        while r.last().is_some_and(|m| m.kind == MoveKind::Rapid) {
            r.pop();
        }
    }
    let SlopeRange { from, to } = range;
    let empty = || GenError::Empty(format!("no ground of the slope range {from} to {to} degrees is in reach of this 3D Finish - widen the range, or pick another pattern"));
    if !met {
        return Err(empty());
    }
    let mut out = super::finish_clip::relink(path, runs, fp, ramp_top).ok_or_else(empty)?;
    if to <= 45.0 {
        out.notes.retain(|n| !n.starts_with(WATERLINES_OFF_NOTE)); // the steep ground is not this pass's
    }
    out.notes.push(format!("slope range: this pass cuts ground at {from} to {to} degrees from horizontal only, and one line past each limit; the other ground is for another operation"));
    Ok(out)
}

/// The hidden-rest scope of the operation kept to the ground of its range: the
/// plan view of that ground. Ground that stands along the tool axis has none,
/// and the scope of the whole operation then stands.
pub(super) fn scope(scope: Option<Region>, facets: &[crate::geometry::Triangle], range: Option<SlopeRange>) -> Result<Option<Region>, GenError> {
    let Some(range) = range else { return Ok(scope) };
    let mut loops = Vec::new();
    for t in facets.iter().filter(|t| range.holds_facet(t)) {
        let [a, b, c] = [t.a, t.b, t.c].map(|p| Point2::new(p.x, p.y));
        let twice = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if !twice.is_finite() || twice.abs() < 2e-9 {
            continue;
        }
        if let Ok(l) = Loop::new(if twice > 0.0 { vec![a, b, c] } else { vec![a, c, b] }) {
            loops.push(l);
        }
    }
    let ground = Region::union_all(loops)?;
    if ground.is_empty() || ground.area().abs() < 1e-4 {
        return Ok(scope);
    }
    Ok(Some(match scope {
        Some(s) => s.intersect(&ground)?,
        None => ground,
    }))
}

#[cfg(test)]
#[path = "finish_slope_tests.rs"]
mod tests;
