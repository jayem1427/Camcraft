//! `DrillAngles`: give a hole-making operation its other angles, bring them
//! up to date, or take them out - one undo step.
//!
//! Provenance: our own design (`crate::hole_angles`); the staged batch of
//! `operation::hole_groups`. No vendor implementation inspected.
//!
//! ## The laws this command keeps
//!
//! - **Built from the commands that the user has.** It makes a setup with
//!   its datum from the one that clamps the part, states its angle, and makes
//!   an operation in it, so each door judges each step.
//! - **All or nothing.** A step that is refused puts the document back.
//! - **Run again, it keeps what still fits.** A line whose holes are the same
//!   is not touched, so its path stays.
//! - **No hole is in two lists.** A hole that goes to a line leaves the first
//!   operation in the same step.
//! - **Setups stay.** Other operations can use them.

use flecs_ecs::prelude::World;

use crate::commands::{
    ActivateSetup, BatchCommand, Command, CommandError, CreateOperation, CreateSetup, DeleteOperation, EditOperationParams, RenameOperation, SetSetupIndex,
};
use crate::hole_angles::{self, Plan, Turn};
use crate::operation::OpParams;
use crate::schema::OperationMeta;
use crate::{model, setup, setup_index};

/// The lines of one operation.
pub struct DrillAngles {
    batch: BatchCommand,
    plan: Option<Plan>,
}

/// Ties a new operation to the first one.
struct Tie {
    name: String,
    prev: OperationMeta,
    next: OperationMeta,
}

impl Tie {
    fn write(&self, world: &World, meta: &OperationMeta) {
        if let Some(e) = model::find_by_name(world, &self.name) {
            e.entity_view(world).set(meta.clone());
        }
    }
}

impl Command for Tie {
    fn apply(&self, world: &World) {
        self.write(world, &self.next);
    }

    fn invert(&self, world: &World) {
        self.write(world, &self.prev);
    }
}

/// The steps that already stand in the world.
struct Staged<'a> {
    world: &'a World,
    steps: Vec<Box<dyn Command>>,
}

impl Staged<'_> {
    fn run(&mut self, c: impl Command + 'static) {
        c.apply(self.world);
        self.steps.push(Box::new(c));
    }

    fn back(&self) {
        self.steps.iter().rev().for_each(|c| c.invert(self.world));
    }
}

impl DrillAngles {
    /// Drill the holes of the other angles with the operation `name`.
    pub fn new(world: &World, name: &str) -> Result<Self, CommandError> {
        let plan = hole_angles::plan(world, name).map_err(CommandError::Invalid)?;
        if plan.turns.is_empty() && hole_angles::lines_of(world, name).is_empty() {
            return Err(CommandError::Invalid(format!("no other angle has a hole of the diameters of '{name}' to drill{}", why(&plan))));
        }
        let steps = staged(world, |s| {
            give_up(s, name, &plan)?;
            let mut left = hole_angles::lines_of(world, name);
            for turn in &plan.turns {
                let at = setup_of(s, &plan.base, turn)?;
                let held = left.iter().position(|(_, e)| model::operation_of(world, e).and_then(|o| o.setup).as_deref() == Some(&at));
                match held.map(|i| left.remove(i)) {
                    Some((line, e)) => keep(s, &line, &e, turn)?,
                    None => add(s, name, &at, turn)?,
                }
            }
            for (line, _) in &left {
                s.run(DeleteOperation::new(world, line)?);
            }
            Ok(())
        })?;
        if steps.is_empty() {
            return Err(CommandError::Invalid(format!("'{name}' already drills each angle{}", why(&plan))));
        }
        Ok(Self { batch: BatchCommand::new("Drill other angles", steps), plan: Some(plan) })
    }

    /// Take the lines of `name` out. The setups stay.
    pub fn clear(world: &World, name: &str) -> Result<Self, CommandError> {
        let lines = hole_angles::lines_of(world, name);
        if lines.is_empty() {
            return Err(CommandError::Invalid(format!("'{name}' drills no other angle")));
        }
        let steps = staged(world, |s| {
            for (line, _) in &lines {
                s.run(DeleteOperation::new(world, line)?);
            }
            Ok(())
        })?;
        Ok(Self { batch: BatchCommand::new("Take out other angles", steps), plan: None })
    }

    /// What the lines drill; `None`: taken out.
    #[must_use]
    pub fn plan(&self) -> Option<&Plan> {
        self.plan.as_ref()
    }
}

/// Runs `build` on the world, puts the world back, and gives the steps.
fn staged<'a>(world: &'a World, build: impl FnOnce(&mut Staged<'a>) -> Result<(), CommandError>) -> Result<Vec<Box<dyn Command>>, CommandError> {
    let active = setup::active(world);
    let mut s = Staged { world, steps: Vec::new() };
    let mut done = build(&mut s);
    // A new setup is the active one: the user stays where they are.
    if done.is_ok() && setup::active(world) != active {
        done = ActivateSetup::new(world, active.as_deref()).map(|c| s.run(c));
    }
    s.back();
    done.map(|()| s.steps)
}

/// The setup that holds the part at the angle of `turn`, made when there is
/// none.
fn setup_of(s: &mut Staged<'_>, base: &str, turn: &Turn) -> Result<String, CommandError> {
    if turn.at.angle_deg == 0.0 {
        return Ok(base.to_owned());
    }
    let world = s.world;
    // A270 holds the part as A-90 does: a setup that the rotary reaches and
    // that stands at either word is the one. The same word comes first.
    let machine = crate::setup_mount::machine_of(world, Some(base)).1;
    let off = |n: &String| {
        let t = setup_index::of(world, Some(n)).filter(|t| t.rotary.eq_ignore_ascii_case(&turn.at.rotary))?;
        let reached = machine.as_ref().is_some_and(|m| setup_index::rotation(m, &t).is_ok());
        let turns = (t.angle_deg - turn.at.angle_deg) / 360.0;
        let same = (turns - turns.round()).abs() * 360.0 < 0.5 * setup_index::ANGLE_STEP_DEG;
        (same && reached && setup_index::clamping(world, n) == base).then_some(turns.round().abs())
    };
    let stands = setup::names(world).into_iter().filter_map(|n| off(&n).map(|d| (d, n)));
    if let Some((_, n)) = stands.min_by(|a, b| a.0.total_cmp(&b.0)) {
        return Ok(n);
    }
    s.run(CreateSetup::new(world, None, Some(base))?);
    let name = setup::active(world).ok_or_else(|| CommandError::Invalid("the new setup is not active".into()))?;
    s.run(SetSetupIndex::new(world, &name, base, &turn.at.rotary, turn.at.angle_deg)?);
    Ok(name)
}

/// The words of `plan` after a refusal.
fn why(plan: &Plan) -> String {
    let said = plan.said();
    if said.is_empty() { said } else { format!(" ({said})") }
}

/// The holes that a line has now leave the list of the first operation.
fn give_up(s: &mut Staged<'_>, name: &str, plan: &Plan) -> Result<(), CommandError> {
    if plan.moved.is_empty() {
        return Ok(());
    }
    let op = model::find_by_name(s.world, name).and_then(|e| model::stored_operation_of(s.world, &e));
    let Some(mut op) = op else { return Ok(()) };
    if let OpParams::Drill { holes, .. } | OpParams::Bore { holes, .. } | OpParams::Thread { holes, .. } = &mut op.params {
        holes.retain(|h| !plan.moved.contains(h));
    }
    s.run(EditOperationParams::new(s.world, name, op.params)?);
    Ok(())
}

/// A line that stands: its holes, if the part changed them.
fn keep(s: &mut Staged<'_>, line: &str, entity: &flecs_ecs::prelude::Entity, turn: &Turn) -> Result<(), CommandError> {
    let Some(op) = model::stored_operation_of(s.world, entity) else { return Ok(()) };
    if hole_angles::holes(&op.params) != Some(&turn.holes) {
        s.run(EditOperationParams::new(s.world, line, hole_angles::with_holes(op.params, turn.holes.clone()))?);
    }
    Ok(())
}

/// A new line of `first` in the setup `at`.
fn add(s: &mut Staged<'_>, first: &str, at: &str, turn: &Turn) -> Result<(), CommandError> {
    let world = s.world;
    let entity = model::find_by_name(world, first).ok_or_else(|| CommandError::NotFound(first.to_owned()))?;
    let op = model::stored_operation_of(world, &entity).ok_or_else(|| CommandError::Invalid(format!("'{first}' is not an operation")))?;
    let deg = setup_index::of(world, Some(at)).map_or(turn.at.angle_deg, |t| t.angle_deg);
    let label = format!("{} at {}{deg}", model::operation_label(world, first, &entity), turn.at.rotary);
    let name = crate::operation::free_name(world, op.params.kind().info().label).ok_or_else(|| CommandError::Invalid("no free operation name".into()))?;
    let params = hole_angles::with_holes(op.params, turn.holes.clone());
    s.run(CreateOperation::for_setup(world, Some(at), &name, &op.tool, op.src, params)?);
    s.run(RenameOperation::new(world, &name, &label)?);
    let made = model::find_by_name(world, &name).ok_or_else(|| CommandError::NotFound(name.clone()))?;
    let prev = model::operation_meta_of(world, &made);
    let next = OperationMeta { angle_of: Some(first.to_owned()), ..prev.clone() };
    s.run(Tie { name, prev, next });
    Ok(())
}

impl Command for DrillAngles {
    fn apply(&self, world: &World) {
        self.batch.apply(world);
    }

    fn invert(&self, world: &World) {
        self.batch.invert(world);
    }
}
