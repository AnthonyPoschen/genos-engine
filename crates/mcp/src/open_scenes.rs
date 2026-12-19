//! Revision checks and edit ownership for the editor and standalone inspection hosts.

use std::collections::BTreeMap;
use std::sync::Mutex;

use genos_scene::{Camera, Scene};

use crate::json::{self, Value};
use crate::Host;

fn number(value: u64) -> Value {
    json::int(i64::try_from(value).unwrap_or(i64::MAX))
}

/// The editor applies each accepted command to its change record before replying.
pub enum Change<'a> {
    Edit(&'a Scene),
    Undo,
}

/// One revision and undo author list per open scene, independent of the current view.
pub struct Document {
    host: Host,
    revision: u64,
    changed: BTreeMap<String, u64>,
    authors: Vec<Option<String>>,
}

impl Document {
    #[must_use]
    pub fn new(scene: Scene) -> Self {
        Self {
            host: Host::detached(scene, Camera::opening()),
            revision: 1,
            changed: BTreeMap::new(),
            authors: Vec::new(),
        }
    }

    /// Observe a local change, including an undo made outside the command service.
    pub fn observe(&mut self, scene: &Scene, steps: usize) {
        if self.host.with_scene(|current| current != scene) {
            self.replace(scene);
            self.bump("*");
        }
        if steps != self.authors.len() {
            self.authors = vec![None; steps];
        }
    }

    /// Invalidate outstanding writes even when a reload has identical contents.
    pub fn reload(&mut self, scene: &Scene) {
        self.host.adopt_drawn(scene, &self.host.camera());
        self.authors.clear();
        self.changed.clear();
        self.bump("*");
    }

    fn replace(&self, scene: &Scene) {
        let same_objects = self.host.with_scene(|old| {
            old.wall_len() == scene.wall_len()
                && old.solid_len() == scene.solid_len()
                && old.light_len() == scene.light_len()
        });
        if same_objects {
            self.host.with_scene(|old| old.clone_from(scene));
        } else {
            self.host.adopt_drawn(scene, &self.host.camera());
        }
    }

    fn bump(&mut self, id: &str) {
        self.revision += 1;
        self.changed.insert(id.to_owned(), self.revision);
    }

    /// Run one command and commit only through the supplied editor change record.
    ///
    /// # Errors
    /// A stale revision, invalid command, conflicting undo or failed commit leaves the revision intact.
    pub fn dispatch(
        &mut self,
        name: &str,
        args: &Value,
        client: Option<&str>,
        camera: &Camera,
        apply: impl FnOnce(Change<'_>) -> Result<(Scene, usize), String>,
    ) -> Result<Value, String> {
        if let Some(value) = args.get("expected_revision") {
            let expected = value
                .as_u64()
                .ok_or("expected_revision is a nonnegative integer")?;
            if expected != self.revision {
                let targets = self
                    .changed
                    .iter()
                    .filter(|(_, rev)| **rev > expected)
                    .map(|(id, _)| json::string(id))
                    .collect();
                return Err(json::encode(&json::object([
                    ("error", json::string("stale revision")),
                    ("revision", number(self.revision)),
                    ("client", client.map_or(Value::Null, json::string)),
                    ("changed_targets", json::array(targets)),
                ])));
            }
        }
        let (mut reply, target) = if name == "undo" {
            crate::inspect::validate_undo(args)?;
            let author = self.authors.last().ok_or("nothing to undo")?;
            if author.as_deref() != client {
                return Err("the latest edit belongs to another client".into());
            }
            let (scene, steps) = apply(Change::Undo)?;
            self.replace(&scene);
            self.authors.pop();
            self.authors.resize(steps, None);
            self.bump("*");
            (json::object([]), Some("*".to_string()))
        } else {
            let staged = self.host.project_copy(camera.clone());
            let (reply, target) = crate::inspect::run(name, args, &staged)?;
            if let Some(id) = &target {
                let next = staged.scene_clone();
                if self.host.with_scene(|old| *old != next) {
                    let (scene, steps) = apply(Change::Edit(&next))?;
                    self.host = staged;
                    if scene != next {
                        self.replace(&scene);
                    }
                    self.bump(id);
                    if steps > self.authors.len() {
                        self.authors.push(client.map(str::to_owned));
                        self.authors.resize(steps, None);
                    } else {
                        self.authors = vec![None; steps];
                    }
                }
            }
            (reply, target)
        };
        let annotate = |row: &mut Value| {
            if let Value::Object(fields) = row {
                fields.push(("revision".into(), number(self.revision)));
                if let Some(id) = client {
                    fields.push(("client".into(), json::string(id)));
                }
                if target.is_some() {
                    fields.push((
                        "undo_steps".into(),
                        json::int(i64::try_from(self.authors.len()).unwrap_or(i64::MAX)),
                    ));
                }
            }
        };
        if let Value::Array(rows) = &mut reply {
            rows.iter_mut().for_each(annotate);
        } else {
            annotate(&mut reply);
        }
        Ok(reply)
    }
}

#[derive(Default)]
struct Open {
    viewed: String,
    editor: Option<BTreeMap<String, Host>>,
    documents: BTreeMap<String, Document>,
    changed: Vec<String>,
    requests: Vec<Option<String>>,
}

static OPEN: std::sync::LazyLock<Mutex<Open>> = std::sync::LazyLock::new(Mutex::default);

fn lock() -> std::sync::MutexGuard<'static, Open> {
    OPEN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn reset() {
    *lock() = Open::default();
}

#[derive(Clone, PartialEq, Eq)]
pub enum Target {
    Viewed,
    Other(String),
}

/// Share the editor's existing documents with read-only debug queries.
pub fn expose(viewed: &str, documents: &BTreeMap<String, Document>) {
    let mut open = lock();
    viewed.clone_into(&mut open.viewed);
    open.editor = Some(
        documents
            .iter()
            .filter(|(name, _)| *name != viewed)
            .map(|(name, doc)| (name.clone(), doc.host.clone()))
            .collect(),
    );
}

/// Standalone hosts retain pending writes until the host takes them.
pub fn publish(viewed: &str, others: Vec<(String, Scene)>) {
    let mut open = lock();
    viewed.clone_into(&mut open.viewed);
    let Open {
        documents, changed, ..
    } = &mut *open;
    documents.retain(|name, _| {
        name == viewed || changed.contains(name) || others.iter().any(|(key, _)| key == name)
    });
    for (name, scene) in others {
        if !changed.contains(&name) {
            documents
                .entry(name)
                .and_modify(|doc| doc.observe(&scene, doc.authors.len()))
                .or_insert_with(|| Document::new(scene));
        }
    }
}

/// Take the background writes on standalone hosts.
pub fn take_edits() -> Vec<(String, Scene)> {
    let mut open = lock();
    std::mem::take(&mut open.changed)
        .into_iter()
        .filter_map(|name| {
            open.documents
                .get(&name)
                .map(|doc| (name, doc.host.scene_clone()))
        })
        .collect()
}

/// # Errors
/// The scene name is invalid or names no open scene.
pub fn target(args: &Value) -> Result<Target, String> {
    lock().target(args)
}

impl Open {
    fn target(&self, args: &Value) -> Result<Target, String> {
        let Some(value) = args.get("scene") else {
            return Ok(Target::Viewed);
        };
        let name = value
            .as_str()
            .filter(|name| !name.is_empty())
            .ok_or("scene is a string")?;
        if self.viewed.is_empty() || name == self.viewed {
            Ok(Target::Viewed)
        } else if self.editor.as_ref().map_or_else(
            || self.documents.contains_key(name),
            |docs| docs.contains_key(name),
        ) {
            Ok(Target::Other(name.to_owned()))
        } else {
            Err(format!("no open scene {name}"))
        }
    }
}

impl Target {
    #[must_use]
    pub fn other_scene(&self) -> Option<Scene> {
        let Self::Other(name) = self else { return None };
        let open = lock();
        if let Some(views) = &open.editor {
            return views.get(name).map(Host::scene_clone);
        }
        open.documents.get(name).map(|doc| doc.host.scene_clone())
    }
}

pub(crate) fn dispatch(host: &Host, name: &str, args: &Value) -> Result<Value, String> {
    let mut open = lock();
    if open.editor.is_some() {
        return Err("send scene commands through the editor command queue".into());
    }
    let target = open.target(args)?;
    if name == "undo" {
        crate::inspect::check_writable(&target)?;
    }
    let key = match &target {
        Target::Viewed => open.viewed.clone(),
        Target::Other(name) => name.clone(),
    };
    let Open {
        documents,
        changed,
        requests,
        ..
    } = &mut *open;
    let doc = documents
        .entry(key.clone())
        .or_insert_with(|| Document::new(host.scene_clone()));
    if target == Target::Viewed {
        doc.observe(&host.scene_clone(), doc.authors.len());
    }
    let before = doc.host.scene_clone();
    let steps = doc.authors.len();
    doc.dispatch(name, args, None, &host.camera(), |change| {
        crate::inspect::check_writable(&target)?;
        match change {
            Change::Undo => {
                requests.push((target != Target::Viewed).then_some(key));
                Ok((before, steps - 1))
            }
            Change::Edit(next) => {
                if target == Target::Viewed {
                    host.with_scene(|scene| {
                        if *scene != before {
                            return Err("the viewed scene changed during this edit".to_string());
                        }
                        crate::inspect::save_scene(next)?;
                        scene.clone_from(next);
                        Ok(())
                    })?;
                    host.mark_dirty();
                } else if !changed.contains(&key) {
                    changed.push(key);
                }
                Ok((next.clone(), steps + 1))
            }
        }
    })
}

/// Set the undo counts for standalone inspection hosts.
pub fn publish_steps(viewed: usize, others: Vec<(String, usize)>) {
    let mut open = lock();
    for (name, steps) in std::iter::once((open.viewed.clone(), viewed)).chain(others) {
        if let Some(doc) = open.documents.get_mut(&name) {
            doc.authors.resize(steps, None);
        }
    }
}

pub fn take_undo_requests() -> Vec<Option<String>> {
    std::mem::take(&mut lock().requests)
}
