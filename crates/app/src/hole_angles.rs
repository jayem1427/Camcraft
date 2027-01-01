//! One drilling operation for the holes of every angle that a rotary
//! reaches: the operation that the user made, and one line for each other
//! angle. Each line stands in the setup that the rotary turns to its angle
//! (`setup_index`), and reads its tool and settings from the first operation.
//!
//! Provenance: our own design. A hole's wall gives its direction (two wall
//! facets that share an edge are square to the axis); what is a hole stays
//! the word of `drilling::recognize`. No vendor implementation inspected.
//!
//! ## The laws here
//!
//! - **One set of settings.** A line keeps its own holes, setup, path and
//!   place in the program. Everything else it reads from the first
//!   operation each time ([`with_settings`]), so an edit there changes every
//!   angle and its path reads stale.
//! - **Each line is an operation.** So the checks, the simulation, rest
//!   machining and the post judge each angle with no exception for this
//!   feature, and drill cycles stay drill cycles.
//! - **The holes of the first operation state the size.** Another angle takes
//!   the holes of the same diameters, and no other.
//! - **A hole is drilled from one side.** A through hole is open at two
//!   angles: the first operation keeps it, else the smaller angle has it.
//! - **A hole belongs to a side that it opens on.** One that starts inside
//!   the part (`side`) goes to the angle where it starts outside. Only a
//!   plain hole that the first operation lists, and that its tool can get
//!   to, stays there: one pass through two walls keeps them in line.
//! - **Nothing is left out without a word.** An angle outside the rotary's
//!   travel is named ([`Plan::skipped`]), and so is a hole that changes its
//!   operation ([`Plan::notes`]).

mod share;
mod side;

use std::collections::HashMap;

use flecs_ecs::core::EntityViewGet;
use flecs_ecs::prelude::{Entity, World};

use crate::drilling::{self, Hole};
use crate::geometry::{Point3, Triangle, transform_point};
use crate::machine::Machine;
use crate::model;
use crate::operation::{OpParams, SrcRef};
use crate::schema::{Location, Operation, OperationMeta};
use crate::setup_index::{self, IndexTurn};
use crate::{setup, setup_align, setup_mount};
use share::Seen;
use side::Side;

/// Two wall facets that turn less than this (a sine) state no direction.
const MIN_TURN: f64 = 0.02;
/// Wall edges that agree on one direction before it counts: a round wall of
/// a mesh has more.
const MIN_EDGES: usize = 6;
/// Directions nearer than this are one, degrees: the rounding of a mesh.
const SAME_DEG: f64 = 0.02;
/// The most angles that one part is searched at.
const MAX_ANGLES: usize = 180;

/// The first operation of a line, if `entity` is a line.
#[must_use]
pub fn leader_of(world: &World, entity: &Entity) -> Option<(String, Entity)> {
    let key = entity.entity_view(world).try_get::<&OperationMeta>(|m| m.angle_of.clone()).flatten()?;
    let first = model::find_by_name(world, &key).filter(|e| e != entity)?;
    Some((key, first))
}

/// The lines of the operation `name`, by key.
#[must_use]
pub fn lines_of(world: &World, name: &str) -> Vec<(String, Entity)> {
    model::named_entities(world)
        .into_iter()
        .filter(|(_, e)| model::operation_meta_of(world, e).angle_of.as_deref() == Some(name) && model::is_operation(world, e))
        .collect()
}

/// The hole list of a hole-making operation.
#[must_use]
pub fn holes(p: &OpParams) -> Option<&Vec<Hole>> {
    match p {
        OpParams::Drill { holes, .. } | OpParams::Bore { holes, .. } | OpParams::Thread { holes, .. } => Some(holes),
        _ => None,
    }
}

/// `p` with the holes `list`, and no pick or radial hole of another angle.
#[must_use]
pub fn with_holes(mut p: OpParams, list: Vec<Hole>) -> OpParams {
    if let OpParams::Drill { holes, picks, .. } | OpParams::Bore { holes, picks, .. } | OpParams::Thread { holes, picks, .. } = &mut p {
        *holes = list;
        *picks = Default::default();
    }
    if let OpParams::Drill { cross, .. } = &mut p {
        cross.clear();
    }
    p
}

/// The line `own` with the tool and settings of its first operation.
#[must_use]
pub fn with_settings(world: &World, own: Operation, first: &Entity) -> Operation {
    let Some(lead) = first.entity_view(world).try_get::<&Operation>(Clone::clone) else { return own };
    let (true, Some(list)) = (lead.params.kind() == own.params.kind(), holes(&own.params)) else { return own };
    Operation {
        params: with_holes(lead.params, list.clone()),
        tool: lead.tool,
        src: lead.src,
        area: lead.area,
        coolant: lead.coolant,
        spindle_rpm: lead.spindle_rpm,
        suppressed: own.suppressed || lead.suppressed,
        ..own
    }
}

/// Why `next` is no edit of the line `name`: it changes what the line reads
/// from its first operation.
#[must_use]
pub fn edit_refusal(world: &World, name: &str, next: &Operation) -> Option<String> {
    let (_, first) = leader_of(world, &model::find_by_name(world, name)?)?;
    (with_settings(world, next.clone(), &first) != *next).then(|| line_refusal(world, name)).flatten()
}

/// Why a line takes no tool, source or setting of its own.
#[must_use]
pub fn line_refusal(world: &World, name: &str) -> Option<String> {
    let (key, _) = leader_of(world, &model::find_by_name(world, name)?)?;
    Some(format!("'{name}' drills another angle of '{key}' and has the tool and settings of '{key}' - change them there, and each angle follows"))
}

/// Why the operation `name` cannot go, or become another kind, while other
/// angles read it.
#[must_use]
pub fn hold_refusal(world: &World, name: &str) -> Option<String> {
    let n = lines_of(world, name).len();
    (n > 0).then(|| format!("{n} other angle(s) have the tool and settings of '{name}' - take the other angles out first"))
}

/// [`hold_refusal`], and the same for a line: neither changes its kind or its
/// setup while the two belong together.
#[must_use]
pub fn kind_refusal(world: &World, name: &str) -> Option<String> {
    let line = || {
        let (key, _) = leader_of(world, &model::find_by_name(world, name)?)?;
        Some(format!("'{name}' drills another angle of '{key}' - take the other angles out first"))
    };
    hold_refusal(world, name).or_else(line)
}

/// The holes of one angle.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    /// `angle_deg` 0 is the setup that clamps the part.
    pub at: IndexTurn,
    pub holes: Vec<Hole>,
}

/// The rotary that can turn other holes of the operation `name` up, for a
/// page that offers it.
#[must_use]
pub fn rotary_for(world: &World, op: &Operation) -> Option<String> {
    holes(&op.params)?;
    let here = setup::effective(world, op.setup.as_deref())?;
    let m = setup_mount::machine_of(world, Some(&setup_index::clamping(world, &here))).1?;
    let (letter, _) = setup_index::word_for(&m, Point3::new(0.0, 0.0, 1.0))?;
    setup_index::rotation(&m, &IndexTurn { rotary: letter.clone(), angle_deg: 0.0 }).is_ok().then_some(letter)
}

/// The other angles of `name` in words, in order: "A45 (1), A90 (2)".
/// Empty: it has none.
#[must_use]
pub fn describe(world: &World, name: &str) -> String {
    let mut rows: Vec<(f64, String)> = lines_of(world, name)
        .iter()
        .filter_map(|(_, e)| {
            let op = model::operation_of(world, e)?;
            let n = holes(&op.params)?.len();
            let at = setup_index::of(world, op.setup.as_deref());
            let deg = at.as_ref().map_or(0.0, |t| t.angle_deg);
            let letter = at.map(|t| t.rotary).or_else(|| rotary_for(world, &op))?;
            Some((deg, format!("{letter}{deg} ({n})")))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|r| r.1).collect::<Vec<_>>().join(", ")
}

/// What the other angles drill.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// The setup that clamps the part.
    pub base: String,
    pub turns: Vec<Turn>,
    /// Angles with such holes that the rotary cannot reach, in words.
    pub skipped: Vec<String>,
    /// Holes of the first operation that a line has now: it gives them up.
    pub moved: Vec<Hole>,
    /// What the user has to know about holes that open on two sides.
    pub notes: Vec<String>,
}

impl Plan {
    /// The skipped angles and the notes as one text; empty: none.
    #[must_use]
    pub fn said(&self) -> String {
        self.skipped.iter().chain(&self.notes).map(String::as_str).collect::<Vec<_>>().join("; ")
    }
}

/// The directions of the round walls of `tris` that are square to the
/// rotary of `m`, as angle words, each one and its opposite.
fn angles(m: &Machine, tris: &[Triangle]) -> Vec<f64> {
    let key = |p: Point3| [p.x, p.y, p.z].map(|v| ((v * 1e5).round() + 0.0).to_bits());
    let mut edges: HashMap<[[u64; 3]; 2], Point3> = HashMap::new();
    let mut votes: Vec<f64> = Vec::new();
    for t in tris {
        let n = t.normal();
        for (a, b) in [(t.a, t.b), (t.b, t.c), (t.c, t.a)] {
            let mut e = [key(a), key(b)];
            e.sort_unstable();
            let Some(other) = edges.insert(e, n) else { continue };
            let c = n.cross(other);
            let len = c.dot(c).sqrt();
            // A sharp corner is no round wall.
            if len < MIN_TURN || n.dot(other) < 0.5 {
                continue;
            }
            let d = Point3::new(c.x / len, c.y / len, c.z / len);
            if let Some((_, w)) = setup_index::word_for(m, d) {
                votes.push(w.rem_euclid(180.0));
            }
        }
    }
    votes.sort_by(f64::total_cmp);
    // One direction is a run of close votes; its middle one stands for it.
    let mut found: Vec<(usize, f64)> = Vec::new();
    for run in votes.chunk_by(|a, b| b - a <= SAME_DEG) {
        if let Some(mid) = run.get(run.len() / 2).filter(|_| run.len() >= MIN_EDGES) {
            found.push((run.len(), setup_index::on_step(*mid)));
        }
    }
    // 179.999 and 0 are one direction.
    found.iter_mut().filter(|f| f.1 > 180.0 - SAME_DEG || f.1 < SAME_DEG).for_each(|f| f.1 = 0.0);
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
    let mut out: Vec<f64> = Vec::new();
    for (_, w) in found {
        for w in [w, if w > 0.0 { w - 180.0 } else { 180.0 }] {
            if !out.contains(&w) {
                out.push(w);
            }
        }
    }
    out.truncate(MAX_ANGLES);
    out.sort_by(|a, b| a.abs().total_cmp(&b.abs()).then(b.total_cmp(a)));
    out
}

/// The word in the travel of the rotary that holds the part as `deg` does,
/// the nearest one to zero.
fn in_travel(m: &Machine, rotary: &str, deg: f64) -> Option<f64> {
    let mut all = [deg, deg - 360.0, deg + 360.0];
    all.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
    all.into_iter().find(|w| setup_index::rotation(m, &IndexTurn { rotary: rotary.to_owned(), angle_deg: *w }).is_ok())
}

/// The middle of a hole's axis as the setup that clamps the part sees it:
/// what two readings of one hole share.
fn middle(h: &Hole, turned: Location) -> Point3 {
    let back = setup_align::inverse(turned);
    transform_point(Point3::new(h.xy.x, h.xy.y, 0.5 * (h.entry_z + h.floor_z)), back.pos, back.rot)
}

/// What the other angles of the operation `name` drill.
///
/// # Errors
/// An operation that makes no holes or has none, one that is a line itself,
/// a part that is not one model, or a setup with no rotary to turn.
pub fn plan(world: &World, name: &str) -> Result<Plan, String> {
    let entity = model::find_by_name(world, name).ok_or_else(|| format!("'{name}' is not in the document"))?;
    let op = model::operation_of(world, &entity).ok_or_else(|| format!("'{name}' is not an operation"))?;
    if let Some((key, _)) = leader_of(world, &entity) {
        return Err(format!("'{name}' drills another angle of '{key}' - start from '{key}'"));
    }
    let own = holes(&op.params).ok_or_else(|| format!("'{name}' makes no holes - a Drill, a Bore or a Thread operation does"))?;
    if matches!(op.params, OpParams::Thread { external: true, .. }) {
        return Err(format!("'{name}' threads a boss - other angles are for holes"));
    }
    if own.is_empty() {
        return Err(format!("'{name}' has no holes yet: detect or pick them first - their diameter says which holes the other angles take"));
    }
    let SrcRef::Entity(part) = &op.src else {
        return Err(format!("'{name}' does not read its holes from one model"));
    };
    let here = setup::effective(world, op.setup.as_deref()).ok_or("make a setup first")?;
    let base = setup_index::clamping(world, &here);
    let m = setup_mount::machine_of(world, Some(&base)).1.ok_or_else(|| format!("setup '{base}' has no machine loaded"))?;
    let rotary = setup_index::rotaries(&m).next().map(|a| a.name.clone()).ok_or_else(|| format!("{} has no rotary that turns the part", m.model))?;
    let zero = IndexTurn { rotary: rotary.clone(), angle_deg: 0.0 };
    setup_index::rotation(&m, &zero).map_err(|why| format!("no other angle: {why}"))?;
    if setup_index::word_for(&m, Point3::new(0.0, 0.0, 1.0)).is_none() {
        return Err(format!("{rotary} of {} does not turn a side of the part up to the tool", m.model));
    }
    let model = model::find_by_name(world, part).ok_or_else(|| format!("the model '{part}' is gone"))?;
    let tris = setup_align::facets_in(world, &model, Some(&base)).ok_or_else(|| format!("'{part}' has no mesh"))?;
    let here_deg = setup_index::of(world, Some(&here)).map_or(0.0, |t| t.angle_deg);
    let origin = crate::setup_turn::wcs_origin(world, &base);
    let fits = |h: &Hole| own.iter().any(|o| 2.0 * (o.radius - h.radius).abs() <= drilling::DIAMETER_GROUP_TOL);
    let seen = |deg: f64| -> Result<Vec<Seen>, String> {
        let rot = setup_index::rotation(&m, &IndexTurn { rotary: rotary.clone(), angle_deg: deg })?;
        let at = setup_align::about_centre(rot, origin).unwrap_or_default();
        let to = |p: Point3| transform_point(p, at.pos, at.rot);
        let turned: Vec<Triangle> = tris.iter().map(|t| Triangle::new(to(t.a), to(t.b), to(t.c))).collect();
        let (found, _, rings) = drilling::analyze(&turned);
        Ok(found.into_iter().filter(|h| fits(h)).map(|h| Seen { mid: middle(&h, at), side: Side::of(&turned, &rings, &h), hole: h }).collect())
    };
    let first = seen(here_deg)?;
    let mut out = Plan { base, turns: Vec::new(), skipped: Vec::new(), moved: Vec::new(), notes: Vec::new() };
    let mut turns: Vec<(f64, Vec<Seen>)> = Vec::new();
    for deg in angles(&m, &tris) {
        let same = (deg - here_deg).rem_euclid(360.0);
        if same.min(360.0 - same) <= SAME_DEG {
            continue;
        }
        match in_travel(&m, &rotary, deg) {
            Some(word) => turns.push((word, seen(word)?)),
            None => out.skipped.push(format!("{rotary} {deg} is outside the travel of {}", m.model)),
        }
    }
    share::share(own, &first, turns, &rotary, name, &mut out);
    Ok(out)
}
