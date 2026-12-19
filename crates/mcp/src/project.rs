use crate::json::{self, Value};
use crate::{rpc, Host};
use genos_scene::saved::{SavedObjects, SavedSolid};
use genos_scene::{Camera, Floor, Quat, Scene, Shape, Solid, Vec3};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// One shared document. Project sessions serialize edits and saves on this document.
#[derive(Clone)]
pub struct ProjectScene {
    host: Host,
    document: Arc<Mutex<Document>>,
}

pub struct ProjectSession {
    scene: ProjectScene,
    id: String,
}

pub(crate) struct Document {
    path: PathBuf,
    name: String,
    source: String,
    solids: Vec<SavedSolid>,
    model_indices: Vec<u32>,
    saved_revision: u64,
}

impl ProjectScene {
    /// Open saved solids and the initial checkpoint without running scripts or loading assets.
    ///
    /// # Errors
    /// Returns the scene path and reason when the file cannot be read or parsed.
    pub fn open(path: &Path) -> Result<Self, String> {
        let path = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let source = read(&path)?;
        let entry =
            genos_scene_lib::parse_str(&source).map_err(|e| format!("{}: {e}", path.display()))?;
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
        let host = Host::detached(scene, camera);
        let document = Document {
            path,
            name: entry.name,
            source,
            solids: entry.saved.solids,
            model_indices: entry.saved.models.iter().map(|m| m.handle.0).collect(),
            saved_revision: host.scene_revision(),
        };
        Ok(Self {
            host,
            document: Arc::new(Mutex::new(document)),
        })
    }

    #[must_use]
    pub fn connect(&self) -> ProjectSession {
        ProjectSession {
            scene: self.clone(),
            id: self.host.open_session(),
        }
    }

    #[must_use]
    pub fn dirty(&self) -> bool {
        self.lock().saved_revision != self.host.scene_revision()
    }

    /// # Errors
    /// Returns an error if the scene file changed since the last load or save.
    pub fn check_source(&self) -> Result<(), String> {
        self.lock().check_source()
    }

    fn lock(&self) -> MutexGuard<'_, Document> {
        self.document
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl ProjectSession {
    /// Dispatch a request on this connection. The bridge checks worktree selection first.
    ///
    /// # Errors
    /// Returns the JSON-RPC code and message for a protocol error.
    pub fn dispatch(&self, method: &str, params: &Value) -> Result<Value, (i64, String)> {
        let mut document = self.scene.lock();
        match rpc::project_dispatch(&self.scene.host, &mut document, &self.id, method, params) {
            rpc::Reply::Result(value) => Ok(value),
            rpc::Reply::Error { code, message } => Err((code, message)),
        }
    }
}

impl Drop for ProjectSession {
    fn drop(&mut self) {
        self.scene.host.close_session(&self.id);
    }
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

impl Document {
    pub(crate) fn context(&self, host: &Host) -> String {
        let revision = host.scene_revision();
        json::encode(&json::object([
            ("scene", json::string(&self.name)),
            ("path", json::string(self.path.display().to_string())),
            (
                "revision",
                json::int(i64::try_from(revision).unwrap_or(i64::MAX)),
            ),
            ("dirty", json::bool(revision != self.saved_revision)),
        ]))
    }

    fn check_source(&self) -> Result<(), String> {
        if self.path.canonicalize().as_ref().ok() != Some(&self.path)
            || read(&self.path)? != self.source
        {
            return Err(format!("{} changed on disk", self.path.display()));
        }
        Ok(())
    }

    pub(crate) fn save(&mut self, host: &Host) -> Result<String, String> {
        self.check_source()?;
        let revision = host.scene_revision();
        if self.saved_revision == revision {
            return Ok(self.context(host));
        }
        let mut edited = host.with_scene(|scene| SavedObjects::from_scene(scene));
        let used: HashSet<_> = self
            .model_indices
            .iter()
            .copied()
            .chain(self.solids.iter().map(|s| s.handle.0))
            .collect();
        let mut free = (1..=u32::MAX).filter(|index| !used.contains(index));
        for (index, solid) in edited.solids.iter_mut().enumerate() {
            if let Some(original) = self.solids.get(index) {
                solid.handle = original.handle;
                solid.yaw = original.yaw;
            } else {
                solid.handle = (free.next().ok_or("no free solid index")?, 1);
            }
        }
        let next = self.with_solids(&edited);
        genos_scene_lib::replace_scene_text(&self.path, &next)?;
        self.source = next;
        self.solids = edited.solids;
        self.saved_revision = revision;
        Ok(self.context(host))
    }

    fn with_solids(&self, edited: &SavedObjects) -> String {
        let mut next = String::with_capacity(self.source.len());
        let mut rows = edited.lines().into_iter().enumerate();
        for line in self.source.split_inclusive('\n') {
            if line.split_whitespace().next() == Some("solid") {
                if let Some((index, row)) = rows.next() {
                    if self.solids.get(index) != edited.solids.get(index) {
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

#[cfg(test)]
mod tests;
