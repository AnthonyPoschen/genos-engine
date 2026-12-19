use super::{
    append,
    history::{Action, Change, History, Inverse, AUTHOR},
    journal::{Journal, OpenMode, Record},
    number, text,
};
use crate::{
    json::{self, object, string, Value},
    live::camera_value,
    rpc, Host,
};
use genos_scene::saved::{SavedObjects, SavedSolid};
use genos_scene::{Camera, Floor, Quat, Scene, Shape, Solid, Vec3};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

pub(super) struct Document {
    path: PathBuf,
    name: String,
    source: String,
    solids: Vec<SavedSolid>,
    model_indices: Vec<u32>,
    host: Host,
    initial: Camera,
    journal: Journal,
    record: Record,
    history: History,
    rendered: OnceLock<Arc<Scene>>,
    solid_ids: OnceLock<Arc<[u64]>>,
}

pub(super) struct View {
    pub(super) camera: Camera,
    selection: Option<String>,
    preview: Option<Preview>,
}

struct Preview {
    revision: u64,
    patch: Value,
    host: Host,
    rendered: OnceLock<Arc<Scene>>,
}

impl Document {
    pub fn open(root: &Path, path: &Path, mode: OpenMode<'_>) -> Result<Self, String> {
        let journal = Journal::new(root, path, mode)?;
        let source = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let record = journal.load(&source, mode)?.unwrap_or_else(|| Record {
            revision: 1,
            saved_revision: 1,
            text: source.clone(),
            history: Value::Null,
        });
        let entry = genos_scene_lib::parse_str(&record.text)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let checkpoint = entry.checkpoints.first().ok_or("scene has no checkpoint")?;
        let [x, y, z] = checkpoint.eye;
        let mut camera = Camera::new(x, z, checkpoint.yaw);
        camera.set_pose(Vec3::new(x, y, z), checkpoint.yaw, checkpoint.pitch);
        let host = Self::host_from_solids(&entry.saved.solids, camera.clone())?;
        let history = History::restore(&record.history, &host, record.revision)?;
        Ok(Self {
            path: path.into(),
            name: entry.name,
            source,
            solids: entry.saved.solids,
            model_indices: entry.saved.models.iter().map(|m| m.handle.0).collect(),
            host,
            initial: camera,
            journal,
            record,
            history,
            rendered: OnceLock::new(),
            solid_ids: OnceLock::new(),
        })
    }

    fn host_from_solids(solids: &[SavedSolid], camera: Camera) -> Result<Host, String> {
        let mut scene = Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 0.0,
            half_z: 0.0,
            color: [1.0; 3],
        });
        for (index, saved) in solids.iter().enumerate() {
            let [x, y, z] = saved.position;
            scene.push_solid(Solid {
                shape: Shape::Square,
                position: Vec3::new(x, y, z),
                size: saved.size,
                height: saved.height,
                color: [1.0; 3],
                absorption: 0.0,
                reflectance: -1.0,
                color_mix: -1.0,
            });
            let handle = scene.solid_handle(index).ok_or("missing solid")?;
            scene
                .set_rotation(handle, Quat::from_axis_angle(Vec3::Y, saved.yaw))
                .map_err(|e| format!("solid {index}: {e:?}"))?;
        }
        Ok(Host::detached(scene, camera))
    }

    pub fn view(&self) -> View {
        View {
            camera: self.initial.clone(),
            selection: None,
            preview: None,
        }
    }

    pub fn picture(&self, view: &mut View) -> super::ProjectPicture {
        self.refresh(view);
        let scene = match &view.preview {
            Some(preview) => Arc::clone(
                preview
                    .rendered
                    .get_or_init(|| Arc::new(preview.host.scene_clone())),
            ),
            None => Arc::clone(
                self.rendered
                    .get_or_init(|| Arc::new(self.host.scene_clone())),
            ),
        };
        super::ProjectPicture {
            path: self.path.clone(),
            name: self.name.clone(),
            revision: self.record.revision,
            dirty: self.dirty(),
            preview: view.preview.is_some(),
            selection: view.selection.clone(),
            solid_ids: Arc::clone(
                self.solid_ids
                    .get_or_init(|| self.host.solid_ids().0.into()),
            ),
            scene,
            camera: view.camera.clone(),
        }
    }

    pub fn dirty(&self) -> bool {
        self.record.revision != self.record.saved_revision
    }

    pub fn checkpoint(&self) -> Result<Value, String> {
        self.journal.checkpoint(&self.source, &self.record)
    }

    pub fn snapshot_view(&self, view: &mut View) -> Value {
        self.refresh(view);
        object([
            ("path", string(self.path.display().to_string())),
            ("revision", number(self.record.revision)),
            ("camera", camera_value(&view.camera)),
            (
                "selection",
                view.selection.as_ref().map_or(Value::Null, string),
            ),
            (
                "preview",
                view.preview
                    .as_ref()
                    .map_or(Value::Null, |p| p.patch.clone()),
            ),
        ])
    }

    pub fn restore_view(&self, state: &Value) -> Result<View, String> {
        if state.get("revision").and_then(Value::as_u64) != Some(self.record.revision) {
            return Err(format!("stale view for {}", self.path.display()));
        }
        let mut view = self.view();
        let camera = state.get("camera").ok_or("missing camera")?;
        if ["position", "yaw", "pitch"]
            .iter()
            .any(|key| camera.get(key).is_none())
        {
            return Err("incomplete camera pose".into());
        }
        let host = self.host.project_copy(view.camera);
        host.apply_project_edit("set_camera", camera)?;
        view.camera = host.camera();
        match state.get("selection") {
            Some(Value::Null) => (),
            Some(Value::String(target)) => {
                self.index(target)?;
                view.selection = Some(target.clone());
            }
            _ => return Err("invalid selection".into()),
        }
        let patch = state.get("preview").ok_or("missing preview")?;
        if !patch.is_null() {
            view.preview = Some(self.preview(&view.camera, arguments("editor.preview", patch)?)?);
        }
        Ok(view)
    }

    fn preview(&self, camera: &Camera, patch: Value) -> Result<Preview, String> {
        self.index(text(&patch, "handle")?)?;
        let host = self.host.project_copy(camera.clone());
        host.apply_project_edit("set_object", &patch)?;
        Ok(Preview {
            revision: self.record.revision,
            patch,
            host,
            rendered: OnceLock::new(),
        })
    }

    pub fn check_source(&self) -> Result<(), String> {
        if self.path.canonicalize().as_ref().ok() != Some(&self.path)
            || fs::read_to_string(&self.path).map_err(|e| e.to_string())? != self.source
        {
            return Err(format!("{} changed on disk", self.path.display()));
        }
        Ok(())
    }

    pub fn execute(
        &mut self,
        client: &str,
        view: &mut View,
        name: &str,
        args: &Value,
    ) -> Result<Value, String> {
        if author_action(name) && client != AUTHOR {
            return Err("only the native author can use this action".into());
        }
        let patch = arguments(name, args)?;
        let request_id = args
            .get("request_id")
            .map(|_| text(args, "request_id"))
            .transpose()?;
        if let Some(id) = request_id {
            if id.is_empty() || id.len() > 128 {
                return Err("request_id must be 1 to 128 bytes".into());
            }
            if let Some(receipt) = self.history.receipt(id) {
                if name == "scene.request_status" {
                    return Ok(receipt);
                }
                return Err(json::encode(&receipt));
            }
        }
        if rpc::document_write(name) || author_action(name) {
            self.history.check(args, self.record.revision, client)?;
        }
        let mut handle = None;
        match name {
            "editor.select" => {
                view.selection = if patch.get("handle").is_some() {
                    let id = text(&patch, "handle")?;
                    self.index(id)?;
                    Some(id.into())
                } else {
                    None
                };
            }
            "set_camera" => {
                let host = self.host.project_copy(view.camera.clone());
                host.apply_project_edit(name, &patch)?;
                view.camera = host.camera();
            }
            "editor.preview" => {
                view.preview = if patch == object([]) {
                    None
                } else {
                    Some(self.preview(&view.camera, patch)?)
                };
            }
            "scene.save" => {
                self.check_source()?;
                if self.dirty() {
                    self.journal.save(&self.source, &self.record)?;
                    self.source.clone_from(&self.record.text);
                    self.record.saved_revision = self.record.revision;
                }
            }
            "set_object" | "spawn_object" | "scene.undo" | "scene.undo_agent" | "scene.redo" => {
                handle = Some(self.edit(client, name, &patch, request_id)?);
            }
            "scene.request_status" => {
                return Ok(object([
                    (
                        "request_id",
                        string(request_id.ok_or("missing request_id")?),
                    ),
                    ("outcome", string("unknown")),
                ]))
            }
            "editor.context" | "read_scene" | "scene.open" => (),
            _ => return Err(format!("unknown tool {name}")),
        }
        let mut result = self.describe(
            view,
            client,
            name == "read_scene" || name == "editor.preview",
        );
        if let Some(id) = request_id {
            append(&mut result, "request_id", string(id));
        }
        if let Some(target) = handle {
            append(&mut result, "handle", string(target));
        }
        Ok(result)
    }

    fn refresh(&self, view: &mut View) {
        if view
            .preview
            .as_ref()
            .is_some_and(|preview| preview.revision != self.record.revision)
        {
            view.preview = None;
        }
        if view
            .selection
            .as_ref()
            .is_some_and(|target| self.index(target).is_err())
        {
            view.selection = None;
        }
    }

    fn describe(&self, view: &mut View, client: &str, full: bool) -> Value {
        self.refresh(view);
        let host = view.preview.as_ref().map_or(&self.host, |p| &p.host);
        let mut result = if full {
            host.project_view(&view.camera)
        } else {
            object([("camera", camera_value(&view.camera))])
        };
        if let (Value::Object(fields), Value::Object(status)) = (&mut result, self.status()) {
            fields.extend(status);
        }
        append(&mut result, "client", string(client));
        append(
            &mut result,
            "selection",
            view.selection.as_ref().map_or(Value::Null, string),
        );
        append(&mut result, "preview", json::bool(view.preview.is_some()));
        append(
            &mut result,
            "capture_dir",
            string(format!("genos-debug/project-server/captures/{client}")),
        );
        result
    }

    pub fn status(&self) -> Value {
        object([
            ("scene", string(&self.name)),
            ("path", string(self.path.display().to_string())),
            ("revision", number(self.record.revision)),
            ("saved_revision", number(self.record.saved_revision)),
            ("dirty", json::bool(self.dirty())),
        ])
    }

    fn index(&self, handle: &str) -> Result<usize, String> {
        let (ids, _) = self.host.solid_ids();
        ids.iter()
            .position(|id| format!("solid:{id}") == handle)
            .ok_or_else(|| format!("unknown saved solid {handle}"))
    }

    fn edit(
        &mut self,
        client: &str,
        name: &str,
        args: &Value,
        request_id: Option<&str>,
    ) -> Result<String, String> {
        self.check_source()?;
        let revision = self
            .record
            .revision
            .checked_add(1)
            .filter(|r| i64::try_from(*r).is_ok())
            .ok_or("revision exhausted")?;
        let mut staged = self.host.project_copy(self.initial.clone());
        let mut solids = self.solids.clone();
        let (action, original) = match name {
            "scene.undo" | "scene.undo_agent" => {
                let edit = self
                    .history
                    .undo((name == "scene.undo").then_some(client))?;
                (Action::Undo(edit.revision), Some(edit))
            }
            "scene.redo" => {
                let undo = self.history.redo()?;
                (Action::Redo(undo.revision), Some(undo))
            }
            _ => (Action::Edit, None),
        };
        let (target, inverse) = match original.map(|edit| (&edit.target, &edit.inverse)) {
            Some((target, Inverse::Remove)) => {
                let index = self.index(target)?;
                staged
                    .apply_project_edit("remove_object", &object([("handle", string(target))]))?;
                (target.clone(), Inverse::Restore(solids.remove(index)))
            }
            Some((target, Inverse::Restore(solid))) => {
                staged = self.restore_spawn(&mut solids, target, solid.clone())?;
                (target.clone(), Inverse::Remove)
            }
            Some((_, Inverse::Set(patch))) => self.stage_set(&staged, patch)?,
            None if name == "spawn_object" => {
                if text(args, "kind")? != "solid" {
                    return Err("only solid objects can be saved".into());
                }
                let handle = staged
                    .apply_project_edit(name, args)?
                    .ok_or("missing new solid handle")?;
                (handle, Inverse::Remove)
            }
            None => self.stage_set(&staged, args)?,
        };
        let change = Change {
            client: client.into(),
            revision,
            target: target.clone(),
            inverse,
            action,
            request_id: request_id.map(str::to_owned),
        };
        let edited = self.saved_objects(&staged, &solids)?;
        if self.solids == edited.solids {
            return Err("edit did not change the document".into());
        }
        let record = Record {
            revision,
            saved_revision: self.record.saved_revision,
            text: self.with_solids(&edited),
            history: self.history.snapshot(&staged, &change),
        };
        genos_scene_lib::parse_str(&record.text)?;
        self.journal.store(&self.source, &record)?;
        self.record = record;
        self.rendered.take();
        self.solid_ids.take();
        self.host = staged;
        self.solids = edited.solids;
        self.history.push(change);
        Ok(target)
    }

    fn stage_set(&self, staged: &Host, patch: &Value) -> Result<(String, Inverse), String> {
        let handle = text(patch, "handle")?;
        let index = self.index(handle)?;
        staged.apply_project_edit("set_object", patch)?;
        let old = &self.solids[index];
        let mut previous = object([("handle", string(handle))]);
        if patch.get("position").is_some() {
            append(
                &mut previous,
                "position",
                json::array(old.position.map(|v| json::float(f64::from(v))).to_vec()),
            );
        }
        if patch.get("size").is_some() {
            append(&mut previous, "size", json::float(f64::from(old.size)));
        }
        if patch.get("height").is_some() {
            append(&mut previous, "height", json::float(f64::from(old.height)));
        }
        Ok((handle.to_owned(), Inverse::Set(previous)))
    }

    fn restore_spawn(
        &self,
        solids: &mut Vec<SavedSolid>,
        target: &str,
        solid: SavedSolid,
    ) -> Result<Host, String> {
        let id = target
            .strip_prefix("solid:")
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or("invalid solid handle")?;
        let (mut ids, next) = self.host.solid_ids();
        let index = ids.partition_point(|other| *other < id);
        ids.insert(index, id);
        if solids.iter().any(|s| s.handle.0 == solid.handle.0) {
            return Err("another solid uses the saved handle".into());
        }
        solids.insert(index, solid);
        let host = Self::host_from_solids(solids, self.initial.clone())?;
        host.restore_solid_ids(ids, next)?;
        Ok(host)
    }

    fn saved_objects(&self, staged: &Host, solids: &[SavedSolid]) -> Result<SavedObjects, String> {
        let mut edited = staged.with_scene(|scene| SavedObjects::from_scene(scene));
        for (i, solid) in edited.solids.iter_mut().enumerate() {
            if let Some(original) = solids.get(i) {
                solid.handle = original.handle;
                solid.yaw = original.yaw;
            } else {
                let used: HashSet<_> = self
                    .model_indices
                    .iter()
                    .copied()
                    .chain(self.solids.iter().map(|s| s.handle.0))
                    .chain(self.history.reserved_indices())
                    .collect();
                solid.handle = (
                    (1..=u32::MAX)
                        .find(|n| !used.contains(n))
                        .ok_or("no free solid index")?,
                    1,
                );
            }
        }
        Ok(edited)
    }

    fn with_solids(&self, edited: &SavedObjects) -> String {
        let mut next = String::with_capacity(self.record.text.len());
        let mut old = self.solids.iter();
        let mut rows = edited.solids.iter().zip(edited.lines()).peekable();
        for line in self.record.text.split_inclusive('\n') {
            if line.split_whitespace().next() == Some("solid") {
                if let Some(previous) = old.next() {
                    if edited.solids.len() > self.solids.len() {
                        if let Some((_, inserted)) =
                            rows.next_if(|(s, _)| s.handle != previous.handle)
                        {
                            next.push_str(&inserted);
                            next.push('\n');
                        }
                    }
                    let Some((solid, row)) = rows.next_if(|(s, _)| s.handle == previous.handle)
                    else {
                        continue;
                    };
                    if previous != solid {
                        next.push_str(&row);
                        next.push_str(&line[line.trim_end().len()..]);
                        continue;
                    }
                }
            }
            next.push_str(line);
        }
        for (_, row) in rows {
            if !next.ends_with('\n') {
                next.push('\n');
            }
            next.push_str(&row);
            next.push('\n');
        }
        next
    }
}

fn author_action(name: &str) -> bool {
    matches!(name, "scene.redo" | "scene.undo_agent")
}

fn arguments(name: &str, args: &Value) -> Result<Value, String> {
    let Value::Object(fields) = args else {
        return Err("expected an arguments object".into());
    };
    let allowed: &[&str] = match name {
        "set_object" | "editor.preview" => &["handle", "position", "size", "height"],
        "spawn_object" => &["kind", "position", "size", "height"],
        "set_camera" => &["position", "yaw", "pitch", "look"],
        "editor.select" => &["handle"],
        "scene.open" => &["path"],
        _ => &[],
    };
    let mut patch = Vec::new();
    for (key, value) in fields {
        if key == "scene"
            || (key == "expected_revision" && (rpc::document_write(name) || author_action(name)))
            || (key == "request_id"
                && matches!(
                    name,
                    "spawn_object" | "set_object" | "scene.undo" | "scene.request_status"
                ))
        {
            continue;
        }
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown field {key}"));
        }
        patch.push((key.clone(), value.clone()));
    }
    Ok(Value::Object(patch))
}
