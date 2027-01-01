//! The project window owns the toolbar and the shared document. The dock
//! keeps its own selection, inspector, pins, gizmos and camera.
use super::{Editor, HostRequests, Surface, Value};
use genos_scene::{saved::Overrides, Scene};

impl Editor {
    /// Build a workspace whose host supplies the toolbar and history.
    #[must_use]
    pub fn embedded() -> Self {
        let mut editor = Self::workspace();
        editor.workspace.host = Some(HostRequests::default());
        editor
    }

    /// Display RGB for background, surface, hover, line, text, muted, accent and on-accent.
    #[must_use]
    pub fn workspace_theme(&self) -> [[f32; 3]; 8] {
        self.custom.layout.theme
    }

    /// Open Find from the host toolbar.
    ///
    /// # Errors
    /// An unfinished preview blocks the change of panel.
    pub fn show_find(&mut self) -> Result<(), String> {
        self.show_surface("find")
    }

    /// Open Cells from the host toolbar.
    ///
    /// # Errors
    /// An unfinished preview blocks the change of panel.
    pub fn show_cells(&mut self) -> Result<(), String> {
        self.show_surface("cells")
    }

    /// Consume a request to open the host's Settings panel.
    pub fn take_settings(&mut self) -> bool {
        self.workspace
            .host
            .as_mut()
            .is_some_and(|h| std::mem::take(&mut h.settings))
    }

    /// Consume a history action for the host to apply to the shared document.
    pub fn take_history(&mut self) -> Option<&'static str> {
        self.workspace.host.as_mut()?.history.take()
    }

    /// Return the current workspace and inspector without polling the Ask queue.
    #[must_use]
    pub fn workspace_context(&self) -> Value {
        let mut state = self.workspace_json();
        if let Value::Object(fields) = &mut state {
            fields.push(("fields".into(), genos_json::array(self.field_json())));
            fields.push(("bill".into(), genos_json::array(self.bill_json())));
        }
        state
    }

    /// A drag owns the next pointer motion and release, even outside its panel.
    #[must_use]
    pub fn pointer_captured(&self) -> bool {
        let w = &self.workspace;
        self.dragging_picture()
            || w.pin_drag.is_some()
            || w.slider.is_some()
            || w.component_drag.is_some()
            || w.submenu
                .as_ref()
                .and_then(|m| m.palette)
                .is_some_and(|p| p.drag.is_some())
    }

    /// The host must defer a worker swap until this gesture or edit ends.
    #[must_use]
    pub fn interacting(&self) -> bool {
        self.pointer_captured() || self.workspace.drafting() || self.previewing()
    }

    /// Return true when Escape belongs to the workspace.
    #[must_use]
    pub fn handles_escape(&self) -> bool {
        self.interacting()
            || self.ask_open()
            || self.selection.is_some()
            || self.assets.selected_path().is_some()
            || self.workspace.surface != Surface::Scene
            || self.workspace.submenu.is_some()
            || self.viewer.is_some()
            || self.mesh_load.status().is_some()
    }

    /// Cancel a pointer gesture on focus loss or Escape. Completed edits stay.
    ///
    /// # Errors
    /// A preview can no longer restore the object's previous field values.
    pub fn cancel_interaction(&mut self) -> Result<(), String> {
        self.cancel_picture_drag();
        self.workspace.pin_drag = None;
        self.workspace.component_drag = None;
        self.dismiss_submenu()?;
        if self.workspace.slider.take().is_some() && self.previewing() {
            self.leave_tool()?;
        }
        Ok(())
    }

    /// Refresh the same document from its owner. Handles must retain their
    /// identity. Use [`Self::open_scene_with_overrides`] for a different document.
    pub fn sync_scene(&mut self, scene: Scene, overrides: &Overrides) {
        self.names.clear();
        self.names.extend(
            overrides
                .instance_names(&scene)
                .map(|(h, name)| ((h.index(), h.generation()), name.to_owned())),
        );
        let old = self.selection;
        self.adopt_scene(scene);
        if old.is_some() && self.selection.is_none() {
            self.workspace.reset_selection();
        }
        self.undo.clear();
        self.redo.clear();
        self.live.edits = Overrides::default();
    }
}
