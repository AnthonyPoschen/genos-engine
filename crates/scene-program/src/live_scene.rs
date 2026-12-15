//! The open scene and the debug settings, for a window that draws its own
//! panel. The editor shows its Game and scene panel (`editor_menu.txt`) as
//! native dock controls: this gives it the rows (`panel`) and applies what a control
//! reports (`apply`) through the same code the lighting program's menu uses.
//! It draws nothing and reads no pointer.

use std::path::{Path, PathBuf};

use genos_debug::{Host, LoadPace};
use genos_render::{Renderer, World};
use genos_scene::{Camera, Scene};
use genos_scene_lib::Kind;
use genos_ui::{Action, PanelBlock};

use super::panel_actions::apply_setting;
use super::{
    editor_layout, jump_camera, load_menu_folds, load_menu_tab, loading_world, menu_folds,
    panel_blocks, panel_title, save_menu_tab, tab_id, tab_title,
    write_fold_names, App, MenuFold, MenuLine, Show,
};

/// The scene catalog: the scene files, then a game's own (`GENOS_SCENES`).
/// A name the list already has keeps its first file.
pub(crate) fn scene_entries() -> Result<Vec<genos_scene_lib::Entry>, String> {
    let mut entries = genos_scene_lib::load_dir(&genos_scene_lib::scenes_dir())?;
    if let Some(dir) = std::env::var_os("GENOS_SCENES").filter(|dir| !dir.is_empty()) {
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
    folds: Vec<MenuFold>,
    out: PathBuf,
    tracked_collapsed: Option<Vec<String>>,
    tracked_tab: Option<String>,
    load_world: World,
    epoch: u64,
}

impl LiveScene {
    /// Read the scene catalog and open `scene`. `out` keeps the folds and the
    /// tab between runs. Mesh scenes are not listed: the mesh viewer is
    /// `genos-mesh`.
    ///
    /// # Errors
    ///
    /// The catalog, the menu table, or the scene cannot be read.
    pub fn open(out: &Path, scene: &str) -> Result<Self, String> {
        std::fs::create_dir_all(out).map_err(|err| err.to_string())?;
        let mut entries = scene_entries()?;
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
        let folds = menu_folds(&menu);
        if let Some(names) = load_menu_folds(out) {
            app.scene().menu.collapsed = names;
        }
        if let Some(name) = load_menu_tab(out) {
            app.scene().menu.tab = name;
        }
        Ok(Self {
            app,
            menu,
            folds,
            out: out.to_path_buf(),
            tracked_collapsed: None,
            tracked_tab: None,
            load_world: loading_world(),
            epoch: 0,
        })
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
        // Imported meshes, textures and baked fields belong to the render world.
        // Copying the editor's scene back on startup or during a preview must
        // preserve them. Fixed draws address walls and solids by index.
        if let Show::Still(world) = &mut self.app.show {
            if world.gltf_surface.is_some()
                && world.scene.wall_len() == scene.wall_len()
                && world.scene.solid_len() == scene.solid_len()
                && world.scene.ceiling.is_some() == scene.ceiling.is_some()
            {
                scene.sync_floor();
                world.scene = scene;
                return;
            }
        }
        self.app.show = Show::Still(World::from_scene(scene));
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

    /// True while a scene is being read.
    #[must_use]
    pub fn loading(&self) -> bool {
        self.app.loading()
    }

    /// Counts the scenes opened since the start. A change means the editor's
    /// model is out of date.
    #[must_use]
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The open catalog scene's name.
    #[must_use]
    pub fn scene_name(&self) -> &str {
        &self.app.entry().name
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
            self.epoch += 1;
            jump_camera(&mut self.app, None, camera)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Turn the scene's suns at the speed the Debug page sets.
    pub fn advance(&mut self, dt: f32) {
        if !self.app.loading() && matches!(self.app.show, Show::Still(_)) {
            self.app.advance(dt);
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
