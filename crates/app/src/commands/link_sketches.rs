//! LinkSketches: put sketches of a model's SolidCraft design into a setup as
//! profiles that lie on the part (`part_sketch`). One command, one undo step,
//! however many sketches are chosen.
//!
//! Provenance: our own command, the pattern of `ImportDxf`. No HSMWorks
//! material consulted.
//!
//! Everything is refused at construction: an unknown setup, a name that is no
//! model, a sketch the design does not hold or cannot give, and a sketch the
//! setup has already. `apply` and `invert` are pure writes, keyed by name.

use flecs_ecs::prelude::World;

use crate::commands::{Command, CommandError};
use crate::geometry::design_sketches::DesignSketches;
use crate::model;
use crate::part_sketch;
use crate::schema::{LEGACY_WCS_NAMES, Location, STOCK_NAME, Sketch};
use crate::sketch;

pub struct LinkSketches {
    sketches: Vec<(String, Sketch)>,
}

impl LinkSketches {
    /// Link the sketches with the timeline ids `features`, from `design` (what
    /// `part_sketch::read` gave for `model`), to `setup` (`None`: the active
    /// setup).
    pub fn new(
        world: &World,
        model: &str,
        setup: Option<&str>,
        design: &DesignSketches,
        features: &[u64],
    ) -> Result<Self, CommandError> {
        let entity = model::find_by_name(world, model).ok_or_else(|| CommandError::NotFound(model.to_owned()))?;
        if !model::is_model(world, &entity) {
            return Err(CommandError::Invalid(format!("'{model}' is not a model")));
        }
        let setup = match setup {
            Some(name) if !crate::setup::exists(world, name) => return Err(CommandError::NotFound(name.to_owned())),
            Some(name) => Some(name.to_owned()),
            None => crate::setup::active(world),
        };
        if features.is_empty() {
            return Err(CommandError::Needs("choose one or more sketches of the design".into()));
        }
        let home = crate::setup::effective(world, setup.as_deref());
        let linked = part_sketch::of_model(world, model);
        let mut sketches: Vec<(String, Sketch)> = Vec::new();
        for feature in features {
            let Some(from) = design.sketches.iter().find(|s| s.feature == *feature) else {
                let why = design.unusable.iter().find(|s| s.feature == Some(*feature)).map_or_else(
                    || format!("the design of '{model}' has no sketch with id {feature}"),
                    |s| format!("the sketch '{}' cannot be used: {}", s.name, s.why),
                );
                return Err(CommandError::Needs(why));
            };
            let same = |s: &Sketch| {
                s.part.as_deref().is_some_and(|p| p.feature == *feature)
                    && crate::setup::effective(world, s.setup.as_deref()) == home
            };
            if let Some((name, _)) = linked.iter().chain(&sketches).find(|(_, s)| same(s)) {
                return Err(CommandError::Needs(format!("the sketch '{}' is in this setup already, as '{name}'", from.name)));
            }
            let profile = part_sketch::linked(model, setup.clone(), from)
                .ok_or_else(|| CommandError::Invalid(format!("the sketch '{}' has no usable plane", from.name)))?;
            let name = free_name(world, &from.name, &sketches)
                .ok_or_else(|| CommandError::NameConflict(from.name.clone()))?;
            sketches.push((name, profile));
        }
        Ok(LinkSketches { sketches })
    }

    /// The names the sketches land under, in the order they were asked for.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.sketches.iter().map(|(name, _)| name.as_str())
    }
}

/// The sketch's own name when it is free, else `name (2)` and so on. Control
/// characters and the names of setup furniture are not taken over.
fn free_name(world: &World, name: &str, taken: &[(String, Sketch)]) -> Option<String> {
    let clean: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let clean = clean.trim();
    let reserved = clean.is_empty()
        || clean.eq_ignore_ascii_case(STOCK_NAME)
        || LEGACY_WCS_NAMES.contains(&clean)
        || crate::setup::is_furniture_shape(clean);
    let stem = if reserved { "Sketch" } else { clean };
    std::iter::once(stem.to_owned())
        .chain((2..10_000).map(|n| format!("{stem} ({n})")))
        .find(|name| model::name_is_free(world, name) && taken.iter().all(|(t, _)| t != name))
}

impl Command for LinkSketches {
    fn apply(&self, world: &World) {
        for (name, profile) in &self.sketches {
            if model::find_by_name(world, name).is_some() {
                continue; // already there (an idempotent redo path)
            }
            let entity = model::spawn(world, name);
            model::set_transform(world, &entity, Location::default());
            entity.entity_view(world).set(profile.clone());
        }
    }

    fn invert(&self, world: &World) {
        for (name, _) in &self.sketches {
            if let Some((entity, _)) = sketch::find(world, name) {
                model::remove(world, &entity);
            }
        }
    }
}
