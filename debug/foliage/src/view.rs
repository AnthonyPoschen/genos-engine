use super::{Mode, Options, Trial};
use genos_debug::{Ctx, FrameTiming, Host, Tools, DEFAULT_STEP};
use genos_foliage::grass::Stroke;
use genos_input::{InputCode, InputSystem};
use genos_math::{f32_from_f64, Vec3};
use genos_render::{Renderer, ScreenLine, ScreenRect};
use genos_scene::{look_direction, viewport_uv, Camera, EngineSettings};
use genos_ui::{button_panel, Action, PanelButton, PanelRow, PanelSlider, Pointer, State};
use genos_window::{FocusGate, Frame, Lifecycle, Window};
use std::time::Instant;

pub(super) fn show(trial: &mut Trial, options: &Options) -> Result<(), String> {
    let mut camera = Camera::opening();
    let mut controls = Controls::new(options);
    controls.jump(trial, &mut camera)?;
    trial.bind();
    let mut window = Window::open_named(1104, 680, "genos-foliage-view", "Genos Foliage")?;
    let frame = window.pump();
    let (device, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)?;
    let mut life = Lifecycle::new(window, device, permit);
    let mut tools = Tools::new();
    tools.set_out_dir(std::path::Path::new(&trial.world.scene.debug.out).join("foliage"));
    let _server = if options.mode == Mode::Play {
        let server = genos_mcp::Server::start_on(
            genos_mcp::Host::new(trial.world.scene.clone(), camera.clone()),
            options.port.unwrap_or(0),
        )?;
        eprintln!("Foliage MCP {}", server.url());
        Some(server)
    } else {
        None
    };
    let mut last = Instant::now();
    let mut elapsed = 0.0;
    let mut ticks = 0;
    loop {
        let frame = life.window.pump();
        if frame.closing {
            break;
        }
        if frame.resized {
            life.device.resize(frame.width, frame.height)?;
        }
        let mut overlay = Vec::new();
        let now = Instant::now();
        let dt = (now - last).as_secs_f32();
        last = now;
        if options.mode == Mode::Play {
            controls.update(trial, &mut camera, &life.window, &frame, &mut overlay)?;
            elapsed += tools.scene_dt(dt.min(0.1));
            while elapsed >= DEFAULT_STEP && options.steps.is_none_or(|n| ticks < n) {
                if !controls.playback.paused {
                    trial.tick();
                    if controls.playback.repeat && trial.field.tick >= 300 {
                        trial.reset();
                    }
                }
                ticks += 1;
                elapsed -= DEFAULT_STEP;
            }
        }
        let read = tools.before_draw(&mut Ctx {
            renderer: &mut life.device,
            camera: &mut camera,
            host: trial,
        });
        let done = options.mode != Mode::Play
            || frame.escape
            || tools.quit_code().is_some()
            || options.steps.is_some_and(|n| ticks >= n);
        let save = done && options.output.screenshot;
        if !tools.show_capture_overlay(!save) {
            overlay.clear();
        }
        trial.sync();
        let viewport = [frame.width, frame.height].map(|v| f32_from_f64(v.into()));
        let lines = if controls.guides {
            guides(trial, &camera, viewport)
        } else {
            Vec::new()
        };
        life.device.set_overlay_lines(&lines);
        let start = Instant::now();
        let pixels =
            life.device
                .draw_with_overlay(&trial.world, &camera, &overlay, read || save, false)?;
        tools.after_draw(
            &mut life.device,
            pixels.as_deref(),
            FrameTiming {
                frame_ms: f64::from(dt) * 1000.,
                draw_ms: start.elapsed().as_secs_f64() * 1000.,
                gpu_ms: None,
            },
        );
        if save {
            save_frame(trial, &life.device, pixels.as_deref(), options.output.dump)?;
        }
        if done {
            break;
        }
    }
    Ok(())
}

fn save_frame(
    trial: &Trial,
    renderer: &Renderer,
    pixels: Option<&[u8]>,
    dump: bool,
) -> Result<(), String> {
    let base = trial.output()?.join("field");
    genos_debug::png::write_png(
        &base.with_extension("png"),
        renderer.width(),
        renderer.height(),
        pixels.ok_or("missing picture")?,
    )?;
    std::fs::write(
        base.with_extension("json"),
        genos_json::encode(&trial.stats(dump)),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn guides(trial: &Trial, camera: &Camera, [w, h]: [f32; 2]) -> Vec<ScreenLine> {
    let mut lines = Vec::new();
    let pixel = |p: Vec3| viewport_uv(camera, w / h, [p.x, p.y, p.z]).map(|[x, y]| [x * w, y * h]);
    let mut line = |a: Vec3, b: Vec3, width: f32, amount: f32| {
        if let (Some(a), Some(b)) = (pixel(a), pixel(b)) {
            lines.push(ScreenLine {
                a,
                b,
                width,
                color: [amount, 1. - amount, 0.8 * (1. - amount)],
            });
        }
    };
    for part in trial.field.tree.segments() {
        line(
            part.start,
            part.end,
            3.,
            if part.detached { 1. } else { part.damage },
        );
    }
    for batch in trial.field.grass.batches() {
        for (start, bend) in batch.corners().into_iter().zip(batch.offsets()) {
            line(
                start,
                start + (Vec3::Y + bend).normalize() * 0.5,
                2.,
                (bend.length() * 0.6).min(1.),
            );
        }
    }
    lines
}

#[derive(Default)]
struct Playback {
    paused: bool,
    repeat: bool,
}

struct Controls {
    input: InputSystem,
    focus: FocusGate,
    ui: State,
    view: String,
    hidden: bool,
    playback: Playback,
    guides: bool,
    brush: Brush,
    note: String,
}

struct Brush {
    erase: bool,
    blocked: bool,
    length: f32,
    radius: f32,
    last: Option<Vec3>,
}

impl Controls {
    fn new(options: &Options) -> Self {
        Self {
            input: InputSystem::new(),
            focus: FocusGate::default(),
            ui: State::default(),
            view: options.view.clone(),
            playback: Playback::default(),
            hidden: false,
            guides: options.guides,
            brush: Brush {
                erase: false,
                blocked: false,
                length: 0.6,
                radius: 0.75,
                last: None,
            },
            note: "Drag on ground to paint".into(),
        }
    }

    fn jump(&self, trial: &mut Trial, camera: &mut Camera) -> Result<(), String> {
        let pose = trial.jump_checkpoint(&self.view)?;
        let [x, y, z] = pose.position;
        camera.set_pose(Vec3::new(x, y, z), pose.yaw, pose.pitch);
        Ok(())
    }

    fn rows(&self, trial: &Trial) -> Vec<PanelRow> {
        let field = &trial.field;
        let roots = field.grass.root_count();
        let guides = 4 * field.grass.batches().len();
        let broken = field.tree.segments().iter().filter(|s| s.broken).count();
        vec![
            buttons(
                "",
                &[(1, "Meadow", false), (2, "Bare", false), (3, "View", false)],
            ),
            buttons(
                "",
                &[
                    (4, "Reset", false),
                    (5, "Pause", self.playback.paused),
                    (6, "Loop", self.playback.repeat),
                ],
            ),
            slider(7, "Wind X", field.wind.velocity.x, -20., 20., 0.5),
            slider(8, "Gust", field.wind.gust, 0., 1., 0.05),
            buttons(
                "Hit",
                &[(9, "Tap", false), (10, "Fork", false), (11, "Fell", false)],
            ),
            buttons(
                "",
                &[
                    (12, "Paint", !self.brush.erase),
                    (13, "Erase", self.brush.erase),
                    (14, "Save", false),
                ],
            ),
            slider(15, "Length", self.brush.length, 0.05, 1.5, 0.05),
            slider(16, "Radius", self.brush.radius, 0.1, 3., 0.05),
            buttons("", &[(17, "Guides", self.guides), (18, "Undo", false)]),
            buttons(&format!("{roots} blades   {guides} guides"), &[]),
            buttons(&format!("{broken} breaks   H hides panel"), &[]),
            buttons(&self.note, &[]),
        ]
    }

    fn update(
        &mut self,
        trial: &mut Trial,
        camera: &mut Camera,
        window: &Window,
        frame: &Frame,
        overlay: &mut Vec<ScreenRect>,
    ) -> Result<(), String> {
        let gated = self.focus.gate(frame);
        self.input.begin_frame();
        window.write_devices(&mut self.input, &gated);
        if self.input.keyboard.pressed(InputCode::key_h) {
            self.hidden ^= true;
        }
        for (key, id) in [
            (InputCode::key_1, 1),
            (InputCode::key_2, 2),
            (InputCode::key_v, 3),
            (InputCode::key_r, 4),
            (InputCode::key_p, 5),
        ] {
            if self.input.keyboard.pressed(key) {
                self.press(id, trial, camera)?;
            }
        }
        let viewport = [frame.width, frame.height].map(|v| f32_from_f64(v.into()));
        let pointer = Pointer::at(
            frame.pointer_x,
            frame.pointer_y,
            gated.mouse_left || gated.capture_click,
        );
        if !self.hidden {
            let rows = self.rows(trial);
            let panel = button_panel(&mut self.ui, "Foliage", &rows, viewport, camera, pointer);
            overlay.extend(panel.paints.into_iter().map(|p| ScreenRect {
                x: p.x,
                y: p.y,
                w: p.w,
                h: p.h,
                color: p.color,
            }));
            for action in panel.actions {
                if let Action::Press(id) = action {
                    self.press(id, trial, camera)?;
                }
                if let Action::Slide { id, value } = action {
                    match id {
                        7 => trial.field.wind.set_key("x", &value.to_string())?,
                        8 => trial.field.wind.set_key("gust", &value.to_string())?,
                        15 => self.brush.length = f32_from_f64(value),
                        16 => self.brush.radius = f32_from_f64(value),
                        _ => {}
                    }
                }
            }
        }
        if !pointer.down {
            self.brush.last = None;
            self.brush.blocked = false;
        } else if !self.hidden && (self.ui.panel_hovered() || self.ui.dragging()) {
            self.brush.blocked = true;
        } else if !self.brush.blocked {
            if let Some(point) = ground(camera, viewport, pointer) {
                if self
                    .brush
                    .last
                    .is_none_or(|last| (point - last).length() >= self.brush.radius * 0.32)
                {
                    if self.brush.last.is_none() {
                        trial.remember();
                    }

                    let stroke = Stroke {
                        center: [point.x, point.z],
                        radius: self.brush.radius,
                        density: if self.brush.erase { 0 } else { 275 },
                        length: [self.brush.length * 0.66, self.brush.length],
                        width: 0.028,
                        seed: 13,
                    };
                    if let Err(e) = trial.paint(stroke) {
                        self.note = e;
                    } else {
                        self.brush.last = Some(point);
                        self.note = format!("X {:.1}   Z {:.1}", point.x, point.z);
                    }
                }
            }
        }
        Ok(())
    }

    fn press(&mut self, id: u32, trial: &mut Trial, camera: &mut Camera) -> Result<(), String> {
        match id {
            1 => trial.load_scene("meadow")?,
            2 => trial.load_scene("bare")?,
            3 => {
                self.view = match self.view.as_str() {
                    "tree" => "grass",
                    "grass" => "paint",
                    _ => "tree",
                }
                .into();
                self.jump(trial, camera)?;
            }
            4 => trial.reset(),
            5 => self.playback.paused ^= true,
            6 => self.playback.repeat ^= true,
            9..=11 => {
                let target = if id == 10 { 4 } else { 0 };
                let bone = trial.field.tree.segments()[target];
                if !bone.detached {
                    trial.remember();
                    let force = bone.break_impulse() * if id == 9 { 0.22 } else { 1.3 };
                    trial
                        .field
                        .tree
                        .hit(bone.start.lerp(bone.end, 0.7), Vec3::X * force);
                }
            }
            12 => self.brush.erase = false,
            13 => self.brush.erase = true,
            14 => {
                trial.save_paint()?;
                self.note = "Saved grass.json".into();
            }
            17 => self.guides ^= true,
            18 if !trial.restore() => self.note = "No snapshot yet".into(),
            _ => {}
        }
        Ok(())
    }
}

fn ground(camera: &Camera, [w, h]: [f32; 2], pointer: Pointer) -> Option<Vec3> {
    let forward = look_direction(camera.yaw, camera.pitch);
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward);
    let ray = forward
        + (right * ((2. * pointer.x - w) / h) + up * (1. - 2. * pointer.y / h)) * camera.view_tan;
    if ray.y >= -0.001 {
        return None;
    }
    let p = camera.position - ray * (camera.position.y / ray.y);
    (p.x.abs() < 17.5 && p.z.abs() < 17.5).then_some(p)
}

fn buttons(label: &str, items: &[(u32, &str, bool)]) -> PanelRow {
    PanelRow {
        label: label.into(),
        buttons: items
            .iter()
            .map(|&(id, text, selected)| PanelButton {
                id,
                text: text.into(),
                selected,
            })
            .collect(),
        slider: None,
        dropdown: None,
        checks: Vec::new(),
    }
}

fn slider(id: u32, label: &str, value: f32, min: f64, max: f64, step: f64) -> PanelRow {
    let mut row = buttons(label, &[]);
    row.slider = Some(PanelSlider::range(
        id,
        value.into(),
        min,
        max,
        step,
        format!("{value:.2}"),
    ));
    row
}
