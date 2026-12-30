//! Shared scene commands and the editor change record. No window or renderer is needed.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use genos_editor_dock::Editor;
use genos_json::Value;
use genos_mcp::command::{self, Pending};
use genos_mcp::open_scenes::{self, Change, Document};
use genos_scene::{Camera, Scene};
use genos_scene_program::LiveScene;

fn read_only(name: &str) -> bool {
    matches!(name, "read_scene" | "list_entities" | "get_entity")
}

const COMMANDS: &[&str] = &[
    "read_scene",
    "set_object",
    "spawn_object",
    "remove_object",
    "list_entities",
    "get_entity",
    "set_transform",
    "set_material",
    "spawn",
    "delete",
    "undo",
    "select",
    "editor_viewer",
    "editor_asset_tree",
];

pub(super) struct Documents {
    mirror: Scene,
    open: BTreeMap<String, Document>,
    held: Vec<(String, Pending)>,
}

impl Documents {
    pub(super) fn new(editor: &Editor) -> Self {
        static RESERVED: LazyLock<Vec<&str>> = LazyLock::new(|| {
            let mut names = COMMANDS.to_vec();
            names.extend(genos_mcp::audio::NAMES);
            names.extend([
                "editor_context",
                "editor_surface_trace",
                "editor_tool",
                "editor_ui",
            ]);
            names
        });
        genos_mcp::audio::install();
        command::reserve(&RESERVED);
        Self {
            mirror: editor.scene().clone(),
            open: BTreeMap::new(),
            held: Vec::new(),
        }
    }

    pub(super) fn loaded(&mut self, editor: &Editor) {
        self.mirror.clone_from(editor.scene());
        if let Some(doc) = self.open.get_mut(editor.scene_name()) {
            doc.reload(editor.scene());
        }
        for (_, pending) in self.held.drain(..) {
            command::reply(pending.id, Err("the scene changed during the hold".into()));
        }
    }

    pub(super) fn reconcile(&mut self, editor: &mut Editor, live: &mut LiveScene) {
        if *editor.scene() != self.mirror {
            live.replace_scene(editor.scene().clone());
        } else if *live.scene() != self.mirror {
            editor.adopt_runtime_scene(live.scene().clone());
            if editor.holding() || editor.scene() != live.scene() {
                live.replace_scene(editor.scene().clone());
            }
        } else {
            return;
        }
        self.mirror.clone_from(editor.scene());
    }

    pub(super) fn serve_live(
        &mut self,
        editor: &mut Editor,
        live: &mut LiveScene,
        camera: &Camera,
    ) {
        self.reconcile(editor, live);
        self.serve(editor, camera);
        self.reconcile(editor, live);
    }

    fn serve(&mut self, editor: &mut Editor, camera: &Camera) {
        genos_mcp::audio::serve();
        let counts = editor.agent_undo_steps();
        self.open
            .retain(|name, _| counts.iter().any(|(open, _)| open == name));
        if let Some(doc) = self.open.get_mut(editor.scene_name()) {
            doc.observe(editor.scene(), counts.first().map_or(0, |(_, n)| *n));
        }
        for (name, scene) in editor.other_scenes() {
            let steps = counts
                .iter()
                .find(|(key, _)| key == &name)
                .map_or(0, |(_, n)| *n);
            self.open
                .entry(name)
                .and_modify(|doc| doc.observe(&scene, steps))
                .or_insert_with(|| Document::new(scene));
        }
        if !editor.holding() {
            for (scene, pending) in std::mem::take(&mut self.held) {
                self.reply(editor, camera, &scene, &pending);
            }
        }
        for pending in command::take_named(COMMANDS) {
            let name = pending.name.as_str();
            let result = match name {
                "select" => select(editor, pending.args),
                "editor_viewer" => editor.viewer_call(&pending.args),
                "editor_asset_tree" => editor.asset_tree_call(&pending.args),
                _ => {
                    let scene = match pending.args.get("scene") {
                        Some(Value::String(scene)) if !scene.is_empty() => scene.clone(),
                        Some(_) => {
                            command::reply(pending.id, Err("scene is a string".into()));
                            continue;
                        }
                        None => editor.scene_name().to_owned(),
                    };
                    if editor.holding() && !read_only(name) {
                        self.held.push((scene, pending));
                    } else {
                        self.reply(editor, camera, &scene, &pending);
                    }
                    continue;
                }
            };
            command::reply(pending.id, result);
        }
        editor.set_held_elsewhere(u32::try_from(self.held.len()).unwrap_or(u32::MAX));
        open_scenes::expose(editor.scene_name(), &self.open);
    }

    fn reply(&mut self, editor: &mut Editor, camera: &Camera, scene: &str, pending: &Pending) {
        let result = self.execute(editor, camera, scene, pending);
        command::reply(pending.id, result);
    }

    fn execute(
        &mut self,
        editor: &mut Editor,
        camera: &Camera,
        name: &str,
        pending: &Pending,
    ) -> Result<Value, String> {
        let viewed = name == editor.scene_name();
        if viewed && editor.previewing() && !read_only(&pending.name) {
            return Err("keep or discard the editor preview before editing this scene".into());
        }
        let scene = snapshot(editor, name)?;
        let doc = self
            .open
            .entry(name.to_owned())
            .or_insert_with(|| Document::new(scene.clone()));
        doc.observe(&scene, steps(editor, name));
        let mut save_error = None;
        let mut result = doc.dispatch(
            &pending.name,
            &pending.args,
            pending.client.as_deref(),
            camera,
            |change| {
                match change {
                    Change::Edit(next) => {
                        if viewed {
                            genos_mcp::inspect::save_scene(next)?;
                        }
                        editor.adopt_scene_of(name, next.clone())?;
                    }
                    Change::Undo => {
                        editor.undo_agent_in(name)?;
                        if viewed {
                            save_error = genos_mcp::inspect::save_scene(editor.scene()).err();
                            editor.set_save_error(save_error.clone());
                        }
                    }
                }
                Ok((snapshot(editor, name)?, steps(editor, name)))
            },
        )?;
        if let (Some(error), Value::Object(fields)) = (save_error, &mut result) {
            fields.push(("save_error".into(), genos_json::string(error)));
        }
        Ok(result)
    }
}

fn snapshot(editor: &Editor, name: &str) -> Result<Scene, String> {
    if name == editor.scene_name() {
        return Ok(editor.scene().clone());
    }
    editor
        .other_scenes()
        .into_iter()
        .find(|(key, _)| key == name)
        .map(|(_, scene)| scene)
        .ok_or_else(|| format!("no open scene {name}"))
}

fn steps(editor: &Editor, name: &str) -> usize {
    editor
        .agent_undo_steps()
        .into_iter()
        .find(|(key, _)| key == name)
        .map_or(0, |(_, n)| n)
}

fn select(editor: &mut Editor, mut value: Value) -> Result<Value, String> {
    if let Value::Object(pairs) = &mut value {
        if !pairs.iter().any(|(key, _)| key == "do") {
            pairs.insert(0, ("do".into(), Value::String("select".into())));
        }
    }
    editor.drive(&genos_json::encode(&value))?;
    Ok(editor.select_json())
}

#[cfg(test)]
mod tests {
    #![expect(clippy::expect_used, reason = "a test aborts when its fixture fails")]

    use super::*;

    fn request(name: &str, client: &str, args: &str) -> Pending {
        Pending {
            id: 1,
            name: name.to_owned(),
            args: genos_json::parse(args).expect("command arguments"),
            client: Some(client.to_owned()),
        }
    }

    #[test]
    fn a_held_command_stays_with_the_original_document_until_release() {
        let mut editor = Editor::workspace();
        editor.open_demo();
        editor.set_scene_name("a");
        editor
            .add_scene("b", editor.scene().clone())
            .expect("open b");
        let mut service = Documents::new(&editor);
        let camera = Camera::opening();
        editor.set_hold(true);
        let initial = editor.scene().clone();
        let args = genos_json::parse(r#"{"kind":"solid","position":[7,0,0]}"#).expect("spawn");
        let caller = std::thread::spawn(move || {
            command::call("spawn_object", args, std::time::Duration::from_secs(5))
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            service.serve(&mut editor, &camera);
            let state = genos_json::parse(&editor.inspect()).expect("editor state");
            if state.get("held").and_then(Value::as_u64) == Some(1) {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the command never reached the editor"
            );
            std::thread::yield_now();
        }
        assert_eq!(*editor.scene(), initial);
        editor.view_scene("b").expect("switch to b");
        editor.set_hold(false);
        service.serve(&mut editor, &camera);
        let accepted = caller
            .join()
            .expect("command thread")
            .expect("accepted spawn");
        assert!(accepted.get("handle").and_then(Value::as_str).is_some());
        assert_eq!(*editor.scene(), initial, "b must not receive a's edit");
        editor.view_scene("a").expect("switch back to a");
        assert_eq!(editor.scene().solid_len(), initial.solid_len() + 1);
    }

    #[test]
    fn a_document_keeps_its_revision_and_author_when_the_view_changes() {
        let mut editor = Editor::workspace();
        editor.open_demo();
        editor.set_scene_name("a");
        editor
            .add_scene("b", editor.scene().clone())
            .expect("open b");
        let camera = Camera::opening();
        let mut service = Documents::new(&editor);
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/document-service.scene");
        std::fs::write(&file, "name b\n").expect("create file");
        genos_mcp::inspect::set_scene_file(&file);
        let read = request("read_scene", "alice", "{}");
        let row = service
            .execute(&mut editor, &camera, "b", &read)
            .expect("read b");
        let base = row
            .get("revision")
            .and_then(Value::as_u64)
            .expect("base revision");
        let handle = row
            .get("solids")
            .and_then(Value::as_array)
            .and_then(|r| r.first())
            .and_then(|solid| solid.get("handle"))
            .and_then(Value::as_str)
            .expect("solid handle");
        let edit = request(
            "set_object",
            "alice",
            &format!(r#"{{"handle":"{handle}","position":[5,0,0],"expected_revision":{base}}}"#),
        );
        let accepted = service
            .execute(&mut editor, &camera, "b", &edit)
            .expect("edit b");
        assert_eq!(
            accepted.get("client").and_then(Value::as_str),
            Some("alice")
        );
        assert_eq!(
            std::fs::read_to_string(&file).expect("read file"),
            "name b\n"
        );

        editor.view_scene("b").expect("switch");
        let stale = service
            .execute(&mut editor, &camera, "b", &edit)
            .expect_err("stale edit");
        let conflict = genos_json::parse(&stale).expect("stale reply");
        assert_eq!(
            conflict.get("revision").and_then(Value::as_u64),
            Some(base + 1)
        );
        let wrong = request("undo", "bob", "{}");
        assert!(service.execute(&mut editor, &camera, "b", &wrong).is_err());
        let visible = service
            .execute(&mut editor, &camera, "b", &read)
            .expect("read b");
        assert_eq!(visible.get("solids"), accepted.get("solids"));
        let undo = request("undo", "alice", "{}");
        let undone = service
            .execute(&mut editor, &camera, "b", &undo)
            .expect("undo by alice");
        assert_eq!(
            undone.get("revision").and_then(Value::as_u64),
            Some(base + 2)
        );
        let restored = service
            .execute(&mut editor, &camera, "b", &read)
            .expect("restored b");
        assert_eq!(restored.get("solids"), row.get("solids"));
        std::fs::remove_file(file).expect("remove test file");
    }
}
