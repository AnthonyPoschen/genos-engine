//! A separate render world keeps drafts off the map until the author saves.
mod input;
mod litter;
mod library;
mod patch;
mod ui;

use super::{Point, EditorInput, panel, EditorKey, Plant, ScreenRect, Value, Grass, Vec3, LiveScene, Brush, Draft, Mode, Link};
use genos_editor_dock::OrbitCamera;
use genos_foliage::grass::{Edge, EdgePattern};
use genos_scene::Camera;
use genos_ui::Rect;
use library::{Kind, Library, Row};
use patch::{Daylight, Patch};

#[derive(Clone, Copy, PartialEq)]
enum Slider {
    Blend,
    Time,
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Litter(usize),
    DebrisWeight(usize),
    Weight,
    Variance,
    Region,
    Grain(usize),
    Colour(usize, bool),
    Min,
    Max,
    Coverage(Kind),
    Seed,
    Density,
    Height,
}
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Litter(Option<usize>),
    Back,
    Discard,
    Save,
    Place,
    New(bool),
    Rename,
    Accept,
    Cancel,
    Group(usize),
    Terrain(usize),
    Row(usize),
    EditTerrain,
    Add,
    Pick(usize),
    Remove,
    Duplicate,
    ClearPlants,
    GroundOnly,
    Edges,
    Source(bool),
    Target(Option<usize>),
    Slide(Slider),
    Pattern(EdgePattern),
    Inherit,
    Ground(usize),
    Materials,
    NewMaterial,
    Regions,
    Change(Field, bool),
    EnterValue(Field),
    Scroll(usize, usize),
    View(usize),
    Zoom(bool),
}
enum Dialog {
    Numeric {
        field: Field,
        text: String,
        replace: bool,
    },
    Name {
        material: bool,
        group: bool,
        create: bool,
        text: String,
        replace: bool,
    },
    Choose,
    Discard,
}
pub(super) struct Studio {
    base: Value,
    original: Library,
    data: Library,
    group: Option<usize>,
    terrain: usize,
    row: usize,
    plant: usize,
    offset: [usize; 4],
    seed: u32,
    density: u32,
    height: f32,
    scene_dir: std::path::PathBuf,
    trees: Vec<String>,
    samples: Vec<(u32, u32, f32)>,
    patch: Option<Patch>,
    orbit: OrbitCamera,
    camera: Camera,
    cursor: Point,
    drag: bool,
    ground_only: bool,
    materials: bool,
    regions: bool,
    litter: Option<usize>,
    edges: bool,
    edge_target: Option<usize>,
    sliding: Option<Slider>,
    daylight: Daylight,
    hide_overlay: bool,
    edge_offset: usize,
    hits: Vec<(Rect, Action)>,
    view: Rect,
    dialog: Option<Dialog>,
    notice: String,
    failure: String,
    dirty_preview: bool,
}

pub(super) const FLOORS: [&str; 3] = ["grass", "litter", "dirt"];

impl Studio {
    fn new(
        grass: &Grass,
        panel: &mut panel::Panel,
        selected: Option<usize>,
        live: &LiveScene,
    ) -> Result<Self, String> {
        let data = Library::load(grass)?;
        for terrain in &data.terrains {
            panel.remember(&terrain.plants);
        }
        let group = selected
            .and_then(|id| grass.template(id))
            .and_then(|name| data.groups.iter().position(|g| g.name == name))
            .or_else(|| (!data.groups.is_empty()).then_some(0));
        let trees = panel
            .library
            .iter()
            .filter(|id| grass.is_tree_mesh(id))
            .cloned()
            .collect();
        let samples: Vec<_> = data
            .groups
            .iter()
            .map(|g| {
                let matching = |id: usize| grass.template(id) == Some(&g.name);
                selected
                    .filter(|i| matching(*i))
                    .or_else(|| (0..grass.strokes().len()).find(|i| matching(*i)))
                    .map_or((42, 180, 0.55), |id| {
                        let stroke = grass.strokes()[id];
                        (stroke.seed, stroke.density.clamp(1, 225), stroke.length[1])
                    })
            })
            .collect();
        let mut studio = Self {
            samples,
            base: grass.to_json(),
            original: data.clone(),
            data,
            group,
            terrain: 0,
            row: 0,
            plant: 0,
            offset: [group.unwrap_or(0), 0, 0, 0],
            seed: 42,
            density: 180,
            height: 0.55,
            trees,
            patch: None,
            orbit: OrbitCamera::default(),
            camera: Camera::new(0., 0., 0.),
            cursor: [0.; 2],
            drag: false,
            ground_only: false,
            materials: false,
            regions: false,
            litter: None,
            edges: false,
            edge_target: None,
            sliding: None,
            daylight: Daylight::new(live.scene()),
            scene_dir: super::scene_dir(live).to_owned(),
            hide_overlay: false,
            edge_offset: 0,
            hits: vec![],
            view: Rect {
                x: 0.,
                y: 0.,
                w: 0.,
                h: 0.,
            },
            dialog: None,
            notice: String::new(),
            failure: String::new(),
            dirty_preview: true,
        };
        studio.preset(0);
        if let Some(i) = group {
            (studio.seed, studio.density, studio.height) = studio.samples[i];
        }
        studio.refresh();
        Ok(studio)
    }

    fn preset(&mut self, index: usize) {
        let (distance, pitch, yaw) = match index {
            1 => (46., -genos_scene::PITCH_LIMIT, 0.),
            2 => (5., -0.29, 0.45),
            _ => (52., -0.78, 0.39),
        };
        self.orbit = OrbitCamera {
            distance,
            pitch,
            yaw,
            target: Vec3::new(0., 0.3, 0.),
        };
        self.pose();
    }
    fn set_hour(&mut self, hour: f32) {
        self.daylight.hour = hour;
        if let Some(patch) = &mut self.patch {
            patch.relight(&self.daylight);
        }
    }
    fn shift(&self) -> Vec3 {
        let right = Vec3::new(self.orbit.yaw.cos(), 0., self.orbit.yaw.sin());
        right * (self.orbit.distance * self.camera.view_tan * 0.11)
    }
    fn pose(&mut self) {
        let shift = self.shift();
        self.camera
            .set_pose(self.orbit.eye() + shift, self.orbit.yaw, self.orbit.pitch);
    }

    fn refresh(&mut self) {
        if !std::mem::take(&mut self.dirty_preview) {
            return;
        }
        self.failure.clear();
        if self.data.terrains.is_empty() {
            return;
        }
        let result = self
            .data
            .preview(
                self.group,
                self.terrain,
                self.seed,
                self.density,
                self.height,
            )
            .and_then(|history| match self.patch.as_mut() {
                Some(p) => p.refresh(&history),
                None => Patch::new(&history, self.trees.clone(), &self.daylight, &self.scene_dir)
                    .map(|p| self.patch = Some(p)),
            });
        if let Err(e) = result {
            self.failure = e;
        }
    }

    fn save(&mut self, live: &mut LiveScene) -> Result<(), String> {
        if !self.failure.is_empty() {
            return Err(self.failure.clone());
        }
        let current = live.terrain_grass().ok_or("No terrain")?.to_json();
        if self.base != current {
            return Err("Scene paint changed. Reopen Flora Studio.".into());
        }
        let history = self.data.history(&self.base)?;
        live.restore_grass(&history)?;
        if let Err(error) = live.save_grass() {
            live.restore_grass(&current)?;
            return Err(error);
        }
        self.base = live.terrain_grass().ok_or("No terrain")?.to_json();
        self.original = self.data.clone();
        self.notice = "Saved to scene".into();
        Ok(())
    }

    fn edge(&self) -> Edge {
        let t = &self.data.terrains[self.selected_terrain()];
        self.edge_target
            .and_then(|id| t.edges.get(&id))
            .copied()
            .unwrap_or(t.edge)
    }
    fn change_edge(&mut self, change: impl FnOnce(&mut Edge)) {
        let source = self.selected_terrain();
        let t = &mut self.data.terrains[source];
        let edge = if let Some(id) = self.edge_target {
            t.edges.entry(id).or_insert(t.edge)
        } else {
            &mut t.edge
        };
        change(edge);
        self.repaint_edges();
    }
    fn repaint_edges(&mut self) {
        let Some(patch) = &mut self.patch else {
            self.dirty_preview = true;
            return;
        };
        let result = self
            .data
            .preview(
                self.group,
                self.terrain,
                self.seed,
                self.density,
                self.height,
            )
            .and_then(|doc| patch.repaint_edges(&doc));
        if let Err(error) = result {
            self.failure = error;
        }
    }

    fn selected_terrain(&self) -> usize {
        self.group
            .map_or(self.terrain, |g| self.data.groups[g].rows[self.row].terrain)
    }
}

impl Brush {
    pub fn in_studio(&self) -> bool {
        self.studio.is_some()
    }
    pub fn open_studio(&mut self, live: &LiveScene) -> Result<(), String> {
        if self.dirty {
            return Err("Apply or cancel the zone edit first".into());
        }
        let grass = live
            .terrain_grass()
            .ok_or("Flora Studio needs a terrain scene")?;
        self.studio = Some(Box::new(Studio::new(
            grass,
            &mut self.panel,
            self.draft.id,
            live,
        )?));
        self.active = true;
        Ok(())
    }
    pub fn studio_preview(
        &mut self,
        camera: Option<Camera>,
        hour: Option<f32>,
        hide_overlay: bool,
    ) -> Result<(), String> {
        let s = self.studio.as_mut().ok_or("Open Flora Studio first")?;
        if let Some(hour) = hour {
            if !(0.0..24.0).contains(&hour) {
                return Err("Flora preview hour must be in [0, 24)".into());
            }
            s.set_hour(hour);
        }
        if let Some(camera) = camera {
            s.orbit.yaw = camera.yaw;
            s.orbit.pitch = camera.pitch;
            s.orbit.distance = camera.position.length().clamp(2., 75.);
            s.camera = camera;
            s.orbit.target = s.camera.position + s.orbit.forward() * s.orbit.distance - s.shift();
        }
        s.hide_overlay = hide_overlay;
        Ok(())
    }
    pub fn studio_overlay(&mut self, size: Point) -> Option<Vec<ScreenRect>> {
        self.studio.as_mut().map(|s| {
            if s.hide_overlay {
                vec![]
            } else {
                s.draw(&mut self.panel, size)
            }
        })
    }
    pub fn studio_view(&self) -> Option<(&genos_render::World, &Camera)> {
        let s = self.studio.as_ref()?;
        let patch = s.patch.as_ref()?;
        Some((
            if s.ground_only {
                patch.ground()
            } else {
                patch.world()
            },
            &s.camera,
        ))
    }
    pub fn studio_input(&mut self, live: &mut LiveScene, p: &EditorInput, focused: bool) -> bool {
        let Some(s) = self.studio.as_mut() else {
            return false;
        };
        let prev = std::mem::replace(&mut self.previous, p.buttons);
        if !focused {
            s.drag = false;
            s.sliding = None;
            return true;
        }
        let Some(action) = s.input(p, prev, &self.panel) else {
            return true;
        };
        if matches!(action, Action::Save | Action::Place) {
            if !s.failure.is_empty() {
                s.notice = "Fix the preview error first".into();
                return true;
            }
            if s.data == s.original {
                s.notice = "No unsaved template changes".into();
            } else {
                if let Err(e) = s.save(live) {
                    s.notice = e;
                    return true;
                }
                self.undo = None;
                self.draft = Draft::default();
                self.mode = Mode::Select;
            }
            if action == Action::Save {
                return true;
            }
        }
        let place = s
            .group
            .filter(|_| action == Action::Place)
            .map(|g| (s.data.groups[g].name.clone(), s.density, s.height));
        self.studio = None;
        self.reset();
        if let Some((name, density, height)) = place {
            if let Some(grass) = live.terrain_grass() {
                let link = match Link::load(grass, &name, 1.) {
                    Ok(link) => link,
                    Err(error) => {
                        self.note = error;
                        return true;
                    }
                };
                self.mode = Mode::Draw;
                self.draft.link = Some(link);
                self.draft.stroke.seed = super::zone_seed(Some(grass));
                self.draft.plant_layer = grass.is_plant_template(&name);
                self.draft.formation = grass.rock_formation(&name);
                self.draft.stroke.density = if self.draft.plant_layer { density.min(100) } else { density };
                self.draft.stroke.length = [height * 0.6, height];
            }
        }
        true
    }
}
