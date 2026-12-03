//! The debug pages inside another program's window. The editor draws them in
//! its Debug leaf: the same menu, the same scene list, checkpoints, presets,
//! and settings the lighting program has, driven by the same code. The window
//! owner gives this the leaf's rectangle and the pointer each frame, and draws
//! the rectangles it returns.

use std::path::{Path, PathBuf};

use genos_debug::{Host, LoadPace};
use genos_input::{debug_keys, InputCode, InputSystem, KeyBindings};
use genos_render::{Renderer, ScreenRect, World};
use genos_scene::{Camera, Scene};
use genos_scene_lib::Kind;
use genos_ui::{button_panel_blocks, show_menu_tab, Action, Pointer, State, MENU_SHOW};

use super::{
    apply_collapsed, hotkeys, jump_camera, load_menu_folds, load_menu_layout, load_menu_tab,
    loading_world, menu_folds, panel_blocks, panel_title, pull_menu, push_menu, round_index,
    save_menu_folds, save_menu_tab, select, slide, split_mesh_panel, strip_id, tab_id, tab_title,
    toggle, App, MenuFold, MenuLine, MenuWrite, Show, ID_CONE_RESET, ID_HDR_SAVE, ID_SCENE,
    MENU_DOCK, MENU_HIDE,
};

/// What a press on the panel reaches besides the app.
pub(crate) struct PanelCtx<'a> {
    pub(crate) ui: &'a State,
    pub(crate) menu_open: &'a mut bool,
    pub(crate) out: &'a Path,
    pub(crate) folds: &'a [MenuFold],
    pub(crate) menu: &'a [MenuLine],
}

/// Apply what the panel reported: sliders, choices, toggles, and presses.
pub(crate) fn apply_actions(
    actions: &[Action],
    app: &mut App,
    camera: &mut Camera,
    tools: &mut genos_debug::Tools,
    mut renderer: Option<&mut Renderer>,
    panel: &mut PanelCtx<'_>,
) -> Result<(), String> {
    for action in actions {
        match *action {
            Action::Slide { id, value } => slide(app, id, value)?,
            Action::Select { id, value } => {
                if let Some(renderer) = renderer.as_deref_mut() {
                    select(app, camera, tools, renderer, id, value)?;
                } else if id == ID_SCENE {
                    select_scene(app, value, camera, tools)?;
                }
            }
            Action::Toggle { id, on } => toggle(app, id, on)?,
            Action::Press(id) => {
                if id == MENU_HIDE {
                    *panel.menu_open = false;
                } else if id == MENU_SHOW {
                    *panel.menu_open = true;
                } else if id == MENU_DOCK {
                    let docked = !app.scene().menu.docked;
                    app.scene().menu.docked = docked;
                } else if id == ID_HDR_SAVE {
                    app.save_look_from_menu();
                } else if id == ID_CONE_RESET {
                    app.reset_cone_from_menu();
                } else if panel.folds.iter().any(|fold| fold.id == id) {
                    save_menu_folds(panel.out, panel.ui, panel.folds)?;
                } else if let Some(name) = tab_title(panel.menu, id) {
                    save_menu_tab(panel.out, name)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Switch catalog scene without a renderer (tests, and the editor when the
/// lighting cache is reset later).
fn select_scene(
    app: &mut App,
    value: f64,
    camera: &mut Camera,
    tools: &mut genos_debug::Tools,
) -> Result<(), String> {
    let index = round_index(value);
    if index == app.index || index >= app.entries.len() {
        return Ok(());
    }
    let name = app.entries[index].name.clone();
    app.start_load(&name)?;
    tools.drop_scene_edits();
    jump_camera(app, None, camera)
}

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

/// A laid-out control, in window pixels.
#[derive(Clone, Debug)]
pub struct DebugWidget {
    pub id: u32,
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl DebugWidget {
    /// The centre of the widget, in window pixels.
    #[must_use]
    pub fn centre(&self) -> [f32; 2] {
        [self.x + self.w * 0.5, self.y + self.h * 0.5]
    }
}

/// The debug pages and the scene they act on.
pub struct DebugDock {
    app: App,
    ui: State,
    menu: Vec<MenuLine>,
    folds: Vec<MenuFold>,
    out: PathBuf,
    menu_open: bool,
    tracked_collapsed: Vec<String>,
    tracked_tab: String,
    keys: KeyBindings,
    load_world: World,
    epoch: u64,
    /// Last layout, in window pixels, for tests and scripted clicks.
    widgets: Vec<DebugWidget>,
}

impl DebugDock {
    /// Read the scene catalog and open `scene`. `out` keeps the menu's folds
    /// and tab between runs. Mesh scenes are not listed: the mesh viewer is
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
        let (menu, _mesh_panel) = split_mesh_panel(load_menu_layout()?);
        let folds = menu_folds(&menu);
        let mut ui = State::default();
        let mut tracked_collapsed = app.scene().menu.collapsed.clone();
        let mut tracked_tab = app.scene().menu.tab.clone();
        if let Some(names) = load_menu_folds(out) {
            app.scene().menu.collapsed.clone_from(&names);
            tracked_collapsed.clone_from(&names);
            apply_collapsed(&mut ui, &folds, &names);
        }
        if let Some(name) = load_menu_tab(out) {
            app.scene().menu.tab.clone_from(&name);
            tracked_tab.clone_from(&name);
            ui.select_tab(strip_id(0), tab_id(&name));
        }
        Ok(Self {
            app,
            ui,
            menu,
            folds,
            out: out.to_path_buf(),
            menu_open: true,
            tracked_collapsed,
            tracked_tab,
            keys: debug_keys()?,
            load_world: loading_world(),
            epoch: 0,
            widgets: Vec::new(),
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
    pub fn replace_scene(&mut self, scene: Scene) {
        self.app.show = Show::Still(World::from_scene(scene));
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
        self.app.overlay_fog();
        self.app.overlay_particles();
        if self.app.loading() && matches!(self.app.take_load()?, LoadPace::Ready) {
            renderer.reset_lighting_cache();
            self.epoch += 1;
            jump_camera(&mut self.app, None, camera)?;
        }
        Ok(())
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

    /// The debug keys (page up and down change scene, and the rest).
    ///
    /// # Errors
    ///
    /// A key's action failed.
    pub fn hotkeys(
        &mut self,
        input: &InputSystem,
        camera: &mut Camera,
        tools: &mut genos_debug::Tools,
        renderer: &mut Renderer,
    ) -> Result<(), String> {
        hotkeys(&mut self.app, input, &self.keys, camera, tools, renderer)
    }

    /// The panel's pointer for a window position: the press, the wheel, and
    /// the keys the panel reads.
    #[must_use]
    pub fn pointer(&self, input: &InputSystem, at: [f32; 2], down: bool, wheel: f32) -> Pointer {
        let key = |code| input.keyboard.pressed(code);
        Pointer {
            x: at[0],
            y: at[1],
            down,
            wheel_y: wheel,
            key_dec: key(InputCode::key_left) || key(InputCode::key_down),
            key_inc: key(InputCode::key_right) || key(InputCode::key_up),
            key_activate: key(InputCode::key_enter),
            key_dismiss: key(InputCode::key_escape),
            key_blur: key(InputCode::key_grave),
            tab_prev: self.keys.pressed(input, "tab_prev")
                || self.keys.pressed(input, "tab_focus_prev"),
            tab_next: self.keys.pressed(input, "tab_next")
                || self.keys.pressed(input, "tab_focus_next"),
        }
    }

    /// Lay out the pages in `rect` (x, y, width, height in window pixels),
    /// apply the pointer, and return what to draw. `pointer` is in window
    /// pixels.
    ///
    /// # Errors
    ///
    /// A setting or a scene switch failed.
    pub fn frame(
        &mut self,
        rect: [f32; 4],
        pointer: Pointer,
        camera: &mut Camera,
        tools: &mut genos_debug::Tools,
        renderer: &mut Renderer,
    ) -> Result<Vec<ScreenRect>, String> {
        pull_menu(
            &mut self.app,
            &mut self.ui,
            &self.folds,
            &mut self.menu_open,
            &mut self.tracked_collapsed,
            &mut self.tracked_tab,
        );
        self.ui.dock = None;
        self.ui.dockable = false;
        self.ui.panel_offset = [0.0, 0.0];
        let [left, top, width, height] = rect;
        let local = Pointer {
            x: pointer.x - left,
            y: pointer.y - top,
            ..pointer
        };
        // The panel is at most a third of the viewport wide: ask for three
        // times the leaf so it may use all of it.
        let viewport = [width * 3.0, height];
        let paints = if self.menu_open {
            self.open_frame(rect, viewport, local, camera, tools, Some(renderer))?
        } else {
            self.widgets.clear();
            self.closed_frame(viewport, local)
        };
        push_menu(
            &mut self.app,
            &self.ui,
            &self.folds,
            &self.menu,
            self.menu_open,
            self.menu_open,
            &mut MenuWrite {
                out: &self.out,
                collapsed: &mut self.tracked_collapsed,
                tab: &mut self.tracked_tab,
            },
        )?;
        Ok(paints.iter().filter_map(|p| clip(p, rect)).collect())
    }

    fn open_frame(
        &mut self,
        rect: [f32; 4],
        viewport: [f32; 2],
        pointer: Pointer,
        camera: &mut Camera,
        tools: &mut genos_debug::Tools,
        renderer: Option<&mut Renderer>,
    ) -> Result<Vec<genos_ui::Paint>, String> {
        let fps_menu = self.app.scene().fps_counter.effective();
        let blocks = panel_blocks(&self.app, tools.view_mode(), &fps_menu, &self.menu);
        let title = panel_title(&self.app);
        let frame = button_panel_blocks(&mut self.ui, &title, &blocks, viewport, camera, pointer);
        let [left, top, _, _] = rect;
        self.widgets = frame
            .shown
            .iter()
            .map(|shown| DebugWidget {
                id: shown.id,
                text: shown.text.clone().unwrap_or_default(),
                x: shown.rect.x + left,
                y: shown.rect.y + top,
                w: shown.rect.w,
                h: shown.rect.h,
            })
            .collect();
        let mut panel = PanelCtx {
            ui: &self.ui,
            menu_open: &mut self.menu_open,
            out: &self.out,
            folds: &self.folds,
            menu: &self.menu,
        };
        apply_actions(
            &frame.actions,
            &mut self.app,
            camera,
            tools,
            renderer,
            &mut panel,
        )?;
        Ok(frame.paints)
    }

    /// The last frame's widgets, in window pixels.
    #[must_use]
    pub fn widgets(&self) -> &[DebugWidget] {
        &self.widgets
    }

    /// Apply a pointer in window pixels without a renderer. A scene switch
    /// still starts, and [`Self::poll_load`] finishes it.
    ///
    /// # Errors
    ///
    /// A setting or a scene switch failed.
    pub fn feed(
        &mut self,
        rect: [f32; 4],
        pointer: Pointer,
        camera: &mut Camera,
        tools: &mut genos_debug::Tools,
    ) -> Result<(), String> {
        pull_menu(
            &mut self.app,
            &mut self.ui,
            &self.folds,
            &mut self.menu_open,
            &mut self.tracked_collapsed,
            &mut self.tracked_tab,
        );
        self.ui.dock = None;
        self.ui.dockable = false;
        self.ui.panel_offset = [0.0, 0.0];
        let [_, _, width, height] = rect;
        let local = Pointer {
            x: pointer.x - rect[0],
            y: pointer.y - rect[1],
            ..pointer
        };
        let viewport = [width * 3.0, height];
        if self.menu_open {
            let _ = self.open_frame(rect, viewport, local, camera, tools, None)?;
        } else {
            self.widgets.clear();
            let _ = self.closed_frame(viewport, local);
        }
        push_menu(
            &mut self.app,
            &self.ui,
            &self.folds,
            &self.menu,
            self.menu_open,
            self.menu_open,
            &mut MenuWrite {
                out: &self.out,
                collapsed: &mut self.tracked_collapsed,
                tab: &mut self.tracked_tab,
            },
        )?;
        Ok(())
    }

    /// Finish a scene load started by [`Self::feed`].
    ///
    /// # Errors
    ///
    /// The scene failed to build.
    pub fn poll_load(&mut self, camera: &mut Camera) -> Result<(), String> {
        self.app.overlay_fog();
        self.app.overlay_particles();
        if self.app.loading() && matches!(self.app.take_load()?, LoadPace::Ready) {
            self.epoch += 1;
            jump_camera(&mut self.app, None, camera)?;
        }
        Ok(())
    }

    /// Fog density enabled flag, for the click check.
    #[must_use]
    pub fn fog_enabled(&self) -> bool {
        self.app.scene_ref().fog.enabled
    }

    fn closed_frame(&mut self, viewport: [f32; 2], pointer: Pointer) -> Vec<genos_ui::Paint> {
        let frame = show_menu_tab(&mut self.ui, viewport, pointer);
        if frame
            .actions
            .iter()
            .any(|action| matches!(action, Action::Press(id) if *id == MENU_SHOW))
        {
            self.menu_open = true;
        }
        frame.paints
    }
}

/// `paint` moved to the leaf's corner and cut to the leaf.
fn clip(paint: &genos_ui::Paint, rect: [f32; 4]) -> Option<ScreenRect> {
    let [left, top, width, height] = rect;
    let x0 = (paint.x + left).max(left);
    let y0 = (paint.y + top).max(top);
    let x1 = (paint.x + paint.w + left).min(left + width);
    let y1 = (paint.y + paint.h + top).min(top + height);
    (x1 > x0 && y1 > y0).then_some(ScreenRect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
        color: paint.color,
    })
}
