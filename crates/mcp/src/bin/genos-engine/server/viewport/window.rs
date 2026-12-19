//! One native seat for the author. The game owns a separate event loop.
use super::{
    drag::{revision, Drag},
    settings::{Effect, Input, Menu},
    toolbar::{hit, Action, Paint, Toolbar},
    Worlds,
};
use crate::server::ask::Ask;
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
use genos_window::{extent_changed, FocusGate, GatedInput, Lifecycle, Window};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::Instant;

#[allow(
    clippy::disallowed_methods,
    reason = "the native launcher, not the headless worker, knows the user's display"
)]
pub(in crate::server) fn display_request(size: Option<&str>) -> Result<Value, String> {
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
    let wayland = var("WAYLAND_DISPLAY");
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
    drag: Option<(f32, f32)>,
    moving: Option<Drag>,
    keys: InputSystem,
    draft: Option<String>,
    queue: (usize, usize),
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
            drag: None,
            moving: None,
            keys: InputSystem::new(),
            draft: None,
            queue: (0, 0),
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

    pub fn present(&mut self, picture: &ProjectPicture, elapsed: f32) -> Result<(), String> {
        let renderer = &mut self.owner.device;
        let width = pixels(renderer.width());
        let height = pixels(renderer.height());
        let size = [width, height];
        let at = self.pointer;
        let world = self.worlds.get_with(picture, Some(&self.menu.prefs));
        renderer.set_debug_view(genos_render::DebugView {
            mode: self.menu.prefs.view(),
            lamp: 0,
        });
        self.menu
            .performance(renderer, world, self.owner.window.stall().longest_ms());
        let fps = self.menu.prefs.fps();
        self.fps.note(fps.enabled, fps.rate_hz, elapsed, size);
        self.overlay.clear();
        let mut ui = Paint {
            font: &self.font,
            rects: &mut self.overlay,
        };
        if world.scene.debug.light_gizmos {
            lights(&mut ui, world, &picture.camera, size);
        }
        let label = if picture.dirty {
            format!("* {}", picture.name)
        } else {
            picture.name.clone()
        };
        Toolbar {
            width,
            label: &label,
            notice: self.notice.as_deref(),
            draft: self.draft.as_deref(),
            queue: self.queue,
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
        renderer.draw_with_overlay(world, &picture.camera, &self.overlay, false, false)?;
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
                self.worlds = Worlds::default();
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
        self.moving.is_some() || self.draft.is_some()
    }

    fn cancel(&mut self, session: &ProjectSession) {
        self.drag = None;
        if self.moving.take().is_some() {
            let _ = session.execute("editor.preview", &object([]));
        }
    }

    fn type_request(&mut self, ask: &mut Ask, view: &ProjectPicture) -> Result<(), String> {
        let Some(draft) = self.draft.as_mut() else {
            return Ok(());
        };
        let keys = &self.keys.keyboard;
        if keys.pressed(InputCode::key_enter) {
            ask.submit(view, draft)?;
            self.draft = None;
            self.queue = ask.summary();
            self.notice = None;
            return Ok(());
        } else if keys.pressed(InputCode::key_backspace) {
            draft.pop();
        } else if let Some(c) = genos_ui::typed_char(&self.keys) {
            if draft.len() < 500 {
                draft.push(c);
            }
        } else {
            return Ok(());
        }
        self.notice = None;
        Ok(())
    }

    fn interact(
        &mut self,
        session: &ProjectSession,
        view: &ProjectPicture,
        at: Pixel,
        pressed: bool,
        project: &Project,
    ) -> Result<(), String> {
        let width = pixels(self.owner.device.width());
        if let Some(drag) = &mut self.moving {
            if !self.down {
                project.verify()?;
            }
            drag.update(session, view, at, self.down)?;
            if !self.down {
                self.moving = None;
            }
            return Ok(());
        }
        let keys = &self.keys.keyboard;
        let control =
            keys.down(InputCode::key_control_left) || keys.down(InputCode::key_control_right);
        let action = if pressed {
            self.notice = None;
            hit(width, at.x, at.y)
        } else if control && keys.pressed(InputCode::key_s) {
            Some(Action::Save)
        } else if control && keys.pressed(InputCode::key_z) {
            Some(Action::Undo)
        } else if control && keys.pressed(InputCode::key_y) {
            Some(Action::Redo)
        } else {
            None
        };
        match action {
            Some(Action::Play) => self.play_hit = true,
            Some(Action::Ask) => self.draft = Some(String::new()),
            Some(Action::Settings) => self.menu.open(),
            Some(which @ (Action::Undo | Action::Redo | Action::Save)) => {
                project.verify()?;
                let args = object([("expected_revision", revision(view.revision)?)]);
                if matches!(which, Action::Save) {
                    session.execute("scene.save", &args)?;
                } else {
                    super::drag::edit_and_save(
                        session,
                        if which == Action::Undo {
                            "scene.undo"
                        } else {
                            "scene.redo"
                        },
                        &args,
                    )?;
                }
                self.notice = None;
            }
            None if pressed => {
                let picked =
                    Drag::pick(session, view, at, width, pixels(self.owner.device.height()))?;
                if self.down {
                    if picked.is_none() {
                        self.drag = Some((at.x, at.y));
                    }
                    self.moving = picked;
                }
            }
            Some(Action::Panel) | None => (),
        }
        Ok(())
    }

    pub fn draw(
        &mut self,
        picture: &mut ProjectPicture,
        playing: bool,
        project: &Project,
        session: &ProjectSession,
        ask: &mut Ask,
    ) -> Result<Frame, String> {
        let frame = self.owner.window.pump();
        let input = self.focus.gate(&frame);
        self.keys.begin_frame();
        self.owner.window.write_devices(&mut self.keys, &input);
        let escape = self.keys.keyboard.pressed(InputCode::key_escape);
        let was_open = self.menu.visible();
        if frame.closing || (escape && !self.editing() && !was_open) {
            return Ok(Frame::Closed);
        }
        let dt = self.clock.elapsed().as_secs_f32();
        self.clock = Instant::now();
        if escape && was_open {
            self.menu.back();
        }
        if !frame.focused || frame.minimized || input.escape || escape {
            self.menu.cancel_drag();
            self.cancel(session);
            if input.escape || escape {
                self.draft = None;
                self.notice = None;
            }
        }
        if frame.minimized || playing {
            self.drag = None;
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
        if self.queue != ask.summary() {
            self.queue = ask.summary();
        }
        let pressed = !self.down && (input.mouse_left || input.capture_click);
        self.down = input.mouse_left;
        self.pointer = at;
        if !escape && !input.escape && (frame.focused || input.capture_click) {
            let result = if was_open {
                self.settings(project, session, picture, pressed, input.wheel_y)
            } else if self.draft.is_some() {
                self.type_request(ask, picture)
            } else {
                self.interact(session, picture, at, pressed, project)
            };
            if let Err(error) = result {
                self.cancel(session);
                self.message(&error);
            }
        }
        *picture = session.picture(None)?;
        if !self.editing()
            && !was_open
            && !self.menu.visible()
            && !input.escape
            && !self.keys.keyboard.down(InputCode::key_control_left)
            && !self.keys.keyboard.down(InputCode::key_control_right)
        {
            if !self.down {
                self.drag = None;
            }
            let motion = self.drag.as_mut().map_or((0., 0.), |last| {
                let delta = (at.x - last.0, at.y - last.1);
                *last = (at.x, at.y);
                delta
            });
            navigate(&mut picture.camera, &input, motion, dt.min(0.05));
        }
        self.present(picture, dt)?;
        Ok(Frame::Presented)
    }
}

fn pixels(value: u32) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

fn navigate(camera: &mut Camera, keys: &GatedInput, (dx, dy): (f32, f32), dt: f32) {
    let yaw = camera.yaw + dx * 0.004;
    let pitch =
        (camera.pitch - dy * 0.004).clamp(-genos_scene::PITCH_LIMIT, genos_scene::PITCH_LIMIT);
    let axis = |a, b| f32::from(u8::from(a)) - f32::from(u8::from(b));
    let forward = look_direction(yaw, pitch);
    let right = look_direction(yaw + std::f32::consts::FRAC_PI_2, 0.);
    let position = camera.position
        + forward * (axis(keys.key_w, keys.key_s) * dt * 5. + keys.wheel_y * 0.5)
        + right * (axis(keys.key_d, keys.key_a) * dt * 5.);
    camera.set_pose(position, yaw, pitch);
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
