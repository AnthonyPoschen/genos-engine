//! Repeatable camera route over 256 km² of ordinary terrain draw data.
use super::{Mode, Options, Trial};
use genos_debug::foliage::stats;
use genos_foliage::grass::{Grass, Stroke};
use genos_json::{array, encode, float, int, object};
use genos_math::{f32_from_f64, Vec3};
use genos_render::{
    foliage::GrassDraw, Bounds, DrawKind, Object, Renderer, Surface, TerrainPatch, TerrainSample,
    TerrainVertex, World, MAT_TERRAIN,
};
use genos_scene::Camera;
use genos_window::{Lifecycle, Window};
use std::time::Instant;

const ALTITUDES: [f32; 9] = [2300., 1200., 400., 100., 35., 18., 8., 4., 1.7];
const GRID: f32 = 125.;
const PAINT: Stroke = Stroke {
    center: [0., 0.],
    radius: 12_000.,
    density: 220,
    length: [0.16, 0.5],
    width: 0.027,
    seed: 733,
};

fn hill(x: f32, z: f32) -> f32 {
    (0.0018 * x + 0.0021 * z).sin() * 48.
        + (0.0036 * z - 0.004 * x).cos() * 23.
        + (0.009 * x + 0.007 * z).sin() * 6.
}

fn terrain(x: f32, z: f32) -> Option<f32> {
    if x.abs() > 8000. || z.abs() > 8000. {
        return None;
    }
    let left = (x / GRID).floor() * GRID;
    let back = (z / GRID).floor() * GRID;
    let u = (x - left) / GRID;
    let v = (z - back) / GRID;
    let right = hill(left + GRID, back);
    let front = hill(left, back + GRID);
    Some(if u + v <= 1. {
        hill(left, back) * (1. - u - v) + u * right + v * front
    } else {
        hill(left + GRID, back + GRID) * (u + v - 1.) + (1. - v) * right + (1. - u) * front
    })
}

fn landscape(world: &mut World) {
    world.objects.clear();
    world.terrain_horizon_m = 10_000.;
    let surface = world.surfaces.len();
    world.surfaces.push(Surface {
        material_flags: MAT_TERRAIN,
        ..Surface::default()
    });
    let mut vertices = Vec::new();
    for i in -64_i16..64 {
        for j in -64_i16..64 {
            let vertex = |dx: i16, dz: i16| {
                let x = f32::from(i + dx) * GRID;
                let z = f32::from(j + dz) * GRID;
                let n = Vec3::new(
                    hill(x - GRID, z) - hill(x + GRID, z),
                    2. * GRID,
                    hill(x, z - GRID) - hill(x, z + GRID),
                )
                .normalize();
                let sample = TerrainSample {
                    height: hill(x, z),
                    normal: [n.x, n.y, n.z],
                    color: [0.27, 0.18, 0.07],
                };
                TerrainVertex::new([x, z], sample, sample)
            };
            let quad = [vertex(0, 0), vertex(0, 1), vertex(1, 0), vertex(1, 1)];
            vertices.extend([0, 1, 2, 2, 1, 3].map(|i| quad[i]));
        }
    }
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0.; 3],
            half: [8000., 80., 8000.],
        },
        kind: DrawKind::Terrain {
            patch: TerrainPatch::new(vertices),
            surface,
            blend: 0.,
        },
    });
}

fn view(leg: usize, t: f32) -> Camera {
    let progress = (f32::from(u16::try_from(leg).unwrap_or_default()) + t) / 8.;
    // Slow the camera as it approaches the ground.
    let path = 1. - (1. - progress).powi(3);
    let x = -6100. + path * 11500.;
    let z = 6100. - path * 11500.;
    let alt = ALTITUDES[leg] + t * (ALTITUDES[leg + 1] - ALTITUDES[leg]);
    let mut camera = Camera::new(x, z, std::f32::consts::FRAC_PI_4);
    camera.position.y = terrain(x, z).unwrap_or_default() + alt;
    camera.pitch = -0.2 - 0.68 * (alt / 2300.).sqrt();
    camera.far = 20_000.;
    camera
}

fn window() -> Result<Lifecycle<Renderer>, String> {
    let mut window = Window::open_named(1104, 680, "genos-foliage-view", "Genos Grass Flight")?;
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)?;
    Ok(Lifecycle::new(window, renderer, permit))
}

fn prepare(options: &Options) -> Result<(Trial, Grass), String> {
    let mut base = Trial::new(&Options {
        scene: "bare".into(),
        wind: options.wind.clone(),
        gust: options.gust.clone(),
        output: super::Output {
            out: options.output.out.clone(),
            ..super::Output::default()
        },
        ..Options::default()
    })?;
    landscape(&mut base.world);
    let eye = view(0, 0.).position;
    let mut grass = if let Some(file) = &options.load {
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        Grass::landscape_from_json(&genos_json::parse(&text)?, eye, terrain)?
    } else {
        let mut grass = Grass::landscape(eye);
        grass.apply(PAINT, terrain)?;
        grass
    };
    for &stroke in &options.strokes {
        grass.apply(stroke, terrain)?;
    }
    base.world.set_grass_cover(grass.strokes());
    Ok((base, grass))
}

pub(super) fn run(options: &Options) -> Result<(), String> {
    if options.mode == Mode::Replay
        || !options.hits.is_empty()
        || options.port.is_some()
        || options.scene != "meadow"
        || options.sweep
        || options.guides
        || options.view != "tree"
    {
        return Err(
            "flight uses its own route and has no tree, playback server or guide overlay".into(),
        );
    }
    let live = options.mode == Mode::Play;
    let ticks = options.steps.unwrap_or(if live { 600 } else { 16 });
    if ticks == 0 || ticks > 100_000 {
        return Err("flight needs 1 to 100000 steps per leg".into());
    }
    let (mut base, mut grass) = prepare(options)?;
    let mut draw = GrassDraw::new(&mut base.world, &grass);
    let mut owner = (live || options.output.screenshot)
        .then(window)
        .transpose()?;
    let mut reports = Vec::new();
    let mut costs = Vec::new();
    for frame in 0..=8 * ticks {
        let leg = (frame / ticks).min(7);
        let t = f32_from_f64(f64::from(frame - leg * ticks) / f64::from(ticks));
        let camera = view(usize::try_from(leg).unwrap_or_default(), t);
        let time = f32_from_f64(f64::from(frame) / 60.);
        let start = Instant::now();
        if grass.follow(camera.position, terrain)? {
            draw.replant(&mut base.world, &grass);
        }
        grass.step(1. / 60., time, &base.field.wind, &[]);
        draw.sync(&mut base.world, &grass);
        costs.push(start.elapsed().as_secs_f64() * 1000.);
        let sample = frame.is_multiple_of(ticks);
        if let Some(life) = owner.as_mut().filter(|_| live || sample) {
            let event = life.window.pump();
            if event.closing || event.escape {
                break;
            }
            if event.resized {
                life.device.resize(event.width, event.height)?;
            }
            let read = sample && options.output.screenshot;
            if let Some(pixels) = life.device.draw(&base.world, &camera, read)? {
                let name = format!("flight-{}.png", frame / ticks);
                genos_debug::png::write_png(
                    &base.output()?.join(name),
                    life.device.width(),
                    life.device.height(),
                    &pixels,
                )?;
            }
        }
        if sample {
            let height = ALTITUDES[reports.len()];
            let report = stats(&grass, None, &base.field.wind, time, options.output.dump);
            eprintln!(
                "flight {height} m: {} roots, {} guides",
                grass.root_count(),
                grass.guide_count()
            );
            reports.push(object([
                ("altitude_m", float(height.into())),
                ("state", report),
            ]));
        }
    }
    costs.sort_by(f64::total_cmp);
    let report = encode(&object([
        ("width_m", int(16000)),
        ("frames", genos_debug::foliage::count(costs.len())),
        (
            "cpu_follow_step_sync_p95_ms",
            float(costs[costs.len() * 95 / 100]),
        ),
        ("samples", array(reports)),
    ]));
    if options.output.screenshot {
        std::fs::write(base.output()?.join("flight.json"), &report).map_err(|e| e.to_string())?;
    }
    if options.output.save {
        base.field.grass = grass;
        base.save_paint()?;
    }
    println!("{report}");
    Ok(())
}
