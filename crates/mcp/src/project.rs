//! The project owns documents. Each connection owns a view of each document it visits.
mod document;
mod history;
mod journal;
mod retention;
pub use retention::HistorySettings;
pub(crate) use retention::HISTORY_LIMITS;
use retention::{Retention, Timeline};
mod solids;
#[cfg(test)]
mod tests;

use crate::{
    json::{self, Value},
    rpc,
};
use document::{Document, View};
use journal::OpenMode;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

type Documents = BTreeMap<PathBuf, Arc<Mutex<Document>>>;

#[derive(Clone)]
pub struct ProjectScene {
    root: PathBuf,
    initial: PathBuf,
    documents: Arc<Mutex<Documents>>,
    retention: Arc<Mutex<Retention>>,
    timeline: Arc<Mutex<Timeline>>,
}

/// A frozen document and client camera for the render thread.
pub struct ProjectPicture {
    /// Immutable source for the renderer. Reading a document never loads the tiles.
    pub terrain: Option<Arc<genos_scene_lib::Entry>>,
    pub path: PathBuf,
    pub name: String,
    pub revision: u64,
    pub dirty: bool,
    pub preview: bool,
    pub selection: Option<String>,
    pub overrides: Arc<genos_scene::saved::Overrides>,
    pub solid_ids: Arc<[u64]>,
    pub scene: Arc<genos_scene::Scene>,
    pub camera: genos_scene::Camera,
}

pub struct ProjectSession {
    project: ProjectScene,
    client: String,
    workspace: Arc<Mutex<Workspace>>,
}

struct Workspace {
    active: PathBuf,
    views: BTreeMap<PathBuf, View>,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl ProjectScene {
    /// Open a standalone scene with recovery under its parent directory.
    /// # Errors
    /// Returns the load or recovery error.
    pub fn open(path: &Path) -> Result<Self, String> {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        Self::open_in(path.parent().ok_or("missing scene parent")?, &path)
    }

    /// # Errors
    /// Reject an invalid project, scene or recovery record.
    pub fn open_in(root: &Path, path: &Path) -> Result<Self, String> {
        let project = Self::empty(root, path)?;
        project.document(&project.initial)?;
        project.load_activity();
        Ok(project)
    }

    fn empty(root: &Path, initial: &Path) -> Result<Self, String> {
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let mut retention = Retention::default();
        retention.settings = HistorySettings::load(&root)?;
        Ok(Self {
            root,
            retention: Arc::new(Mutex::new(retention)),
            timeline: Arc::default(),
            initial: initial.canonicalize().map_err(|e| e.to_string())?,
            documents: Arc::default(),
        })
    }

    /// Flush every open document after the owner has stopped dispatch.
    /// # Errors
    /// Report external changes, inconsistent records and recovery write failures.
    pub fn checkpoint(&self) -> Result<Value, String> {
        let manifest = lock(&self.documents)
            .values()
            .map(|doc| lock(doc).checkpoint())
            .collect::<Result<_, _>>()?;
        self.store_activity()?;
        Ok(json::array(manifest))
    }

    /// Open the exact document revisions in a checkpoint without changing recovery files.
    /// # Errors
    /// Reject a missing, changed or unreadable document before the owner can retire.
    pub fn resume(root: &Path, initial: &Path, manifest: &Value) -> Result<Self, String> {
        let project = Self::empty(root, initial)?;
        let mut documents = lock(&project.documents);
        for entry in manifest.as_array().ok_or("invalid checkpoint manifest")? {
            let path = Path::new(text(entry, "path")?);
            if documents.contains_key(path) {
                return Err(format!("duplicate checkpoint for {}", path.display()));
            }
            let document = project.load_document(path, OpenMode::Resume(entry))?;
            documents.insert(path.to_owned(), document);
            lock(&project.retention)
                .used
                .insert(path.to_owned(), std::time::Instant::now());
        }
        if !documents.contains_key(&project.initial) {
            return Err("checkpoint omits the initial scene".into());
        }
        drop(documents);
        project.load_activity();
        Ok(project)
    }

    fn document(&self, path: &Path) -> Result<Arc<Mutex<Document>>, String> {
        let mut documents = lock(&self.documents);
        let document = if let Some(document) = documents.get(path) {
            Arc::clone(document)
        } else {
            let document = self.load_document(path, OpenMode::Recover)?;
            documents.insert(path.to_owned(), Arc::clone(&document));
            document
        };
        lock(&self.retention)
            .used
            .insert(path.to_owned(), std::time::Instant::now());
        Ok(document)
    }

    fn load_document(
        &self,
        path: &Path,
        mode: OpenMode<'_>,
    ) -> Result<Arc<Mutex<Document>>, String> {
        if !path.starts_with(&self.root)
            || path.starts_with(self.root.join("genos-debug"))
            || path.extension().is_none_or(|ext| ext != "scene")
            || !path.is_file()
            || path.canonicalize().as_deref().ok() != Some(path)
        {
            return Err("expected a .scene file inside the project".into());
        }
        for dir in path.ancestors().skip(1).take_while(|dir| *dir != self.root) {
            if dir.ends_with(".git")
                || dir.join(".git").exists()
                || dir.join(".genos/project.toml").exists()
            {
                return Err("scene crosses a checkout or project boundary".into());
            }
        }
        let settings = lock(&self.retention).settings;
        let mut document = Document::open(&self.root, path, mode, settings)?;
        if matches!(mode, OpenMode::Recover) {
            document.set_limits(settings)?;
        }
        Ok(Arc::new(Mutex::new(document)))
    }

    fn resolve(&self, name: &str) -> Result<PathBuf, String> {
        let relative = Path::new(name);
        if relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err("use a project-relative scene path".into());
        }
        let path = self
            .root
            .join(relative)
            .canonicalize()
            .map_err(|e| format!("{name}: {e}"))?;
        if !path.starts_with(&self.root) {
            return Err("scene outside the project".into());
        }
        Ok(path)
    }

    #[must_use]
    pub fn connect(&self) -> ProjectSession {
        static ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.connect_as(format!(
            "local-{}-{}",
            std::process::id(),
            ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ))
    }

    #[must_use]
    pub fn connect_as(&self, client: String) -> ProjectSession {
        let session = ProjectSession {
            project: self.clone(),
            client,
            workspace: Arc::new(Mutex::new(Workspace {
                active: self.initial.clone(),
                views: BTreeMap::new(),
            })),
        };
        self.register(&session);
        session
    }

    #[must_use]
    pub fn dirty(&self) -> bool {
        lock(&self.documents).values().any(|doc| lock(doc).dirty())
    }

    /// Protocol 3 compares these rows exactly across worker builds. Keep
    /// diagnostics such as retention estimates in the history response.
    #[must_use]
    pub fn status(&self) -> Value {
        self.document_rows(Document::recovery_status)
    }

    fn document_rows(&self, report: fn(&Document) -> Value) -> Value {
        json::array(
            lock(&self.documents)
                .values()
                .map(|doc| report(&lock(doc)))
                .collect(),
        )
    }

    /// # Errors
    /// Reports an external change to any open scene.
    pub fn check_source(&self) -> Result<(), String> {
        for doc in lock(&self.documents).values() {
            lock(doc).check_source()?;
        }
        Ok(())
    }
}

impl ProjectSession {
    /// Read the current view or a background scene without changing the active scene.
    /// # Errors
    /// Reject a scene outside this project or one whose recovery failed.
    pub fn picture(&self, scene: Option<&str>) -> Result<ProjectPicture, String> {
        let mut workspace = lock(&self.workspace);
        let path = match scene {
            Some(name) => self.project.resolve(name)?,
            None => workspace.active.clone(),
        };
        let doc = self.project.document(&path)?;
        let doc = lock(&doc);
        let view = workspace.views.entry(path).or_insert_with(|| doc.view());
        Ok(doc.picture(view))
    }

    /// Commit the completed solid gesture as one revision for this session.
    /// The caller keeps intermediate frames local and saves the accepted revision.
    ///
    /// # Errors
    /// Rejects a stale or foreign picture, invalid changes or a journal failure.
    pub fn edit_solids(
        &self,
        before: &ProjectPicture,
        after: &genos_scene::Scene,
        changes: &genos_scene::saved::Overrides,
    ) -> Result<u64, String> {
        let workspace = lock(&self.workspace);
        if workspace.active != before.path || before.preview {
            return Err("Choose the active scene before editing".into());
        }
        let document = self.project.document(&workspace.active)?;
        let mut doc = lock(&document);
        let previous = doc.revision();
        let revision = doc.edit_solids(&self.client, before, after, changes)?;
        self.record_activity(&doc, previous);
        Ok(revision)
    }

    /// The active camera, if the client has already used this view.
    #[must_use]
    pub fn active_camera(&self) -> Option<genos_scene::Camera> {
        let workspace = lock(&self.workspace);
        workspace
            .views
            .get(&workspace.active)
            .map(|view| view.camera.clone())
    }

    /// Update the author's private camera from focused window input.
    pub fn move_camera(&self, camera: genos_scene::Camera) {
        let mut workspace = lock(&self.workspace);
        let path = workspace.active.clone();
        if let Some(view) = workspace.views.get_mut(&path) {
            view.camera = camera;
        }
    }

    #[must_use]
    pub fn active_path(&self) -> PathBuf {
        lock(&self.workspace).active.clone()
    }

    /// Capture the client's active scene and each document's private view.
    #[must_use]
    pub fn snapshot(&self) -> Value {
        let mut workspace = lock(&self.workspace);
        let documents = lock(&self.project.documents);
        let views = workspace
            .views
            .iter_mut()
            .map(|(path, view)| lock(&documents[path]).snapshot_view(view))
            .collect();
        json::object([
            (
                "active",
                json::string(workspace.active.display().to_string()),
            ),
            ("views", json::array(views)),
        ])
    }

    /// Restore a client's private views on an already resumed project.
    /// # Errors
    /// Reject invalid views or unknown paths without changing the session.
    pub fn restore(&self, state: &Value) -> Result<(), String> {
        let mut workspace = lock(&self.workspace);
        let documents = lock(&self.project.documents);
        let active = PathBuf::from(text(state, "active")?);
        if !documents.contains_key(&active) {
            return Err(format!("unknown active scene {}", active.display()));
        }
        let mut views = BTreeMap::new();
        for row in state
            .get("views")
            .and_then(Value::as_array)
            .ok_or("missing views")?
        {
            let path = PathBuf::from(text(row, "path")?);
            let doc = documents
                .get(&path)
                .ok_or_else(|| format!("unknown view for {}", path.display()))?;
            if views.insert(path, lock(doc).restore_view(row)?).is_some() {
                return Err("duplicate scene view".into());
            }
        }
        *workspace = Workspace { active, views };
        Ok(())
    }

    /// # Errors
    /// Returns a JSON-RPC code and message for protocol errors.
    pub fn dispatch(&self, method: &str, params: &Value) -> Result<Value, (i64, String)> {
        match rpc::project_dispatch(self, method, params) {
            rpc::Reply::Result(value) => Ok(value),
            rpc::Reply::Error { code, message } => Err((code, message)),
        }
    }

    /// Run an operation on this session, including its private view.
    ///
    /// # Errors
    /// Rejects unknown operations, invalid arguments and conflicting edits.
    pub fn execute(&self, name: &str, args: &Value) -> Result<Value, String> {
        if name == "project.history" {
            return self.history_call(args);
        }
        let mut workspace = lock(&self.workspace);
        let opening = name == "scene.open";
        let path = match (opening, args.get("scene")) {
            (true, None) => self.project.resolve(text(args, "path")?)?,
            (true, Some(_)) => return Err("scene.open takes path only".into()),
            (false, Some(_)) => self.project.resolve(text(args, "scene")?)?,
            (false, None) => workspace.active.clone(),
        };
        let doc = self.project.document(&path)?;
        let mut doc = lock(&doc);
        let view = workspace
            .views
            .entry(path.clone())
            .or_insert_with(|| doc.view());
        let previous = doc.revision();
        let result = doc.execute(&self.client, view, name, args)?;
        self.record_activity(&doc, previous);
        if opening {
            workspace.active = path;
        }
        Ok(result)
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing {key}"))
}

fn number(n: u64) -> Value {
    json::int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn append(value: &mut Value, key: &str, item: Value) {
    if let Value::Object(fields) = value {
        fields.push((key.to_owned(), item));
    }
}
