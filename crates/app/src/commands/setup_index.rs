//! `SetSetupIndex`: a setup holds the part in the clamping of another one,
//! turned by a rotary to an angle - or states no angle any more.
//!
//! Provenance: our own design (the `SetSetupRelative` shape, #316); no
//! vendor implementation inspected.
//!
//! ## The laws this command keeps
//!
//! - **Validated at construction.** The base clamps the part on a mill, the
//!   two setups share the machine, the post and the work offset, and the
//!   machine's one rotary carries the part to the angle
//!   ([`crate::setup_index`]). `apply` / `invert` are pure writes.
//! - **The angle turns the part.** The part alignment and the link to the
//!   base are written with the angle, in one undo step. While a setup states
//!   an angle, no other command moves its part ([`not_indexed`]).
//! - **The pivot is of the clamping.** A setup that states no WCS origin
//!   from its rotary pivot takes the figure of the base.
//! - **To clear it keeps the part where it is.** Only the angle goes.

use flecs_ecs::prelude::World;

use crate::commands::{Command, CommandError, SetSetupRelative};
use crate::model;
use crate::setup;
use crate::schema::SetupDef;
use crate::setup_index::{self, IndexTurn};

/// Refuses a move of the part in a setup whose angle states where it is.
pub(super) fn not_indexed(world: &World, name: &str) -> Result<(), CommandError> {
    match setup_index::of(world, Some(name)).filter(|_| setup::exists(world, name)) {
        None => Ok(()),
        Some(t) => Err(CommandError::Invalid(format!(
            "setup '{name}' turns {} to {}, and that angle states how the part sits - change or clear the angle first",
            t.rotary, t.angle_deg
        ))),
    }
}

/// What the command writes beside the part's place.
#[derive(Clone, PartialEq)]
struct Kept {
    index: Vec<IndexTurn>,
    wcs_from_pivot: Option<[f64; 3]>,
}

/// State (or clear) the rotary angle of a setup.
pub struct SetSetupIndex {
    setup: String,
    prev: Kept,
    next: Kept,
    /// The link to the base and the turn (`None`: cleared, nothing moves).
    place: Option<SetSetupRelative>,
}

impl SetSetupIndex {
    /// `name` holds the part as `base` clamps it, with `rotary` at
    /// `angle_deg` - the word that the control reads.
    pub fn new(world: &World, name: &str, base: &str, rotary: &str, angle_deg: f64) -> Result<Self, CommandError> {
        let def = held(world, name)?;
        held(world, base)?;
        let refuse = |why: String| CommandError::Invalid(format!("setup '{name}': {why}"));
        if name == base {
            return Err(refuse("a setup cannot share its own clamping".into()));
        }
        let turn = IndexTurn { rotary: rotary.trim().to_ascii_uppercase(), angle_deg: setup_index::on_step(angle_deg) };
        if let Some(why) = setup_index::invalid(std::slice::from_ref(&turn)).or_else(|| setup_index::base_problem(world, name, base)) {
            return Err(refuse(why));
        }
        if let Some(child) = setup::names(world).into_iter().find(|n| setup_index::of(world, Some(n)).is_some() && setup_index::clamping(world, n) == name) {
            return Err(refuse(format!("it clamps the part for '{child}', so it cannot be turned itself")));
        }
        let at = setup_index::alignment(world, base, &turn).map_err(refuse)?;
        let pivot = setup::def_of(world, base).and_then(|d| d.wcs_from_pivot);
        let prev = Kept { index: def.index, wcs_from_pivot: def.wcs_from_pivot };
        let next = Kept { index: vec![turn], wcs_from_pivot: def.wcs_from_pivot.or(pivot) };
        let moves = def.relative_to.as_deref() != Some(base) || !crate::setup_relative::same(def.part_alignment, at);
        if !moves && prev == next {
            return Err(refuse("the rotary already stands at that angle".into()));
        }
        let place = moves.then(|| SetSetupRelative::place(world, name, base, at)).transpose()?;
        Ok(Self { setup: name.to_owned(), prev, next, place })
    }

    /// `name` states no angle; the part stays where it is.
    pub fn clear(world: &World, name: &str) -> Result<Self, CommandError> {
        let def = held(world, name)?;
        if def.index.is_empty() {
            return Err(CommandError::Invalid(format!("setup '{name}' states no rotary angle")));
        }
        let prev = Kept { index: def.index, wcs_from_pivot: def.wcs_from_pivot };
        let next = Kept { index: Vec::new(), ..prev.clone() };
        Ok(Self { setup: name.to_owned(), prev, next, place: None })
    }

    fn write(&self, world: &World, kept: &Kept) {
        let Some(entity) = model::find_by_name(world, &self.setup) else { return };
        if let Some(mut def) = setup::def_of(world, &self.setup) {
            def.index.clone_from(&kept.index);
            def.wcs_from_pivot = kept.wcs_from_pivot;
            entity.entity_view(world).set(def);
        }
    }
}

fn held(world: &World, name: &str) -> Result<SetupDef, CommandError> {
    if model::find_by_name(world, name).is_none() {
        return Err(CommandError::NotFound(name.to_owned()));
    }
    setup::def_of(world, name).ok_or_else(|| CommandError::Invalid(format!("'{name}' is not a setup")))
}

impl Command for SetSetupIndex {
    fn apply(&self, world: &World) {
        if let Some(p) = &self.place {
            p.apply(world);
        }
        self.write(world, &self.next);
    }

    fn invert(&self, world: &World) {
        self.write(world, &self.prev);
        if let Some(p) = &self.place {
            p.invert(world);
        }
    }
}
