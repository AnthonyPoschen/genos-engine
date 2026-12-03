//! The scenes an agent can name besides the one in view.
//!
//! The editor publishes the scenes it holds but does not show. A scene tool
//! that carries `"scene":"b"` reads and writes that copy. The editor takes the
//! changed copies on its next frame and records them as an agent's edits. No
//! scene file is written for them: saving waits on the scene file format.
//!
//! Undo belongs to the editor's change record. A tool's `undo` is a request
//! the editor answers by undoing an agent's last change in that scene.

use std::sync::Mutex;

use genos_scene::Scene;

use crate::json::Value;

struct Open {
    viewed: String,
    others: Vec<(String, Scene)>,
    /// Edited by an agent and not yet taken by the editor.
    changed: Vec<String>,
    /// Scenes whose newest agent change the editor is asked to undo. `None` is the viewed scene.
    requests: Vec<Option<String>>,
    /// Agent changes the editor's record can undo, by scene. `None` is the viewed scene.
    steps: Vec<(Option<String>, usize)>,
}

static OPEN: Mutex<Open> = Mutex::new(Open { viewed: String::new(), others: Vec::new(), changed: Vec::new(), requests: Vec::new(), steps: Vec::new() });

fn lock() -> std::sync::MutexGuard<'static, Open> {
    OPEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Which scene a tool call means.
#[derive(Clone, PartialEq, Eq)]
pub enum Target {
    /// The scene in view, bound to the host.
    Viewed,
    /// An open scene that is not in view.
    Other(String),
}

/// The editor tells the agent tools which scene is in view and the copies of
/// the others. A copy an agent changed and the editor has not taken stays.
pub fn publish(viewed: &str, others: Vec<(String, Scene)>) {
    let mut open = lock();
    viewed.clone_into(&mut open.viewed);
    let kept: Vec<(String, Scene)> = open
        .changed
        .iter()
        .filter_map(|name| open.others.iter().find(|(held, _)| held == name).cloned())
        .collect();
    open.others = others
        .into_iter()
        .map(|(name, scene)| kept.iter().find(|(held, _)| *held == name).cloned().unwrap_or((name, scene)))
        .collect();
    let names: Vec<String> = open.others.iter().map(|(name, _)| name.clone()).collect();
    open.changed.retain(|name| names.contains(name));
    open.requests.retain(|target| target.as_ref().is_none_or(|name| names.contains(name)));
}

/// How many unviewed scenes an agent edited that the editor has not taken.
#[must_use]
pub fn pending() -> usize {
    lock().changed.len()
}

/// The scenes an agent edited since the last call, by name.
pub fn take_edits() -> Vec<(String, Scene)> {
    let mut open = lock();
    let names = std::mem::take(&mut open.changed);
    names
        .into_iter()
        .filter_map(|name| open.others.iter().find(|(held, _)| *held == name).cloned())
        .collect()
}

/// The `scene` argument: omitted or the viewed scene's name is the viewed scene.
///
/// # Errors
///
/// `scene` is not a string, or no open scene has that name.
pub fn target(args: &Value) -> Result<Target, String> {
    let Some(value) = args.get("scene") else {
        return Ok(Target::Viewed);
    };
    let name = value.as_str().filter(|name| !name.is_empty()).ok_or("scene is a string")?;
    let open = lock();
    if open.viewed.is_empty() || name == open.viewed {
        return Ok(Target::Viewed);
    }
    if open.others.iter().any(|(held, _)| held == name) {
        Ok(Target::Other(name.to_string()))
    } else {
        Err(format!("no open scene {name}"))
    }
}

impl Target {
    /// A copy of the scene this names, when it is not the viewed one.
    #[must_use]
    pub fn other_scene(&self) -> Option<Scene> {
        let Self::Other(name) = self else { return None };
        lock().others.iter().find(|(held, _)| held == name).map(|(_, scene)| scene.clone())
    }

    /// Replace an unviewed scene with `next`.
    pub fn commit_other(&self, next: &Scene) {
        let Self::Other(name) = self else { return };
        let mut open = lock();
        if let Some(slot) = open.others.iter_mut().find(|(held, _)| held == name) {
            slot.1.clone_from(next);
        }
        if !open.changed.contains(name) {
            open.changed.push(name.clone());
        }
    }

    /// Count one more agent change in this scene until the editor reports its own count.
    pub fn note_edit(&self) {
        let key = self.key();
        let mut open = lock();
        match open.steps.iter_mut().find(|(held, _)| *held == key) {
            Some(slot) => slot.1 = slot.1.saturating_add(1),
            None => open.steps.push((key, 1)),
        }
    }

    /// Ask the editor to undo an agent's last change in this scene.
    ///
    /// # Errors
    ///
    /// The scene has no agent change to undo.
    pub fn request_undo(&self) -> Result<(), String> {
        let key = self.key();
        let mut open = lock();
        let slot = open
            .steps
            .iter_mut()
            .find(|(held, _)| *held == key)
            .filter(|slot| slot.1 > 0)
            .ok_or_else(|| "nothing to undo".to_string())?;
        slot.1 -= 1;
        open.requests.push(key);
        Ok(())
    }

    /// How many agent changes this scene can undo.
    #[must_use]
    pub fn undo_steps(&self) -> usize {
        let key = self.key();
        lock().steps.iter().find(|(held, _)| *held == key).map_or(0, |slot| slot.1)
    }

    fn key(&self) -> Option<String> {
        match self {
            Self::Viewed => None,
            Self::Other(name) => Some(name.clone()),
        }
    }
}

/// The editor reports how many agent changes each scene can undo. `viewed` is
/// the scene in view; the rest are the others by name.
pub fn publish_steps(viewed: usize, others: Vec<(String, usize)>) {
    let mut open = lock();
    open.steps = std::iter::once((None, viewed))
        .chain(others.into_iter().map(|(name, count)| (Some(name), count)))
        .collect();
}

/// The scenes an agent asked to undo since the last call, in order.
/// `None` is the viewed scene.
pub fn take_undo_requests() -> Vec<Option<String>> {
    std::mem::take(&mut lock().requests)
}
