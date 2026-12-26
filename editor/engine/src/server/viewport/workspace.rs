//! The existing editor dock owns interaction and layout. The MCP document is
//! authoritative. Never save the dock's private scene directly to a file.
pub(super) mod bindings;
use super::{
    drag::{edit_and_save, revision},
    preferences::Preferences,
};
use crate::{project::Project, wire};
use genos_editor_dock::{input, Editor, EditorInput};
use genos_input::{InputCode as Key, InputSystem};
use genos_mcp::{
    json::{object, string, Value},
    ProjectPicture, ProjectSession,
};
use genos_render::{Renderer, ScreenLine, ScreenRect};
use genos_scene::{Camera, Vec3};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub(super) struct Workspace {
    pub editor: Editor,
    path: PathBuf,
    revision: u64,
    started: Instant,
    ids: std::sync::Arc<[u64]>,
    pub suppress_until_release: bool,
    system: Option<PathBuf>,
}

impl Workspace {
    // Return the queue to the worker even if the document or renderer failed.
    pub fn with_inbox<T>(
        &mut self,
        inbox: &mut genos_editor_dock::AskInbox,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        self.editor.swap_inbox(inbox);
        let result = run(self);
        self.editor.swap_inbox(inbox);
        result
    }

    pub fn new(root: &Path, system: Option<PathBuf>, prefs: &Preferences) -> Self {
        let mut editor = Editor::embedded();
        editor.set_workspace_font(&genos_ui::desktop_face());
        editor.set_assets_root(root.to_owned());
        editor.set_ui_catalog(bindings::rows(prefs), vec![]);
        let mut dock = Self {
            editor,
            path: PathBuf::new(),
            revision: 0,
            started: Instant::now(),
            ids: std::sync::Arc::default(),
            suppress_until_release: false,
            system: None,
        };
        dock.load(root, system);
        dock
    }

    fn load(&mut self, root: &Path, system: Option<PathBuf>) {
        self.system.clone_from(&system);
        if let Err(error) = self
            .editor
            .load_ui(system, Some(root.join(".genos/editor.json")))
        {
            eprintln!("editor.ui: {error}");
        }
    }

    pub fn attach(&mut self, root: &Path, system: Option<PathBuf>, prefs: &Preferences) {
        self.refresh(prefs);
        if self.system != system {
            self.load(root, system);
        }
    }

    pub fn refresh(&mut self, prefs: &Preferences) {
        self.editor.refresh_ui_rows(bindings::rows(prefs));
    }

    pub fn revision_reset(&mut self) {
        self.revision = 0;
        self.suppress_until_release = false;
    }

    pub fn sync(&mut self, view: &ProjectPicture) {
        // Recycled scene handles must never send a pinned tool to a different solid.
        let remapped = self.revision != view.revision && !view.solid_ids.starts_with(&self.ids);
        if self.revision != view.revision && self.editor.pointer_captured() {
            let _ = self.editor.cancel_interaction();
            self.suppress_until_release = true;
        }
        if self.path != view.path || remapped {
            self.path.clone_from(&view.path);
            self.editor
                .open_scene_with_overrides((*view.scene).clone(), &view.overrides);
            self.editor.set_scene_name(&view.name);
            self.revision = view.revision;
            self.restore_selection(view);
        } else if self.revision != view.revision {
            self.editor
                .sync_scene((*view.scene).clone(), &view.overrides);
            self.revision = view.revision;
        }
        if !std::sync::Arc::ptr_eq(&self.ids, &view.solid_ids) {
            self.editor.set_solid_ids(&view.solid_ids);
        }
        self.ids = std::sync::Arc::clone(&view.solid_ids);
        let camera = &view.camera;
        let current = self.editor.camera();
        if (current.eye() - camera.position).length() > 1e-3
            || (current.yaw - camera.yaw).abs() > 1e-4
            || (current.pitch - camera.pitch).abs() > 1e-4
        {
            self.editor
                .look_from(camera.position, camera.yaw, camera.pitch);
        }
    }

    fn restore_selection(&mut self, view: &ProjectPicture) {
        if let Some(i) = view
            .solid_ids
            .iter()
            .position(|id| view.selection.as_deref() == Some(&format!("solid:{id}")))
        {
            if let Some(handle) = self.editor.scene().solid_handle(i) {
                let _ = self.editor.select(handle);
            }
        }
    }

    pub fn place(&self, camera: &mut Camera) {
        let orbit = self.editor.camera();
        camera.view_tan = genos_gizmo::DEFAULT_VIEW_TAN;
        camera.parallel_half = 0.;
        camera.captured = false;
        camera.set_pose(orbit.eye(), orbit.yaw, orbit.pitch);
    }

    pub fn input(
        &self,
        at: genos_gizmo::Pixel,
        keys: &InputSystem,
        down: bool,
        wheel: f32,
    ) -> EditorInput {
        EditorInput {
            x: at.x,
            y: at.y,
            buttons: [
                down,
                keys.mouse.down(Key::mouse_right),
                keys.mouse.down(Key::mouse_middle),
            ],
            wheel,
            shift: input::held(keys, Key::key_shift_left, Key::key_shift_right),
            ctrl: input::held(keys, Key::key_control_left, Key::key_control_right),
            keys: input::keys(keys),
            walk: input::walk(keys),
            now_ms: u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX),
            motion: None,
        }
    }

    pub fn paint(&mut self, renderer: &mut Renderer, overlay: &mut Vec<ScreenRect>, height: &dyn Fn(Vec3) -> Option<f32>) {
        let paint = self.editor.paint_on_terrain(height);
        overlay.extend(paint.rects.iter().map(|p| ScreenRect {
            x: p.x,
            y: p.y,
            w: p.w,
            h: p.h,
            color: p.color,
        }));
        let lines: Vec<_> = paint
            .strokes
            .iter()
            .map(|s| ScreenLine {
                a: s.a,
                b: s.b,
                width: s.width,
                color: s.color,
            })
            .collect();
        renderer.set_overlay_lines(&lines);
    }

    pub fn select(&self, author: &ProjectSession, view: &ProjectPicture) -> Result<(), String> {
        let target = self
            .editor
            .selection()
            .first()
            .and_then(|h| self.editor.scene().solid_index(*h))
            .and_then(|i| view.solid_ids.get(i))
            .map(|id| format!("solid:{id}"));
        if target != view.selection {
            let args = target.map_or_else(|| object([]), |id| object([("handle", string(id))]));
            author.execute("editor.select", &args)?;
        }
        Ok(())
    }

    // This is the sole commit boundary for the inspector, field bindings,
    // gizmos and tool previews. Both human and agent callers take this path.
    pub fn flush(
        &mut self,
        project: &Project,
        session: &ProjectSession,
        view: &ProjectPicture,
        agent_write: bool,
    ) -> Result<(), String> {
        if let Some(command) = self.editor.take_history() {
            project.verify()?;
            let args = object([("expected_revision", revision(view.revision)?)]);
            return edit_and_save(session, &format!("scene.{command}"), &args);
        }
        let mut changes = self.editor.take_scene_edits();
        if agent_write {
            changes.update(&view.scene, self.editor.scene())?;
        }
        let structural = self.editor.scene().solid_len() != view.scene.solid_len();
        if changes.is_empty() && !structural {
            return Ok(());
        }
        self.revision = 0;
        project.verify()?;
        let next = session.edit_solids(view, self.editor.scene(), &changes)?;
        if !structural {
            self.revision = next;
        }
        if next != view.revision {
            session
                .execute(
                    "scene.save",
                    &object([("expected_revision", revision(next)?)]),
                )
                .map_err(|error| format!("Unsaved. {error}"))?;
        }
        Ok(())
    }
}

impl super::Views {
    pub(in crate::server) fn inspector_context(&mut self) -> Value {
        self.workspace.as_mut().map_or(Value::Null, |dock| {
            dock.with_inbox(&mut self.ask.inbox, |dock| dock.editor.workspace_context())
        })
    }

    pub(in crate::server) fn inspector_call(
        &mut self,
        project: &Project,
        session: &ProjectSession,
        tool: &str,
        params: &Value,
    ) -> Result<Value, String> {
        let view = self.author.picture(None)?;
        let mut args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| object([]));
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("describe");
        let write = action == "write";
        let modifies = tool == "editor.tool"
            || !matches!(action, "describe" | "bindings" | "read" | "validate");
        if modifies {
            project.verify()?;
            if view.path != session.active_path() {
                return Err(
                    "The native editor is on a different scene. Check editor.context first.".into(),
                );
            }
            if self.editing() || self.holding() {
                return Err("Finish the native interaction or resume edits first.".into());
            }
        }
        if write {
            if args.get("expected_revision").and_then(Value::as_u64) != Some(view.revision) {
                return Err(format!(
                    "Read the scene again. Current revision is {}",
                    view.revision
                ));
            }
            wire::fields(&mut args)?.retain(|(key, _)| key != "expected_revision");
            if args
                .get("binding")
                .and_then(Value::as_str)
                .is_some_and(|b| b.starts_with("setting."))
            {
                return Err(
                    "Window preferences are local. Use a bound control for the author to adjust."
                        .into(),
                );
            }
        }
        let dock = self.workspace.get_or_insert_with(|| {
            Workspace::new(
                &project.root,
                super::preferences::config_path().map(|p| p.with_file_name("editor.json")),
                &Preferences::load(None),
            )
        });
        dock.sync(&view);
        if tool == "editor.tool" {
            return dock.editor.agent_tool(&args);
        }
        let reply = dock.editor.ui_call(&args)?;
        if write {
            dock.flush(project, session, &view, true)?;
            if let Some(window) = self.window.as_mut() {
                window.actions(dock)?;
            }
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests;
