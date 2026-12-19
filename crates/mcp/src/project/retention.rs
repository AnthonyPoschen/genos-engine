mod activity;
mod settings;
#[cfg(test)]
mod tests;

use super::{json, lock, number, Document, ProjectScene, ProjectSession, Value, Workspace};
use activity::now;
pub(super) use activity::Timeline;
pub use settings::HistorySettings;
pub(crate) use settings::HISTORY_LIMITS;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::Instant,
};

#[derive(Default)]
pub(super) struct Retention {
    pub settings: HistorySettings,
    pub used: BTreeMap<PathBuf, Instant>,
    clients: Vec<(String, Weak<Mutex<Workspace>>)>,
}

impl ProjectScene {
    pub(super) fn register(&self, session: &ProjectSession) {
        let mut pool = lock(&self.retention);
        pool.clients
            .push((session.client.clone(), Arc::downgrade(&session.workspace)));
        let mut timeline = lock(&self.timeline);
        timeline.prune(pool.settings, now());
        timeline.connection(&session.client, None);
    }

    /// Checkpoint-time review log. Recovery of actual edits never depends on it.
    pub(super) fn store_activity(&self) -> Result<(), String> {
        let settings = lock(&self.retention).settings;
        let mut timeline = lock(&self.timeline);
        let time = now();
        timeline.prune(settings, time);
        super::journal::Journal::store_activity(
            &self.root,
            &timeline.value(time, 0, activity::MAX_EVENTS),
        )
    }

    pub(super) fn load_activity(&self) {
        let settings = lock(&self.retention).settings;
        let time = now();
        match super::journal::Journal::load_activity(&self.root)
            .and_then(|v| Timeline::restore(&v, time))
        {
            Ok(mut timeline) => {
                timeline.prune(settings, time);
                *lock(&self.timeline) = timeline;
            }
            Err(error) => eprintln!("Cannot recover history timeline: {error}"),
        }
    }

    /// Apply the configured limits to resumed documents after acquiring the writer lease.
    /// # Errors
    /// A journal could not be compacted.
    pub fn activate_history(&self) -> Result<(), String> {
        let documents = lock(&self.documents);
        let settings = lock(&self.retention).settings;
        for doc in documents.values() {
            lock(doc).set_limits(settings)?;
        }
        Ok(())
    }

    /// Release inactive clean scenes and expired activity. Called on the worker's timer.
    pub fn maintain_history(&self) {
        self.maintain_at(Instant::now(), now());
    }

    fn maintain_at(&self, instant: Instant, time: u64) {
        let mut documents = lock(&self.documents);
        let mut pool = lock(&self.retention);
        let settings = pool.settings;
        lock(&self.timeline).prune(settings, time);
        let clients: Vec<_> = pool
            .clients
            .iter()
            .filter_map(|(_, session)| session.upgrade())
            .collect();
        // Session operations lock their workspace before looking up the document.
        // Skip this sweep instead of blocking a concurrent operation in reverse order.
        let Ok(mut views) = clients
            .iter()
            .map(|c| c.try_lock())
            .collect::<Result<Vec<_>, _>>()
        else {
            return;
        };
        documents.retain(|path, doc| {
            if path == &self.initial
                || Arc::strong_count(doc) > 1
                || views.iter().any(|view| view.active == *path)
                || pool.used.get(path).is_none_or(|last| {
                    instant.saturating_duration_since(*last).as_secs() < settings.idle_minutes * 60
                })
                || lock(doc).dirty()
            {
                return true;
            }
            for view in &mut views {
                view.views.remove(path);
            }
            pool.used.remove(path);
            false
        });
    }
}

impl Drop for ProjectSession {
    fn drop(&mut self) {
        let mut pool = lock(&self.project.retention);
        pool.clients
            .retain(|(_, ws)| !ws.ptr_eq(&Arc::downgrade(&self.workspace)));
        if !pool
            .clients
            .iter()
            .any(|(client, _)| client == &self.client)
        {
            lock(&self.project.timeline).connection(&self.client, Some(now()));
        }
    }
}

impl ProjectSession {
    /// Return the shared limits, per-document footprint and newest activity first.
    pub fn history_status(&self) -> Value {
        self.history_page(0, activity::MAX_EVENTS)
    }

    fn history_page(&self, offset: usize, limit: usize) -> Value {
        let documents = self.project.document_rows(Document::status);
        let settings = lock(&self.project.retention).settings;
        let mut timeline = lock(&self.project.timeline);
        let time = now();
        timeline.prune(settings, time);
        json::object([
            ("settings", settings.value()),
            ("documents", documents),
            (
                "activity_limit",
                number(u64::try_from(activity::MAX_EVENTS).unwrap_or(u64::MAX)),
            ),
            (
                "activity_count",
                number(u64::try_from(timeline.len()).unwrap_or(u64::MAX)),
            ),
            ("activity", timeline.value(time, offset, limit)),
        ])
    }

    /// Apply a validated partial update from either the native editor or MCP.
    /// # Errors
    /// Reject malformed limits, external file changes and failed journal writes.
    pub fn update_history(&self, patch: &Value) -> Result<Value, String> {
        self.set_history(patch)?;
        Ok(self.history_status())
    }

    fn set_history(&self, patch: &Value) -> Result<(), String> {
        {
            let documents = lock(&self.project.documents);
            let mut pool = lock(&self.project.retention);
            let settings = pool.settings.patch(patch)?;
            if settings != pool.settings {
                let compact = settings.undo_limit < pool.settings.undo_limit
                    || settings.history_mib < pool.settings.history_mib
                    || settings.receipt_limit < pool.settings.receipt_limit;
                if compact {
                    for document in documents.values() {
                        lock(document).checkpoint()?;
                    }
                }
                settings.save(&self.project.root, pool.settings)?;
                lock(&self.project.timeline).prune(pool.settings, now());
                pool.settings = settings;
            }
            for document in documents.values() {
                lock(document).set_limits(settings)?;
            }
        }
        self.project.maintain_history();
        Ok(())
    }

    pub(super) fn history_call(&self, args: &Value) -> Result<Value, String> {
        let Value::Object(fields) = args else {
            return Err("expected history arguments".into());
        };
        for (index, (key, _)) in fields.iter().enumerate() {
            if !matches!(key.as_str(), "offset" | "limit" | "patch")
                || fields[..index].iter().any(|(k, _)| k == key)
            {
                return Err(format!("unexpected or repeated history argument {key}"));
            }
        }
        let count = |key, default| {
            args.get(key).map_or(Ok(default), |v| {
                v.as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|n| *n <= activity::MAX_EVENTS)
                    .ok_or_else(|| format!("{key} must be between 0 and {}", activity::MAX_EVENTS))
            })
        };
        let offset = count("offset", 0)?;
        let limit = count("limit", 20)?;
        if let Some(patch) = args.get("patch") {
            self.set_history(patch)?;
        }
        Ok(self.history_page(offset, limit))
    }

    pub(super) fn record_activity(&self, doc: &Document, previous: u64) {
        if doc.revision() > previous {
            lock(&self.project.timeline).record(doc, previous);
        }
    }
}
