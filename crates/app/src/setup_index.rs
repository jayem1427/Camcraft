//! The index angle of a setup (#5436, a hold whose fixtures follow the turn,
//! is a later step and not done here): "the
//! same clamping as Setup1, with the rotary at 90 degrees". The part turns
//! in the setup, so each kind that a turned setup takes works at the angle,
//! and the program turns the rotary in place of a stop for a re-clamp.
//!
//! Provenance: our own design. A rotary that carries the part turns it by
//! the opposite of the tool angle (ISO 841, as `posting_index_swing` and the
//! posts read it); the algebra is a rigid turn about a line. No vendor
//! implementation inspected.
//!
//! ## The laws here
//!
//! - **The machine states the axis.** The setup keeps the rotary's name and
//!   the angle word that the control reads. The line, the sense, the travel
//!   and what the rotary carries come from the machine file. So no letter is
//!   special, and a reversed table is the same feature.
//! - **One transform.** The turned part is the setup's part alignment
//!   (#326), linked to the base setup (#316). `SetSetupIndex` writes both.
//!   [`problem`] works the turn out again from the angle and refuses a setup
//!   whose alignment says something else: what is cut and the angle word
//!   cannot disagree.
//! - **One work offset.** The rotary turns about the line through the WCS
//!   origin, and the two setups state the same origin and the same offset.
//!   An origin off the line is refused (#5325).
//! - **Same clamping.** Base and indexed setup run on one machine and one
//!   post. The fixtures of the base hold the part in both, so the indexed
//!   setup has a copy of each (`setup_index_fixtures`).
//! - **Refuse what is not verified.** A head that tilts, a machine with more
//!   than one rotary, and an operation that turns a rotary itself.

use flecs_ecs::prelude::World;
use serde::{Deserialize, Serialize};

use crate::geometry::Point3;
use crate::machine::{AxisLimits, Machine, RotarySignConvention};
use crate::schema::Location;
use crate::{setup, setup_align, setup_mount, setup_relative, setup_turn};

/// One rotary held at one angle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IndexTurn {
    /// The rotary's name in the machine file.
    pub rotary: String,
    /// The angle word that the control reads, degrees.
    pub angle_deg: f64,
}

/// The posts write an angle to three decimals, so a setup keeps no finer
/// one: the part turns by the angle that the program states.
pub const ANGLE_STEP_DEG: f64 = 1e-3;

/// How far a stored alignment may stand from the angle's own turn, mm: half
/// of the last digit that a post writes.
const SAME_MM: f64 = 5e-4;

/// The same as a turn (a sine): 5e-4 mm at 1000 mm from the line.
const SAME_TURN: f64 = 5e-7;

/// `deg` on the posts' own step.
#[must_use]
pub fn on_step(deg: f64) -> f64 {
    let v = (deg / ANGLE_STEP_DEG).round() * ANGLE_STEP_DEG;
    if v == 0.0 { 0.0 } else { v }
}

/// Why `turns` can be no index, or `None`. Reads no document: the project
/// loader asks it too.
#[must_use]
pub fn invalid(turns: &[IndexTurn]) -> Option<String> {
    if turns.len() > 1 {
        return Some("the setup states an angle for more than one rotary - one is supported".into());
    }
    turns.iter().find_map(|t| {
        if t.rotary.trim().is_empty() {
            Some("the setup states an index angle and no rotary".into())
        } else if !t.angle_deg.is_finite() || t.angle_deg.abs() > 36_000.0 {
            Some(format!("the index angle of {} is not an angle", t.rotary))
        } else {
            None
        }
    })
}

/// The index that a declared setup context states.
#[must_use]
pub fn of(world: &World, declared: Option<&str>) -> Option<IndexTurn> {
    setup::effective(world, declared).and_then(|s| setup::def_of(world, &s)).and_then(|d| d.index.into_iter().next())
}

/// The setup whose clamping `name` shares: its base, else itself.
#[must_use]
pub fn clamping(world: &World, name: &str) -> String {
    of(world, Some(name)).and_then(|_| setup_relative::relative_to(world, name)).unwrap_or_else(|| name.to_owned())
}

/// Does the operator leave the part alone between these two setups?
#[must_use]
pub fn same_clamping(world: &World, a: &str, b: &str) -> bool {
    clamping(world, a) == clamping(world, b)
}

/// The rotaries of `m` that an index can name: each that carries the part.
pub fn rotaries(m: &Machine) -> impl Iterator<Item = &AxisLimits> {
    m.axes.iter().filter(|a| a.rotary && a.turns_part == Some(true))
}

/// What the setup `name` can be turned with: the setup that clamps the part
/// (its own base, else the one of the setup before it) and the one rotary of
/// that setup's mill. `None`: nothing to offer.
#[must_use]
pub fn offer(world: &World, name: &str) -> Option<(String, String)> {
    let base = if of(world, Some(name)).is_some() {
        setup_relative::relative_to(world, name)?
    } else {
        let names = setup::names(world);
        let before = names.iter().position(|n| n == name)?.checked_sub(1)?;
        clamping(world, names.get(before)?)
    };
    let (_, m) = setup_mount::machine_of(world, Some(&base));
    let m = m.filter(|m| m.axes.iter().filter(|a| a.rotary).count() == 1)?;
    let letter = rotaries(&m).next()?.name.clone();
    Some((base, letter))
}

/// The unit line of a rotary, with its sense: the stated vector, else the
/// letter's own (A about X, B about Y, C about Z; RS-274).
fn line(a: &AxisLimits) -> Option<[f64; 3]> {
    let d = match a.axis {
        Some(d) => d,
        None => match a.name.to_ascii_uppercase().as_str() {
            "A" => [1.0, 0.0, 0.0],
            "B" => [0.0, 1.0, 0.0],
            "C" => [0.0, 0.0, 1.0],
            _ => return None,
        },
    };
    let len = d[0].hypot(d[1]).hypot(d[2]);
    (len.is_finite() && len > 0.0).then(|| d.map(|v| v / len))
}

/// +1 where the word is the part's own turn about the line (`table_rh`), -1
/// where it is the tool's angle and a table turns the part against it.
fn sense(m: &Machine, a: &AxisLimits) -> f64 {
    if m.effective_sign_convention(Some(a)) == RotarySignConvention::TableRh { 1.0 } else { -1.0 }
}

/// The word that turns the direction `d` of the part up to the tool, in
/// (-180, 180], with the one rotary of `m`. `None`: `d` is not square to the
/// rotary's line, or that line is not level, so no angle does it.
#[must_use]
pub fn word_for(m: &Machine, d: Point3) -> Option<(String, f64)> {
    let a = rotaries(m).next()?;
    let l = line(a).filter(|l| l[2].abs() <= SQUARE)?;
    let along = d.x * l[0] + d.y * l[1] + d.z * l[2];
    if along.abs() > SQUARE {
        return None;
    }
    // l . (d x z), with z = (0, 0, 1).
    let across = l[0] * d.y - l[1] * d.x;
    let deg = on_step(sense(m, a) * across.atan2(d.z).to_degrees());
    Some((a.name.clone(), if deg <= -180.0 { 180.0 } else { deg }))
}

/// How far a direction may lean from square to the rotary's line (a cosine):
/// 0.02 degrees, the rounding of an imported mesh.
pub const SQUARE: f64 = 3.5e-4;

/// The turn that the part makes when the control reads `turn` on `m`.
///
/// # Errors
/// A rotary that the machine does not state, one that does not carry the
/// part, one with no line, a second rotary, or an angle outside the travel.
pub fn rotation(m: &Machine, turn: &IndexTurn) -> Result<[f64; 4], String> {
    let (letter, deg) = (&turn.rotary, turn.angle_deg);
    let mut all = m.axes.iter().filter(|a| a.rotary);
    let Some(a) = all.clone().find(|a| a.name.eq_ignore_ascii_case(letter)) else {
        return Err(format!("{} states no rotary {letter}", m.model));
    };
    if all.nth(1).is_some() {
        return Err(format!("{} has more than one rotary - a setup angle is supported on a machine with one", m.model));
    }
    match a.turns_part {
        Some(true) => {}
        Some(false) => return Err(format!("{letter} of {} tilts the tool and does not turn the part", m.model)),
        None => {
            return Err(format!(
                "{} does not state what {letter} turns (saved by an older version): load the machine again",
                m.model
            ));
        }
    }
    if crate::posting::index_swing::off_origin(a) {
        return Err(format!("{} states {letter} about a line that is not through the work offset", m.model));
    }
    let Some(d) = line(a) else {
        return Err(format!("{} states no direction for {letter}", m.model));
    };
    if let Some((lo, hi)) = a.travel
        && (deg < lo - 1e-6 || deg > hi + 1e-6)
    {
        return Err(format!("{letter} {deg} is outside the travel of {}, {lo} to {hi} degrees", m.model));
    }
    // A table turns the part against the tool angle; `table_rh` states the
    // part's own angle.
    let (s, c) = setup_align::half_turn(sense(m, a) * deg);
    Ok([d[0] * s, d[1] * s, d[2] * s, c])
}

/// Where the part sits in a setup indexed from `base` by `turn`: as `base`
/// holds it, turned about the rotary's line through the WCS origin of
/// `base`. `Ok(None)` is "as modelled".
///
/// # Errors
/// As [`rotation`], or a machine that is not loaded.
pub fn alignment(world: &World, base: &str, turn: &IndexTurn) -> Result<Option<Location>, String> {
    let (_, machine) = setup_mount::machine_of(world, Some(base));
    let m = machine.ok_or_else(|| format!("setup '{base}' has no machine loaded, so nothing states the rotary"))?;
    let rot = rotation(&m, turn)?;
    let held = setup_align::stored(world, base).unwrap_or_default();
    let about = setup_align::about_centre(rot, setup_turn::wcs_origin(world, base)).unwrap_or_default();
    Ok(setup_relative::normalised(setup_align::compose(about, held)))
}

/// Why setup `name` cannot share the clamping of `base`.
#[must_use]
pub fn base_problem(world: &World, name: &str, base: &str) -> Option<String> {
    if of(world, Some(base)).is_some() {
        return Some(format!("'{base}' is turned by a rotary itself - choose the setup that clamps the part"));
    }
    if setup_mount::kind_of_setup(world, Some(base)) != crate::machine::Kind::Mill {
        return Some(format!("'{base}' does not run on a mill"));
    }
    let same = |a: bool, what: &str| {
        (!a).then(|| format!("'{name}' and '{base}' have {what}, and one clamping has one - make the setup with its datum from '{base}'"))
    };
    let at = |s: &str| setup::wcs_entity(world, Some(s)).and_then(|e| crate::model::transform_of(world, &e)).unwrap_or_default();
    let (here, there) = (at(name), at(base));
    let near = |a: Point3, b: Point3| (a.x - b.x).abs().max((a.y - b.y).abs()).max((a.z - b.z).abs()) <= SAME_MM;
    same(setup_mount::machine_of(world, Some(name)) == setup_mount::machine_of(world, Some(base)), "different machines")
        .or_else(|| same(setup_mount::post_of(world, Some(name)) == setup_mount::post_of(world, Some(base)), "different posts"))
        .or_else(|| same(setup::wcs_slot(world, Some(name)) == setup::wcs_slot(world, Some(base)), "different work offsets"))
        .or_else(|| same(near(here.pos, there.pos) && here.rot == there.rot, "different WCS origins"))
}

/// Why no operation of `declared` may be made or posted: the setup states an
/// index, and the document no longer agrees with it. `None` for each setup
/// without one.
#[must_use]
pub fn problem(world: &World, declared: Option<&str>) -> Option<String> {
    let name = setup::effective(world, declared)?;
    let turn = of(world, Some(&name))?;
    let head = format!("setup '{name}' turns {} to {}", turn.rotary, turn.angle_deg);
    let again = "state the angle again, or clear it";
    let Some(base) = setup_relative::relative_to(world, &name) else {
        return Some(format!("{head}, and the setup that clamps the part is not stated - {again}"));
    };
    if !setup::exists(world, &base) {
        return Some(format!("{head}, and the setup '{base}' that clamps the part is gone - {again}"));
    }
    if let Some(why) = base_problem(world, &name, &base) {
        return Some(format!("{head}, but {why}"));
    }
    let want = match alignment(world, &base, &turn) {
        Ok(a) => a,
        Err(why) => return Some(format!("{head}, but {why}")),
    };
    if !agrees(setup_align::stored(world, &name), want) {
        return Some(format!("{head}, but the part does not sit at that angle any more (the machine, the WCS origin or the part moved) - {again}"));
    }
    let pivot = |s: &str| crate::posting::swing_pivot::stated(world, Some(s));
    if pivot(&name) != pivot(&base) {
        return Some(format!("{head}, but '{name}' and '{base}' state different WCS origins from the rotary pivot"));
    }
    if let Some(off) = crate::posting::pivot_line::off_line(world, Some(&name)) {
        return Some(format!("{head}, but its WCS origin is {off:.3} mm from the line of {} - put the origin on the line", turn.rotary));
    }
    let missing = fixtures::missing(world, &base, &name);
    if !missing.is_empty() {
        return Some(format!(
            "{head}, and '{base}' holds the part there too, but '{name}' has no copy of {}, so no check sees it - add it to '{name}' where it stands after the turn",
            missing.iter().map(|n| format!("'{n}'")).collect::<Vec<_>>().join(", ")
        ));
    }
    None
}

/// Do two alignments put each point of a part in the same place?
fn agrees(a: Option<Location>, b: Option<Location>) -> bool {
    let d = setup_align::compose(a.unwrap_or_default(), setup_align::inverse(b.unwrap_or_default()));
    let [x, y, z, _] = d.rot;
    // The pivot and the document zero can be far apart: the shift is read
    // where `b` puts the document zero, not at the setup's own zero.
    let at = b.unwrap_or_default().pos;
    let to = a.unwrap_or_default().pos;
    let off = (at.x - to.x).hypot(at.y - to.y).hypot(at.z - to.z);
    2.0 * x.hypot(y).hypot(z) <= SAME_TURN && off <= SAME_MM
}

/// The rotary word of each section of one setup, for the post: its own
/// index, or zero where another setup of the program turns a rotary of the
/// same clamping. `None`: the program has no setup angle on this machine.
#[must_use]
pub fn section_turn(world: &World, declared: Option<&str>) -> Option<IndexTurn> {
    if let Some(t) = of(world, declared) {
        return Some(t);
    }
    let here = setup::effective(world, declared)?;
    if !setup::names(world).iter().any(|n| of(world, Some(n)).is_some()) {
        return None;
    }
    let mounts = setup_mount::program_mounts(world, false);
    let turned = mounts.iter().find(|m| m.setups.contains(&here))?.setups.iter().find_map(|n| of(world, Some(n)))?;
    Some(IndexTurn { angle_deg: 0.0, ..turned })
}

/// State the angle on one operation's records, and refuse an operation that
/// turns a rotary itself in an indexed setup.
///
/// # Errors
/// A move that leans, in a setup that states an index.
pub(crate) fn insert(world: &World, declared: Option<&str>, path: &crate::cl::Toolpath, records: &mut Vec<crate::post::cnc::Record>) -> Result<(), String> {
    let Some(turn) = section_turn(world, declared) else { return Ok(()) };
    let leans = path.moves.iter().any(|m| m.rotary.is_some() || m.axis.is_some_and(|a| !crate::cl::is_vertical(&a)));
    if leans {
        // An operation with its own tilt states its own angle on each move.
        return match of(world, declared) {
            None => Ok(()),
            Some(t) => Err(format!("the operation leans the tool, and its setup turns {} to {} - one of the two can state the angle", t.rotary, t.angle_deg)),
        };
    }
    crate::post::setup_index::state(records, &turn.rotary, turn.angle_deg);
    Ok(())
}

/// The clause of the program gate: each setup that posts and whose index
/// does not hold, once.
#[must_use]
pub fn program_problems(world: &World) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for m in setup_mount::program_mounts(world, true) {
        for why in m.setups.iter().filter_map(|s| problem(world, Some(s))) {
            if !seen.contains(&why) {
                seen.push(why);
            }
        }
    }
    seen
}

#[path = "setup_index_fixtures.rs"]
mod fixtures;

#[cfg(test)]
#[path = "setup_index_tests.rs"]
mod tests;
