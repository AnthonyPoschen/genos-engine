use super::{jump, Entry, Lifecycle, Options, Renderer, Trial};
use genos_input::{InputCode, InputSystem};
use genos_render::ScreenRect;
use genos_ui::{button_panel, Action, PanelButton, PanelRow, PanelSlider, Pointer, State};
use genos_window::FocusGate;
use std::time::Instant;

fn row(label: &str, items: &[(u32, &str, bool)]) -> PanelRow {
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
        checks: vec![],
    }
}

fn rows(trial: &Trial, view: &str, density: u8, cycle: bool) -> Vec<PanelRow> {
    let guide = match view {
        "front" | "quarter" | "side" | "rear" => "Check crown shape and branch spacing",
        "needles" => "Inspect the tips and needle density",
        "leaves" => "Check leaf folds and attachment",
        "shrub" => "Look for gaps between leaf layers",
        "blades" => "Inspect curved blades and roots",
        "medium" | "distant" => "Check the same crowns on approach",
        "distant-scope" => "Inspect crowns at 8x",
        "distant-detail" => "Compare with the native 8x image",
        "canopy" => "Inspect the treeline across the valley",
        "mountain" => "Check silhouettes along the peaks",
        "mountain-scope" => "Inspect the distant forest at 8x",
        "understory" => "Inspect the grass and bushes",
        "ridge" => "Find the gap between the trees",
        "detail" | "mountain-detail" => "Compare native 8x with scope",
        "scope" => "Compare the same gap at 8x",
        "clearing" => "Check the outline against grass",
        "soldier" => "Inspect the boots and silhouette",
        "kit" => "Inspect straps and fabric",
        _ => "Inspect the receiver and optic",
    };
    let mut slider = row("Density", &[]);
    slider.slider = Some(PanelSlider::range(
        5,
        density.into(),
        0.,
        100.,
        5.,
        format!("{density}%"),
    ));
    let roots = match &trial.forest {
        Some(f) if f.layout.detailed() => format!(
            "{} clumps   {} grass roots",
            f.stands.iter().map(|s| s.clumps).sum::<usize>(),
            trial.roots
        ),
        _ => format!("{} grass roots", trial.roots),
    };
    vec![
        row(
            view,
            &[(1, "Next", false), (2, "Reset", false), (3, "Loop", cycle)],
        ),
        row(&guide.replace("8x", &format!("{}x", trial.zoom)), &[]),
        slider,
        row(
            &format!(
                "{} trees   {} bushes",
                trial.trees,
                trial.forest.as_ref().map_or(0, |f| f
                    .stands
                    .iter()
                    .map(|s| s.bushes)
                    .sum::<usize>())
            ),
            &[(4, "Apply", density != trial.density)],
        ),
        row(&roots, &[]),
        row(
            if trial.screen {
                "Screen LOD"
            } else {
                "Source geometry"
            },
            &[],
        ),
        row("1 sparse  2 full  Z zoom  H hide", &[]),
    ]
}

fn initial_view(entry: &Entry, options: &Options) -> usize {
    entry
        .checkpoints
        .iter()
        .position(|p| Some(&p.name) == options.view.as_ref())
        .unwrap_or(0)
}

pub fn run(
    life: &mut Lifecycle<Renderer>,
    entry: &Entry,
    options: &Options,
    mut trial: Trial,
) -> Result<(), String> {
    let mut input = InputSystem::new();
    let mut focus = FocusGate::default();
    let mut ui = State::default();
    let initial = initial_view(entry, options);
    let mut index = initial;
    let mut camera = jump(&mut life.device, &entry.checkpoints[index], trial.zoom);
    let mut hidden = false;
    let mut cycle = false;
    let start = Instant::now();
    let mut since = start;
    let mut density = trial.density;
    let mut ticks = 0;
    loop {
        let frame = life.window.pump();
        if frame.closing || frame.escape {
            return Ok(());
        }
        resize(life, &frame)?;
        let gated = focus.gate(&frame);
        input.begin_frame();
        life.window.write_devices(&mut input, &gated);
        if input.keyboard.pressed(InputCode::key_h) {
            hidden ^= true;
        }
        let mut actions = Vec::new();
        let mut overlay = Vec::new();
        if !hidden {
            (overlay, actions) = panel(
                &mut ui,
                &frame,
                &gated,
                &camera,
                &rows(&trial, &entry.checkpoints[index].name, density, cycle),
            );
        }
        shortcuts(
            &input,
            &mut actions,
            cycle && since.elapsed().as_secs() >= 3,
        );
        for action in actions {
            match action {
                Action::Press(id @ (1 | 2)) => {
                    index = if id == 1 {
                        (index + 1) % entry.checkpoints.len()
                    } else {
                        initial
                    };
                    camera = jump(&mut life.device, &entry.checkpoints[index], trial.zoom);
                    since = Instant::now();
                }
                Action::Press(8) => {
                    trial.zoom = next_zoom(trial.zoom);
                    camera = jump(&mut life.device, &entry.checkpoints[index], trial.zoom);
                }
                Action::Press(3) => {
                    cycle ^= true;
                    since = Instant::now();
                }
                Action::Press(id @ (4 | 6 | 7)) => {
                    density = match id {
                        6 => 0,
                        7 => 100,
                        _ => density,
                    };
                    trial.configure(density)?;
                }
                Action::Slide { id: 5, value } => {
                    density = (0..=100u8)
                        .find(|&v| (f64::from(v) - value).abs() < 0.5)
                        .unwrap_or(density);
                }
                Action::SetLamp { .. }
                | Action::ScaleIntensity(_)
                | Action::SetAntialias(_)
                | Action::ToggleBoxRun
                | Action::Press(_)
                | Action::Slide { .. }
                | Action::Select { .. }
                | Action::Toggle { .. } => {}
            }
        }
        trial.focus(camera.position)?;
        trial
            .world
            .set_plant_wind(start.elapsed().as_secs_f32(), trial.wind);
        trial.select(&camera, &life.device, false)?;
        ticks += 1;
        let done = options.frames == Some(ticks);
        let pixels = life
            .device
            .draw_with_overlay(&trial.world, &camera, &overlay, done, false)?;
        if done {
            return save_review(&life.device, &trial, pixels);
        }
    }
}

fn save_review(renderer: &Renderer, trial: &Trial, pixels: Option<Vec<u8>>) -> Result<(), String> {
    let image = pixels.ok_or("review readback failed")?;
    std::fs::create_dir_all(trial.output()).map_err(|e| e.to_string())?;
    genos_debug::png::write_png(
        &trial.output().join("review.png"),
        renderer.width(),
        renderer.height(),
        &image,
    )
}

fn panel(
    ui: &mut State,
    frame: &genos_window::Frame,
    gated: &genos_window::GatedInput,
    camera: &genos_scene::Camera,
    rows: &[PanelRow],
) -> (Vec<ScreenRect>, Vec<Action>) {
    let viewport = [frame.width, frame.height].map(|v| genos_math::f32_from_f64(v.into()));
    let pointer = Pointer::at(
        frame.pointer_x,
        frame.pointer_y,
        gated.mouse_left || gated.capture_click,
    );
    let panel = button_panel(ui, "Geometry", rows, viewport, camera, pointer);
    let overlay = panel
        .paints
        .into_iter()
        .map(|p| ScreenRect {
            x: p.x,
            y: p.y,
            w: p.w,
            h: p.h,
            color: p.color,
        })
        .collect();
    (overlay, panel.actions)
}

fn resize(life: &mut Lifecycle<Renderer>, frame: &genos_window::Frame) -> Result<(), String> {
    if frame.resized {
        life.device.resize(frame.width, frame.height)?;
    }
    Ok(())
}

fn next_zoom(zoom: u16) -> u16 {
    if zoom == 1024 {
        8
    } else {
        zoom * 2
    }
}

fn shortcuts(input: &InputSystem, actions: &mut Vec<Action>, advance: bool) {
    for (key, id) in [
        (InputCode::key_v, 1),
        (InputCode::key_r, 2),
        (InputCode::key_1, 6),
        (InputCode::key_2, 7),
        (InputCode::key_z, 8),
    ] {
        if input.keyboard.pressed(key) {
            actions.push(Action::Press(id));
        }
    }
    if advance && actions.is_empty() {
        actions.push(Action::Press(1));
    }
}
