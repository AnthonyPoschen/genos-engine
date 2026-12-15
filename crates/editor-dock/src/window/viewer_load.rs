//! One background mesh open per editor. A newer choice replaces the queued
//! choice. Closing the viewer disowns the result without waiting for disk I/O.

use super::viewer::{MeshSource, ViewChannel, Viewer, ViewerState};
use super::Editor;
use super::viewer_shade::PreviewMaterial;
use std::thread::{Builder, JoinHandle};

// The editor model does not depend on a renderer. A host can prepare its CPU-side
// draw data on the same worker, with the same cancellation and error lifetime.
type Prepared = Box<dyn std::any::Any + Send>;
type Prepare = std::sync::Arc<dyn Fn(&ViewerState<'_>) -> Prepared + Send + Sync>;

#[derive(Clone, PartialEq)]
pub(super) enum Target {
    File(String),
    Document(String),
}

impl Target {
    fn label(&self) -> &str {
        match self {
            Self::File(path) | Self::Document(path) => path,
        }
    }

    fn load(&self, source: MeshSource) -> Result<Viewer, String> {
        let doc = match self {
            Self::File(path) => (source.open_file)(path)?,
            Self::Document(name) => name.clone(),
        };
        (source.snapshot)(&doc).map(Viewer::new)
    }
}

struct Worker {
    superseded: bool,
    task: JoinHandle<Result<(Viewer, Option<Prepared>), String>>,
    // The source may hold the document store lock throughout the load.
    names: Vec<String>,
}

#[derive(Default)]
pub(super) struct MeshLoad {
    prepare: Option<Prepare>,
    ready: Option<Prepared>,
    worker: Option<Worker>,
    requested: Option<Target>,
    pub error: Option<String>,
}

impl MeshLoad {
    pub fn cancel(&mut self) {
        self.ready = None;
        self.requested = None;
        self.error = None;
        if let Some(worker) = &mut self.worker {
            worker.superseded = true;
        }
    }

    pub fn pending(&self) -> Option<&str> {
        self.requested.as_ref().map(Target::label)
    }

    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }

    pub fn status(&self) -> Option<String> {
        self.pending().map(|name| format!("Loading {name}")).or_else(|| self.error.clone())
    }

    fn start(&mut self, source: MeshSource, style: Option<(bool, PreviewMaterial, ViewChannel)>) {
        let Some(job) = self.requested.clone() else { return };
        let names = (source.names)();
        let prepare = self.prepare.clone();
        match Builder::new().name("mesh-open".into()).spawn(move || {
            let mut viewer = job.load(source)?;
            // Use the same display settings that show_mesh inherits. Otherwise
            // opening from a channel view would immediately rebuild the atlas.
            if let Some((solid, material, channel)) = style {
                viewer.solid = solid;
                viewer.material = material;
                viewer.channel = channel;
            }
            let ready = prepare.map(|f| f(&viewer.state()));
            Ok((viewer, ready))
        }) {
            Ok(task) => self.worker = Some(Worker { superseded: false, task, names }),
            Err(err) => {
                self.error = Some(format!("Cannot load {}: {err}", self.pending().unwrap_or("mesh")));
                self.requested = None;
            }
        }
    }
}

impl Editor {
    /// Build the host's initial draw data on the mesh worker before publishing the viewer.
    pub fn prepare_mesh_on_open<T: Send + 'static>(&mut self, prepare: fn(&ViewerState<'_>) -> T) {
        self.mesh_load.prepare = Some(std::sync::Arc::new(move |state| Box::new(prepare(state))));
    }

    /// Take the last successful interactive open's draw data once, on the render thread.
    pub fn take_prepared_mesh<T: Send + 'static>(&mut self) -> Option<T> {
        self.mesh_load.ready.take()?.downcast().ok().map(|data| *data)
    }

    pub(super) fn mesh_names(&self) -> Vec<String> {
        if let Some(worker) = &self.mesh_load.worker {
            return worker.names.clone();
        }
        self.mesh_source.map_or_else(Vec::new, |source| (source.names)())
    }

    pub(super) fn request_mesh(&mut self, target: Target) -> Result<(), String> {
        let source = self.mesh_source.ok_or("this program has no mesh documents to open")?;
        if self.author == super::Author::Agent {
            return match target {
                Target::File(path) => self.open_file(&path),
                Target::Document(name) => self.open_viewer(&name),
            };
        }
        if self.mesh_load.requested.as_ref() == Some(&target) {
            return Ok(());
        }
        self.mesh_load.cancel();
        self.viewer_waits = None;
        self.viewer_wait_view = None;
        self.mesh_load.requested = Some(target);
        if !self.mesh_load.busy() {
            let style = self.viewer.as_ref().map(|v| (v.solid, v.material, v.channel));
            self.mesh_load.start(source, style);
        }
        Ok(())
    }

    pub(super) fn poll_mesh(&mut self) {
        let Some(worker) = self.mesh_load.worker.take() else { return };
        if !worker.task.is_finished() {
            self.mesh_load.worker = Some(worker);
            return;
        }
        let result = worker.task.join().unwrap_or_else(|_| Err("mesh worker stopped".into()));
        let Some(wanted) = self.mesh_load.requested.take() else { return };
        if worker.superseded {
            drop(result);
            let _ = self.request_mesh(wanted);
            return;
        }
        match result {
            Ok((viewer, ready)) => {
                self.show_mesh(viewer);
                self.mesh_load.ready = ready;
            }
            Err(reason) => self.mesh_load.error = Some(format!("Cannot load {}: {reason}", wanted.label())),
        }
    }
}
