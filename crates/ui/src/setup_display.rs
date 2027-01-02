//! Which setups the viewport draws (#1494): the active setup always, any
//! other setup only while the user has turned its browser eye on. Display
//! only - like the other browser eyes it is view state (not undoable, not
//! saved) and never reaches posting, simulation or collision checks: a
//! setup's operations, fixtures and work offset keep cutting and being
//! judged whether or not they are drawn.
//! Provenance: our own view-state design (issue #1494); no vendor material.

use camcraft_app::{fixture, model, setup};

use crate::state::State;

impl State {
    /// Is `name` drawn: the active setup always, another only when its eye
    /// is on. A document without setups has nothing to hide.
    #[must_use]
    pub(crate) fn setup_displayed(&self, name: &str) -> bool {
        setup::active(&self.world).as_deref() == Some(name) || self.shown_setups.iter().any(|n| n == name)
    }

    /// Flip another setup's eye. The active setup is always drawn, so its
    /// eye changes nothing.
    pub(crate) fn toggle_setup_display(&mut self, name: &str) {
        if setup::active(&self.world).as_deref() != Some(name) {
            Self::toggle_visibility(&mut self.shown_setups, name);
        }
    }

    /// The setups not drawn right now (empty without setups).
    fn undisplayed_setups(&self) -> Vec<String> {
        let active = setup::active(&self.world);
        setup::names(&self.world).into_iter().filter(|n| active.as_ref() != Some(n) && !self.shown_setups.contains(n)).collect()
    }

    /// Does this operation's path stay undrawn because its setup is?
    #[must_use]
    pub(crate) fn op_hidden_by_setup(&self, name: &str) -> bool {
        let off = self.undisplayed_setups();
        if off.is_empty() {
            return false;
        }
        let Some(entity) = model::find_by_name(&self.world, name) else {
            return false;
        };
        let Some(op) = model::operation_of(&self.world, &entity) else {
            return false;
        };
        setup::effective(&self.world, op.setup.as_deref()).is_some_and(|s| off.contains(&s))
    }

    /// Draw the path of `name`: a button that points at one of its moves
    /// (Issues, "Show move") must not look into an empty view. Its own eye and
    /// the eye of its setup are turned on; both are view state.
    pub(crate) fn reveal_path(&mut self, name: &str) {
        self.hidden_paths.retain(|h| h != name);
        if self.op_hidden_by_setup(name) {
            let setup = model::find_by_name(&self.world, name)
                .and_then(|e| model::operation_of(&self.world, &e))
                .and_then(|op| setup::effective(&self.world, op.setup.as_deref()));
            if let Some(s) = setup {
                self.toggle_setup_display(&s);
            }
        }
    }

    /// The work offsets whose gizmo stays undrawn because their setup is:
    /// read once for all gizmos of a frame, not once for each.
    #[must_use]
    pub(crate) fn wcs_hidden_by_setup(&self) -> std::collections::HashSet<String> {
        self.undisplayed_setups().iter().map(|s| setup::wcs_entity_name(&self.world, Some(s))).collect()
    }

    /// Does this fixture stay undrawn (and unpickable) because its setup is?
    /// The same bodies as [`fixture::tagged`] of the setups not drawn, read
    /// from the one body: the draw asks for each part in each frame.
    #[must_use]
    pub(crate) fn fixture_hidden_by_setup(&self, name: &str) -> bool {
        let Some(entity) = model::find_by_name(&self.world, name) else {
            return false;
        };
        let Some(def) = fixture::def_of(&self.world, &entity) else {
            return false;
        };
        model::is_model(&self.world, &entity)
            && setup::effective(&self.world, def.setup.as_deref())
                .is_some_and(|s| !self.setup_displayed(&s) && setup::exists(&self.world, &s))
    }
}
