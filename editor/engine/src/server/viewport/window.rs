//! One native seat for the author. The game owns a separate event loop.
use super::{
    drag::{revision, Drag},
    settings::{Effect, Input, Menu},
    toolbar::{hit, Action, Cells, Paint, Toolbar},
    Workspace, Worlds,
};
use crate::{project::Project, wire};
use genos_gizmo::Pixel;
use genos_input::{InputCode, InputSystem};
use genos_mcp::ProjectSession;
use genos_mcp::{
    json::{int, object, string, Value},
    ProjectPicture,
};
use genos_render::{Renderer, ScreenRect, World};
use genos_scene::{look_direction, Camera};
use genos_window::{extent_changed, FocusGate, Lifecycle, Window};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::Instant;

#[allow(
    clippy::disallowed_methods,
    reason = "the native launcher, not the headless worker, knows the user's display"
)]
pub(in crate::server) fn display_request(
    runtime: &std::path::Path,
    size: Option<&str>,
) -> Result<Value, String> {
    let (w, h) = size
        .unwrap_or("1280x720")
        .split_once('x')
        .ok_or("expected --size WxH")?;
    let dimension = |n: &str| {
        n.parse::<u32>()
            .ok()
            .filter(|x| (128..=8192).contains(x))
            .ok_or("size must be between 128 and 8192")
    };
    let var = |key| std::env::var(key).ok().filter(|s| !s.is_empty());
    // The worker may have started headless without XDG_RUNTIME_DIR.
    // Resolve the socket in the launching session before crossing IPC.
    let wayland = var("WAYLAND_DISPLAY").map(|name| runtime.join(name).display().to_string());
    let x11 = var("DISPLAY");
    if wayland.is_none() && x11.is_none() {
        return Err("no Wayland or X11 display in the editor session".into());
    }
    Ok(object([
        (
            "preferences",
            super::preferences::config_path()
                .and_then(|p| p.to_str().map(string))
                .unwrap_or(Value::Null),
        ),
        ("width", int(i64::from(dimension(w)?))),
        ("height", int(i64::from(dimension(h)?))),
        ("WAYLAND_DISPLAY", wayland.map_or(Value::Null, string)),
        ("DISPLAY", x11.map_or(Value::Null, string)),
        ("XAUTHORITY", var("XAUTHORITY").map_or(Value::Null, string)),
    ]))
}

pub(super) struct Viewport {
    owner: Lifecycle<Renderer>,
    focus: FocusGate,
    clock: Instant,
    down: bool,
    moving: Option<Drag>,
    keys: InputSystem,
    play_hit: bool,
    notice: Option<String>,
    overlay: Vec<ScreenRect>,
    font: genos_ui::WorkspaceFont,
    fps: genos_ui::FpsOverlay,
    worlds: Worlds,
    pointer: Pixel,
    display: Value,
    pub menu: Menu,
}

pub(super) enum Frame {
    Closed,
    Minimized,
    Presented,
}

impl Drop for Viewport {
    fn drop(&mut self) {
        Renderer::clear_blocker();
    }
}

fn dimension(display: &Value, key: &str) -> Result<u32, String> {
    display
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| (128..=8192).contains(n))
        .ok_or_else(|| format!("invalid window {key}"))
}

impl Viewport {
    pub fn open(display: &Value) -> Result<Self, String> {
        let width = dimension(display, "width")?;
        let height = dimension(display, "height")?;
        let app = "genos-engine";
        let title = "Genos Editor";
        let mut window = if let Some(name) = display.get("WAYLAND_DISPLAY").and_then(Value::as_str)
        {
            Window::open_named_on(width, height, app, title, Some(name))
        } else {
            Window::open_named_x11(width, height, app, title, &wire::text(display, "DISPLAY")?)
        }
        .map_err(|e| format!("cannot open editor display: {e}"))?;
        window.install_seat_pump();
        let first = window.pump();
        if first.closing {
            return Err("editor display closed during attachment".into());
        }
        Renderer::set_blocker(genos_window::seat_enter, genos_window::seat_leave);
        let (renderer, permit) =
            Renderer::open_with_metrics(window.display, window.surface, first.width, first.height)
                .inspect_err(|_| Renderer::clear_blocker())?;
        Ok(Self {
            owner: Lifecycle::new(window, renderer, permit),
            focus: FocusGate::default(),
            clock: Instant::now(),
            down: false,
            moving: None,
            keys: InputSystem::new(),
            play_hit: false,
            notice: None,
            overlay: Vec::new(),
            font: genos_ui::WorkspaceFont::new(&genos_ui::desktop_face()),
            fps: genos_ui::FpsOverlay::new(),
            worlds: Worlds::default(),
            pointer: Pixel::new(0., 0.),
            display: display.clone(),
            menu: Menu::new(
                display
                    .get("preferences")
                    .and_then(Value::as_str)
                    .map(Into::into),
            ),
        })
    }

    pub fn bytes(&self) -> u64 {
        self.owner.device.device_bytes()
    }

    pub fn present(
        &mut self,
        picture: &ProjectPicture,
        elapsed: f32,
        dock: &mut Workspace,
    ) -> Result<(), String> {
        let renderer = &mut self.owner.device;
        let width = pixels(renderer.width());
        let height = pixels(renderer.height());
        let size = [width, height];
        let at = self.pointer;
        dock.editor.set_viewport(size);
        let mut camera = picture.camera.clone();
        let prefs = Some(&self.menu.prefs);
        let ready = self.worlds.prepare(picture);
        dock.editor.set_terrain_cells(self.worlds.cell_m());
        dock.editor.set_terrain_bounds(self.worlds.grid_bounds());
        renderer.set_frame_dt(elapsed);
        renderer.set_antialias(self.menu.prefs.antialias());
        renderer.set_debug_view(genos_render::DebugView {
            mode: self.menu.prefs.view(),
            lamp: 0,
        });
        self.overlay.clear();
        if self.menu.visible() {
            renderer.set_overlay_lines(&[]);
        } else {
            dock.paint(renderer, &mut self.overlay, &|eye| self.worlds.height(eye));
        }
        let preview = (!picture.preview && dock.editor.interacting()).then(|| dock.editor.scene());
        let result = ready.and_then(|ready| {
            if ready {
                self.worlds.get(picture, &mut camera, prefs, preview)
            } else {
                Err("Loading terrain...".into())
            }
        });
        let fallback;
        let (world, notice) = match result {
            Ok(world) => (world, self.notice.as_deref()),
            Err(ref error) => {
                fallback = super::studio((*picture.scene).clone(), prefs);
                (&fallback, Some(error.as_str()))
            }
        };
        self.menu
            .performance(renderer, world, self.owner.window.stall().longest_ms());
        let fps = self.menu.prefs.fps();
        self.fps.note(fps.enabled, fps.rate_hz, elapsed, size);
        let mut ui = Paint {
            font: &self.font,
            rects: &mut self.overlay,
        };
        if world.scene.debug.light_gizmos {
            lights(&mut ui, world, &camera, size);
        }
        let label = if picture.dirty {
            format!("* {}", picture.name)
        } else {
            picture.name.clone()
        };
        Toolbar {
            width,
            height,
            label: &label,
            notice,
            ask_open: dock.editor.ask_open(),
            cells: if dock.editor.cells_open() {
                Cells::Open
            } else if dock.editor.has_marked_cells() {
                Cells::Marked
            } else {
                Cells::Idle
            },
            theme: dock.editor.workspace_theme(),
            queued: dock.editor.ask_count(),
            settings: self.menu.visible(),
            held: self.menu.holding,
            hover: hit(width, at.x, at.y),
        }
        .paint(&mut ui);
        if self.menu.visible() {
            self.menu.paint(&mut ui, size, at);
        }
        self.overlay
            .extend(self.fps.paints().iter().map(|p| ScreenRect {
                x: p.x,
                y: p.y,
                w: p.w,
                h: p.h,
                color: p.color,
            }));
        renderer.draw_with_overlay(world, &camera, &self.overlay, false, false)?;
        Ok(())
    }

    fn settings(
        &mut self,
        project: &Project,
        session: &ProjectSession,
        view: &ProjectPicture,
        pressed: bool,
        wheel: f32,
    ) -> Result<(), String> {
        let input = Input {
            keys: &self.keys,
            at: self.pointer,
            pressed,
            down: self.down,
            wheel,
            size: [
                pixels(self.owner.device.width()),
                pixels(self.owner.device.height()),
            ],
        };
        match self.menu.drive(&input, project, view, session)? {
            Effect::Redraw => {
                self.worlds.invalidate();
                self.owner.device.reset_lighting_cache();
            }
            Effect::Edit(name) => {
                project.verify()?;
                super::drag::edit_and_save(
                    session,
                    name,
                    &object([("expected_revision", revision(view.revision)?)]),
                )?;
                self.menu.close();
            }
            Effect::Mesh(mut command) => {
                let mut child = launch(&mut command, &self.display).map_err(|e| e.to_string())?;
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Effect::Hold => self.menu.close(),
            Effect::None => (),
        }
        Ok(())
    }

    pub fn play(&mut self, project: &Project, display: &Value) -> Result<Child, String> {
        self.play_hit = false;
        self.notice = None;
        let executable = project.game_executable()?;
        let mut command = Command::new(&executable);
        command.current_dir(&project.root);
        launch(&mut command, display).map_err(|e| format!("{}: {e}", executable.display()))
    }

    pub fn requested_play(&self) -> bool {
        self.play_hit
    }

    pub fn message(&mut self, message: &str) {
        if self.menu.visible() {
            self.menu.message = Some(message.into());
        } else {
            self.notice = Some(message.into());
        }
    }

    pub fn editing(&self) -> bool {
        self.moving.is_some()
    }

    fn cancel(&mut self, session: &ProjectSession) {
        if self.moving.take().is_some() {
            let _ = session.execute("editor.preview", &object([]));
        }
    }

    pub fn actions(&mut self, dock: &mut Workspace) -> Result<(), String> {
        if dock.editor.take_settings() && !dock.editor.recording_active() {
            self.menu.open();
        }
        for action in dock.editor.take_ui_actions() {
            let result = super::workspace::bindings::apply(&mut self.menu.prefs, action);
            self.worlds.invalidate();
            self.owner.device.reset_lighting_cache();
            dock.refresh(&self.menu.prefs);
            result?;
        }
        Ok(())
    }

    fn interact(
        &mut self,
        session: &ProjectSession,
        view: &ProjectPicture,
        pressed: bool,
        project: &Project,
        dock: &mut Workspace,
        wheel: f32,
    ) -> Result<(), String> {
        let at = self.pointer;
        let size = [
            pixels(self.owner.device.width()),
            pixels(self.owner.device.height()),
        ];
        dock.editor.set_viewport(size);
        dock.editor.set_terrain_cells(self.worlds.cell_m());
        dock.editor.set_terrain_bounds(self.worlds.grid_bounds());
        if let Some(drag) = &mut self.moving {
            if !self.down {
                project.verify()?;
            }
            drag.update(session, view, at, self.down)?;
            if self.down {
                return Ok(());
            }
            self.moving = None;
            let release = dock.input(at, &self.keys, false, 0.);
            dock.editor.input_on_terrain(&release, &|eye| self.worlds.height(eye))?;
            return Ok(());
        }
        let input = dock.input(at, &self.keys, self.down || pressed, wheel);
        if pressed && !dock.editor.pointer_captured() {
            self.notice = None;
            if let Some(action) = hit(size[0], at.x, at.y) {
                // A held toolbar press must not become a second click outside
                // the newly opened composer on the next native frame.
                dock.suppress_until_release = self.down;
                match action {
                    Action::Play => {
                        dock.editor.cancel_recording();
                        self.play_hit = true;
                    }
                    Action::Ask => dock.editor.toggle_ask()?,
                    Action::Cells => dock.editor.show_cells()?,
                    Action::Settings if dock.editor.recording_active() => {
                        return Err("Stop the recording before opening settings".into());
                    }
                    Action::Settings => self.menu.open(),
                    Action::Find => dock.editor.show_find()?,
                    Action::Panel => (),
                }
                return Ok(());
            }
        }
        if input.ctrl && self.keys.keyboard.pressed(InputCode::key_s) && !dock.editor.interacting()
        {
            project.verify()?;
            session.execute(
                "scene.save",
                &object([("expected_revision", revision(view.revision)?)]),
            )?;
            return Ok(());
        }
        dock.editor.window_input_on_terrain(&input, &|eye| self.worlds.height(eye))?;
        let picked = dock.editor.take_picture_press().is_some();
        dock.flush(project, session, view, false)?;
        self.actions(dock)?;
        if picked && self.down {
            self.moving = Drag::pick(session, view, at, size[0], size[1])?;
        }
        let mut camera = view.camera.clone();
        dock.place(&mut camera);
        session.move_camera(camera);
        Ok(())
    }

    pub fn draw(
        &mut self,
        picture: &mut ProjectPicture,
        playing: bool,
        project: &Project,
        session: &ProjectSession,
        dock: &mut Workspace,
    ) -> Result<Frame, String> {
        let frame = self.owner.window.pump();
        let input = self.focus.gate(&frame);
        if !frame.focused || frame.minimized || playing {
            dock.editor.cancel_recording();
        }
        self.keys.begin_frame();
        self.owner.window.write_devices(&mut self.keys, &input);
        let escape = self.keys.keyboard.pressed(InputCode::key_escape);
        let was_open = self.menu.visible();
        dock.sync(picture);
        let dock_escape = escape && !was_open && !self.editing() && dock.editor.handles_escape();
        if frame.closing || (escape && !self.editing() && !was_open && !dock_escape) {
            return Ok(Frame::Closed);
        }
        let dt = self.clock.elapsed().as_secs_f32();
        self.clock = Instant::now();
        if escape && was_open {
            self.menu.back();
            dock.refresh(&self.menu.prefs);
        }
        if !frame.focused || frame.minimized || input.escape || escape {
            self.menu.cancel_drag();
            if dock.editor.pointer_captured() {
                dock.suppress_until_release = true;
                if let Err(error) = dock.editor.cancel_interaction() {
                    self.message(&error);
                }
            } else if dock_escape {
                let clear = dock.input(self.pointer, &self.keys, false, 0.);
                if let Err(error) = dock
                    .editor
                    .input_on_terrain(&clear, &|eye| self.worlds.height(eye))
                    .and_then(|()| dock.flush(project, session, picture, false))
                {
                    self.message(&error);
                }
            }
            self.cancel(session);
            if input.escape || escape {
                self.notice = None;
            }
        }
        if frame.minimized || playing {
            return Ok(Frame::Minimized);
        }
        let renderer = &mut self.owner.device;
        if extent_changed(
            renderer.width(),
            renderer.height(),
            frame.width,
            frame.height,
        ) || frame.resized
        {
            renderer.resize(frame.width, frame.height)?;
        }
        let at = Pixel::new(frame.pointer_x, frame.pointer_y);
        let pressed = !self.down && (input.mouse_left || input.capture_click);
        self.down = input.mouse_left;
        self.pointer = at;
        if dock.suppress_until_release {
            dock.suppress_until_release = self.down;
        } else if !escape && !input.escape && frame.focused {
            let result = if was_open {
                let result = self.settings(project, session, picture, pressed, input.wheel_y);
                if !self.menu.visible() {
                    dock.refresh(&self.menu.prefs);
                }
                result
            } else {
                self.interact(session, picture, pressed, project, dock, input.wheel_y)
            };
            if let Err(error) = result {
                self.cancel(session);
                self.message(&error);
            }
        }
        *picture = session.picture(None)?;
        dock.sync(picture);
        if let Err(error) = dock.select(session, picture) {
            self.message(&error);
        }
        self.present(picture, dt, dock)?;
        Ok(Frame::Presented)
    }
}

fn pixels(value: u32) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

fn launch(command: &mut Command, display: &Value) -> std::io::Result<Child> {
    command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    for key in ["WAYLAND_DISPLAY", "DISPLAY", "XAUTHORITY"] {
        command.env_remove(key);
        if let Some(value) = display.get(key).and_then(Value::as_str) {
            command.env(key, value);
        }
    }
    command.spawn()
}

fn lights(ui: &mut Paint<'_>, world: &World, c: &Camera, [width, height]: [f32; 2]) {
    let projection = genos_gizmo::Picture::looking(
        c.position,
        look_direction(c.yaw, c.pitch),
        width,
        height,
        c.view_tan,
        c.parallel_half,
    );
    for lamp in world.scene.lights() {
        if let Some(pos) = projection.project(lamp.position) {
            let x = pos.x.round();
            let y = pos.y.round();
            let gold = [1., 0.78, 0.23];
            ui.round(x - 6., y - 6., 12., 12., gold);
            for d in [-10., 7.] {
                ui.fill(x + d, y - 1., 3., 2., gold);
                ui.fill(x - 1., y + d, 2., 3., gold);
            }
        }
    }
}
