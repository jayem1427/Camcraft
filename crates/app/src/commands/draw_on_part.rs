//! Profiles that CamCraft draws from a part (`crate::drawn`): `DrawOnPart`
//! places one, `RedrawOnPart` draws it again from the document as it stands or
//! from new numbers, and `AddSpiralCut` places a clearing spiral with the 2D
//! Contour that cuts it, as one undo step.
//!
//! Provenance: our own commands over `crate::drawn`; the pattern is
//! `CreateSketchRecipe`'s and `AddQuickOp`'s. No vendor material consulted.
//!
//! ## The laws these commands keep
//!
//! - **Everything is refused at construction**, by name; nothing is clamped.
//! - **A redraw keeps the picks it can be sure of.** A spiral is one line and
//!   stays that line, and so is an outline of one loop: each pick on it goes to
//!   the new line. Any other pick is left as it was, and generation names it.
//! - **A redraw keeps the depth of the cut with the drawing's** where they were
//!   the same.

use std::sync::Arc;

use flecs_ecs::prelude::World;

use super::update_model_follow::stores;
use crate::commands::{BatchCommand, Command, CommandError, CreateOperation, WithOpenFeeds};
use crate::drawn::{self, DrawShape, DrawSpec};
use crate::geometry::sketch_chains::ChainId;
use crate::model;
use crate::open_feeds::OpenFeeds;
use crate::operation::{FeatureSel, GeoSel, Height, HeightReference, OpParams, SrcRef};
use crate::schema::{Drawn, LEGACY_WCS_NAMES, Location, Operation, STOCK_NAME, Sketch};
use crate::sketch;

/// The sketch of `spec` as the document stands, and the area it bridges.
fn drawn_sketch(world: &World, setup: Option<String>, spec: &DrawSpec) -> Result<(Sketch, f64), CommandError> {
    let drawing = drawn::draw(world, setup.as_deref(), spec).map_err(CommandError::Needs)?;
    let inputs = drawn::inputs(world, setup.as_deref(), spec)
        .ok_or_else(|| CommandError::Needs("the part, the stock or the tool is not in this document".into()))?;
    let drawn = Some(Arc::new(Drawn { spec: spec.clone(), inputs }));
    Ok((Sketch { setup, data: Arc::new(drawing.data), recipe: None, part: None, drawn }, drawing.bridged))
}

pub struct DrawOnPart {
    name: String,
    sketch: Sketch,
    bridged: f64,
}

impl DrawOnPart {
    /// Draw `spec` on the stock of `setup` (`None`: the active setup), under
    /// `name`, or under the shape's own name made unique.
    pub fn new(world: &World, setup: Option<&str>, spec: &DrawSpec, name: Option<&str>) -> Result<Self, CommandError> {
        let setup = match setup {
            Some(name) if !crate::setup::exists(world, name) => return Err(CommandError::NotFound(name.to_owned())),
            Some(name) => Some(name.to_owned()),
            None => crate::setup::active(world),
        };
        let name = profile_name(world, spec, name)?;
        let (sketch, bridged) = drawn_sketch(world, setup, spec)?;
        Ok(DrawOnPart { name, sketch, bridged })
    }

    /// The name the profile lands under.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What the user has to know of the drawing.
    #[must_use]
    pub fn note(&self) -> Option<String> {
        drawn::bridged_note(self.bridged)
    }
}

fn profile_name(world: &World, spec: &DrawSpec, stated: Option<&str>) -> Result<String, CommandError> {
    let Some(name) = stated else {
        let stem = match spec.shape {
            DrawShape::Spiral { .. } => "Clearing spiral",
            DrawShape::Outline { .. } => "Part outline",
        };
        return sketch::free_name(world, stem).ok_or_else(|| CommandError::NameConflict(stem.to_owned()));
    };
    let reserved = name.eq_ignore_ascii_case(STOCK_NAME) || LEGACY_WCS_NAMES.contains(&name) || crate::setup::is_furniture_shape(name);
    if name.trim().is_empty() || reserved {
        return Err(CommandError::Invalid(format!("'{name}' is not a usable name for a profile")));
    }
    if !model::name_is_free(world, name) {
        return Err(CommandError::NameConflict(name.to_owned()));
    }
    Ok(name.to_owned())
}

impl Command for DrawOnPart {
    fn apply(&self, world: &World) {
        if model::find_by_name(world, &self.name).is_some() {
            return; // already there (an idempotent redo path)
        }
        let entity = model::spawn(world, &self.name);
        model::set_transform(world, &entity, Location::default());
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

pub struct RedrawOnPart {
    name: String,
    prev: Sketch,
    next: Sketch,
    ops: Vec<OpChange>,
    bridged: f64,
}

impl RedrawOnPart {
    /// Draw the profile `name` again: with the numbers of `spec`, or with its
    /// own.
    pub fn new(world: &World, name: &str, spec: Option<DrawSpec>) -> Result<Self, CommandError> {
        let (_, prev) = sketch::find(world, name).ok_or_else(|| CommandError::NotFound(name.to_owned()))?;
        let Some(old) = prev.drawn.as_deref().map(|d| d.spec.clone()) else {
            return Err(CommandError::Invalid(format!("'{name}' was not drawn from a part, so it cannot be drawn again")));
        };
        let spec = spec.unwrap_or_else(|| old.clone());
        let keeps = match (&old.shape, &spec.shape) {
            // The operation's feeds and speeds are those of its tool.
            (DrawShape::Spiral { tool: a, .. }, DrawShape::Spiral { tool: b, .. }) => a == b,
            (DrawShape::Outline { .. }, DrawShape::Outline { .. }) => true,
            _ => false,
        };
        if !keeps || old.model != spec.model {
            return Err(CommandError::Invalid(format!(
                "'{name}' stays a drawing of the same kind, part and tool - delete it and draw a new one for another"
            )));
        }
        let (next, bridged) = drawn_sketch(world, prev.setup.clone(), &spec)?;
        let ops = follow(world, name, (&prev, &old), (&next, &spec));
        Ok(RedrawOnPart { name: name.to_owned(), prev, next, ops, bridged })
    }

    /// What the user has to know of the drawing.
    #[must_use]
    pub fn note(&self) -> Option<String> {
        drawn::bridged_note(self.bridged)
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

/// The one line of a drawing; `None` when it has more.
fn only_chain(sketch: &Sketch) -> Option<ChainId> {
    let mut all = sketch.data.chains().all();
    let one = all.next()?;
    all.next().is_none().then(|| one.id())
}

/// The operations that change with the drawing.
fn follow(world: &World, name: &str, prev: (&Sketch, &DrawSpec), next: (&Sketch, &DrawSpec)) -> Vec<OpChange> {
    let (Some(from), Some(to)) = (only_chain(prev.0), only_chain(next.0)) else { return Vec::new() };
    let bottom = |spec: &DrawSpec| Height::of(HeightReference::TopOfStock, -spec.depth);
    let mut out = Vec::new();
    for (key, entity) in crate::setup::operation_order(world) {
        let Some(op) = model::stored_operation_of(world, &entity) else { continue };
        let mut changed = op.clone();
        let mut cuts_it = false;
        if let SrcRef::Selection(items) = &op.src {
            cuts_it = items.iter().any(|g| g.entity == name);
        }
        stores::for_each_pick_mut(&mut changed, |g| {
            if g.entity == name && g.feature == FeatureSel::SketchChain(from) {
                g.feature = FeatureSel::SketchChain(to);
            }
        });
        for row in changed.params.chain_overrides_mut().into_iter().flatten() {
            if row.entity == name && row.chain == from {
                row.chain = to;
            }
        }
        if cuts_it
            && let OpParams::Contour { bottom_z, .. } = &mut changed.params
            && *bottom_z == bottom(prev.1)
        {
            *bottom_z = bottom(next.1);
        }
        if changed != op {
            out.push(OpChange { key, prev: op, next: changed });
        }
    }
    out
}

impl Command for RedrawOnPart {
    fn apply(&self, world: &World) {
        self.write(world, true);
    }

    fn invert(&self, world: &World) {
        self.write(world, false);
    }
}

/// A clearing spiral and the 2D Contour that cuts it, as one undo step.
pub struct AddSpiralCut {
    profile: String,
    operation: String,
    note: Option<String>,
    batch: BatchCommand,
}

impl AddSpiralCut {
    /// `params` must be a 2D Contour's; its top goes to the top of the stock,
    /// its bottom to the spiral's depth. The tool is the spiral's. Nothing of it
    /// stays in the world or the history on a refusal.
    pub fn new(
        world: &World,
        spec: &DrawSpec,
        name: Option<&str>,
        operation: &str,
        mut params: OpParams,
        given: OpenFeeds,
    ) -> Result<Self, CommandError> {
        let DrawShape::Spiral { tool, .. } = &spec.shape else {
            return Err(CommandError::Invalid("only a clearing spiral comes with its cut".into()));
        };
        let OpParams::Contour { top_z, bottom_z, stock_to_leave, .. } = &mut params else {
            return Err(CommandError::Invalid("a spiral is cut by a 2D Contour; give 2D Contour parameters".into()));
        };
        *top_z = Height::of(HeightReference::TopOfStock, 0.0);
        *bottom_z = Height::of(HeightReference::TopOfStock, -spec.depth);
        // The spiral itself keeps off the wall: the tool's centre rides it.
        *stock_to_leave = 0.0;
        if !crate::row_names::is_free(world, operation) {
            return Err(CommandError::NameConflict(operation.to_owned()));
        }
        let profile = DrawOnPart::new(world, None, spec, name)?;
        let (name, note) = (profile.name().to_owned(), profile.note());
        let chain = only_chain(&profile.sketch).ok_or_else(|| CommandError::Invalid("the spiral is not one line".into()))?;
        let src = SrcRef::Selection(vec![GeoSel { entity: name.clone(), feature: FeatureSel::SketchChain(chain) }]);
        profile.apply(world);
        let op = CreateOperation::new(world, operation, tool, src, params);
        profile.invert(world);
        let op = WithOpenFeeds::new(op?, operation, OpenFeeds::BOTH.without(given));
        let batch = BatchCommand::new(format!("Clear around {}", spec.model), vec![Box::new(profile), Box::new(op)]);
        Ok(AddSpiralCut { profile: name, operation: operation.to_owned(), note, batch })
    }

    /// The profile's name.
    #[must_use]
    pub fn profile(&self) -> &str {
        &self.profile
    }

    /// The operation's name.
    #[must_use]
    pub fn operation(&self) -> &str {
        &self.operation
    }

    /// What the user has to know of the drawing.
    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }
}

impl Command for AddSpiralCut {
    fn apply(&self, world: &World) {
        self.batch.apply(world);
    }

    fn invert(&self, world: &World) {
        self.batch.invert(world);
    }
}
