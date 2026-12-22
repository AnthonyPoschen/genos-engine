//! Navigation belongs to the window. Only explicit display changes reach the
//! preference file, and the two document pickers operate on the author's view.
mod history;
mod paint;
mod performance;
#[cfg(test)]
mod tests;
use super::{
    catalog::Catalog,
    preferences::{Kind, Preferences, Setting},
    toolbar::Paint,
};
use crate::project::Project;
use genos_gizmo::Pixel;
use genos_input::{InputCode as Key, InputSystem};
use genos_mcp::{ProjectPicture, ProjectSession};
use genos_render::{Renderer, World};
use history::{History, Limit};
use paint::Layout;
use performance::Performance;
use std::{path::PathBuf, process::Command};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Home,
    Scene,
    Rendering,
    Scope,
    Performance,
    Meshes,
    Changes,
    History,
    Limit(&'static Limit),
    Scenes,
    Checkpoints,
    Choice(Setting),
    Reset,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Home => "Settings",
            Self::Scene => "Scene",
            Self::Rendering => "Rendering",
            Self::Scope => "Scope",
            Self::Performance => "Performance",
            Self::Meshes => "Meshes",
            Self::Changes => "Changes",
            Self::History => "History",
            Self::Limit(limit) => limit.label,
            Self::Scenes => "Choose scene",
            Self::Checkpoints => "Checkpoints",
            Self::Choice(_) => "Choose",
            Self::Reset => "Reset preferences?",
        }
    }
}

#[derive(Default)]
struct Location {
    page: Page,
    search: String,
    offset: usize,
    selected: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Page(Page),
    Setting(Setting),
    Pick(usize),
    Change(&'static str),
    Hold,
    Reset,
    Back,
    Info,
    Heading,
    Record(usize),
}

struct Row {
    label: String,
    item: Item,
}
impl Row {
    fn new(label: impl Into<String>, item: Item) -> Self {
        Self {
            label: label.into(),
            item,
        }
    }
    fn link(page: Page) -> Self {
        Self::new(page.title(), Item::Page(page))
    }
}

pub(super) enum Effect {
    None,
    Redraw,
    Edit(&'static str),
    Mesh(Command),
    Hold,
}
pub(super) struct Menu {
    pub prefs: Preferences,
    catalog: Catalog,
    open: bool,
    here: Location,
    stack: Vec<Location>,
    rows: Vec<Row>,
    metrics: Performance,
    history: History,
    slider: Option<(Setting, usize)>,
    pub message: Option<String>,
    pub holding: bool,
    pub held: usize,
}

pub(super) struct Input<'a> {
    pub keys: &'a InputSystem,
    pub at: Pixel,
    pub pressed: bool,
    pub down: bool,
    pub wheel: f32,
    pub size: [f32; 2],
}
impl Menu {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            prefs: Preferences::load(path),
            catalog: Catalog::default(),
            open: false,
            here: Location::default(),
            stack: Vec::new(),
            rows: Vec::new(),
            metrics: Performance::default(),
            history: History::default(),
            slider: None,
            message: None,
            holding: false,
            held: 0,
        }
    }
    pub fn visible(&self) -> bool {
        self.open
    }
    pub fn open(&mut self) {
        self.open = true;
        self.here = Location::default();
        self.stack.clear();
        self.message = self.prefs.warning().map(str::to_string);
        self.populate();
    }
    pub fn close(&mut self) {
        self.open = false;
        self.slider = None;
    }
    pub fn cancel_drag(&mut self) {
        self.slider = None;
    }
    pub fn back(&mut self) {
        self.message = None;
        if self.slider.take().is_some() {
            return;
        }
        if !self.here.search.is_empty() {
            self.search(String::new());
        } else if let Some(previous) = self.stack.pop() {
            self.here = previous;
            self.populate();
        } else {
            self.close();
        }
    }
    fn search(&mut self, s: String) {
        self.message = None;
        self.here.search = s;
        self.here.offset = 0;
        self.populate();
        self.here.selected = if self.here.search.is_empty() {
            None
        } else {
            self.rows.iter().position(|row| row.item != Item::Heading)
        };
    }
    fn move_selection(&mut self, down: bool, capacity: usize) {
        let selectable = |&i: &usize| self.rows[i].item != Item::Heading;
        let index = if down {
            let first = self.here.offset.min(self.rows.len().saturating_sub(1));
            let start = self.here.selected.map_or(first, |i| i + 1);
            (start..self.rows.len()).find(selectable)
        } else {
            let end = self.here.selected.unwrap_or(self.rows.len());
            (0..end.min(self.rows.len())).rev().find(selectable)
        };
        if let Some(i) = index {
            self.here.selected = Some(i);
            self.here.offset = self
                .here
                .offset
                .min(i)
                .max((i + 1).saturating_sub(capacity));
        }
    }
    fn populate(&mut self) {
        use Page::{
            Changes, Checkpoints, Choice, Home, Meshes, Performance, Rendering, Reset, Scene,
            Scenes, Scope,
        };
        let rows = &mut self.rows;
        rows.clear();
        let controls = |keys: &'static [Setting]| {
            keys.iter()
                .map(|&key| Row::new(self.prefs.control(key).label, Item::Setting(key)))
        };
        let query = self.here.search.to_lowercase();
        let documents = |names: &[String]| {
            names
                .iter()
                .enumerate()
                .filter(|(_, name)| query.is_empty() || name.to_lowercase().contains(&query))
                .map(|(i, name)| Row::new(name, Item::Pick(i)))
                .collect::<Vec<_>>()
        };
        match self.here.page {
            Home => {
                rows.extend(controls(&[Setting::Fps]));
                rows.extend([Scene, Rendering, Performance, Meshes, Changes].map(Row::link));
                rows.push(Row::new("Reset preferences", Item::Page(Reset)));
                if !self.here.search.is_empty() {
                    rows.extend(
                        [
                            Setting::SCENE,
                            Setting::FEATURES,
                            Setting::SCOPE,
                            &Setting::PERF[1..],
                            Setting::LIMITS,
                        ]
                        .into_iter()
                        .flat_map(controls),
                    );
                    rows.extend([Row::link(Scope), Row::link(Checkpoints)]);
                    rows.extend(change_rows(self.holding));
                }
            }
            Scene => {
                rows.push(Row::new("Scene", Item::Page(Scenes)));
                rows.push(Row::new("Checkpoint", Item::Page(Checkpoints)));
                rows.extend(controls(Setting::SCENE));
                rows.extend(controls(Setting::LIMITS));
                if !self.catalog.review().is_empty() {
                    rows.push(Row::new(self.catalog.review(), Item::Info));
                }
            }
            Rendering => {
                rows.extend(controls(Setting::FEATURES));
                rows.push(Row::link(Scope));
            }
            Scope => rows.extend(controls(Setting::SCOPE)),
            Performance => rows.extend(controls(Setting::PERF)),
            Changes => rows.extend(change_rows(self.holding)),
            Page::History => self.history.rows(rows),
            Page::Limit(limit) => {
                limit.options(rows, &query, self.history.value(limit));
                return;
            }
            Scenes => rows.extend(documents(self.catalog.scenes())),
            Meshes => rows.extend(documents(self.catalog.meshes())),
            Checkpoints => rows.extend(documents(self.catalog.checkpoints())),
            Choice(key) => rows.extend(
                (0..=self.prefs.control(key).max).map(|i| Row::new(key.option(i), Item::Pick(i))),
            ),
            Reset => {
                rows.push(Row::new("Keep current settings", Item::Back));
                rows.push(Row::new("Restore display defaults", Item::Reset));
            }
        }
        if !query.is_empty() && !matches!(self.here.page, Scenes | Meshes | Checkpoints) {
            rows.retain(|row| row.label.to_lowercase().contains(&query));
        }
    }

    fn enter(
        &mut self,
        page: Page,
        project: &Project,
        view: &ProjectPicture,
    ) -> Result<(), String> {
        if matches!(page, Page::Scene | Page::Meshes)
            || (page == Page::Checkpoints && self.here.page != Page::Scene)
        {
            self.catalog.refresh(project, view)?;
        }
        let next = Location {
            page,
            ..Location::default()
        };
        self.stack.push(std::mem::replace(&mut self.here, next));
        self.populate();
        Ok(())
    }
    fn choose(
        &mut self,
        index: usize,
        author: &ProjectSession,
        view: &ProjectPicture,
    ) -> Result<Effect, String> {
        match self.here.page {
            Page::Scenes => {
                self.catalog.open_scene(index, author)?;
                self.close();
                return Ok(Effect::Redraw);
            }
            Page::Checkpoints => {
                let mut picture = author.picture(None)?;
                self.catalog.jump(index, &mut picture)?;
                author.move_camera(picture.camera);
                self.close();
            }
            Page::Meshes => {
                let cmd = self.catalog.mesh_command(index)?;
                self.close();
                return Ok(Effect::Mesh(cmd));
            }
            Page::Choice(key) => {
                self.here.search.clear();
                self.back();
                return Ok(self.set(key, index));
            }
            Page::Limit(limit) => {
                self.history.set(limit, index, author)?;
                self.here.search.clear();
                self.back();
            }
            Page::Home
            | Page::Scene
            | Page::Rendering
            | Page::Scope
            | Page::Performance
            | Page::Changes
            | Page::History
            | Page::Reset => return Err(format!("No option for {}", view.name)),
        }
        Ok(Effect::None)
    }

    fn set(&mut self, key: Setting, value: usize) -> Effect {
        let result = self.prefs.set(key, value);
        if let Err(e) = result {
            self.message = Some(e);
        }
        if matches!(key, Setting::Fps | Setting::FpsHz | Setting::View | Setting::Antialias) {
            Effect::None
        } else {
            Effect::Redraw
        }
    }

    fn activate(
        &mut self,
        item: Item,
        project: &Project,
        view: &ProjectPicture,
        author: &ProjectSession,
    ) -> Result<Effect, String> {
        self.message = None;
        match item {
            Item::Page(p) => {
                if p == Page::History {
                    self.history.refresh(&author.history_status());
                }
                self.enter(p, project, view)?;
            }
            Item::Setting(key) => {
                let c = self.prefs.control(key);
                if c.kind == Kind::Toggle {
                    return Ok(self.set(key, usize::from(c.value == 0)));
                }
                self.enter(Page::Choice(key), project, view)?;
            }
            Item::Pick(index) => {
                project.verify()?;
                return self.choose(index, author, view);
            }
            Item::Change(name) => return Ok(Effect::Edit(name)),
            Item::Hold => {
                self.holding = !self.holding;
                self.populate();
                return Ok(Effect::Hold);
            }
            Item::Back => self.back(),
            Item::Reset => {
                let result = self.prefs.reset();
                self.open();
                if let Err(error) = result {
                    self.message = Some(error);
                }
                return Ok(Effect::Redraw);
            }
            Item::Info => self.message = Some(self.catalog.review().to_owned()),
            Item::Heading => (),
            Item::Record(i) => self.message = Some(self.history.records[i].detail.clone()),
        }
        Ok(Effect::None)
    }

    pub fn drive(
        &mut self,
        input: &Input<'_>,
        project: &Project,
        view: &ProjectPicture,
        author: &ProjectSession,
    ) -> Result<Effect, String> {
        if self.here.page == Page::History && self.history.stale() {
            self.history.refresh(&author.history_status());
            self.populate();
        }
        let layout = Layout::new(input.size, self);
        if let Some((key, _)) = self.slider {
            let value = layout.slider_value(input.at.x, self.prefs.control(key).max);
            if input.down {
                self.slider = Some((key, value));
                return Ok(Effect::None);
            }
            self.slider = None;
            return Ok(self.set(key, value));
        }
        if input.pressed {
            let Some(index) = layout.row(input.at, self.here.offset) else {
                if !layout.contains(input.at) {
                    self.close();
                } else if layout.back(input.at) {
                    self.back();
                } else if layout.clear(input.at) {
                    self.search(String::new());
                }
                return Ok(Effect::None);
            };
            self.here.selected = None;
            if let Some(row) = self.rows.get(index) {
                if let Item::Setting(key) = row.item {
                    let c = self.prefs.control(key);
                    if c.kind == Kind::Slider && input.at.x >= layout.track_start() {
                        let value = layout.slider_value(input.at.x, c.max);
                        if !input.down {
                            return Ok(self.set(key, value));
                        }
                        self.slider = Some((key, value));
                        return Ok(Effect::None);
                    }
                }
                return self.activate(row.item, project, view, author);
            }
        }
        if input.wheel != 0. {
            let end = self.row_count().saturating_sub(layout.capacity);
            self.here.offset = if input.wheel < 0. {
                (self.here.offset + 3).min(end)
            } else {
                self.here.offset.saturating_sub(3)
            };
            self.here.selected = None;
        }
        let keys = &input.keys.keyboard;
        if keys.pressed(Key::key_backspace) {
            let mut text = self.here.search.clone();
            text.pop();
            self.search(text);
        } else if let Some(c) = genos_ui::typed_char(input.keys) {
            if self.here.search.len() < 100 {
                self.search(format!("{}{c}", self.here.search));
            }
        } else if keys.pressed(Key::key_down) || keys.pressed(Key::key_up) {
            self.move_selection(keys.pressed(Key::key_down), layout.capacity);
        } else if let Some(row) = self.here.selected.and_then(|i| self.rows.get(i)) {
            if keys.pressed(Key::key_enter) {
                return self.activate(row.item, project, view, author);
            }
            if let Item::Setting(key) = row.item {
                let c = self.prefs.control(key);
                if keys.pressed(Key::key_left) {
                    return Ok(self.set(key, c.value.saturating_sub(1)));
                }
                if keys.pressed(Key::key_right) {
                    return Ok(self.set(key, (c.value + 1).min(c.max)));
                }
            }
        }
        Ok(Effect::None)
    }
    fn readings(&self) -> impl Iterator<Item = &(String, String)> {
        let query = self.here.search.to_lowercase();
        self.metrics.rows.iter().filter(move |(name, _)| {
            self.here.page == Page::Performance
                && (query.is_empty() || name.to_lowercase().contains(&query))
        })
    }
    fn row_count(&self) -> usize {
        (self.rows.len() + self.readings().count()).max(1)
    }
    pub fn performance(&mut self, renderer: &mut Renderer, world: &World, stall: f64) {
        if self.visible() && self.here.page == Page::Performance {
            self.metrics.update(renderer, world, stall);
        }
    }
}

fn change_rows(holding: bool) -> [Row; 5] {
    [
        Row::new("Undo", Item::Change("scene.undo")),
        Row::new("Redo", Item::Change("scene.redo")),
        Row::new("Undo agent change", Item::Change("scene.undo_agent")),
        Row::new(
            if holding {
                "Resume agent edits"
            } else {
                "Hold agent edits"
            },
            Item::Hold,
        ),
        Row::link(Page::History),
    ]
}
