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
//! - **A pick follows its curves** by their ids (the law of a linked sketch,
//!   `update_model_follow::sketches`). One whose curves are gone stays as it
//!   was, so generation refuses it, and the command names its operation
//!   ([`EditHandSketch::lost`]).

use flecs_ecs::prelude::World;

use super::update_model_follow::{sketches, stores};
use crate::commands::{Command, CommandError};
use crate::geometry::sketch_chains::ChainId;
use crate::hand_sketch;
use crate::model;
use crate::operation::FeatureSel;
use crate::schema::{LEGACY_WCS_NAMES, Location, Operation, STOCK_NAME, Sketch};
use crate::sketch;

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

/// An operation as it stood, and with its picks on the new lines.
struct OpChange {
    key: String,
    prev: Operation,
    next: Operation,
}

pub struct EditHandSketch {
    name: String,
    prev: Sketch,
    next: Sketch,
    ops: Vec<OpChange>,
    lost: Vec<String>,
}

impl EditHandSketch {
    /// Put `drawn` in the place of the sketch that the profile `name` is.
    pub fn new(world: &World, name: &str, drawn: camcraft_sketcher::Sketch) -> Result<Self, CommandError> {
        let (_, prev) = sketch::find(world, name).ok_or_else(|| CommandError::NotFound(name.to_owned()))?;
        if prev.hand.is_none() {
            return Err(CommandError::Invalid(format!("'{name}' was not drawn here as a sketch, so it cannot be edited as one")));
        }
        let next = hand_sketch::profile(prev.setup.clone(), drawn).map_err(CommandError::Needs)?;
        let (ops, lost) = follow(world, name, &prev, &next);
        Ok(EditHandSketch { name: name.to_owned(), prev, next, ops, lost })
    }

    /// The operations with a pick whose curves the edit took away or joined to
    /// others: they ask for a new pick.
    #[must_use]
    pub fn lost(&self) -> &[String] {
        &self.lost
    }

    fn write(&self, world: &World, forward: bool) {
        if let Some((entity, _)) = sketch::find(world, &self.name) {
            entity.entity_view(world).set(if forward { &self.next } else { &self.prev }.clone());
        }
        for c in &self.ops {
            if let Some(entity) = model::find_by_name(world, &c.key) {
                entity.entity_view(world).set(if forward { &c.next } else { &c.prev }.clone());
            }
        }
    }
}

/// The operations that change with the sketch, and the ones that lose a pick.
fn follow(world: &World, name: &str, prev: &Sketch, next: &Sketch) -> (Vec<OpChange>, Vec<String>) {
    let (mut out, mut lost) = (Vec::new(), Vec::new());
    for (key, entity) in crate::setup::operation_order(world) {
        let Some(op) = model::stored_operation_of(world, &entity) else { continue };
        if !sketches::reads(&op, name) {
            continue;
        }
        let mut ids: Vec<ChainId> = Vec::new();
        stores::for_each_pick(&op, |g| {
            if g.entity == name
                && let FeatureSel::SketchChain(id) = g.feature
            {
                ids.push(id);
            }
        });
        ids.extend(op.params.chain_overrides().iter().filter(|r| r.entity == name).map(|r| r.chain));
        let mut moved: Vec<(ChainId, ChainId)> = Vec::new();
        for id in ids {
            // A pick that was lost before stays as it is.
            let Some(was) = prev.data.chains().find(id) else { continue };
            match sketches::follow(prev, next, was, &sketches::curve_ids(was, prev)) {
                Ok(f) => moved.push((id, f.to)),
                Err(_) if !lost.contains(&key) => lost.push(key.clone()),
                Err(_) => {}
            }
        }
        let to = |id: ChainId| moved.iter().find(|(from, _)| *from == id).map(|(_, to)| *to);
        let mut changed = op.clone();
        stores::for_each_pick_mut(&mut changed, |g| {
            if g.entity == name
                && let FeatureSel::SketchChain(id) = g.feature
                && let Some(to) = to(id)
            {
                g.feature = FeatureSel::SketchChain(to);
            }
        });
        for row in changed.params.chain_overrides_mut().into_iter().flatten() {
            if row.entity == name
                && let Some(to) = to(row.chain)
            {
                row.chain = to;
            }
        }
        if changed != op {
            out.push(OpChange { key, prev: op, next: changed });
        }
    }
    (out, lost)
}

impl Command for EditHandSketch {
    fn apply(&self, world: &World) {
        self.write(world, true);
    }

    fn invert(&self, world: &World) {
        self.write(world, false);
    }
}
