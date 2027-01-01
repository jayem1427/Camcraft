//! The sketch chooser: after a SolidCraft design (`.sc`) is imported, and
//! from "Link sketches…" on its Browser row, it lists the sketches of the
//! design, and links the ticked ones to the setup that was active when it
//! opened - one undoable `LinkSketches`.
//!
//! Provenance: our own UI state over this repo's `part_sketch` and
//! `LinkSketches`; no vendor material consulted.

use std::sync::Arc;

use camcraft_app::commands::LinkSketches;
use camcraft_app::geometry::design_sketches::{DesignSketch, DesignSketches};
use camcraft_app::{part_sketch, setup};

use super::{ErrorScope, State};

/// The open chooser.
#[derive(Clone, Debug)]
pub struct SketchChooser {
    pub model: String,
    /// The setup that gets the sketches: the active one when it opened.
    pub setup: Option<String>,
    pub rows: Vec<SketchChoice>,
    design: Arc<DesignSketches>,
}

/// One sketch of the design.
#[derive(Clone, Debug)]
pub struct SketchChoice {
    pub name: String,
    /// The timeline id; `None` on a sketch that cannot be linked.
    pub feature: Option<u64>,
    /// What the user should know before the tick: why it cannot be linked, or
    /// that nothing can cut it in this setup.
    pub note: Option<String>,
    pub on: bool,
}

impl State {
    /// Open the chooser for `model`. `asked` says the user asked for it: then
    /// a design that cannot be read, or that has no sketches, says so; after
    /// an import it just does not open.
    pub(crate) fn open_sketch_chooser(&mut self, model: &str, asked: bool) {
        let design = match part_sketch::read(&self.world, model, self.project_path.as_deref()) {
            Ok(design) => design,
            Err(why) => {
                if asked {
                    self.refuse(ErrorScope::Setup, format!("sketches not read: {why}"));
                }
                return;
            }
        };
        if design.sketches.is_empty() && (!asked || design.unusable.is_empty()) {
            if asked {
                *self.status = format!("the SolidCraft design of {model} has no sketches");
            }
            return;
        }
        let setup = setup::active(&self.world);
        let mut rows: Vec<SketchChoice> =
            design.sketches.iter().map(|s| self.sketch_choice(model, setup.as_deref(), s)).collect();
        rows.extend(design.unusable.iter().map(|s| SketchChoice {
            name: s.name.clone(),
            feature: None,
            note: Some(format!("cannot be used: {}", s.why)),
            on: false,
        }));
        self.sketch_chooser = Some(SketchChooser { model: model.to_owned(), setup, rows, design: Arc::new(design) });
    }

    fn sketch_choice(&self, model: &str, setup: Option<&str>, from: &DesignSketch) -> SketchChoice {
        let home = setup::effective(&self.world, setup);
        let linked = part_sketch::of_model(&self.world, model).into_iter().any(|(_, s)| {
            s.part.as_deref().is_some_and(|p| p.feature == from.feature)
                && setup::effective(&self.world, s.setup.as_deref()) == home
        });
        let probe = part_sketch::linked(model, setup.map(str::to_owned), from);
        let (feature, note) = match probe {
            _ if linked => (None, Some("in this setup already".to_owned())),
            None => (None, Some("cannot be used: its plane is not valid".to_owned())),
            Some(s) => (
                Some(from.feature),
                part_sketch::problem(&self.world, &from.name, &s)
                    .map(|_| "not square to the tool in this setup: drawn, but not cut".to_owned()),
            ),
        };
        SketchChoice { name: from.name.clone(), feature, note, on: false }
    }

    /// The chooser's answer: link the ticked sketches, or (`false`) none.
    pub(super) fn resolve_sketch_chooser(&mut self, link: bool) {
        let Some(chooser) = self.sketch_chooser.take() else { return };
        let features: Vec<u64> = chooser.rows.iter().filter(|r| r.on).filter_map(|r| r.feature).collect();
        if !link || features.is_empty() {
            return;
        }
        match LinkSketches::new(&self.world, &chooser.model, chooser.setup.as_deref(), &chooser.design, &features) {
            Ok(cmd) => {
                let names = cmd.names().collect::<Vec<_>>().join(", ");
                self.history.execute(&self.world, cmd);
                self.doc_version += 1;
                *self.status = format!("linked {names} from the SolidCraft design of {}", chooser.model);
            }
            Err(err) => self.refuse(ErrorScope::Setup, format!("sketches not linked: {err}")),
        }
    }
}
