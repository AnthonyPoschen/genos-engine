//! The project owns documents. Each connection owns a view of each document it visits.
mod document;
mod history;
mod journal;
#[cfg(test)]
mod tests;

use crate::{
    json::{self, Value},
    rpc,
};
use document::{Document, View};
use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

type Documents = BTreeMap<PathBuf, Arc<Mutex<Document>>>;

#[derive(Clone)]
pub struct ProjectScene {
    root: PathBuf,
    initial: PathBuf,
    documents: Arc<Mutex<Documents>>,
}

pub struct ProjectSession {
    project: ProjectScene,
    client: String,
    workspace: Mutex<Workspace>,
}

struct Workspace {
    active: PathBuf,
    views: HashMap<PathBuf, View>,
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
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let initial = path.canonicalize().map_err(|e| e.to_string())?;
        let project = Self {
            root,
            initial,
            documents: Arc::default(),
        };
        project.document(&project.initial)?;
        Ok(project)
    }

    fn document(&self, path: &Path) -> Result<Arc<Mutex<Document>>, String> {
        let mut documents = lock(&self.documents);
        if let Some(document) = documents.get(path) {
            return Ok(Arc::clone(document));
        }
        if !path.starts_with(&self.root)
            || path.starts_with(self.root.join("genos-debug"))
            || path.extension().is_none_or(|ext| ext != "scene")
            || !path.is_file()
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
        let document = Arc::new(Mutex::new(Document::open(&self.root, path)?));
        documents.insert(path.to_owned(), Arc::clone(&document));
        Ok(document)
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
        ProjectSession {
            project: self.clone(),
            client,
            workspace: Mutex::new(Workspace {
                active: self.initial.clone(),
                views: HashMap::new(),
            }),
        }
    }

    #[must_use]
    pub fn dirty(&self) -> bool {
        lock(&self.documents).values().any(|doc| lock(doc).dirty())
    }

    #[must_use]
    pub fn status(&self) -> Value {
        json::array(
            lock(&self.documents)
                .values()
                .map(|doc| lock(doc).status())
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
    /// # Errors
    /// Returns a JSON-RPC code and message for protocol errors.
    pub fn dispatch(&self, method: &str, params: &Value) -> Result<Value, (i64, String)> {
        match rpc::project_dispatch(self, method, params) {
            rpc::Reply::Result(value) => Ok(value),
            rpc::Reply::Error { code, message } => Err((code, message)),
        }
    }

    pub(crate) fn execute(&self, name: &str, args: &Value) -> Result<Value, String> {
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
        let result = doc.execute(&self.client, view, name, args)?;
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
