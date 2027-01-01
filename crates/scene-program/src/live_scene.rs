//! The open scene and the debug settings, for a window that draws its own
//! panel. The editor shows its Game and scene panel (`editor_menu.txt`) as
//! native dock controls: this gives it the rows (`panel`) and applies what a control
//! reports (`apply`) through the same code the lighting program's menu uses.
//! It draws nothing and reads no pointer.

use std::path::{Path, PathBuf};

use genos_debug::{Host, LoadPace};
use genos_foliage::{grass::{Grass, Stroke}, tree::Tree, Contact, Wind};
use genos_render::{Renderer, World};
use genos_scene::{saved::Overrides, Camera, Scene, Vec3};
use genos_scene_lib::{Kind, TerrainTree};
use genos_ui::{Action, PanelBlock};

use super::panel_actions::apply_setting;
use super::{
    editor_layout, jump_camera, load_menu_folds, load_menu_tab, loading_world, menu_folds,
    panel_blocks, panel_title, save_menu_tab, tab_id, tab_title,
    write_fold_names, App, MenuFold, MenuLine, Show,
};

mod bindings;
#[cfg(test)]
mod grass_tests;

/// Keep a released preview's trail moving with the editor clock.
pub(super) fn advance_water(scene: &mut Scene, dt: f32) {
    if !scene.water.is_empty() {
        scene.water_seconds += dt;
        scene.water.age_wakes(scene.water_seconds);
    }
}

/// The game scene directory selected by the launcher's `--scenes` option.
#[must_use]
pub fn game_scenes_dir() -> Option<std::ffi::OsString> {
    std::env::var_os("GENOS_SCENES").filter(|dir| !dir.is_empty())
}

/// The scene catalog: the scene files, then a game's own (`GENOS_SCENES`).
/// A name the list already has keeps its first file.
pub(crate) fn scene_entries() -> Result<Vec<genos_scene_lib::Entry>, String> {
    let mut entries = genos_scene_lib::load_dir(&genos_scene_lib::scenes_dir())?;
    if let Some(dir) = game_scenes_dir() {
        for entry in genos_scene_lib::load_dir(Path::new(&dir))? {
            if !entries.iter().any(|known| known.name == entry.name) {
                entries.push(entry);
            }
        }
    }
    Ok(entries)
}

/// What the panel shows this frame.
pub struct PanelModel {
    /// The open scene's name.
    pub title: String,
    /// Tabs, folds, and rows, with the live value of every control.
    pub blocks: Vec<PanelBlock>,
    /// The tab to open, set when the scene's menu state changed since the
    /// last model (the first model, or an agent's edit).
    pub tab: Option<u32>,
    /// Each fold's collapsed state, set when the scene's menu state changed.
    pub folds: Option<Vec<(u32, bool)>>,
}

/// The debug settings and the scene they act on.
pub struct LiveScene {
    app: App,
    menu: Vec<MenuLine>,
    bindings: bindings::Registry,
    folds: Vec<MenuFold>,
    out: PathBuf,
    tracked_collapsed: Option<Vec<String>>,
    tracked_tab: Option<String>,
    load_world: World,
    pending_edits: Option<(usize, Overrides)>,
    selected_models: ModelLayer,
}

/// Decoded models shared between a preview and its accepted spawn.
#[derive(Default)]
pub struct ModelLayer {
    models: std::collections::BTreeMap<PathBuf, genos_load::GltfScene>,
}

impl ModelLayer {
    /// Borrow a decoded source for one or more independent preview instances.
    ///
    /// # Errors
    /// Returns an error if the path cannot be resolved or the model cannot be loaded.
    pub fn load(&mut self, path: impl AsRef<Path>) -> Result<&genos_load::GltfScene, String> {
        let key = genos_load::model_path(path.as_ref()).canonicalize().map_err(|e| format!("{}: {e}", path.as_ref().display()))?;
        Ok(match self.models.entry(key) {
            std::collections::btree_map::Entry::Occupied(slot) => slot.into_mut(),
            std::collections::btree_map::Entry::Vacant(slot) => {
                let model = genos_load::load_gltf_file(slot.key()).map_err(|e| e.to_string())?;
                slot.insert(model)
            }
        })
    }

    /// Consume the matching source for a mutable instance, or load a cache miss.
    ///
    /// # Errors
    /// Returns an error if an uncached model cannot be loaded.
    pub fn take(&mut self, path: &Path) -> Result<genos_load::GltfScene, String> {
        if let Some(model) = genos_load::model_path(path).canonicalize().ok().and_then(|key| self.models.remove(&key)) {
            return Ok(model);
        }
        genos_load::load_gltf_file(path).map_err(|e| e.to_string())
    }
}

impl LiveScene {
    /// The most recently accepted preview, bounded to one pending selection.
    pub fn selected_models(&mut self) -> &mut ModelLayer {
        &mut self.selected_models
    }

    /// Record a runtime diagnostic in the current scene session log.
    pub fn log_session(&mut self, line: &str) {
        use std::io::Write as _;
        let _ = writeln!(self.app.log, "{line}");
    }

    /// Read the scene catalog and open `scene`. `out` keeps the folds and the
    /// tab between runs. Mesh scenes are not listed: the mesh viewer is
    /// `genos-mesh`.
    ///
    /// # Errors
    ///
    /// The catalog, the menu table, or the scene cannot be read.
    pub fn open(out: &Path, scene: &str) -> Result<Self, String> {
        Self::open_catalog(out, scene, scene_entries()?)
    }

    /// Load only the installed game's scene. The root also resolves script paths.
    ///
    /// # Errors
    /// The scene, its assets or the session directory could not be opened.
    pub fn open_game(root: &Path, scene: &Path, out: &Path) -> Result<Self, String> {
        let entry = genos_scene_lib::parse_path(&root.join(scene))?;
        std::fs::create_dir_all(out).map_err(|err| err.to_string())?;
        let log = std::fs::File::create(out.join("game.log")).map_err(|err| err.to_string())?;
        let app = App::open(vec![entry], root.to_path_buf(), log)?;
        Ok(Self::from_app(app, out, Vec::new(), bindings::Registry::default()))
    }

    fn open_catalog(out: &Path, scene: &str, mut entries: Vec<genos_scene_lib::Entry>) -> Result<Self, String> {
        std::fs::create_dir_all(out).map_err(|err| err.to_string())?;
        entries.retain(|entry| !matches!(entry.kind, Kind::Mesh { .. }));
        if entries.is_empty() {
            return Err("no scenes in debug/scenes".into());
        }
        let log = std::fs::File::create(out.join("dock.log")).map_err(|err| err.to_string())?;
        let first = entries
            .iter()
            .position(|entry| entry.name == genos_scene_lib::canonical(scene))
            .ok_or_else(|| format!("unknown scene {scene}"))?;
        entries.swap(0, first);
        let mut app = App::open(entries, genos_scene_lib::repo_root(), log)?;
        app.overlay_fog();
        app.overlay_particles();
        let menu = editor_layout()?;

        if let Some(names) = load_menu_folds(out) {
            app.scene().menu.collapsed = names;
        }
        if let Some(name) = load_menu_tab(out) {
            app.scene().menu.tab = name;
        }
        let bindings = bindings::Registry::new(&menu)?;
        Ok(Self::from_app(app, out, menu, bindings))
    }

    fn from_app(app: App, out: &Path, menu: Vec<MenuLine>, bindings: bindings::Registry) -> Self {
        let folds = menu_folds(&menu);
        Self {
            app,
            bindings,
            menu,
            folds,
            out: out.to_path_buf(),
            tracked_collapsed: None,
            tracked_tab: None,
            load_world: loading_world(),
            pending_edits: None,
            selected_models: ModelLayer::default(),
        }
    }

    /// Save only the fields the person just changed. A failed write stays
    /// pending for the next edit of this document.
    ///
    /// # Errors
    /// The viewed scene is changing, has no source file, or cannot be written.
    pub fn save_editor_edits(&mut self, name: &str, scene: &Scene, edits: &Overrides) -> Result<(), String> {
        if self.loading() || self.scene_name() != name {
            return Err(format!("cannot save {name} while another scene is loading or open"));
        }
        let changes = edits.for_source(scene, &self.app.authored)?;
        let index = self.app.index;
        let pending = self.pending_edits.get_or_insert_with(|| (index, Overrides::default()));
        if pending.0 != index {
            *pending = (index, Overrides::default());
        }
        pending.1.extend(&changes);
        let entry = &mut self.app.entries[index];
        let path = entry.path.as_deref().ok_or_else(|| format!("{name} has no scene file"))?;
        // Read again so later HDR, comment and unrelated field edits survive.
        let text = std::fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display()))?;
        let disk = genos_scene_lib::parse_str(&text).map_err(|err| format!("{}: {err}", path.display()))?;
        if disk.name != name || disk.kind != entry.kind {
            return Err(format!("{} now describes a different scene", path.display()));
        }
        let mut overrides = disk.overrides;
        overrides.merge_changes(&pending.1, &self.app.authored);
        let next = overrides.merge_into(&text);
        if let Some(stream) = &mut self.app.terrain {
            stream.save_children(path.parent().ok_or("missing scene folder")?, entry, scene)?;
        }
        if next != text {
            genos_scene_lib::replace_scene_text(path, &next)?;
        }
        entry.overrides = overrides;
        self.pending_edits = None;
        if self.app.terrain.is_some() {
            let (stream, world) = self.app.terrain_mut()?;
            stream.move_grades(world, scene)?;
        }
        Ok(())
    }

    /// What the debug tools and the MCP edit tools act on.
    pub fn host(&mut self) -> &mut dyn Host {
        &mut self.app
    }

    /// The open scene.
    #[must_use]
    pub fn scene(&self) -> &Scene {
        self.app.scene_ref()
    }

    /// Put `scene` in the open world, keeping the catalog entry.
    pub fn replace_scene(&mut self, mut scene: Scene) {
        if scene.water.same_columns(&self.scene().water) {
            scene.water.sync_wakes(&self.scene().water);
            scene.water_seconds = self.scene().water_seconds;
        }
        // Imported meshes, textures and baked fields belong to the render world.
        // Copying the editor's scene back on startup or during a preview must
        // preserve them. Fixed draws address walls and solids by index.
        if let Show::Still(world) = &mut self.app.show {
            if (world.gltf_surface.is_some() || self.app.terrain.is_some())
                && world.scene.wall_len() == scene.wall_len()
                && world.scene.solid_len() == scene.solid_len()
                && world.scene.ceiling.is_some() == scene.ceiling.is_some()
            {
                scene.sync_floor();
                world.scene = scene;
                if let Some(stream) = &self.app.terrain {
                    stream.sync_children(world);
                }
                return;
            }
        }
        let mut next = World::from_scene(scene);
        if let (Some(stream), Show::Still(previous)) = (&mut self.app.terrain, &mut self.app.show) {
            stream.move_to(previous, &mut next);
            stream.sync_children(&mut next);
        }
        self.app.show = Show::Still(next);
        // The placed meshes' rows came with the scene; their drawings did not.
        #[cfg(feature = "mesh")]
        {
            self.app.placements.rebuilt = true;
        }
    }

    /// What to draw: the open scene, or a dark room while one loads.
    #[must_use]
    pub fn world(&self) -> &World {
        if self.app.loading() {
            &self.load_world
        } else {
            self.app.world()
        }
    }

    /// The scene folder, parking checkpoint and vehicle settings, independent
    /// of the current camera or the scene's opening view.
    #[must_use]
    pub fn terrain_vehicle(&self) -> Option<(&Path, &genos_scene_lib::Checkpoint, &str)> {
        let entry = self.app.entry();
        let Kind::Terrain { vehicle: Some(vehicle), .. } = &entry.kind else {
            return None;
        };
        let dir = entry.path.as_deref().and_then(Path::parent).unwrap_or_else(|| Path::new("."));
        Some((dir, entry.checkpoint(&vehicle.checkpoint)?, &vehicle.setup))
    }

    /// Append or pose transient editor models after the streamed terrain slots.
    /// A scene reload or fixed topology change discards those models.
    pub fn terrain_world_mut(&mut self) -> Option<&mut World> {
        self.app.terrain_mut().ok().map(|(_, world)| world)
    }

    /// True while a scene is being read.
    #[must_use]
    pub fn loading(&self) -> bool {
        self.app.loading()
    }

    /// Counts the scenes opened since the start. A change means the editor's
    /// model is out of date.
    #[must_use]
    pub fn epoch(&self) -> u64 {
        self.app.load_epoch
    }

    /// The active catalog entry, including the project's terrain models and checkpoints.
    #[must_use]
    pub fn entry(&self) -> &genos_scene_lib::Entry {
        self.app.entry()
    }

    /// The open catalog scene's name.
    #[must_use]
    pub fn scene_name(&self) -> &str {
        &self.app.entry().name
    }

    /// Fixed scenery for this terrain scene, shared across streaming updates.
    #[must_use]
    pub fn terrain_obstacles(&self) -> Option<&std::sync::Arc<genos_terrain::collision::Obstacles>> {
        self.app.terrain.as_ref().map(|stream| &stream.ground.obstacles)
    }

    /// Original piece names and world object indices, one per material draw.
    /// Rebind after a topology edit. Hidden pieces retain their indices.
    #[must_use]
    pub fn terrain_piece_draws(&self, structure: &str) -> Vec<(&str, usize)> {
        self.app.terrain.as_ref().map_or_else(Vec::new, |s| s.piece_draws(structure))
    }

    /// Apply changes to terrain obstacles and advance visible collapses by `dt` seconds.
    pub fn sync_terrain_damage(&mut self, dt: f32) {
        if let (Some(stream), Show::Still(world)) = (&mut self.app.terrain, &mut self.app.show) {
            stream.sync_damage(world, dt);
        }
    }

    /// Detail residency after the latest terrain update, for opted-in scenes.
    #[must_use]
    pub fn scenery_stats(&self) -> Option<super::SceneryStats> {
        self.app.terrain.as_ref()?.scenery_stats()
    }

    /// Finish streaming the start of a fixed-tick replay before sampling its first wheel.
    ///
    /// # Errors
    /// The terrain or a requested tile could not load.
    pub fn prepare_terrain(&mut self, eye: genos_scene::Vec3) -> Result<(), String> {
        let (stream, world) = self.app.terrain_mut()?;
        stream.prepare([eye.x, eye.y, eye.z], world)
    }

    /// Cached planet frame for the finest streamed cell at this location.
    #[must_use]
    pub fn terrain_frame(&self, p: Vec3) -> Option<genos_math::curvature::CellFrame> {
        self.app.terrain.as_ref()?.frame_at(p)
    }

    /// Map selection can use the coarser landscape beyond collision residency.
    #[must_use]
    pub fn survey_height(&self, p: Vec3) -> Option<f32> {
        self.app.terrain.as_ref()?.ground.survey_height(p, self.world().scene.water.sea_level())
    }

    /// Height of the resident terrain, step or deck at this position.
    /// The eye or vehicle height selects the active floor and reachable decks.
    #[must_use]
    pub fn terrain_height(&self, eye: genos_scene::Vec3) -> Option<f32> {
        self.terrain_height_sampler()(eye)
    }

    /// Borrow only the resident ground for concurrent height queries.
    /// Scoped workers finish before the scene can stream the next tiles.
    pub fn terrain_height_sampler(&self) -> impl Fn(Vec3) -> Option<f32> + Sync + '_ {
        let ground = self.app.terrain.as_ref().map(|terrain| &terrain.ground);
        move |eye| ground?.height([eye.x, eye.y, eye.z])
    }

    /// Regional pack origins and sizes in cells, independent of streamed tiles.
    pub fn terrain_bounds(&self) -> impl Iterator<Item = ([i32; 2], [u32; 2])> + '_ {
        self.app.terrain.iter().flat_map(super::terrain::Stream::grid_bounds)
    }

    /// World width of one loaded terrain cell, or `None` without terrain.
    #[must_use]
    pub fn terrain_cell_m(&self) -> Option<f32> {
        Some(self.app.terrain.as_ref()?.cell_m())
    }

    /// Height on the resident Flora floor where a new plant fits. The
    /// caller also checks the brush history's explicit exclusion polygons.
    #[must_use]
    pub fn plant_ground(&self, x: f32, z: f32, radius: f32) -> Option<f32> {
        let stream = self.app.terrain.as_ref()?;
        let y = stream.foliage.plant_ground(&stream.ground, x, z, radius)?;
        let point = genos_scene::water::WidePos::new(x.into(), y.into(), z.into());
        if self.world().scene.water.sample(point, 0.).is_some_and(|w| w.surface_y >= point.y) {
            return None;
        }
        Some(y)
    }

    /// Resident patches and full brush history. Use `Grass::to_json` to save the paint.
    #[must_use]
    pub fn terrain_grass(&self) -> Option<&Grass> {
        Some(&self.app.terrain.as_ref()?.foliage.grass)
    }

    /// Paint on the opening checkpoint's terrain floor.
    ///
    /// # Errors
    /// The brush is invalid or its center has no resident terrain.
    pub fn paint_grass(&mut self, stroke: Stroke) -> Result<(), String> {
        self.paint_grass_mix(stroke, Vec::new())
    }

    /// Paint a weighted selection of built-in tufts and scene-relative plant GLBs.
    /// An empty list selects the default grass.
    ///
    /// # Errors
    /// The brush, mesh, or ground is invalid. Previous paint stays intact.
    pub fn paint_grass_mix(&mut self, stroke: Stroke, mix: Vec<(String, u32)>) -> Result<(), String> {
        self.paint_flora(stroke, mix, false)
    }

    /// Paint foliage with an optional leaf-litter ground layer.
    ///
    /// # Errors
    /// The brush, mesh, or ground is invalid. Previous paint stays intact.
    pub fn paint_flora(&mut self, stroke: Stroke, mix: Vec<(String, u32)>, litter: bool) -> Result<(), String> {
        let (stream, world) = self.app.terrain_mut()?;
        stream.foliage.paint(&stream.ground, world, stroke, mix, litter)
    }

    /// Append a Flora zone or brush stamp with per-entry scale ranges.
    ///
    /// # Errors
    /// Reject invalid geometry, unavailable models and unloaded brush centers.
    pub fn paint_flora_json(&mut self, value: &genos_json::Value) -> Result<(), String> {
        let (stream, world) = self.app.terrain_mut()?;
        stream.foliage.paint_json(&mut stream.ground, world, value)
    }

    /// Atomically replace the current scene's existing terrain-grass file.
    ///
    /// # Errors
    /// No paint file is configured, the file is missing or it cannot be written.
    pub fn save_grass(&self) -> Result<(), String> {
        self.app.terrain.as_ref().ok_or("no terrain")?.foliage.save()
    }

    /// Replace the paint with a saved brush history, including strokes outside the current view.
    ///
    /// # Errors
    /// The scene has no terrain or the history is invalid. Previous paint stays intact.
    pub fn restore_grass(&mut self, history: &genos_json::Value) -> Result<(), String> {
        let (stream, world) = self.app.terrain_mut()?;
        stream.foliage.restore(&mut stream.ground, world, history)
    }

    /// Draw a draft planting zone without changing saved paint or collisions.
    /// Pass an existing layer index to replace its visuals or omit the index
    /// to preview a new layer. Passing no zone restores the committed plants.
    ///
    /// # Errors
    /// The terrain, zone or referenced brush is unavailable or invalid.
    pub fn preview_plants(
        &mut self,
        zone: Option<(Option<usize>, &genos_json::Value)>,
    ) -> Result<(), String> {
        let (stream, world) = self.app.terrain_mut()?;
        stream.foliage.preview_plants(world, zone)
    }

    /// Return a stable scene index after the trees from the scene file.
    ///
    /// # Errors
    /// The height is invalid or the opening floor has no resident ground at (x, z).
    pub fn plant_tree(&mut self, x: f32, z: f32, height: f32, seed: u32) -> Result<usize, String> {
        let (stream, world) = self.app.terrain_mut()?;
        stream.foliage.plant(&stream.ground, world, TerrainTree::new(x, z, height, seed)?)
    }

    /// The current pose and damage of a resident tree. Indices start at zero in file order.
    #[must_use]
    pub fn terrain_tree(&self, index: usize) -> Option<&Tree> {
        self.app.terrain.as_ref()?.foliage.tree(index)
    }

    /// The resident trees in scene order, including damaged trees and new plantings.
    pub fn terrain_trees(&self) -> impl Iterator<Item = &Tree> {
        self.app.terrain.iter().flat_map(|stream| stream.foliage.trees())
    }

    /// Wind parameters and clock for consumers that sample the field on the GPU.
    #[must_use]
    pub fn terrain_wind(&self) -> (Wind, f32) {
        self.app.terrain.as_ref().map_or_else(Default::default, |stream| {
            (stream.foliage.wind, stream.foliage.time_s)
        })
    }

    /// Sample the wind at the current foliage time, or still air outside terrain scenes.
    #[must_use]
    pub fn terrain_wind_at(&self, position: Vec3) -> Vec3 {
        self.app.terrain.as_ref().map_or(Vec3::ZERO, |stream| {
            let foliage = &stream.foliage;
            foliage.wind.sample(position, foliage.time_s)
        })
    }

    /// Return the struck segment, or `None` if the point misses or the tree is absent.
    pub fn hit_tree(&mut self, index: usize, point: Vec3, impulse: Vec3) -> Option<usize> {
        let (stream, world) = self.app.terrain_mut().ok()?;
        stream.foliage.hit(world, index, point, impulse)
    }

    /// Edit the wind that the grass and trees sample on the next step.
    pub fn terrain_wind_mut(&mut self) -> Option<&mut Wind> {
        let (stream, _) = self.app.terrain_mut().ok()?;
        Some(&mut stream.foliage.wind)
    }

    /// The editor loads instance labels from the same entry as the scene.
    #[must_use]
    pub fn editor_overrides(&self) -> &Overrides {
        &self.app.entry().overrides
    }

    /// Take a finished scene load. The camera goes to the scene's first view.
    ///
    /// # Errors
    ///
    /// The scene failed to build.
    pub fn pump(&mut self, camera: &mut Camera, renderer: &mut Renderer) -> Result<(), String> {
        if self.finish_load(camera)? {
            renderer.reset_lighting_cache();
        }
        Ok(())
    }

    /// Finish a scene load started by [`Self::apply`] when there is no
    /// renderer to reset (tests).
    ///
    /// # Errors
    ///
    /// The scene failed to build.
    pub fn poll_load(&mut self, camera: &mut Camera) -> Result<(), String> {
        self.finish_load(camera).map(|_| ())
    }

    fn finish_load(&mut self, camera: &mut Camera) -> Result<bool, String> {
        self.app.overlay_fog();
        self.app.overlay_particles();
        if self.app.loading() && matches!(self.app.take_load()?, LoadPace::Ready) {
            self.pending_edits = None;
            jump_camera(&mut self.app, None, camera)?;
            return Ok(true);
        }
        if !self.app.loading() {
            self.app.stream_terrain(camera)?;
        }
        Ok(false)
    }

    /// Fraction of a walk step clear of wood. Match the standing
    /// hull used by terrain scenery and leave room to move away from contact.
    #[must_use]
    pub fn tree_walk_fraction(&self, start: Vec3, end: Vec3) -> f32 {
        use genos_foliage::tree::SweepBox;
        let hull = |eye| SweepBox::new(
            genos_math::Mat4::from_translation(eye - Vec3::Y * genos_scene::CAMERA_HEIGHT),
            Vec3::Y * 1.04,
            Vec3::new(0.3, 0.8, 0.3),
        );
        let delta = end - start;
        let a = hull(start);
        let b = hull(end);
        self.terrain_trees()
            .filter_map(|tree| tree.sweep_walker(a, b))
            .filter(|hit| delta.dot(hit.normal) < 0.)
            .map(|hit| (hit.time - 0.01 / delta.length().max(0.01)).max(0.))
            .fold(1., f32::min)
    }

    /// Resolve each swept chassis against the resident trees while sampling
    /// ground at the same simulation tick. Finish with `advance_with_wheels`.
    pub fn with_terrain_physics(
        &mut self,
        drive: impl FnOnce(&dyn Fn(Vec3) -> Option<f32>, &mut [&mut Tree]),
    ) {
        if let Ok((stream, _)) = self.app.terrain_mut() {
            let height = |p: Vec3| stream.ground.height([p.x, p.y, p.z]);
            drive(&height, &mut stream.foliage.resident_trees());
        }
    }

    /// Advance wind and loose wood after chassis contacts. Wheels displace
    /// grass without applying a second impact to the tree.
    pub fn advance_with_wheels<'a>(&mut self, dt: f32, steps: impl IntoIterator<Item = (f32, &'a [Contact])>) {
        self.advance_with_physics(dt, []);
        if let Ok((stream, world)) = self.app.terrain_mut() {
            stream.foliage.step_wheels(world, steps);
        }
    }

    /// Advance water, sunlight and foliage without moving bodies.
    pub fn advance(&mut self, dt: f32) {
        self.advance_with_contacts(dt, &[]);
    }

    /// Advance the scene once. Sample each body's contact for both grass and trees.
    pub fn advance_with_contacts(&mut self, dt: f32, contacts: &[Contact]) {
        self.advance_with_physics(dt, [(dt, contacts)]);
    }

    /// Advance water and sunlight by `dt`, sampling foliage at each physics tick.
    pub fn advance_with_physics<'a>(&mut self, dt: f32, steps: impl IntoIterator<Item = (f32, &'a [Contact])>) {
        if !self.app.loading() && matches!(self.app.show, Show::Still(_)) {
            self.app.advance(dt, steps);
        }
    }

    /// The first view of the open scene, for the camera.
    ///
    /// # Errors
    ///
    /// The scene has no first view.
    pub fn opening_view(&mut self, camera: &mut Camera) -> Result<(), String> {
        jump_camera(&mut self.app, None, camera)
    }

    /// The rows to show now, from the menu table and the live values.
    pub fn panel(&mut self, tools: &genos_debug::Tools) -> PanelModel {
        let menu = self.app.scene().menu.clone();
        let folds = (self.tracked_collapsed.as_ref() != Some(&menu.collapsed)).then(|| {
            self.folds
                .iter()
                .map(|fold| (fold.id, menu.collapsed.iter().any(|name| name == &fold.key)))
                .collect()
        });
        self.tracked_collapsed = Some(menu.collapsed);
        let tab = (self.tracked_tab.as_ref() != Some(&menu.tab) && !menu.tab.is_empty())
            .then(|| tab_id(&menu.tab));
        self.tracked_tab = Some(menu.tab);
        let fps_menu = self.app.scene().fps_counter.effective();
        PanelModel {
            title: panel_title(&self.app),
            blocks: panel_blocks(&self.app, tools.view_mode(), &fps_menu, &self.menu),
            tab,
            folds,
        }
    }

    /// Apply what the controls reported: sliders, choices, toggles, and
    /// presses. A scene switch starts a load; [`Self::pump`] finishes it.
    ///
    /// # Errors
    ///
    /// A setting or a scene switch failed.
    pub fn apply(
        &mut self,
        actions: &[Action],
        camera: &mut Camera,
        tools: &mut genos_debug::Tools,
        mut renderer: Option<&mut Renderer>,
    ) -> Result<(), String> {
        for action in actions {
            apply_setting(action, &mut self.app, camera, tools, renderer.as_deref_mut())?;
        }
        Ok(())
    }

    /// The panel opened tab `id`: the scene keeps its name, and so does the
    /// next run.
    ///
    /// # Errors
    ///
    /// The tab name cannot be written.
    pub fn set_tab(&mut self, id: u32) -> Result<(), String> {
        let Some(name) = tab_title(&self.menu, id).map(str::to_string) else {
            return Ok(());
        };
        if self.app.scene().menu.tab != name {
            save_menu_tab(&self.out, &name)?;
            self.app.scene().menu.tab.clone_from(&name);
        }
        self.tracked_tab = Some(name);
        Ok(())
    }

    /// The panel folded or opened section `id`.
    ///
    /// # Errors
    ///
    /// The fold names cannot be written.
    pub fn set_fold(&mut self, id: u32, collapsed: bool) -> Result<(), String> {
        let Some(key) = self.folds.iter().find(|fold| fold.id == id).map(|fold| fold.key.clone())
        else {
            return Ok(());
        };
        let mut names = self.app.scene().menu.collapsed.clone();
        names.retain(|name| name != &key);
        if collapsed {
            names.push(key);
        }
        write_fold_names(&self.out, &names)?;
        self.app.scene().menu.collapsed.clone_from(&names);
        self.tracked_collapsed = Some(names);
        Ok(())
    }

    /// Fog density enabled flag, for the click check.
    #[must_use]
    pub fn fog_enabled(&self) -> bool {
        self.app.scene_ref().fog.enabled
    }
}

#[test]
fn scene_edits_survive_switch_and_restart_without_overwriting_defaults() -> Result<(), String> {
    use std::fs;

    let out = std::env::temp_dir().join(format!("genos-reopen-{}", std::process::id()));
    fs::create_dir_all(&out).map_err(|err| err.to_string())?;
    let path = out.join("room.scene");
    let source = "name room\nkind rhai\nrhai examples/stress/scenes/room.rhai\n\
                  checkpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\n";
    let write = |text: &str| fs::write(&path, text).map_err(|err| err.to_string());
    write(source)?;
    fs::write(out.join("other.scene"), source.replace("name room", "name other"))
        .map_err(|err| err.to_string())?;
    let open = || LiveScene::open_catalog(&out, "room", genos_scene_lib::load_dir(&out)?);
    let mut live = open()?;
    let defaults = live.scene().clone();
    let mut tuned = defaults.clone();
    tuned.light_mut(0).color = [0.5, 1.0, 1.5];
    let mut lamp = Overrides::default();
    lamp.update(&defaults, &tuned)?;
    let handle = tuned.light_handle(0).ok_or("missing light")?;
    lamp.rename(&tuned, handle, "Light #3 // West")?;
    assert!(live.save_editor_edits("other", &tuned, &lamp).is_err());
    // A changed source must not receive another scene's edits. A later
    // successful drag retries the unsaved light and keeps a new comment.
    let wrong = source.replace("name room", "name replaced");
    write(&wrong)?;
    assert!(live.save_editor_edits("room", &tuned, &lamp).is_err());
    assert_eq!(fs::read_to_string(&path).map_err(|err| err.to_string())?, wrong);
    let edited_source = format!("{source}# keep this\nwater lake 2 1 0 0 8 0 8 8 0 8\n");
    write(&edited_source)?;
    let mut moved = tuned.clone();
    let solid = moved.solid_handle(0).ok_or("missing solid")?;
    moved.set_field(solid, "x", "3.25").map_err(|err| err.to_string())?;
    let mut drag = Overrides::default();
    drag.update(&tuned, &moved)?;
    live.save_editor_edits("room", &moved, &drag)?;
    let opening = live.epoch();
    live.host().load_scene("other")?;
    assert_ne!(live.epoch(), opening);
    assert!(live.editor_overrides().instance_names(live.scene()).next().is_none());
    assert_eq!(live.scene().light(0).color, defaults.light(0).color);
    let other = live.epoch();
    live.host().begin_load("room")?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while matches!(live.host().poll_load()?, LoadPace::Pending) {
        assert!(std::time::Instant::now() < deadline, "scene load timed out");
        std::thread::yield_now();
    }
    assert_ne!(live.epoch(), other);
    assert_eq!(live.scene().light(0).color, tuned.light(0).color);
    drop(live);
    let mut boot = open()?;
    assert_eq!(
        boot.editor_overrides().instance_names(boot.scene()).collect::<Vec<_>>(),
        [(handle, "Light #3 // West")]
    );
    assert_eq!(boot.scene().light(0).color, tuned.light(0).color);
    assert_eq!(boot.scene().local_transform(solid), moved.local_transform(solid));
    let point = genos_scene::water::WidePos::new(4.0, 1.5, 4.0);
    let lake = boot.scene().water.sample(point, 0.0).ok_or("editor save lost the lake")?;
    assert!((lake.immersion - 0.5).abs() < 1e-6);
    let mut undo = Overrides::default();
    undo.update(boot.scene(), &defaults)?;
    undo.rename(boot.scene(), handle, "Light 1")?;
    boot.save_editor_edits("room", &defaults, &undo)?;
    assert_eq!(fs::read_to_string(&path).map_err(|err| err.to_string())?, edited_source);
    assert_eq!(open()?.scene().light(0).color, defaults.light(0).color);
    fs::remove_dir_all(out).map_err(|err| err.to_string())
}

#[test]
fn water_in_the_open_world_keeps_its_clock_across_editor_edits() -> Result<(), String> {
    use genos_scene::water::WidePos;
    let out = std::env::temp_dir().join(format!("genos-water-clock-{}", std::process::id()));
    let entry = genos_scene_lib::parse_str(
        "name water\nkind rhai\nrhai examples/stress/scenes/room.rhai\n\
         checkpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\n\
         water ocean 2 80 1 0 0.5 8 2 0\n\
         water river 100 12 0 10 2 1 120 10 0 14 4 3\n",
    )?;
    let mut live = LiveScene::open_catalog(&out, "water", vec![entry])?;
    let mut edited = live.scene().clone();
    let deck = WidePos::new(110.0, 18.0, 0.0);
    let river = live.world().scene.water.sample(deck, 0.0).ok_or("missing river")?;
    assert!((river.immersion + 7.0).abs() < 1e-5);
    assert!((river.depth - 3.0).abs() < 1e-5);
    assert!(river.velocity.x > 1.9);
    live.advance(1.0);
    live.advance(0.0);
    assert_eq!(live.scene(), &edited, "a water tick counted as an editor change");
    edited.light_mut(0).color = [0.5; 3];
    let mut appearance = edited.water.appearance(0).ok_or("missing ocean")?;
    appearance.clarity = 0.4;
    edited.water.set_appearance(0, appearance)?;
    live.replace_scene(edited);
    assert_eq!(live.scene().water.appearance(0), Some(appearance));
    let scene = &live.world().scene;
    let wave = scene.water.sample(WidePos::ZERO, scene.water_seconds).ok_or("missing ocean")?;
    assert!((wave.surface_y - 1.5).abs() < 1e-5);
    let mut other = scene.clone();
    other.water = genos_scene::water::Water::new();
    other.water_seconds = 0.0;
    live.replace_scene(other);
    assert!(live.scene().water_seconds.abs() < 1e-6, "water time leaked across scenes");
    std::fs::remove_dir_all(out).map_err(|err| err.to_string())
}

#[test]
fn an_editor_light_edit_keeps_the_imported_draws() -> Result<(), String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../load/fixtures/tri.gltf");
    let model = genos_load::load_gltf_file(path).map_err(|e| e.to_string())?;
    let out = std::env::temp_dir().join(format!("genos-scene-edit-{}", std::process::id()));
    std::fs::create_dir(&out).map_err(|e| e.to_string())?;
    let mut live = LiveScene::open(&out, "room")?;
    let mut world = World::from_scene(live.scene().clone());
    let pose = genos_render::identity_pose();
    let imported = world.add_gltf(&model, &pose, false);
    assert_eq!(imported.len(), 1);
    world.keep_gltf_surface(&model, &pose);
    let count = world.objects.len();
    live.app.show = Show::Still(world);
    let mut scene = live.scene().clone();
    let color = [0.23, 0.41, 0.8];
    scene.light_at_mut(0).ok_or("missing room light")?.color = color;
    live.replace_scene(scene);
    assert_eq!(live.world().objects.len(), count);
    assert!(live.world().gltf_surface.is_some());
    assert_eq!(live.scene().light_at(0).map(|l| l.color), Some(color));
    std::fs::remove_dir_all(out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod terrain_damage;

#[cfg(test)]
mod terrain_tests {
    use super::LiveScene;
    use genos_render::DrawKind;
    use genos_scene::{Camera, Ceiling};
    use std::fs;
    use std::time::{Duration, Instant};

    #[test]
    fn terrain_child_moves_one_draw_and_its_collision_across_boots() -> Result<(), Box<dyn std::error::Error>> {
        use genos_scene::{saved::Overrides, Vec3};
        use genos_terrain::collision::Hull;

        let dir = std::env::temp_dir().join(format!("genos-terrain-child-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let raw = dir.join("flat.r16");
        fs::write(&raw, vec![0; 257 * 257 * 2])?;
        let terrain = dir.join("flat.terrain");
        if terrain.exists() {
            fs::remove_file(&terrain)?;
        }
        genos_terrain::pack(&raw, &terrain, [0, 0], [1, 1], [0., 1.])?;
        let vertices = [0_f32, 0., 0., 0., 4., 0., 4., 0., 0.];
        fs::write(
            dir.join("s.bin"),
            vertices.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>(),
        )?;
        fs::write(
            dir.join("hall.gltf"),
            r#"{
            "asset":{"version":"2.0"},
            "buffers":[{"uri":"s.bin","byteLength":36}],
            "bufferViews":[{"buffer":0,"byteLength":36}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
            "nodes":[
                {"name":"Hall","translation":[100,0,100],"children":[1,2]},
                {"mesh":0,"name":"Panel.solid","translation":[10,0,0]},
                {"mesh":0,"name":"Panel.solid","translation":[20,0,0]}
            ]
        }"#,
        )?;
        let path = dir.join("hall.scene");
        fs::write(&path, "name hall\nkind terrain\nterrain flat.terrain\nterrain-model hall.gltf\ncheckpoint start 100 2 95 yaw 0\ncheck start mean 1\n")?;
        let open = || LiveScene::open_catalog(&dir, "hall", genos_scene_lib::load_dir(&dir)?);
        let mut live = open()?;
        let blocked = |live: &LiveScene, x| {
            let at = |z| Hull::walker(Vec3::new(x, 0., z));
            live.terrain_obstacles().unwrap().sweep(at(98.), at(102.)).is_some()
        };
        let drawn = |live: &LiveScene, x: f32| {
            live.world().objects.iter().any(|o|
            matches!(&o.kind, DrawKind::Mesh{pose,..} if (pose[12] - x).abs() < 0.001 && (o.bounds.center[0] - (x+2.)).abs() < 0.001))
        };
        assert!(blocked(&live, 111.) && !blocked(&live, 131.));
        assert_eq!(live.plant_ground(111., 100., 0.25), None);
        assert_eq!(live.plant_ground(111., 99.8, 0.25), None);
        assert_eq!(live.plant_ground(111., 99.5, 0.25), Some(0.));
        assert_eq!(live.plant_ground(-1., 99.5, 0.25), None);
        let mut edited = live.scene().clone();
        let handle = edited.models().next().unwrap().0;
        use genos_terrain::grade::{Grades, Modifier};
        let grade_path = path.with_extension("grades.json");
        let source = edited.models().next().unwrap().1.source.clone();
        Grades {
            modifiers: vec![Modifier {
                id: "panel foundation".into(),
                points: vec![[110., 99.], [114., 99.], [114., 101.], [110., 101.]],
                follow: Some((source, [110., 0., 100.])),
                height: 0.25,
                ..Modifier::default()
            }],
        }
        .save(&grade_path)?;
        live.reload_grades()?;
        let foundation = |scene: &LiveScene, x| scene.terrain_height(Vec3::new(x, 2., 100.));
        assert_eq!(foundation(&live, 111.), Some(0.25));
        edited.set_field(handle, "x", "130")?;
        let mut edits = Overrides::default();
        edits.update(live.scene(), &edited)?;
        let original = live.scene().clone();
        live.replace_scene(edited.clone());
        assert!(drawn(&live, 130.) && !drawn(&live, 110.) && drawn(&live, 120.));
        live.replace_scene(original);
        assert!(drawn(&live, 110.) && !drawn(&live, 130.) && drawn(&live, 120.));
        live.replace_scene(edited.clone());
        assert!(drawn(&live, 130.) && !drawn(&live, 110.) && drawn(&live, 120.));
        live.save_editor_edits("hall", &edited, &edits)?;
        assert!(blocked(&live, 131.) && !blocked(&live, 111.));
        assert_eq!(foundation(&live, 111.), Some(0.));
        assert_eq!(foundation(&live, 131.), Some(0.25));
        drop(live);
        let reopened = open()?;
        assert_eq!(foundation(&reopened, 131.), Some(0.25));
        assert!(drawn(&reopened, 130.) && !drawn(&reopened, 110.) && drawn(&reopened, 120.));
        assert!(blocked(&reopened, 131.) && !blocked(&reopened, 111.) && blocked(&reopened, 121.));
        drop(reopened);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    fn bounds(live: &LiveScene) -> Option<[f32; 3]> {
        let mut bounds: Option<[f32; 3]> = None;
        for object in &live.world().objects {
            if !object.hidden && matches!(&object.kind, DrawKind::Terrain { patch, .. } if patch.is_regional()) {
                let b = &object.bounds;
                let min = b.center[0] - b.half[0];
                let max = b.center[0] + b.half[0];
                let span = bounds.get_or_insert([min, max, b.center[1]]);
                span[0] = span[0].min(min);
                span[1] = span[1].max(max);
                if (span[2] - b.center[1]).abs() > 0.01 {
                    return None;
                }
            }
        }
        bounds
    }

    fn travel(live: &mut LiveScene, x: f32, y: f32, expected: Option<[f32; 3]>) -> Result<(), String> {
        let mut camera = Camera::new(x, 32.0, 0.0);
        camera.position.y = y;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            live.poll_load(&mut camera)?;
            if bounds(live) == expected {
                return Ok(());
            }
            if Instant::now() > deadline {
                return Err(format!("view ({x}, {y}) {:?} expected {expected:?}", bounds(live)));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn terrain_foliage_follows_residency_and_keeps_damage_across_edits() -> Result<(), Box<dyn std::error::Error>> {
        use genos_foliage::{grass::Stroke, Contact};
        use genos_scene::Vec3;

        let dir = std::env::temp_dir().join(format!("genos-meadow-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let raw = dir.join("flat.r16");
        let packed = dir.join("flat.terrain");
        fs::write(&raw, vec![0; 257 * 257 * 2])?;
        if packed.exists() {
            fs::remove_file(&packed)?;
        }
        genos_terrain::pack(&raw, &packed, [0, 0], [1, 1], [7.0, 24.0])?;
        let scene = dir.join("meadow.scene");
        let text = "name meadow\nkind terrain\ncheckpoint hill 32 16 32 yaw 0\ncheck hill mean 1\n\
                    terrain-level 0 500 5 flat.terrain\nterrain-level -100 0 -95 flat.terrain\n";
        fs::write(&scene, text)?;
        let open = || LiveScene::open_catalog(&dir, "meadow", genos_scene_lib::load_dir(&dir)?);
        let visible = |live: &LiveScene| live.world().objects.iter().filter(|object| {
            !object.hidden && matches!(object.kind, DrawKind::Mesh { .. } | DrawKind::SkinnedMesh { .. })
        }).count();
        let brush = Stroke {
            center: [32., 32.], radius: 5., seed: 13, length: [0.25, 0.65], width: 0.025, density: 64,
        };
        let mut live = open()?;
        assert!(live.plant_tree(-4., 32., 5., 1).is_err());
        live.paint_grass(brush)?;
        let grass = live.terrain_grass().ok_or("missing paint")?;
        let count = grass.root_count();
        assert!(count > 0);
        // The draw check below requires at least one whole tuft inside the brush.
        assert!(grass.clumps().next().is_some());
        assert!(grass.batches().flat_map(genos_foliage::strand::Batch::roots)
            .all(|root| (root.position.y - 12.).abs() < 0.001));
        let saved = grass.to_json();
        fs::write(dir.join("paint.json"), genos_json::encode(&saved))?;
        assert!(live.restore_grass(&genos_json::Value::Null).is_err());
        assert_eq!(live.terrain_grass().ok_or("lost paint")?.root_count(), count);
        let slots = live.world().objects.len();
        live.paint_grass(Stroke { density: 0, ..brush })?;
        assert_eq!(visible(&live), 0);
        live.restore_grass(&saved)?;
        assert!(visible(&live) > 0);
        assert_eq!(live.world().objects.len(), slots);

        fs::write(&scene, format!("{text}terrain-grass paint.json\nterrain-tree 32 32 5 7\nterrain-wind 8 0 0 0 11\n"))?;
        let mut live = open()?;
        assert_eq!(live.terrain_grass().ok_or("missing sidecar")?.root_count(), count);
        let root = Vec3::new(32., 12., 32.);
        let tree = live.terrain_tree(0).ok_or("missing tree")?;
        assert_eq!(tree.segments()[0].start, root);
        let tip = tree.segments()[3].end;
        let rest = live.world().skins.clone();
        live.advance(0.25);
        assert_ne!(live.world().skins, rest);
        assert!(live.terrain_tree(0).ok_or("missing tree")?.segments()[3].end.x > tip.x);
        assert!(live.terrain_grass().ok_or("grass")?.batches().any(|p| p.offsets()[0].x > 0.));
        let second = live.plant_tree(36., 32., 5., 8)?;
        assert_eq!(live.terrain_trees().count(), 2);
        let command = |live: &mut LiveScene, name, args: &str| {
            let mut camera = Camera::opening();
            live.host().scene_command(name, &genos_json::parse(args)?, &mut camera, 1.)
                .ok_or("missing terrain command")?
        };
        let report = command(&mut live, "foliage_snapshot", r#"{"dump":true}"#)?;
        assert_eq!(report.get("paint"), Some(&saved));
        command(&mut live, "foliage_wind", r#"{"x":-3}"#)?;
        let mut fern = brush.to_json();
        if let genos_json::Value::Object(fields) = &mut fern {
            fields.push(("ground".into(), genos_json::Value::String("litter".into())));
        }
        command(&mut live, "foliage_paint", &genos_json::encode(&fern))?;
        let painted = live.terrain_grass().ok_or("missing brush")?;
        assert!(painted.is_litter(painted.strokes().len() - 1));
        let erase = genos_json::encode(&Stroke { density: 0, ..brush }.to_json());
        let erased = command(&mut live, "foliage_paint", &erase)?;
        assert_eq!(erased.get("roots"), Some(&genos_json::int(0)));
        let hit = command(&mut live, "foliage_hit", r#"{"tree":1,"point":[36,13,32],"impulse":[500,0,0]}"#)?;
        assert_eq!(hit.get("joint"), Some(&genos_json::int(0)));
        assert!(live.terrain_tree(second).ok_or("missing tree")?.segments()[0].broken);
        command(&mut live, "foliage_restore", "{}")?;
        let restored = command(&mut live, "foliage_stats", r#"{"tree":1,"dump":true}"#)?;
        assert_eq!(restored.get("paint"), Some(&saved));
        assert_eq!(restored.get("wind"), report.get("wind"));
        assert_eq!(restored.get("breaks"), Some(&genos_json::int(0)));
        let point = root + Vec3::Y;
        assert_eq!(live.hit_tree(0, point, Vec3::X * 500.), Some(0));
        let contact = Contact { center: Vec3::new(35.8, 13., 32.), velocity: Vec3::X * 20., radius: 0.5, mass: 1000. };
        let mut sampled = false;
        live.with_terrain_physics(|height, trees| {
            sampled = true;
            assert_eq!(height(root), Some(root.y));
            assert_eq!(trees.len(), 2);
            assert!(trees[0].segments()[0].broken);
        });
        assert!(sampled);
        // Even a wheel overlapping a trunk cannot reapply a chassis impact.
        live.advance_with_wheels(0.1, [(0.1, &[contact][..])]);
        assert!(!live.terrain_tree(second).ok_or("missing second tree")?.segments()[0].broken);
        live.advance_with_physics(0.1, []);
        assert!(!live.terrain_tree(second).ok_or("missing second tree")?.segments()[0].broken);
        let wind = live.terrain_wind_mut().ok_or("missing wind")?;
        wind.gust = 0.5;
        let wind = *wind;
        live.advance_with_physics(0., [(0.1, &[contact][..]), (0.1, &[][..])]);
        assert!((live.terrain_wind_at(root) - wind.sample(root, 0.55)).length() < 1e-5);
        assert!(live.terrain_tree(second).ok_or("missing second tree")?.segments()[0].broken);
        let draws = visible(&live);
        let mut changed = live.scene().clone();
        changed.ceiling = Some(Ceiling { height: 100., color: [1.; 3] });
        live.replace_scene(changed);
        live.advance(0.1);
        assert_eq!(visible(&live), draws);
        let slots = live.world().skins.len();
        travel(&mut live, 32., -10., Some([0., 256., -88.]))?;
        assert_eq!(visible(&live), 0);
        assert!(live.terrain_tree(0).is_none());
        assert_eq!(live.terrain_trees().count(), 0);
        assert!(live.world().skins.iter().all(Vec::is_empty));
        assert!(live.world().objects.iter().all(|object| match &object.kind {
            DrawKind::SkinnedMesh { vertices, .. } => vertices.is_empty(),
            _ => true,
        }));
        travel(&mut live, 32., 16., Some([0., 256., 12.]))?;
        assert_eq!(live.world().skins.len(), slots);
        assert_eq!(visible(&live), draws);
        assert!(live.terrain_tree(0).ok_or("lost tree")?.segments()[0].broken);
        assert_eq!(live.terrain_trees().count(), 2);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn terrain_foliage_tracks_a_descent_inside_a_single_survey_tile() -> Result<(), Box<dyn std::error::Error>> {
        // Changing altitude without streaming new ground must still update the guides.
        let dir = std::env::temp_dir().join(format!("genos-flight-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let raw = dir.join("flat.r16");
        let packed = dir.join("flat.terrain");
        fs::write(&raw, vec![0; 257 * 257 * 2])?;
        genos_terrain::pack(&raw, &packed, [0, 0], [1, 1], [0., 1.])?;
        fs::write(dir.join("field.json"),
            r#"{"strokes":[{"center":[8192,8192],"radius":12000,"density":240,"length":[0.2,0.5],"width":0.03,"seed":7}]}"#)?;
        fs::write(dir.join("survey.scene"),
            "name survey\nkind terrain\nterrain flat.terrain\nterrain-spacing 64\nterrain-grass field.json\n\
             checkpoint sky 8192 2300 8192 yaw 0\ncheck sky mean 1\n")?;
        let mut live = LiveScene::open_catalog(&dir, "survey", genos_scene_lib::load_dir(&dir)?)?;
        let mut camera = Camera::new(8192., 8192., 0.);
        let mut counts = Vec::new();
        for height in [2300., 1200., 100., 18., 1.7, 18., 1200., 2300.] {
            camera.position.y = height;
            live.poll_load(&mut camera)?;
            live.advance(1. / 60.);
            let grass = live.terrain_grass().ok_or("missing field")?;
            assert!(live.world().skins.is_empty(), "grass should share rigid tuft meshes");
            assert!(grass.clumps().next().is_some());
            let variants = grass.clumps().map(|c| c.variant).collect::<std::collections::BTreeSet<_>>();
            assert_eq!(variants.len(), live.world().objects.iter().filter(|o| {
                !o.hidden && matches!(o.kind, genos_render::DrawKind::Mesh { .. })
            }).count());
            counts.push((grass.root_count(), grass.guide_count()));
        }
        // No distant CPU anchor grids. The mesh placements above remain resident.
        assert_eq!(counts[..3], [(0, 0); 3]);
        assert!(counts[3].1 > 0 && counts[3].1 < counts[4].1);
        assert_eq!(counts[5..], [counts[3], counts[1], counts[0]]);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn a_deck_supports_walkers_and_wheels_above_another_path() -> Result<(), Box<dyn std::error::Error>> {
        use genos_scene::Vec3;
        use genos_terrain::collision::Surface;

        let dir = std::env::temp_dir().join(format!("genos-deck-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let raw = dir.join("flat.r16");
        fs::write(&raw, vec![0; 257 * 257 * 2])?;
        for (file, cell, range) in [("flat", [-1, -1], [125., 126.]), ("bed", [-3, -2], [123., 124.])] {
            let terrain = dir.join(format!("{file}.terrain"));
            if terrain.exists() {
                fs::remove_file(&terrain)?;
            }
            genos_terrain::pack(&raw, &terrain, cell, [1, 1], range)?;
        }
        let vertices = [0_f32, 0., 0., 0., 0., 4., 4., 0., 0.];
        fs::write(dir.join("deck.bin"), vertices.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>())?;
        fs::write(dir.join("deck.gltf"), r#"{
            "asset":{"version":"2.0"},
            "buffers":[{"uri":"deck.bin","byteLength":36}],
            "bufferViews":[{"buffer":0,"byteLength":36}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],
            "materials":[{"name":"Asphalt worn"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0}]}],
            "nodes":[
                {"mesh":0,"name":"Bridge.deck","translation":[-132,133,-128]},
                {"mesh":0,"name":"Gravel shoulder.dirt.deck","translation":[-128,133,-128]},
                {"mesh":0,"name":"Step.ground","translation":[-132,125.25,-128]},
                {"mesh":0,"name":"Landing.ground","translation":[-132,129,-128]}
            ]
        }"#)?;
        fs::write(dir.join("deck.scene"),
            "name deck\nkind terrain\nterrain-level 0 400 0 flat.terrain\nterrain-inset bed.terrain\n\
             terrain-model deck.gltf\ncheckpoint top -131 390 -127 yaw 0\ncheck top mean 1\n")?;
        let mut live = LiveScene::open_catalog(&dir, "deck", genos_scene_lib::load_dir(&dir)?)?;
        let height = |y| live.terrain_height(Vec3::new(-131., y, -127.));
        assert_eq!(height(134.7), Some(133.), "walking eye");
        assert_eq!(live.plant_ground(-131., -127., 0.25), None, "paved deck");
        assert_eq!(live.plant_ground(-127., -127., 0.25), None, "dirt deck");
        assert_eq!(live.plant_ground(-125., -127., 0.25), None, "edge of shoulder");
        assert_eq!(live.plant_ground(-124., -127., 0.25), Some(125.));
        assert_eq!(height(133.47), Some(133.), "wheel hub");
        assert_eq!(height(132.75), Some(133.), "vehicle origin on the approach");
        assert_eq!(height(126.95), Some(125.25), "steps beneath the deck");
        assert_eq!(height(130.), Some(125.25), "a high .ground face is still out of reach");
        assert_eq!(height(401.), None, "inactive terrain floor");
        assert_eq!(live.terrain_height(Vec3::new(-126., 134.7, -125.)), Some(125.), "beside the shoulder");
        let surfaces = live.terrain_obstacles().ok_or("missing deck")?;
        assert_eq!(surfaces.surface_at(Vec3::new(-131., 133., -127.)), Some(Surface::Pavement));
        assert_eq!(surfaces.surface_at(Vec3::new(-127., 133., -127.)), Some(Surface::Dirt));

        let mut camera = Camera::new(-131., -127., 0.);
        camera.position.y = 134.7;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            live.poll_load(&mut camera)?;
            assert_eq!(live.terrain_height(camera.position), Some(133.));
            if live.terrain_height(Vec3::new(-131., 125., -127.)) == Some(123.) {
                break;
            }
            if Instant::now() > deadline {
                return Err("the fine bed never replaced the path under the deck".into());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        drop(live);
        // A reopened scene must see external buffer edits even if the glTF is unchanged.
        let mut raised = vertices;
        for corner in raised.chunks_exact_mut(3) {
            corner[1] += 1.;
        }
        fs::write(dir.join("deck.bin"), raised.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>())?;
        let updated = LiveScene::open_catalog(&dir, "deck", genos_scene_lib::load_dir(&dir)?)?;
        assert_eq!(updated.terrain_height(Vec3::new(-131., 135.7, -127.)), Some(134.));
        drop(updated);
        fs::remove_file(dir.join("deck.bin"))?;
        let missing = LiveScene::open_catalog(&dir, "deck", genos_scene_lib::load_dir(&dir)?);
        assert!(matches!(missing, Err(error) if error.contains("deck.gltf")));
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn walking_uses_the_visible_triangles_as_detail_arrives_and_leaves() -> Result<(), Box<dyn std::error::Error>> {
        use genos_scene::Vec3;
        let dir = std::env::temp_dir().join(format!("genos-inset-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let raw = dir.join("grid.r16");
        let mut data = vec![0_u16; 257 * 257];
        for (name, origin, range) in [("base", -1, [3., 4.]), ("road", -3, [7., 15.])] {
            if name == "road" {
                data[129 * 257 + 129] = u16::MAX;
            }
            fs::write(&raw, data.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>())?;
            let path = dir.join(format!("{name}.terrain"));
            if path.exists() {
                fs::remove_file(&path)?;
            }
            genos_terrain::pack(&raw, &path, [origin; 2], [1, 1], range)?;
        }
        let file = dir.join("hill.scene");
        let text = "name hill\nkind terrain\ncheckpoint top -160 200 -160 yaw 0\ncheck top mean 1\n\
                    terrain-level -10 300 2 base.terrain\nterrain-inset road.terrain\n";
        fs::write(&file, text)?;
        let open = || LiveScene::open_catalog(&dir, "hill", genos_scene_lib::load_dir(&dir)?);
        let mut live = open()?;
        let mut camera = Camera::new(-160., -160., 0.);
        let height = |live: &LiveScene, x, z| live.terrain_height(Vec3::new(x, 12., z));
        assert_eq!(height(&live, -160., -160.), Some(9.), "aerial terrain lost its grade");
        assert_eq!(height(&live, 1., -160.), None);
        assert_eq!(live.terrain_height(Vec3::new(-160., 301., -160.)), None);
        // Each of the four outer edges joins 64 parent intervals. Collapsing
        // the intermediate rim nodes removes one triangle per omitted node.
        let full = 256 * 256 * 6 - 4 * (256 - 64) * 3;
        let count = |live: &LiveScene| {
            live.world().objects.iter().filter(|o| !o.hidden).map(|o| match &o.kind {
                DrawKind::Terrain { patch, .. } if !patch.is_regional() => patch.len(),
                _ => 0,
            }).sum::<usize>()
        };
        let aerial = count(&live);
        assert!(aerial > 0 && aerial < full / 2, "unexpected aerial vertex count {aerial}");
        for (altitude, expected) in [(12_u16, full), (96, full), (200, aerial), (285, 0), (12, full)] {
            camera.position.y = f32::from(altitude);
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                live.poll_load(&mut camera)?;
                let detail = count(&live);
                let regional = live.world().objects.iter().filter(|o| {
                    !o.hidden && matches!(&o.kind, DrawKind::Terrain { patch, .. } if patch.is_regional())
                }).count();
                assert_eq!(regional, if detail == 0 { 16 } else { 15 });
                assert_eq!(height(&live, -160., -160.), Some(if detail == 0 { 5. } else { 9. }));
                if detail == expected {
                    break;
                }
                if Instant::now() > deadline {
                    return Err(format!("at {altitude} m, expected {expected} inset vertices, saw {detail}").into());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            if altitude == 96 {
                for obj in &live.world().objects {
                    if let DrawKind::Terrain { blend, ref patch, .. } = obj.kind {
                        if patch.is_regional() { continue; }
                        assert!(blend > 0. && blend < 1., "no intermediate surface at {altitude} m");
                    }
                }
            }
        }
        // One raised corner. Bilinear sampling would miss the flat triangle.
        assert_eq!(height(&live, -159.9375, -159.9375), Some(9.));
        assert_eq!(height(&live, -159.8125, -159.8125), Some(13.));
        assert_eq!(height(&live, -192., -160.), Some(5.));
        assert_eq!(height(&live, -191.875, -160.), Some(7.));
        assert_eq!(height(&live, -128., -160.), Some(5.));
        fs::write(&file, format!("{text}terrain-inset road.terrain\n"))?;
        assert!(open().is_err_and(|msg| msg.contains("overlapping terrain-inset")));
        fs::write(&file, text.replace("inset road", "inset base").replace("2 base", "2 road"))?;
        assert!(open().is_err_and(|msg| msg.contains("outside its parent")));
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn terrain_spacing_preserves_heights_and_scales_the_view_and_slopes() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("genos-hills-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let raw = dir.join("slope.r16");
        let row: Vec<_> = (0_u16..=256).flat_map(|x| (x * 128).to_le_bytes()).collect();
        fs::write(&raw, row.repeat(257))?;
        let path = dir.join("slope.terrain");
        if path.exists() {
            fs::remove_file(&path)?;
        }
        genos_terrain::pack(&raw, &path, [7, -8], [1, 1], [0.0, 5000.0])?;
        fs::write(dir.join("hills.scene"),
            "name hills\nkind terrain\nterrain slope.terrain\nterrain-spacing 19.53125\n\
             checkpoint top 37500 3000 -37500 yaw 0\ncheck top mean 1\n")?;
        let mut live = LiveScene::open_catalog(&dir, "hills", genos_scene_lib::load_dir(&dir)?)?;
        let mut camera = Camera::new(0.0, 0.0, 0.0);
        live.opening_view(&mut camera)?;
        live.poll_load(&mut camera)?;
        let frame = live.terrain_frame(camera.position).ok_or("missing resident frame")?;
        assert_eq!(frame.center, [37500., -37500.]);
        assert_eq!(Some(frame), camera.physics.terrain_frame);
        assert!(frame.down.x < 0. && frame.down.z > 0. && frame.down.y < -0.99);
        assert!(camera.far > 60_000.0, "survey horizon clipped at {} m", camera.far);
        let mut points = 0;
        let mut first = [f32::MAX; 3];
        let mut last = [f32::MIN; 3];
        for object in &live.world().objects {
            if object.hidden {
                continue;
            }
            if let DrawKind::Terrain { patch, .. } = &object.kind {
                for (vertex, n) in patch.fine_corners() {
                    for axis in 0..3 {
                        first[axis] = first[axis].min(vertex[axis]);
                        last[axis] = last[axis].max(vertex[axis]);
                        assert!((vertex[axis] - object.bounds.center[axis]).abs() <= object.bounds.half[axis] + 0.001);
                    }
                    assert!((n[0] + 0.4472).abs() < 0.001 && (n[1] - 0.8944).abs() < 0.001);
                    points += 1;
                }
            }
        }
        assert!(points > 0);
        assert_eq!(first, [35000.0, 0.0, -40000.0]);
        assert_eq!([last[0], last[2]], [40000.0, -35000.0]);
        assert!((last[1] - 2500.0).abs() < 0.05);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn camera_streams_across_files_and_down_to_a_second_floor() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("genos-valley-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let raw = dir.join("flat.r16");
        fs::write(&raw, vec![0; 257 * 257 * 2])?;
        for (name, x) in [("west", -1), ("east", 8), ("lower", -1)] {
            let path = dir.join(format!("{name}.terrain"));
            if path.exists() {
                fs::remove_file(&path)?;
            }
            genos_terrain::pack(&raw, &path, [x, 0], [1, 1], [2.0, 24.0])?;
        }
        let scene = dir.join("valley.scene");
        let text = "name valley\nkind terrain\ncheckpoint top -0.5 12 32 yaw 0\ncheck top mean 1\n\
                    terrain-level -10 500 0 west.terrain\nterrain-level -10 500 0 east.terrain\n\
                    terrain-level -200 -10 -100 lower.terrain\n";
        fs::write(&scene, text)?;
        let open = || LiveScene::open_catalog(&dir, "valley", genos_scene_lib::load_dir(&dir)?);
        let mut live = open()?;
        let both = Some([-256.0, 2304.0, 2.0]);
        assert_eq!(bounds(&live), both);
        let mut scene_edit = live.scene().clone();
        scene_edit.ceiling = Some(Ceiling { height: 57.0, color: [0.6; 3] });
        live.replace_scene(scene_edit);
        assert_eq!(bounds(&live), both);
        travel(&mut live, -0.5, -10.0, both)?;
        travel(&mut live, -0.5, -10.1, Some([-256.0, 0.0, -98.0]))?;
        travel(&mut live, -0.5, 12.0, both)?;
        travel(&mut live, 2.0, 12.0, both)?;
        travel(&mut live, 2060.0, 12.0, both)?;
        travel(&mut live, 5000.0, 12.0, Some([2048.0, 2304.0, 2.0]))?;
        travel(&mut live, 8192.0, 12.0, None)?;
        // Reverse a request while it is in flight.
        live.poll_load(&mut Camera::new(2060.0, 32.0, 0.0))?;
        travel(&mut live, -0.5, 12.0, both)?;
        fs::write(scene, text.replace("-200 -10", "-200 0"))?;
        assert!(open().is_err_and(|e| e.contains("overlapping terrain")));
        drop(live);
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}

impl LiveScene {
    /// Refresh only the terrain sidecar, preserving unsaved objects and the camera.
    ///
    /// # Errors
    /// Returns an error if the scene has no file or terrain, or if the engine
    /// cannot read, validate, anchor or apply the grades.
    pub fn reload_grades(&mut self) -> Result<(), String> {
        let path = self
            .entry()
            .path
            .as_ref()
            .ok_or("no scene file")?
            .with_extension("grades.json");
        let mut grades = genos_terrain::grade::Grades::load(&path)?;
        crate::terrain::grading::anchor(&mut grades, self.scene())?;
        let (stream, world) = self.app.terrain_mut()?;
        stream.replace_grades(world, grades)
    }
}

impl LiveScene {
    /// # Errors
    /// Returns an error if a referenced terrain child is missing or the
    /// adjusted grades fail validation.
    pub fn anchor_grades(&self, grades: &mut genos_terrain::grade::Grades) -> Result<(), String> {
        crate::terrain::grading::anchor(grades, self.scene())
    }
}

#[cfg(test)]
mod grades;
