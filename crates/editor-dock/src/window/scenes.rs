//! Many scenes. The editor views one scene and holds the rest, each with its
//! own undo, redo and tuning sessions. An agent can open scenes and edit one
//! that is not in view: the picture of the viewed scene does not change. A
//! scene an agent changed carries a mark until it is viewed.

use std::collections::BTreeMap;

use genos_json::Value;
use genos_scene::{Scene, SceneHandle};

use super::{tuning, Editor, Entry};

/// A scene that is open and not in view.
pub(crate) struct Doc {
    name: String,
    scene: Scene,
    names: BTreeMap<(u32, u32), String>,
    selection: Option<SceneHandle>,
    extra: Vec<SceneHandle>,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    tuning: Vec<tuning::Session>,
    /// An agent changed it since it was last viewed.
    changed: bool,
}

impl Editor {
    /// Open `scene` as `name` without viewing it.
    ///
    /// # Errors
    ///
    /// A scene of that name is already open.
    pub fn add_scene(&mut self, name: &str, scene: Scene) -> Result<(), String> {
        if name.is_empty() || name == self.scene_name || self.docs.iter().any(|doc| doc.name == name) {
            return Err(format!("scene {name} is already open"));
        }
        if self.docs.is_empty() && self.scene_name.is_empty() {
            "scene".clone_into(&mut self.scene_name);
        }
        self.docs.push(Doc {
            name: name.to_string(),
            scene,
            names: BTreeMap::new(),
            selection: None,
            extra: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            tuning: Vec::new(),
            changed: false,
        });
        Ok(())
    }

    /// Put `name` in view. The scene that was in view keeps its undo.
    ///
    /// # Errors
    ///
    /// No such open scene.
    pub fn view_scene(&mut self, name: &str) -> Result<(), String> {
        if name == self.scene_name {
            return Ok(());
        }
        let index = self.doc_index(name)?;
        self.swap_doc(index);
        self.docs[index].changed = false;
        Ok(())
    }

    /// Run `edit` on scene `name` as if it were in view, then put the view back.
    ///
    /// # Errors
    ///
    /// No such open scene, or `edit` failed.
    pub fn edit_in<F>(&mut self, name: &str, edit: F) -> Result<(), String>
    where
        F: FnOnce(&mut Self) -> Result<(), String>,
    {
        if name == self.scene_name {
            return edit(self);
        }
        let index = self.doc_index(name)?;
        let selection = self.selection;
        self.swap_doc(index);
        let result = edit(self);
        self.swap_doc(index);
        self.selection = selection;
        self.docs[index].changed = true;
        self.rebuild();
        result
    }

    fn doc_index(&self, name: &str) -> Result<usize, String> {
        self.docs.iter().position(|doc| doc.name == name).ok_or_else(|| format!("no open scene {name}"))
    }

    /// Exchange the scene in view with `docs[index]`, state and all.
    fn swap_doc(&mut self, index: usize) {
        let doc = &mut self.docs[index];
        std::mem::swap(&mut self.scene_name, &mut doc.name);
        std::mem::swap(&mut self.scene, &mut doc.scene);
        std::mem::swap(&mut self.names, &mut doc.names);
        std::mem::swap(&mut self.selection, &mut doc.selection);
        std::mem::swap(&mut self.extra, &mut doc.extra);
        std::mem::swap(&mut self.undo, &mut doc.undo);
        std::mem::swap(&mut self.redo, &mut doc.redo);
        std::mem::swap(&mut self.tuning, &mut doc.tuning);
        doc.changed = false;
        self.rebuild();
    }

    /// The open scenes for `inspect`: the viewed one first.
    pub(super) fn scenes_json(&self) -> Value {
        let mut list = vec![genos_json::object([
            ("name", genos_json::string(self.scene_name.clone())),
            ("viewing", genos_json::bool(true)),
            ("changed", genos_json::bool(false)),
        ])];
        list.extend(self.docs.iter().map(|doc| {
            genos_json::object([
                ("name", genos_json::string(doc.name.clone())),
                ("viewing", genos_json::bool(false)),
                ("changed", genos_json::bool(doc.changed)),
            ])
        }));
        genos_json::array(list)
    }
}
