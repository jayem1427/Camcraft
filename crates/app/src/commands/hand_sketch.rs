//! Sketches drawn by hand (`crate::hand_sketch`): `AddHandSketch` places one
//! on the stock of a setup, `EditHandSketch` puts its changed sketch in its
//! place.
//!
//! Provenance: our own commands over `crate::hand_sketch`; the pattern is
//! `CreateSketchRecipe`'s. No vendor material consulted.
//!
//! ## The laws these commands keep
//!
//! - **Everything is refused at construction**, by name.
//! - **One edit of a sketch is one undo step**, whatever was drawn in it.
//! - **A pick follows its curves** by their ids ([`follow`]). One whose curves
//!   are gone stays as it was, so generation refuses it, and the command names
//!   its operation ([`EditHandSketch::lost`]).

use flecs_ecs::prelude::World;

use crate::commands::{Command, CommandError};
use crate::hand_sketch;
use crate::model;
use crate::schema::{LEGACY_WCS_NAMES, Location, STOCK_NAME, Sketch};
use crate::sketch;

mod follow;
use follow::{Followed, follow};

pub struct AddHandSketch {
    name: String,
    at: Location,
    sketch: Sketch,
}

impl AddHandSketch {
    /// Place `drawn` on the stock of `setup` (`None`: the active setup) at `at`
    /// (`hand_sketch::place`), under `name` or as the next "Sketch".
    pub fn new(world: &World, setup: Option<&str>, at: Location, drawn: camcraft_sketcher::Sketch, name: Option<&str>) -> Result<Self, CommandError> {
        let setup = match setup {
            Some(name) if !crate::setup::exists(world, name) => return Err(CommandError::NotFound(name.to_owned())),
            Some(name) => Some(name.to_owned()),
            None => crate::setup::active(world),
        };
        if sketch::stock_face(world, setup.as_deref()).map_err(|w| CommandError::Needs(w.into()))?.is_none() {
            return Err(CommandError::Needs("there is no stock to draw on - set up stock first".into()));
        }
        if sketch::face_placement(at).is_none() {
            return Err(CommandError::Invalid("a sketch lies flat on the top of the stock".into()));
        }
        let name = match name {
            Some(name) => {
                let reserved = name.eq_ignore_ascii_case(STOCK_NAME) || LEGACY_WCS_NAMES.contains(&name) || crate::setup::is_furniture_shape(name);
                if name.trim().is_empty() || reserved {
                    return Err(CommandError::Invalid(format!("'{name}' is not a usable name for a sketch")));
                }
                if !model::name_is_free(world, name) {
                    return Err(CommandError::NameConflict(name.to_owned()));
                }
                name.to_owned()
            }
            None => sketch::free_name(world, "Sketch").ok_or_else(|| CommandError::NameConflict("Sketch".into()))?,
        };
        let sketch = hand_sketch::profile(setup, drawn).map_err(CommandError::Needs)?;
        Ok(AddHandSketch { name, at, sketch })
    }

    /// The name the sketch lands under.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Command for AddHandSketch {
    fn apply(&self, world: &World) {
        if model::find_by_name(world, &self.name).is_some() {
            return; // already there (an idempotent redo path)
        }
        let entity = model::spawn(world, &self.name);
        model::set_transform(world, &entity, self.at);
        entity.entity_view(world).set(self.sketch.clone());
    }

    fn invert(&self, world: &World) {
        if let Some((entity, _)) = sketch::find(world, &self.name) {
            model::remove(world, &entity);
        }
    }
}

pub struct EditHandSketch {
    name: String,
    prev: Sketch,
    next: Sketch,
    followed: Followed,
}

impl EditHandSketch {
    /// Put `drawn` in the place of the sketch that the profile `name` is.
    pub fn new(world: &World, name: &str, drawn: camcraft_sketcher::Sketch) -> Result<Self, CommandError> {
        let (_, prev) = sketch::find(world, name).ok_or_else(|| CommandError::NotFound(name.to_owned()))?;
        if prev.hand.is_none() {
            return Err(CommandError::Invalid(format!("'{name}' was not drawn here as a sketch, so it cannot be edited as one")));
        }
        let next = hand_sketch::profile(prev.setup.clone(), drawn).map_err(CommandError::Needs)?;
        let followed = follow(world, name, &prev, &next);
        Ok(EditHandSketch { name: name.to_owned(), prev, next, followed })
    }

    /// The operations with a pick whose curves the edit took away or joined to
    /// others: they ask for a new pick.
    #[must_use]
    pub fn lost(&self) -> &[String] {
        &self.followed.lost
    }

    /// The operations that cut a closed line on the other side now, because
    /// their side is Auto and the edit changed what is a hole.
    #[must_use]
    pub fn other_side(&self) -> &[String] {
        &self.followed.other_side
    }

    fn write(&self, world: &World, forward: bool) {
        if let Some((entity, _)) = sketch::find(world, &self.name) {
            entity.entity_view(world).set(if forward { &self.next } else { &self.prev }.clone());
        }
        for c in &self.followed.ops {
            if let Some(entity) = model::find_by_name(world, &c.key) {
                entity.entity_view(world).set(if forward { &c.next } else { &c.prev }.clone());
            }
        }
    }
}

impl Command for EditHandSketch {
    fn apply(&self, world: &World) {
        self.write(world, true);
    }

    fn invert(&self, world: &World) {
        self.write(world, false);
    }
}
