//! The sketch chooser window (`state.sketch_chooser`): one tick per sketch of
//! the SolidCraft design, with a note on each one that cannot be linked or
//! cannot be cut in this setup. Link answers through the command queue;
//! Cancel, Escape or the close button links nothing.
//!
//! Provenance: our own layout over the kit's `Confirm` (`kit_prompt`), after
//! the DXF units prompt; no vendor material consulted.

use egui::Id;
use solidcraft_ui_kit::{Action, Tone};

use super::kit_prompt::{self, Labels, Prompt};
use crate::state::{CommandKind, State};

pub(crate) const TITLE: &str = "SolidCraft sketches";
const LINK: &str = "Link sketches";

pub(crate) fn window(ctx: &egui::Context, state: &mut State) {
    let keys = kit_prompt::takes_keys(state, Prompt::SketchChooser);
    let Some(chooser) = state.sketch_chooser.as_mut() else { return };
    let labels = Labels { ok: LINK, left: None, cancel: "Cancel" };
    let answer = kit_prompt::ask(ctx, Id::unique("sketch-chooser"), ("help", TITLE, Tone::Info), &labels, keys, |ui| {
        let place = chooser.setup.as_ref().map_or_else(String::new, |s| format!(" for setup {s}"));
        kit_prompt::message(ui, format!("Choose the sketches of {} to use{place}. They lie on the part and follow the design when you save it in SolidCraft.", chooser.model));
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for row in &mut chooser.rows {
                ui.add_enabled(row.feature.is_some(), egui::Checkbox::new(&mut row.on, row.name.as_str()));
                if let Some(note) = &row.note {
                    ui.indent(("sketch-note", row.name.as_str()), |ui| kit_prompt::message(ui, note.as_str()));
                }
            }
        });
    });
    if let Some(action) = answer {
        state.pending.push_back(CommandKind::ResolveSketchChooser(action == Action::Ok));
    }
}
