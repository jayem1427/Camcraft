//! The Stock page's "Draw from the part" group: a clearing spiral round a part
//! or its outline, from numbers, and the same numbers on the row of a profile
//! that was drawn so. The fields hold drafts; each button queues one undoable
//! command.
//!
//! Provenance: our own form over `camcraft_app::drawn` and the shared property
//! rows. No vendor material consulted.

use egui::Ui;

use camcraft_app::drawn::{self, DrawShape, DrawSpec};
use camcraft_app::model;
use camcraft_app::schema::{Drawn, Sketch};
use camcraft_app::units::Unit;

use crate::state::{CommandKind, State};

use super::fields::{combo, combo_owned, num_valid, numeric};
use super::layout::{button_enabled, note, prop_row};

pub(super) const GROUP: &str = "Draw from the part";
const SHAPES: [&str; 2] = ["Clearing spiral", "Part outline"];
const DIRECTIONS: [&str; 2] = ["Climb", "Conventional"];
/// The stepover of a new spiral, as a share of the tool's diameter.
const STEPOVER: f64 = 0.1;

#[derive(Clone)]
struct Draft {
    shape: usize,
    part: String,
    tool: String,
    depth: f64,
    /// `None`: [`STEPOVER`] of the chosen tool.
    stepover: Option<f64>,
    leave: f64,
    conventional: bool,
    distance: f64,
}

impl Default for Draft {
    fn default() -> Self {
        Draft { shape: 0, part: String::new(), tool: String::new(), depth: 10.0, stepover: None, leave: 0.25, conventional: false, distance: 0.0 }
    }
}

fn pick(ui: &mut Ui, label: &str, id: &str, names: &[String], chosen: &mut String) {
    let mut index = names.iter().position(|n| n == chosen).unwrap_or(0);
    prop_row(ui, label, |ui| ui.add_enabled_ui(!names.is_empty(), |ui| combo_owned(ui, id, &mut index, names)));
    *chosen = names.get(index).cloned().unwrap_or_default();
}

/// The numbers of a spec; false while one of them is refused.
fn numbers(ui: &mut Ui, units: Unit, spec: &mut DrawSpec) -> bool {
    let mut valid = true;
    let mut length = |ui: &mut Ui, label: &str, value: &mut f64| {
        valid &= prop_row(ui, label, |ui| num_valid(ui, units, value));
    };
    length(ui, "Depth below top", &mut spec.depth);
    match &mut spec.shape {
        DrawShape::Spiral { stepover, leave, climb, .. } => {
            length(ui, "Stepover", stepover);
            length(ui, "Stock to leave", leave);
            let mut way = usize::from(!*climb);
            prop_row(ui, "Cut direction", |ui| combo(ui, "draw_direction", &mut way, &DIRECTIONS));
            *climb = way == 0;
        }
        DrawShape::Outline { distance } => length(ui, "Distance from the part", distance),
    }
    valid
}

pub(super) fn group_body(ui: &mut Ui, state: &mut State) {
    let _span = crate::frame_cost::span("ui/properties.stock.draw_on_part");
    ui.push_id(("stock_draw_on_part", state.history.identity()), |ui| {
        let id = ui.make_persistent_id("draft");
        let mut draft = ui.data(|data| data.get_temp::<Draft>(id)).unwrap_or_default();
        prop_row(ui, "Shape to draw", |ui| combo(ui, "draw_shape", &mut draft.shape, &SHAPES));
        let parts: Vec<String> = model::model_entities(&state.world)
            .into_iter()
            .filter(|(_, e)| !model::is_fixture(&state.world, e))
            .map(|(name, _)| name)
            .collect();
        pick(ui, "Part", "draw_part", &parts, &mut draft.part);
        let spiral = draft.shape == 0;
        let mut shown = draft.distance;
        if spiral {
            pick(ui, "Spiral tool", "draw_tool", &state.tool_names(), &mut draft.tool);
            let diameter = model::find_by_name(&state.world, &draft.tool).and_then(|e| model::tool_of(&state.world, &e)).map_or(0.0, |t| t.diameter);
            shown = draft.stepover.unwrap_or(diameter * STEPOVER);
        }
        let shape = if spiral {
            DrawShape::Spiral { tool: draft.tool.clone(), stepover: shown, leave: draft.leave, climb: !draft.conventional }
        } else {
            DrawShape::Outline { distance: shown }
        };
        let mut spec = DrawSpec { model: draft.part.clone(), depth: draft.depth, shape };
        let valid = numbers(ui, state.units(), &mut spec);
        draft.depth = spec.depth;
        match spec.shape {
            DrawShape::Spiral { stepover, leave, climb, .. } => {
                if stepover != shown {
                    draft.stepover = Some(stepover);
                }
                draft.leave = leave;
                draft.conventional = !climb;
            }
            DrawShape::Outline { distance } => draft.distance = distance,
        }
        let help = if parts.is_empty() {
            "Import a part first"
        } else if spiral && draft.tool.is_empty() {
            "Add a document tool on the Tools page first"
        } else {
            "Correct the highlighted numbers first"
        };
        let ready = valid && !parts.is_empty() && !(spiral && draft.tool.is_empty());
        ui.horizontal_wrapped(|ui| {
            if spiral
                && button_enabled(ui, ready, "Add spiral and its cut")
                    .on_hover_text("Draw the spiral on the stock top and add a 2D Contour that cuts it, down to the depth")
                    .on_disabled_hover_text(help)
                    .clicked()
            {
                state.pending.push_back(CommandKind::DrawOnPart { spec: spec.clone(), cut: true });
            }
            if button_enabled(ui, ready, "Draw only")
                .on_hover_text("Draw it as a profile on the stock top, for an operation or a boundary of your own")
                .on_disabled_hover_text(help)
                .clicked()
            {
                state.pending.push_back(CommandKind::DrawOnPart { spec, cut: false });
            }
        });
        ui.data_mut(|data| data.insert_temp(id, draft));
    });
}

/// What a profile was drawn from, if that changed since, its numbers, and
/// "Draw again".
pub(super) fn drawn_fields(ui: &mut Ui, state: &mut State, name: &str, entity_id: u64, profile: &Sketch, drawn: &Drawn) {
    let from = match &drawn.spec.shape {
        DrawShape::Spiral { tool, .. } => format!("Drawn from {} for the tool {tool}.", drawn.spec.model),
        DrawShape::Outline { .. } => format!("Drawn from {}.", drawn.spec.model),
    };
    note(ui, from);
    let problem = drawn::problem(&state.world, name, profile);
    for warning in problem.iter().cloned().chain(drawn::note(drawn)) {
        ui.colored_label(super::colorvision::text_inks(ui, &state.session_prefs).warn, warning);
    }
    ui.push_id(("stock_drawn", state.history.identity(), entity_id, name), |ui| {
        let id = ui.make_persistent_id("draft");
        // An edit, Undo or Redo can change what the row is based on.
        let mut draft = ui
            .data(|data| data.get_temp::<(DrawSpec, DrawSpec)>(id))
            .filter(|(original, _)| *original == drawn.spec)
            .map_or_else(|| drawn.spec.clone(), |(_, draft)| draft);
        let valid = numbers(ui, state.units(), &mut draft);
        let changed = draft != drawn.spec;
        if button_enabled(ui, valid && (changed || problem.is_some() || numeric::editing(ui)), "Draw again")
            .on_hover_text("Draw it from the part, the stock and the tool as they are now; the operations on it follow")
            .clicked()
            && (changed || problem.is_some())
        {
            state.pending.push_back(CommandKind::RedrawOnPart { name: name.to_owned(), spec: draft.clone() });
        }
        ui.data_mut(|data| {
            if changed {
                data.insert_temp(id, (drawn.spec.clone(), draft));
            } else {
                data.remove::<(DrawSpec, DrawSpec)>(id);
            }
        });
    });
}
