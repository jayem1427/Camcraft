//! The setup page's rotary angle: this setup holds the part as the setup
//! before it clamps it, with the machine's rotary at an angle
//! (`setup_index`). Shown only where a machine with one rotary that turns
//! the part gives the setup something to share. Each change queues one
//! undoable `SetSetupIndex`; nothing here writes the world.
//!
//! Provenance: our own UI; no vendor material consulted.

use camcraft_app::setup_index;
use egui::Ui;

use super::fields::numeric;
use crate::state::{CommandKind, State};

/// Turns the rotary to the typed angle.
pub(crate) const TURN: &str = "Turn";
/// States no angle any more.
pub(crate) const CLEAR: &str = "Clear angle";

/// The accessible name of the angle field.
pub(crate) fn field_name(rotary: &str) -> String {
    format!("Rotary angle {rotary}")
}

/// The row of setup `name`. `true`: the setup states an angle, and that
/// angle says how the part sits.
pub(super) fn row(ui: &mut Ui, state: &mut State, name: &str) -> bool {
    let held = setup_index::of(&state.world, Some(name));
    let (base, rotary) = match (&held, setup_index::offer(&state.world, name)) {
        (_, Some(offer)) => offer,
        // The machine changed under the angle: it can still be cleared.
        (Some(t), None) => (setup_index::clamping(&state.world, name), t.rotary.clone()),
        (None, None) => return false,
    };
    let id = ui.scope_id().with(("setup_index_draft", name));
    let stated = held.as_ref().map_or(0.0, |t| t.angle_deg);
    // The draft goes with the stated angle it started from: an undo or
    // another door that moves the angle starts it again.
    let (from, mut draft) = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || (stated, stated)));
    if from != stated {
        draft = stated;
    }
    let mut queued = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(format!("    Clamped as {base}, {rotary} at")).on_hover_text(format!(
            "The rotary turns the part from how {base} holds it, and the operator does not touch it: the program \
             turns {rotary} to this angle and does not stop. Type the angle that the control reads. The WCS origin \
             is on the rotary's line, and it is the one of {base}."
        ));
        let r = numeric::add(ui, &mut draft, -36_000.0..=36_000.0, numeric::Field { suffix: "\u{b0}", ..numeric::Field::new(1.0) });
        let _ = super::fields::named(r, &field_name(&rotary));
        if ui.button(TURN).clicked() {
            queued = Some(Some((base.clone(), rotary.clone(), draft)));
        }
        if held.is_some() && ui.button(CLEAR).on_hover_text("The part stays as it is turned, and the program stops for a hand again.").clicked() {
            queued = Some(None);
        }
    });
    ui.data_mut(|d| d.insert_temp(id, (stated, draft)));
    if let Some(turn) = queued {
        state.pending.push_back(CommandKind::SetupIndex { setup: name.to_owned(), turn });
    }
    held.is_some()
}
