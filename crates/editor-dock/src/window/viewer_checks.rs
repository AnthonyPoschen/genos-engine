//! Native mesh diagnostics requested from the viewer. The host supplies the
//! checker so the editor need not depend on the mesh kernel.

use std::thread::{Builder, JoinHandle};

use genos_scene::SnapshotCheck;

use super::{viewer::Viewer, Editor};

type Report = Result<Vec<SnapshotCheck>, String>;
type Check = fn(&str, u64) -> Report;

#[derive(Default)]
pub(super) struct Checks {
    run: Option<Check>,
    // At most one job, even if a document changes on every frame.
    worker: Option<JoinHandle<Report>>,
}

pub(super) enum Status {
    Deferred,
    Running,
    Ready,
    Failed(String),
}

impl Viewer {
    pub(super) fn checks_status(&self) -> &'static str {
        match self.checks {
            Status::Deferred if !self.checks_open => "deferred",
            Status::Deferred | Status::Running => "pending",
            Status::Ready => "ready",
            Status::Failed(_) => "error",
        }
    }

    pub(super) fn checks_error(&self) -> Option<&str> {
        match &self.checks {
            Status::Failed(reason) => Some(reason),
            Status::Deferred | Status::Running | Status::Ready => None,
        }
    }

    pub(super) fn set_checks_open(&mut self, open: bool) {
        if open && !self.checks_open && matches!(self.checks, Status::Failed(_)) {
            self.checks = Status::Deferred;
        }
        self.checks_open = open;
    }
}

impl Checks {
    /// Only the exact snapshot that started a job can be Running. A
    /// replacement invalidates that state even on a close and reopen of
    /// the same document at the same revision.
    pub(super) fn reset(&self, viewer: &mut Viewer) {
        viewer.checks = if self.run.is_some() && viewer.snapshot.kind == "native" {
            Status::Deferred
        } else {
            Status::Ready
        };
    }

    pub(super) fn poll(&mut self, viewer: &mut Viewer) {
        let Some(run) = self.run else { return };
        if let Some(task) = self.worker.take() {
            if !task.is_finished() {
                self.worker = Some(task);
                return;
            }
            let report = task.join().unwrap_or_else(|_| Err("mesh checker stopped".into()));
            if matches!(viewer.checks, Status::Running) {
                viewer.checks = match report {
                    Ok(mut checks) => {
                        // The snapshot already contains its immediate diagnostics.
                        let rows = &mut viewer.snapshot.checks;
                        rows.retain(|row| !checks.iter().any(|new| new.name == row.name));
                        checks.append(rows);
                        viewer.shown.checks.clone_from(&checks);
                        *rows = checks;
                        Status::Ready
                    }
                    Err(reason) => Status::Failed(reason),
                };
            }
        }
        if viewer.checks_open && matches!(viewer.checks, Status::Deferred) && viewer.error.is_none() {
            let name = viewer.doc.clone();
            let revision = viewer.snapshot.revision;
            viewer.checks = match Builder::new().name("mesh-checks".into()).spawn(move || run(&name, revision)) {
                Ok(task) => {
                    self.worker = Some(task);
                    Status::Running
                }
                Err(reason) => Status::Failed(format!("Cannot start mesh checks: {reason}")),
            };
        }
    }
}

impl Editor {
    /// Register the on-demand checker for a source that defers native mesh
    /// quality checks. The checker receives a document name and its revision.
    pub fn set_mesh_checks(&mut self, run: fn(&str, u64) -> Result<Vec<SnapshotCheck>, String>) {
        self.mesh_checks.run = Some(run);
        if let Some(viewer) = &mut self.viewer {
            self.mesh_checks.reset(viewer);
        }
    }
}
