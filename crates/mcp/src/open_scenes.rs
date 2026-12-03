//! The scenes an agent can name besides the one in view.
//!
//! The editor publishes the scenes it holds but does not show. A scene tool
//! that carries `"scene":"b"` reads and writes that copy. The editor takes the
//! changed copies on its next frame and records them as an agent's edits. No
//! scene file is written for them: saving waits on the scene file format.

use std::sync::Mutex;

use genos_scene::Scene;

use crate::json::Value;

struct Open {
    viewed: String,
    others: Vec<(String, Scene)>,
    /// Edited by an agent and not yet taken by the editor.
    changed: Vec<String>,
    /// One entry per edit, newest last. `None` is the viewed scene.
    undo: Vec<(Option<String>, Scene)>,
}

static OPEN: Mutex<Open> = Mutex::new(Open { viewed: String::new(), others: Vec::new(), changed: Vec::new(), undo: Vec::new() });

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
    if open.viewed != viewed {
        // A new scene is in view: an undo step belongs to its scene, not to "the view".
        let old = std::mem::take(&mut open.viewed);
        for (target, _) in &mut open.undo {
            match target {
                None => *target = Some(old.clone()),
                Some(name) if name == viewed => *target = None,
                Some(_) => {}
            }
        }
        viewed.clone_into(&mut open.viewed);
    }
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
    open.undo.retain(|(target, _)| target.as_ref().is_none_or(|name| names.contains(name)));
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

    /// Replace an unviewed scene with `next` and keep `before` for undo.
    pub fn commit_other(&self, before: &Scene, next: &Scene) {
        let Self::Other(name) = self else { return };
        let mut open = lock();
        if let Some(slot) = open.others.iter_mut().find(|(held, _)| held == name) {
            slot.1.clone_from(next);
        }
        if !open.changed.contains(name) {
            open.changed.push(name.clone());
        }
        open.undo.push((Some(name.clone()), before.clone()));
    }

    /// Keep `before` as the viewed scene's newest undo step.
    pub fn push_viewed_undo(before: &Scene) {
        lock().undo.push((None, before.clone()));
    }

    /// Take this scene's newest undo step.
    #[must_use]
    pub fn pop_undo(&self) -> Option<Scene> {
        let key = self.key();
        let mut open = lock();
        let at = open.undo.iter().rposition(|(target, _)| *target == key)?;
        Some(open.undo.remove(at).1)
    }

    /// Put an undone scene back in an unviewed slot.
    pub fn restore_other(&self, scene: &Scene) {
        let Self::Other(name) = self else { return };
        let mut open = lock();
        if let Some(slot) = open.others.iter_mut().find(|(held, _)| held == name) {
            slot.1.clone_from(scene);
        }
        if !open.changed.contains(name) {
            open.changed.push(name.clone());
        }
    }

    /// How many edits this scene can undo.
    #[must_use]
    pub fn undo_steps(&self) -> usize {
        let key = self.key();
        lock().undo.iter().filter(|(target, _)| *target == key).count()
    }

    fn key(&self) -> Option<String> {
        match self {
            Self::Viewed => None,
            Self::Other(name) => Some(name.clone()),
        }
    }
}
