//! The Geometry tab's other angles of a hole operation: on a mill with a
//! rotary under the part, one button drills the same holes at each angle that
//! the rotary reaches (`hole_angles`). A line of another angle says whose
//! settings it has. Each click queues one undoable `DrillAngles`; nothing
//! here writes the world.
//!
//! Provenance: our own UI; no vendor material consulted.

use camcraft_app::{hole_angles, model};
use egui::Ui;

use super::fields::{button, field, hint};
use super::op_tabs::SEC_GEO;
use crate::state::{CommandKind, State};

pub(crate) const DRILL: &str = "Drill other angles";
pub(crate) const AGAIN: &str = "Find other angles again";
pub(crate) const TAKE_OUT: &str = "Take out other angles";

/// The rows of the operation `name`, on its Geometry tab.
pub(super) fn row(ui: &mut Ui, state: &mut State, tab: usize, name: &str) {
    if tab != SEC_GEO || hole_angles::holes(&state.op_ui.params).is_none() {
        return;
    }
    let Some(entity) = model::find_by_name(&state.world, name) else { return };
    if let Some((first, e)) = hole_angles::leader_of(&state.world, &entity) {
        let first = model::operation_label(&state.world, &first, &e);
        hint(ui, &format!("One of the other angles of {first}. The tool and the settings are those of {first}: change them there."));
        return;
    }
    let Some(op) = model::stored_operation_of(&state.world, &entity) else { return };
    let Some(rotary) = hole_angles::rotary_for(&state.world, &op) else { return };
    let also = hole_angles::describe(&state.world, name);
    field(ui, "Other angles");
    let mut clicked = None;
    if also.is_empty() {
        hint(ui, &format!("{rotary} can turn holes of the same diameter up to the tool"));
        if button(ui, DRILL).clicked() {
            clicked = Some(false);
        }
    } else {
        hint(ui, &format!("Also drills {also}"));
        ui.horizontal_wrapped(|ui| {
            if button(ui, AGAIN).clicked() {
                clicked = Some(false);
            }
            if button(ui, TAKE_OUT).clicked() {
                clicked = Some(true);
            }
        });
    }
    if let Some(clear) = clicked {
        state.pending.push_back(CommandKind::DrillAngles { name: name.to_owned(), clear });
    }
}
