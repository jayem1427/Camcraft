//! The entry ramp's own spindle speed (`links.approach.ramp_rpm`): each
//! helical entry of a 2D Pocket, a 2D Adaptive or a 3D Pocket runs at the ramp's rpm, the
//! passes after it at the operation's. The changes are the CL records of
//! #6684 ([`SpindleChange`]).
//!
//! A control can hold the next feed until the spindle reaches its speed, so
//! neither change may stand in the cut: the first is made before the rapid
//! over the entry, the second after a lift up the hole that the helix cut.
//!
//! Provenance: our own path edit over our own records. No vendor material
//! consulted.

use super::*;
use crate::cl::{Move, MoveKind, SpindleChange, Toolpath};
use crate::geometry::Point3;

/// The entry ramp's own rpm changes the path and its speeds: bytes only when stated.
pub(super) fn digest<H: std::hash::Hasher>(h: &mut H, ramp_rpm: Option<f64>) {
    if let Some(rpm) = ramp_rpm {
        h.write_u8(0xDC);
        h.write(&rpm.to_bits().to_le_bytes());
    }
}

/// The lift off the helix's own floor before the tool moves to its axis, mm,
/// past the height that the last turn left standing.
const FLOOR_CLEAR: f64 = 0.5;

const EPS: f64 = 1e-9;

/// The ramp rpm that `params` states.
pub(crate) fn rpm(params: &OpParams) -> Option<f64> {
    params.links().and_then(|l| l.approach.ramp_rpm)
}

fn refuse(why: &str) -> GenError {
    GenError::Invalid(format!("the entry ramp rpm: {why} - clear the ramp rpm (the ramp then runs at the operation's speed)"))
}

/// `path` with its helical entries at the stated ramp rpm; unchanged when
/// none is stated. Refused by name for a kind or an entry that it cannot do.
pub(super) fn applied(path: Toolpath, params: &OpParams) -> Result<Toolpath, GenError> {
    let Some(rpm) = rpm(params) else { return Ok(path) };
    if !matches!(params, OpParams::Pocket { .. } | OpParams::Adaptive2D { .. } | OpParams::Pocket3D { .. }) {
        return Err(refuse("only 2D Pocket, 2D Adaptive and 3D Pocket read it"));
    }
    split(path, rpm, super::kinds::plunge_of(params))
}

/// A move of a helical descent.
fn helical(m: &Move) -> bool {
    m.arc.is_some() && m.kind != MoveKind::Rapid && m.to.z < m.from.z - EPS
}

/// Does `moves` enter the cut on a straight ramp: a sloped descent after a
/// rapid, before the first level cut, or one to a new depth. A micro-lift
/// that glides back onto a floor already cut is neither.
fn straight_ramp(moves: &[Move]) -> bool {
    let (mut entering, mut floor) = (true, f64::INFINITY);
    for m in moves {
        let across = (m.to.x - m.from.x).hypot(m.to.y - m.from.y) > EPS;
        if m.kind == MoveKind::Rapid {
            entering = true;
            continue;
        }
        if m.arc.is_none() && across && m.to.z < m.from.z - EPS && (entering || m.to.z < floor - EPS) {
            return true;
        }
        if across && (m.to.z - m.from.z).abs() <= EPS {
            entering = false;
        }
        floor = floor.min(m.to.z);
    }
    false
}

/// The first move of the approach to the helix at `first`: the rapid that
/// comes before it, over straight plunges only.
fn approach(moves: &[Move], first: usize) -> Option<usize> {
    let mut i = first;
    while i > 0 {
        i -= 1;
        let m = &moves[i];
        let straight_down = (m.to.x - m.from.x).hypot(m.to.y - m.from.y) < EPS && m.to.z <= m.from.z + EPS;
        match m.kind {
            // A rapid that starts below the entry leaves a cut: change after it.
            MoveKind::Rapid => return Some(if m.from.z >= moves[first].from.z - EPS { i } else { i + 1 }),
            _ if m.arc.is_none() && straight_down => {}
            _ => return None,
        }
    }
    None
}

/// The changes and the lifts, over every helical entry of `path`.
fn split(mut path: Toolpath, rpm: f64, plunge: f64) -> Result<Toolpath, GenError> {
    // These records name moves by index; none belongs to a pocket's path today.
    if !(path.cycles.is_empty() && path.comps.is_empty() && path.threads.is_empty() && path.probes.is_empty() && path.spindle.is_empty())
        || path.plasma.is_some()
    {
        return Err(refuse("the path carries records that name its moves"));
    }
    if straight_ramp(&path.moves) {
        return Err(refuse("the path has a straight ramp, and only a helical entry can change its speed"));
    }
    if !path.moves.iter().any(helical) {
        path.notes.push(format!("the entry ramp rpm {rpm:.0} is not used: the path has no helical entry"));
        return Ok(path);
    }
    let old = std::mem::take(&mut path.moves);
    let mut out: Vec<Move> = Vec::with_capacity(old.len() + 16);
    // Where each old move starts in `out`, then the changes: (index in `out`, rpm).
    let mut starts = Vec::with_capacity(old.len());
    let mut changes: Vec<(usize, Option<f64>)> = Vec::new();
    let mut i = 0;
    while i < old.len() {
        if !helical(&old[i]) {
            starts.push(out.len());
            out.push(old[i]);
            i += 1;
            continue;
        }
        let first = i;
        while i < old.len() && helical(&old[i]) {
            starts.push(out.len());
            out.push(old[i]);
            i += 1;
        }
        let air = approach(&old, first).ok_or_else(|| refuse("a helical entry does not start from a rapid, so the speed would change in the cut"))?;
        // The next entry starts before the speed would change back.
        if changes.last().is_some_and(|(at, _)| *at >= starts[air]) {
            changes.pop();
        }
        changes.push((starts[air], Some(rpm)));
        // A path that ends on the helix, or lifts off it, needs no lift of ours.
        let Some(next) = old.get(i) else { continue };
        if next.kind == MoveKind::Rapid {
            changes.push((out.len() + 1, None));
            continue;
        }
        let last = lift(&mut out, &old[first..i], plunge)?;
        changes.push((last, None));
    }
    // A change that no move follows changes nothing.
    changes.retain(|(at, _)| *at < out.len());
    path.spindle = changes
        .into_iter()
        .map(|(at, rpm)| SpindleChange::before(&out, at, rpm).ok_or_else(|| refuse("the rpm is not a speed")))
        .collect::<Result<_, _>>()?;
    path.moves = out;
    path.notes.push(format!("the helical entry runs at {rpm:.0} rpm; the tool lifts up the helix's own hole to change the speed"));
    Ok(path)
}

/// Up the hole of `helix` to the height where it started, and back to its
/// end; the index of the first move down, where the speed changes back. The
/// tool rises on the helix's own end, which each turn above has cut, and
/// takes the axis only over the last turn's ramp.
fn lift(out: &mut Vec<Move>, helix: &[Move], plunge: f64) -> Result<usize, GenError> {
    let (top, end) = (helix[0].from.z, helix[helix.len() - 1]);
    let (p, pose) = (end.to, end.axis);
    let c = end.arc.ok_or_else(|| refuse("the helix has no centre"))?.center;
    // The drop of the last full turn: how high its ramp stands over the floor.
    let mut turn = 0.0;
    let mut from = p.z;
    for m in helix.iter().rev() {
        if turn >= std::f64::consts::TAU - 1e-6 {
            break;
        }
        turn += sweep(m);
        from = m.from.z;
    }
    let low = (from + FLOOR_CLEAR).min(top);
    if low <= p.z + EPS {
        return Err(refuse("the helix has no depth to lift out of"));
    }
    let at = |xy: Point2, z: f64| Point3::new(xy.x, xy.y, z);
    let e = Point2::new(p.x, p.y);
    let mut go = |kind, from: Point3, to: Point3, feed| {
        if (to.x - from.x).hypot(to.y - from.y).max((to.z - from.z).abs()) > EPS {
            out.push(Move::new(kind, from, to, feed).attach_axis(pose));
        }
        out.len()
    };
    go(MoveKind::Feed, p, at(e, low), Some(plunge));
    go(MoveKind::Feed, at(e, low), at(c, low), Some(plunge));
    let back = go(MoveKind::Rapid, at(c, low), at(c, top), None);
    go(MoveKind::Rapid, at(c, top), at(c, low), None);
    go(MoveKind::Feed, at(c, low), at(e, low), Some(plunge));
    go(MoveKind::Plunge, at(e, low), p, Some(plunge));
    Ok(back)
}

/// The angle that an arc move turns, radians.
fn sweep(m: &Move) -> f64 {
    let Some(a) = m.arc else { return 0.0 };
    let ang = |p: Point3| (p.y - a.center.y).atan2(p.x - a.center.x);
    let d = if a.ccw { ang(m.to) - ang(m.from) } else { ang(m.from) - ang(m.to) };
    let d = d.rem_euclid(std::f64::consts::TAU);
    if d < 1e-9 { std::f64::consts::TAU } else { d }
}

#[cfg(test)]
#[path = "ramp_spindle_tests.rs"]
mod tests;
