//! Checkpoints: named snapshots of the document to try an edit, score it,
//! and keep it or go back. Each records the checkpoint it grew from (so
//! tries form branches), a note on what was done and an optional score, so
//! the list doubles as a log of choices against score changes.

use std::collections::BTreeMap;

use crate::Mesh;

/// One saved state.
#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    /// The mesh as it was, without its own checkpoints or reference
    /// images (those stay with the document); `None` once pruned, when only
    /// the log entry is kept. Shared, so undo-history copies of the document
    /// do not copy it.
    pub mesh: Option<std::sync::Arc<Mesh>>,
    /// The checkpoint this one grew from: the last one made or gone back to.
    pub parent: Option<String>,
    /// What was tried since the parent: tool, parameters, intent.
    pub note: String,
    /// The score the agent measured here, if any (higher is better).
    pub score: Option<f64>,
    /// Order of creation.
    pub order: u64,
}

/// A checkpoint as listed.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub parent: Option<String>,
    pub note: String,
    pub score: Option<f64>,
    /// Score minus the parent's, when both have one.
    pub delta: Option<f64>,
}

impl Mesh {
    /// Save the current state as `name` (replacing one of that name), grown
    /// from the current checkpoint, which `name` then becomes.
    ///
    /// # Errors
    /// An empty name or a score that is not a number.
    pub fn checkpoint(&mut self, name: &str, note: &str, score: Option<f64>) -> Result<(), String> {
        if name.is_empty() {
            return Err("a checkpoint needs a name".into());
        }
        if score.is_some_and(|s| !s.is_finite()) {
            return Err("a score is a number".into());
        }
        let mut snapshot = self.clone();
        snapshot.checkpoints = BTreeMap::new();
        snapshot.current_checkpoint = None;
        snapshot.references = BTreeMap::new();
        snapshot.regions = BTreeMap::new();
        let order = self
            .checkpoints
            .values()
            .map(|c| c.order + 1)
            .max()
            .unwrap_or(0);
        let parent = self.current_checkpoint.clone().filter(|p| p != name);
        self.checkpoints.insert(
            name.to_owned(),
            Checkpoint {
                mesh: Some(std::sync::Arc::new(snapshot)),
                parent,
                note: note.to_owned(),
                score,
                order,
            },
        );
        self.current_checkpoint = Some(name.to_owned());
        Ok(())
    }

    /// Go back to checkpoint `name`: the mesh becomes what it was there, the
    /// checkpoints stay, and the next checkpoint branches from `name`.
    ///
    /// # Errors
    /// No checkpoint of that name.
    pub fn revert_to(&mut self, name: &str) -> Result<(), String> {
        let saved = self
            .checkpoints
            .get(name)
            .ok_or_else(|| format!("no checkpoint {name}"))?;
        let snapshot = saved
            .mesh
            .as_ref()
            .ok_or_else(|| format!("checkpoint {name} was pruned: only its log entry is kept"))?;
        let mut back = (**snapshot).clone();
        back.checkpoints = std::mem::take(&mut self.checkpoints);
        back.references = std::mem::take(&mut self.references);
        back.regions = std::mem::take(&mut self.regions);
        back.current_checkpoint = Some(name.to_owned());
        *self = back;
        Ok(())
    }

    /// The checkpoints in the order they were made, with each score's change
    /// from its parent.
    #[must_use]
    pub fn checkpoint_log(&self) -> Vec<Entry> {
        let mut all: Vec<(&String, &Checkpoint)> = self.checkpoints.iter().collect();
        all.sort_by_key(|(_, c)| c.order);
        all.into_iter()
            .map(|(name, c)| {
                let before = c
                    .parent
                    .as_ref()
                    .and_then(|p| self.checkpoints.get(p))
                    .and_then(|p| p.score);
                Entry {
                    name: name.clone(),
                    parent: c.parent.clone(),
                    note: c.note.clone(),
                    score: c.score,
                    delta: c.score.zip(before).map(|(a, b)| a - b),
                }
            })
            .collect()
    }

    /// Drop the snapshots of all but the newest `keep` checkpoints, the
    /// current one and its ancestors; their log entries stay. Returns how
    /// many snapshots were dropped.
    pub fn prune_checkpoints(&mut self, keep: usize) -> usize {
        let mut kept: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut at = self.current_checkpoint.clone();
        while let Some(name) = at {
            at = self.checkpoints.get(&name).and_then(|c| c.parent.clone());
            if !kept.insert(name) {
                break;
            }
        }
        let mut newest: Vec<(&String, u64)> =
            self.checkpoints.iter().map(|(n, c)| (n, c.order)).collect();
        newest.sort_by_key(|(_, order)| std::cmp::Reverse(*order));
        kept.extend(newest.into_iter().take(keep).map(|(n, _)| n.clone()));
        let mut dropped = 0;
        for (name, c) in &mut self.checkpoints {
            if !kept.contains(name) && c.mesh.take().is_some() {
                dropped += 1;
            }
        }
        dropped
    }
}
