//! Many scenes. The editor views one scene and holds the rest, each with its
//! own undo, redo and tuning sessions. An agent can open scenes and edit one
//! that is not in view: the picture of the viewed scene does not change. A
//! scene an agent changed carries a mark until it is viewed.

use std::collections::BTreeMap;

use genos_json::Value;
use genos_scene::{Scene, SceneHandle};
use genos_ui::{Action, PanelBlock, PanelRow, SliderStep};

use super::{tuning, Editor, Entry};
use crate::DebugEvent;

/// The id of the scene dropdown in the program's panel.
const SCENE_DROPDOWN: u32 = 2000;
/// Open scenes are picked with a value from here up, past any catalog index.
const OPEN_BASE: f64 = 10_000.0;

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
    tools: super::tools::Tools,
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
            tools: super::tools::Tools::default(),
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
        if self.tools.active() {
            self.leave_tool()?;
        }
        self.set_play_available(false);
        self.workspace.reset();
        self.assets.clear_selection();
        self.free_camera();
        self.swap_doc(index);
        self.reload_groups();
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
        let pulse = std::mem::take(&mut self.pulse);
        self.swap_doc(index);
        let result = edit(self);
        self.swap_doc(index);
        self.selection = selection;
        // The rings mark objects of the scene in view.
        self.pulse = pulse;
        self.docs[index].changed = true;
        self.rebuild();
        result
    }

    /// The name of the scene in view. Empty before a second scene is open and
    /// the host has named the first.
    #[must_use]
    pub fn scene_name(&self) -> &str {
        &self.scene_name
    }

    /// The open scenes that are not in view, by name.
    #[must_use]
    pub fn other_scenes(&self) -> Vec<(String, Scene)> {
        self.docs.iter().map(|doc| (doc.name.clone(), doc.scene.clone())).collect()
    }

    /// How many agent batches each open scene can undo, the viewed one first.
    #[must_use]
    pub fn agent_undo_steps(&self) -> Vec<(String, usize)> {
        let mut list = vec![(self.scene_name.clone(), Self::agent_batches(&self.undo))];
        list.extend(self.docs.iter().map(|doc| (doc.name.clone(), Self::agent_batches(&doc.undo))));
        list
    }

    /// Undo an agent's last batch in scene `name`.
    ///
    /// # Errors
    ///
    /// No such open scene, or the record refuses the undo.
    pub fn undo_agent_in(&mut self, name: &str) -> Result<(), String> {
        self.edit_in(name, |editor| {
            editor.as_author(super::Author::Agent, |target| target.run("undo_agent"))
        })
    }

    /// Take a scene an agent edited by its name. The viewed scene goes through
    /// [`Editor::adopt_scene`]. An unviewed one is marked changed and each
    /// difference is recorded as the agent's.
    ///
    /// # Errors
    ///
    /// No such open scene.
    pub fn adopt_scene_of(&mut self, name: &str, mut scene: Scene) -> Result<(), String> {
        if name == self.scene_name {
            self.adopt_scene(scene);
            return Ok(());
        }
        let mut note = String::new();
        let result = self.edit_in(name, |editor| {
            editor.reconcile_tool(&mut scene);
            let old = std::mem::replace(&mut editor.scene, scene);
            editor.rebuild();
            let before = editor.note.clone();
            editor.record_outside_edit(old);
            if editor.note != before {
                note = std::mem::replace(&mut editor.note, before);
            }
            Ok(())
        });
        if !note.is_empty() {
            self.note = format!("{note} in {name}");
        }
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
        std::mem::swap(&mut self.tools, &mut doc.tools);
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

fn relist(blocks: &mut [PanelBlock], open: &[(f64, String, bool)]) {
    fn rows(rows: &mut [PanelRow], open: &[(f64, String, bool)]) {
        for row in rows {
            let Some(dropdown) = row.dropdown.as_mut().filter(|dropdown| dropdown.id == SCENE_DROPDOWN) else {
                continue;
            };
            let mut choices: Vec<SliderStep> = open
                .iter()
                .map(|(value, name, changed)| SliderStep {
                    name: if *changed { format!("{name} *") } else { name.clone() },
                    value: *value,
                })
                .collect();
            choices.extend(
                dropdown
                    .choices
                    .drain(..)
                    .filter(|choice| !open.iter().any(|(_, name, _)| *name == choice.name)),
            );
            dropdown.choices = choices;
            dropdown.value = open.first().map_or(dropdown.value, |first| first.0);
        }
    }
    for block in blocks {
        match block {
            PanelBlock::Rows(list) => rows(list, open),
            PanelBlock::Section(section) => {
                rows(&mut section.rows, open);
                relist(&mut section.blocks, open);
            }
            PanelBlock::Tabs(strip) => {
                for tab in &mut strip.tabs {
                    relist(&mut tab.blocks, open);
                }
            }
        }
    }
}

impl Editor {
    /// The scene dropdown lists the open scenes first, the viewed one selected
    /// and a `*` on any an agent changed. The rest of the catalog follows.
    pub(super) fn list_open_scenes(&mut self, blocks: &mut [PanelBlock]) {
        self.picker.clear();
        if self.docs.is_empty() {
            return;
        }
        let mut open = vec![(OPEN_BASE, self.scene_name.clone(), false)];
        for (at, doc) in self.docs.iter().enumerate() {
            let value = OPEN_BASE + f64::from(u16::try_from(at.saturating_add(1)).unwrap_or(u16::MAX));
            open.push((value, doc.name.clone(), doc.changed));
        }
        self.picker = open.iter().map(|(value, name, _)| (*value, name.clone())).collect();
        relist(blocks, &open);
    }

    /// A pick of an open scene puts it in view and goes no further. Any
    /// other event passes through to the program.
    pub(super) fn pick_open_scene(&mut self, events: Vec<DebugEvent>) -> Vec<DebugEvent> {
        let mut rest = Vec::new();
        for event in events {
            if let DebugEvent::Act(Action::Select { id: SCENE_DROPDOWN, value }) = &event {
                if let Some(name) = self.picker.iter().find(|(open, _)| (open - value).abs() < 0.5).map(|(_, name)| name.clone()) {
                    let _ = self.view_scene(&name);
                    continue;
                }
            }
            rest.push(event);
        }
        rest
    }
}

#[cfg(test)]
mod picker {
    use super::*;
    use genos_ui::PanelDropdown;

    fn blocks() -> Vec<PanelBlock> {
        let catalog = vec![
            SliderStep { name: "b".into(), value: 0.0 },
            SliderStep { name: "room".into(), value: 1.0 },
        ];
        let row = PanelRow {
            label: "Scene".into(),
            buttons: Vec::new(),
            slider: None,
            dropdown: Some(PanelDropdown::new(SCENE_DROPDOWN, 1.0, catalog)),
            checks: Vec::new(),
        };
        vec![PanelBlock::Rows(vec![row])]
    }

    fn names(blocks: &[PanelBlock]) -> Vec<(String, f64)> {
        let PanelBlock::Rows(rows) = &blocks[0] else { return Vec::new() };
        let choices = rows.iter().filter_map(|row| row.dropdown.as_ref()).flat_map(|d| d.choices.iter());
        choices.map(|c| (c.name.clone(), c.value)).collect()
    }

    #[test]
    fn open_scenes_lead_the_scene_dropdown_and_a_pick_views_one() {
        let mut editor = Editor::new();
        editor.set_scene_name("a");
        let mut list = blocks();
        editor.list_open_scenes(&mut list);
        assert_eq!(names(&list).len(), 2, "no open scenes beyond the viewed one: the catalog stays");
        let copy = editor.scene().clone();
        assert_eq!(editor.add_scene("b", copy), Ok(()));
        let mut list = blocks();
        editor.list_open_scenes(&mut list);
        let shown = names(&list);
        assert_eq!(shown[0].0, "a");
        assert_eq!(shown[1].0, "b");
        assert_eq!(shown.len(), 3, "b is listed once, the catalog's room follows");
        let pick = DebugEvent::Act(Action::Select { id: SCENE_DROPDOWN, value: shown[1].1 });
        let other = DebugEvent::Act(Action::Select { id: SCENE_DROPDOWN, value: 1.0 });
        let rest = editor.pick_open_scene(vec![pick, other]);
        assert_eq!(rest.len(), 1, "the open pick is taken, the catalog pick passes on");
        assert_eq!(editor.scene_name, "b");
    }
}
