use super::{
    append,
    history::{Change, History},
    journal::{Journal, Record},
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
}

pub(super) struct View {
    camera: Camera,
    selection: Option<String>,
    preview: Option<(u64, Host)>,
}

impl Document {
    pub fn open(root: &Path, path: &Path) -> Result<Self, String> {
        let journal = Journal::new(root, path)?;
        let source = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let record = journal.load(&source)?.unwrap_or_else(|| Record {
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
        let mut scene = Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 0.0,
            half_z: 0.0,
            color: [1.0; 3],
        });
        for (index, saved) in entry.saved.solids.iter().enumerate() {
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
        let host = Host::detached(scene, camera.clone());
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
        })
    }

    pub fn view(&self) -> View {
        View {
            camera: self.initial.clone(),
            selection: None,
            preview: None,
        }
    }

    pub fn dirty(&self) -> bool {
        self.record.revision != self.record.saved_revision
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
        if rpc::document_write(name) {
            self.history.check(args, self.record.revision, client)?;
        }
        let patch = arguments(name, args)?;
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
                    self.index(text(&patch, "handle")?)?;
                    let host = self.host.project_copy(view.camera.clone());
                    host.apply_project_edit("set_object", &patch)?;
                    Some((self.record.revision, host))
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
            "set_object" | "spawn_object" | "scene.undo" => {
                handle = Some(self.edit(client, name, &patch)?);
            }
            "editor.context" | "read_scene" | "scene.open" => (),
            _ => return Err(format!("unknown tool {name}")),
        }
        let mut result = self.describe(
            view,
            client,
            name == "read_scene" || name == "editor.preview",
        );
        if let Some(target) = handle {
            append(&mut result, "handle", string(target));
        }
        Ok(result)
    }

    fn describe(&self, view: &mut View, client: &str, full: bool) -> Value {
        if view
            .preview
            .as_ref()
            .is_some_and(|(rev, _)| *rev != self.record.revision)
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
        let host = view.preview.as_ref().map_or(&self.host, |(_, host)| host);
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

    fn edit(&mut self, client: &str, name: &str, args: &Value) -> Result<String, String> {
        self.check_source()?;
        let revision = self
            .record
            .revision
            .checked_add(1)
            .filter(|r| i64::try_from(*r).is_ok())
            .ok_or("revision exhausted")?;
        let staged = self.host.project_copy(self.initial.clone());
        let mut solids = self.solids.clone();
        let mut inverse = Value::Null;
        let mut undo_of = None;
        let target = match name {
            "scene.undo" => {
                let original = self.history.undo(client)?;
                undo_of = Some(original.revision);
                let index = self.index(&original.target)?;
                if original.inverse.is_null() {
                    staged.apply_project_edit(
                        "remove_object",
                        &object([("handle", string(&original.target))]),
                    )?;
                    solids.remove(index);
                } else {
                    staged.apply_project_edit("set_object", &original.inverse)?;
                }
                original.target.clone()
            }
            "spawn_object" => {
                if text(args, "kind")? != "solid" {
                    return Err("only solid objects can be saved".into());
                }
                staged
                    .apply_project_edit(name, args)?
                    .ok_or("missing new solid handle")?
            }
            _ => {
                let handle = text(args, "handle")?;
                let index = self.index(handle)?;
                staged.apply_project_edit(name, args)?;
                let old = &self.solids[index];
                inverse = object([("handle", string(handle))]);
                if args.get("position").is_some() {
                    append(
                        &mut inverse,
                        "position",
                        json::array(old.position.map(|v| json::float(f64::from(v))).to_vec()),
                    );
                }
                if args.get("size").is_some() {
                    append(&mut inverse, "size", json::float(f64::from(old.size)));
                }
                if args.get("height").is_some() {
                    append(&mut inverse, "height", json::float(f64::from(old.height)));
                }
                handle.to_owned()
            }
        };
        let change = Change {
            client: client.into(),
            revision,
            target: target.clone(),
            inverse,
            undo_of,
        };
        let mut edited = staged.with_scene(|scene| SavedObjects::from_scene(scene));
        let used: HashSet<_> = self
            .model_indices
            .iter()
            .copied()
            .chain(self.solids.iter().map(|s| s.handle.0))
            .collect();
        for (i, solid) in edited.solids.iter_mut().enumerate() {
            if let Some(original) = solids.get(i) {
                solid.handle = original.handle;
                solid.yaw = original.yaw;
            } else {
                solid.handle = (
                    (1..=u32::MAX)
                        .find(|n| !used.contains(n))
                        .ok_or("no free solid index")?,
                    1,
                );
            }
        }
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
        self.host = staged;
        self.solids = edited.solids;
        self.history.push(change);
        Ok(target)
    }

    fn with_solids(&self, edited: &SavedObjects) -> String {
        let mut next = String::with_capacity(self.record.text.len());
        let mut old = self.solids.iter();
        let mut rows = edited.solids.iter().zip(edited.lines()).peekable();
        for line in self.record.text.split_inclusive('\n') {
            if line.split_whitespace().next() == Some("solid") {
                if let Some(previous) = old.next() {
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
        if key == "scene" || (key == "expected_revision" && rpc::document_write(name)) {
            continue;
        }
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown field {key}"));
        }
        patch.push((key.clone(), value.clone()));
    }
    Ok(Value::Object(patch))
}
