#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

//! Lavapipe froxel against the CPU column integral.
//!
//! `run_fog` is the inject and integrate dispatches. The frame test draws a
//! Low-preset picture with fog and without it. The composed bytes must differ,
//! and the frame's own column buffer must match the CPU integral.
//! Times are lavapipe timestamps, not RTX 4070 measurements.

mod common;
#[allow(dead_code, reason = "only the four-power scope is needed here")]
mod scope_fixture;
#[path = "froxel_gpu/cloud_motion.rs"]
mod cloud_motion;
#[path = "froxel_gpu/daylight.rs"]
mod daylight;
use common::PresentedFrame;
use genos_render::{
    column_peak, composed_frame_camera, composed_frame_scene, inject, integrate_unshadowed,
    picture_mean_abs, picture_unchanged, DirectSun, FogDispatch, FogView, GridSize, Renderer,
    World, FOG_DEPTH, WEATHER_GRID, WEATHER_SURFACE,
};
use genos_scene::FogSettings;
use genos_window::Window;

fn pixel_count(n: usize) -> f64 {
    f64::from(u32::try_from(n).expect("test image dimensions fit u32"))
}

const COLUMN_ABS: f32 = 1.0e-3;

fn open(width: u32, height: u32) -> Result<genos_window::Lifecycle<Renderer>, String> {
    let mut window = Window::open_proof(width, height)?;
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)?;
    Ok(genos_window::Lifecycle::new(window, renderer, permit))
}

fn height_fog() -> FogSettings {
    FogSettings {
        enabled: true,
        density: 0.08,
        thickness: 40.0,
        albedo: 1.0,
        phase_g: 0.4,
        history: false,
        gi: false,
        ..FogSettings::default()
    }
}

fn job(settings: FogSettings, size: GridSize) -> FogDispatch {
    FogDispatch {
        settings,
        view: FogView::look([0.0, 1.6, 0.0], 0.0, 0.0, 0.5, 1.0),
        size,
        sun: DirectSun {
            toward: [0.0, 1.0, 0.0],
            color: [1.0, 0.95, 0.85],
        },
        lamps: Vec::new(),
        scene: None,
        flags: 0,
        stop_slices: 0,
        read_extinction: true,
        reference_far: 0.0,
    }
}

fn peak_column(gpu: &[genos_render::FogColumn], cpu: &[genos_render::FogColumn]) -> f32 {
    let mut peak = 0.0_f32;
    for (left, right) in gpu.iter().zip(cpu) {
        for channel in 0..3 {
            peak = peak.max((left.inscatter[channel] - right.inscatter[channel]).abs());
        }
        peak = peak.max((left.transmittance - right.transmittance).abs());
    }
    peak
}

#[test]
fn gpu_columns_match_the_unshadowed_integral() {
    let mut owner = open(64, 64).expect("lavapipe device");
    let renderer = &mut *owner.device;
    let settings = height_fog();
    let size = GridSize {
        width: 4,
        height: 2,
        slices: 4,
    };
    let view = FogView::look([0.0, 1.6, 0.0], 0.0, 0.0, 0.5, 1.0);
    let sun = DirectSun {
        toward: [0.0, 1.0, 0.0],
        color: [1.0, 0.95, 0.85],
    };
    let cpu = integrate_unshadowed(&settings, &view, size, sun);
    let extinction = inject(&settings, &view, size);
    let gpu = renderer
        .run_fog(&job(settings, size))
        .expect("froxel dispatch");
    assert_eq!(gpu.columns.len(), cpu.len());
    let err = peak_column(&gpu.columns, &cpu);
    assert!(
        err <= COLUMN_ABS,
        "column abs {err} limit {COLUMN_ABS} pass_ms {} vram {}",
        gpu.pass_ms,
        gpu.vram_bytes
    );
    assert_eq!(gpu.extinction.len(), extinction.extinction.len());
    let mut ext = 0.0_f32;
    for (left, right) in gpu.extinction.iter().zip(&extinction.extinction) {
        ext = ext.max((left - right).abs());
    }
    assert!(ext <= COLUMN_ABS, "extinction abs {ext} limit {COLUMN_ABS}");
    assert!(gpu.vram_bytes > 0, "froxel allocation was 0");
    println!(
        "froxel parity lavapipe pass_ms {} vram_bytes {} column_abs {err} extinction_abs {ext}",
        gpu.pass_ms, gpu.vram_bytes
    );
}

#[test]
fn a_low_preset_frame_dispatches_the_froxel() {
    let mut owner = open(64, 64).expect("lavapipe device");
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let scene = composed_frame_scene(true);
    let world = World::from_scene(scene.clone());
    let camera = composed_frame_camera();
    let _ = window.pump();
    let on = renderer
        .draw(&world, &camera, true)
        .expect("draw")
        .expect("readback");
    let probe = renderer.fog_frame_probe(&scene.fog, scene.lighting.preset);
    assert_eq!(probe.dispatches, 1, "the frame did not dispatch froxel");
    assert_eq!(probe.history_accepts, 0);
    assert_eq!(probe.history_rejects, 0);
    assert!(probe.vram_bytes > 0, "frame vram was 0");
    assert!(probe.pass_ms.is_finite() && probe.pass_ms > 0.0);
    let columns = renderer.frame_fog_columns().expect("frame columns");
    let reference = renderer.frame_fog_reference(&scene);
    let err = column_peak(&columns, &reference);
    assert!(
        err <= f64::from(COLUMN_ABS),
        "frame column abs {err} limit {COLUMN_ABS}"
    );
    let off_scene = composed_frame_scene(false);
    let off_probe = renderer.fog_frame_probe(&off_scene.fog, off_scene.lighting.preset);
    assert_eq!(off_probe.dispatches, 0);
    assert_eq!(off_probe.pass_ms, 0.0);
    let off_world = World::from_scene(off_scene);
    let off = renderer
        .draw(&off_world, &camera, true)
        .expect("fog off draw")
        .expect("fog off readback");
    let unchanged = picture_unchanged(&on, &off);
    let mean = picture_mean_abs(&on, &off);
    println!(
        "froxel frame lavapipe pass_ms {} vram_bytes {} column_abs {err} picture_unchanged {unchanged} picture_mean_abs {mean}",
        probe.pass_ms, probe.vram_bytes
    );
    assert!(
        unchanged <= 0.0,
        "fog did not change the composed picture, mean abs {mean}"
    );
}

/// GPU froxel columns against `genos-fog-ref` on the Low grid (ADR 0026 F2).
///
/// Relative error is at most 1% where the reference in-scatter or transmittance
/// is above 1e-3. Below that the absolute error is at most 1e-5. The four
/// scenes are uniform density, height fog, a point lamp, and a sun shaft.
const F2_REL: f32 = 0.01;
const F2_ABS: f32 = 1.0e-5;
const F2_LUMA: f64 = 1.0e-3;

#[test]
fn gpu_froxel_matches_fog_ref_within_one_percent() {
    use genos_fog_ref::froxel::Preset;

    let mut owner = open(64, 64).expect("lavapipe device");
    let renderer = &mut *owner.device;
    let grid = Preset::Low.grid();
    let mut worst = Vec::new();
    for scene in f2_scenes() {
        let cam = f2_camera(&scene.ray);
        let frame = scene.scene.froxel_frame(grid, cam);
        let gpu = renderer
            .run_fog(&f2_job(&scene, cam, grid))
            .expect("froxel dispatch");
        let err = f2_column_error(&frame, cam, grid, &gpu.columns);
        println!(
            "f2 {} rel_or_abs {err:.6} columns {}",
            scene.name,
            gpu.columns.len()
        );
        if err > F2_REL {
            worst.push(format!("{} {err:.6}", scene.name));
        }
    }
    assert!(worst.is_empty(), "fog-ref 1% gate: {worst:?}");
}

struct F2Scene {
    name: &'static str,
    scene: genos_fog_ref::Scene,
    ray: genos_fog_ref::Ray,
}

fn f2_scenes() -> Vec<F2Scene> {
    vec![f2_uniform(), f2_height(), f2_lamp(), f2_shaft()]
}

fn f2_uniform() -> F2Scene {
    use genos_fog_ref::{Light, Medium, Ray, Scene, V3};
    let sun = V3::new(0.5, 1.0, 0.0).norm();
    F2Scene {
        name: "uniform density",
        scene: Scene {
            medium: Medium::Homogeneous {
                sigma_t: 0.2,
                albedo: 0.8,
                top: 5.0,
            },
            g: 0.6,
            lights: vec![Light::Sun {
                to_light: sun,
                irradiance: 3.0,
            }],
            occluders: vec![],
            background: 0.5,
        },
        ray: Ray {
            o: V3::new(0.0, 1.0, 0.0),
            d: V3::new(1.0, 0.0, 0.0),
            tmax: 10.0,
        },
    }
}

fn f2_height() -> F2Scene {
    use genos_fog_ref::{Light, Medium, Ray, Scene, V3};
    let down = V3::new(1.0, -0.2, 0.0).norm();
    F2Scene {
        name: "height fog",
        scene: Scene {
            medium: Medium::Height {
                sigma0: 0.3,
                scale_height: 1.5,
                albedo: 0.9,
            },
            g: 0.3,
            lights: vec![Light::Sun {
                to_light: V3::new(1.0, 0.15, 0.3).norm(),
                irradiance: 2.0,
            }],
            occluders: vec![],
            background: 0.0,
        },
        ray: Ray {
            o: V3::new(0.0, 2.0, 0.0),
            d: down,
            tmax: 2.0 / -down.y,
        },
    }
}

fn f2_lamp() -> F2Scene {
    use genos_fog_ref::{Light, Medium, Ray, Scene, V3};
    F2Scene {
        name: "lamp in fog",
        scene: Scene {
            medium: Medium::Homogeneous {
                sigma_t: 0.15,
                albedo: 0.8,
                top: f64::INFINITY,
            },
            g: 0.0,
            lights: vec![Light::Point {
                pos: V3::new(0.0, 2.0, 0.5),
                intensity: 8.0,
                on: true,
            }],
            occluders: vec![],
            background: 0.0,
        },
        ray: Ray {
            o: V3::new(-5.0, 1.0, 0.0),
            d: V3::new(1.0, 0.0, 0.0),
            tmax: 10.0,
        },
    }
}

fn f2_shaft() -> F2Scene {
    use genos_fog_ref::{Aabb, Light, Medium, Ray, Scene, V3};
    let (ceil_lo, ceil_hi, half, big) = (3.0, 3.2, 0.5, 10.0);
    let slab = |min, max| Aabb { min, max };
    F2Scene {
        name: "sun shafts",
        scene: Scene {
            medium: Medium::Homogeneous {
                sigma_t: 0.1,
                albedo: 0.9,
                top: ceil_lo,
            },
            g: 0.2,
            lights: vec![Light::Sun {
                to_light: V3::new(0.3, 1.0, 0.0).norm(),
                irradiance: 5.0,
            }],
            occluders: vec![
                slab(V3::new(-big, ceil_lo, -big), V3::new(-half, ceil_hi, big)),
                slab(V3::new(half, ceil_lo, -big), V3::new(big, ceil_hi, big)),
                slab(V3::new(-half, ceil_lo, -big), V3::new(half, ceil_hi, -half)),
                slab(V3::new(-half, ceil_lo, half), V3::new(half, ceil_hi, big)),
            ],
            background: 0.0,
        },
        ray: Ray {
            o: V3::new(-6.0, 1.0, 0.0),
            d: V3::new(1.0, 0.0, 0.0),
            tmax: 12.0,
        },
    }
}

fn f2_camera(ray: &genos_fog_ref::Ray) -> genos_fog_ref::froxel::Camera {
    use genos_fog_ref::froxel::Camera;
    Camera {
        pos: ray.o,
        forward: ray.d,
        fov_y: 60_f64.to_radians(),
        aspect: 16.0 / 9.0,
        near: 0.1,
        far: ray.tmax,
    }
}

fn f2_basis(forward: genos_fog_ref::V3) -> (genos_fog_ref::V3, genos_fog_ref::V3) {
    use genos_fog_ref::V3;
    let up = if forward.y.abs() > 0.99 {
        V3::new(0.0, 0.0, 1.0)
    } else {
        V3::new(0.0, 1.0, 0.0)
    };
    let right = cross64(forward, up);
    let right = right * (1.0 / right.len());
    let up = cross64(right, forward);
    (right, up)
}

fn cross64(a: genos_fog_ref::V3, b: genos_fog_ref::V3) -> genos_fog_ref::V3 {
    use genos_fog_ref::V3;
    V3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

fn f32_of(value: f64) -> f32 {
    genos_render::pack_f32(value)
}

fn f2_job(
    scene: &F2Scene,
    cam: genos_fog_ref::froxel::Camera,
    grid: genos_fog_ref::froxel::Grid,
) -> FogDispatch {
    use genos_fog_ref::{Light, Medium};
    use genos_render::{DirectSun, FogPointLamp, FogView, GridSize, FOG_F2_REFERENCE};
    use genos_scene::{FogSettings, FogShape, FogVolume};
    let (right, up) = f2_basis(cam.forward);
    let ty = f32_of((cam.fov_y * 0.5).tan());
    let view = FogView {
        origin: [f32_of(cam.pos.x), f32_of(cam.pos.y), f32_of(cam.pos.z)],
        forward: [
            f32_of(cam.forward.x),
            f32_of(cam.forward.y),
            f32_of(cam.forward.z),
        ],
        right: [f32_of(right.x), f32_of(right.y), f32_of(right.z)],
        up: [f32_of(up.x), f32_of(up.y), f32_of(up.z)],
        tan_half_x: ty * f32_of(cam.aspect),
        tan_half_y: ty,
    };
    let (density, height, thickness, albedo) = match scene.scene.medium {
        Medium::Homogeneous {
            sigma_t,
            albedo,
            top,
        } => (
            f32_of(sigma_t),
            if top.is_finite() { f32_of(top) } else { 1.0e20 },
            0.0,
            f32_of(albedo),
        ),
        Medium::Height {
            sigma0,
            scale_height,
            albedo,
        } => (f32_of(sigma0), 0.0, f32_of(scale_height), f32_of(albedo)),
    };
    let mut sun = DirectSun {
        toward: [0.0, 1.0, 0.0],
        color: [0.0, 0.0, 0.0],
    };
    let mut lamps = Vec::new();
    for light in &scene.scene.lights {
        match *light {
            Light::Sun {
                to_light,
                irradiance,
            } => {
                let e = f32_of(irradiance);
                sun = DirectSun {
                    toward: [f32_of(to_light.x), f32_of(to_light.y), f32_of(to_light.z)],
                    color: [e, e, e],
                };
            }
            Light::Point { pos, intensity, on } if on => {
                let e = f32_of(intensity);
                lamps.push(FogPointLamp {
                    position: [f32_of(pos.x), f32_of(pos.y), f32_of(pos.z)],
                    color: [e, e, e],
                });
            }
            Light::Point { .. } => {}
        }
    }
    let volumes = scene
        .scene
        .occluders
        .iter()
        .map(|box_| FogVolume {
            shape: FogShape::Box,
            position: [f32_of(box_.min.x), f32_of(box_.min.y), f32_of(box_.min.z)],
            extents: [f32_of(box_.max.x), f32_of(box_.max.y), f32_of(box_.max.z)],
            density: 0.0,
            albedo: 0.0,
            phase_g: 0.0,
            falloff: 0.0,
        })
        .collect();
    FogDispatch {
        settings: FogSettings {
            enabled: true,
            density,
            height,
            thickness,
            albedo,
            phase_g: f32_of(scene.scene.g),
            volumes,
            ..FogSettings::default()
        },
        view,
        size: GridSize {
            width: grid.w,
            height: grid.h,
            slices: grid.d,
        },
        sun,
        lamps,
        scene: None,
        flags: FOG_F2_REFERENCE,
        stop_slices: 0,
        read_extinction: false,
        reference_far: f32_of(cam.far),
    }
}

fn f2_column_error(
    frame: &genos_fog_ref::froxel::Frame,
    cam: genos_fog_ref::froxel::Camera,
    grid: genos_fog_ref::froxel::Grid,
    gpu: &[genos_render::FogColumn],
) -> f32 {
    use genos_fog_ref::Ray;
    let mut worst = 0.0_f32;
    for row in 0..grid.h {
        for col in 0..grid.w {
            let u = (f64::from(col) + 0.5) / f64::from(grid.w);
            let v = (f64::from(row) + 0.5) / f64::from(grid.h);
            let dir = cam.dir(u, v);
            let cos = dir.dot(cam.forward).max(1.0e-6);
            let ray = Ray {
                o: cam.pos,
                d: dir,
                tmax: cam.far / cos,
            };
            let lit = frame.compose(ray, 0.0);
            let trans = frame.compose(ray, 1.0) - lit;
            let index = usize::try_from(row * grid.w + col).unwrap_or(0);
            let Some(column) = gpu.get(index) else {
                return f32::MAX;
            };
            for channel in column.inscatter {
                worst = worst.max(f2_gate(f32_of(lit), channel));
            }
            worst = worst.max(f2_gate(f32_of(trans), column.transmittance));
        }
    }
    worst
}

fn f2_gate(reference: f32, got: f32) -> f32 {
    let gap = (reference - got).abs();
    if f64::from(reference.abs()) > F2_LUMA {
        gap / reference.abs()
    } else if gap > F2_ABS {
        F2_REL + gap
    } else {
        0.0
    }
}

fn wall_scene(distance: f32) -> genos_scene::Scene {
    wall_target(distance, distance * 0.4)
}

// These rays land at x = 0 or 32 m, up to 500 m above the ground.
// Leave margin for the centre pixel without voxelizing a 1.44 km wide
// facade in the background cone field during a cold pipeline build.
fn shadow_receiver() -> genos_scene::Scene {
    let mut scene = wall_scene(1800.);
    scene.wall_mut(0).half_x = 96.;
    scene
}

fn wall_target(distance: f32, half: f32) -> genos_scene::Scene {
    use genos_scene::{AmbientMode, HdrSettings, Light, LightingPreset, Vec3, Wall};
    let mut scene = composed_frame_scene(true).replace_parts(
        vec![Wall {
            position: Vec3::new(0.0, 0.0, -distance - 0.1),
            half_x: half,
            half_z: 0.1,
            height: 2. * half,
            base: 1.0 - half,
            color: [1.0; 3],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        }],
        vec![],
        vec![Light {
            position: Vec3::ZERO,
            color: [1.0; 3],
            direction: Vec3::new(0.0, -0.1, -1.0),
        }],
    );
    scene.hdr = HdrSettings::for_preset(LightingPreset::High);
    scene.lighting.gi.enabled = false;
    scene.lighting.bounce.count = 0;
    scene.lighting.ambient.mode = AmbientMode::Off;
    scene.lighting.probes.enabled = false;
    scene.lighting.world_cache.enabled = false;
    scene.lighting.compose_reuse = false;
    scene.lighting.direct.resolution_scale = 1;
    scene.lighting.direct.specular = false;
    scene.lighting.restir_di = false;
    scene
}

#[test]
fn fog_transmission_stops_at_the_visible_wall() -> Result<(), String> {
    use genos_scene::{FogShape, FogVolume, Vec3};
    let mut owner = open(64, 64)?;
    let mut camera = composed_frame_camera();
    camera.far = 3000.0;
    camera.set_pose(Vec3::new(0.0, 1.0, 0.0), 0.0, 0.0);
    let mut warmup = 128;
    for (distance, uniform, expected) in [
        (5.0, Some(0.1), 0.60653),
        (5.0, Some(0.001), 0.99501),
        (25.0, Some(0.001), 0.97531),
        (100.0, Some(0.001), 0.90484),
        (500.0, Some(0.001), 0.60653),
        (1000.0, Some(0.001), 0.36788),
        (5000.0, Some(0.001), 0.00674),
        (99.0, None, 1.0),
        (150.0, None, 0.60653),
        (300.0, None, 0.36788),
    ] {
        // Only the centre ray is measured. Keep several pixels of wall
        // around it without voxelising a 4 km square at the farthest range.
        let mut scene = wall_target(distance, (distance * 0.4_f32).min(16.).max(distance * 0.06));
        scene.hdr.exposure_mode = genos_scene::ExposureMode::Fixed;
        scene.fog.thickness = 0.0;
        scene.fog.albedo = 0.0;
        scene.fog.density = uniform.unwrap_or(0.0);
        if uniform.is_none() {
            scene.fog.volumes = vec![FogVolume {
                shape: FogShape::Box,
                position: [0.0, 1.0, -150.0],
                extents: [50.0; 3],
                density: 0.01,
                albedo: 0.0,
                phase_g: 0.0,
                falloff: 0.0,
            }];
        }
        let mut draw = |enabled: bool, far: f32| -> Result<(f64, u8), String> {
            camera.far = far;
            scene.fog.enabled = enabled;
            let frame = PresentedFrame::from_draw(
                &mut owner.window,
                &mut owner.device,
                &World::from_scene(scene.clone()),
                &camera,
            );
            let image = owner.device.read_scene()?;
            let index = usize::try_from((image.height / 2) * image.width + image.width / 2)
                .map_err(|e| e.to_string())?;
            assert!((image.distance_m[index] - f64::from(distance)).abs() < 1.0);
            Ok((image.rgb[3 * index], frame.pixels[4 * index + 1]))
        };
        let near_limit = if distance >= 3000. { 6000. } else { 3000. };
        // The first wall can still change after frame 48 during startup.
        // Keep the clear reference and the post-fog drift check independent.
        for _ in 0..warmup {
            draw(false, near_limit)?;
        }
        warmup = 48;
        let clear = draw(false, near_limit)?;
        assert!(clear.0 > 0.1);
        let mut min_t = f64::INFINITY;
        let mut max_t = f64::NEG_INFINITY;
        for far in [near_limit, 2. * near_limit] {
            for _ in 0..3 {
                let (linear, display) = draw(true, far)?;
                let transmission = linear / clear.0;
                min_t = min_t.min(transmission);
                max_t = max_t.max(transmission);
                eprintln!(
                    "wall {distance} m far {far} transmission {transmission} expected {expected}"
                );
                assert!(
                    (transmission - expected).abs() < 0.01,
                    "{transmission} vs {expected} (guard {FOG_DEPTH})"
                );
                if expected < 0.5 {
                    assert!(
                        display.saturating_add(3) < clear.1,
                        "{display} vs {clear:?} (guard {FOG_DEPTH})"
                    );
                }
            }
        }
        let after = draw(false, near_limit)?;
        assert!(
            (after.0 / clear.0 - 1.).abs() < 0.005,
            "clear wall {distance} m changed from {clear:?} to {after:?}"
        );
        assert!(
            max_t - min_t < 0.01,
            "wall {distance} m varied from {min_t} to {max_t}"
        );
    }
    Ok(())
}

#[test]
fn street_transmission_matches_across_nested_cell_boundaries() -> Result<(), String> {
    use genos_scene::{
        Vec3,
        weather::{Column, WeatherGrid},
    };
    let mut owner = open(65, 65)?;
    let mut camera = composed_frame_camera();
    camera.set_pose(Vec3::new(0., 6., 0.), 0., 0.);
    let mut scene = wall_scene(40.);
    scene.light_mut(0).direction = Vec3::new(-1., -0.1, -1.).normalize();
    scene.fog.enabled = false;
    let mut world = World::from_scene(scene);
    let mut opaque = Column::new(0., 10., 5., [0.; 2]);
    opaque.layers[0].aerosol_per_m = 1.;
    let mut sample = |n: usize, extinction: f64| -> Result<f64, String> {
        let mut local = opaque;
        local.layers[0].aerosol_per_m = extinction;
        // At 64 m spacing both ends lie within one cell. At 16 m
        // spacing the same line crosses three cells of identical air.
        let origin = [-92., -108.];
        let parent = WeatherGrid::new(origin, [1, 1], 128., vec![opaque])?;
        let count = u32::try_from(n).map_err(|e| e.to_string())?;
        let child = WeatherGrid::new(origin, [n, n], 128. / f64::from(count), vec![local; n * n])?;
        world.set_nested_weather(&parent, [&child])?;
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        let i = image.distance_m.len() / 2;
        assert!((image.distance_m[i] - 40.).abs() < 0.1);
        Ok(image.rgb[3 * i])
    };
    let clear = sample(8, 0.)?;
    let obscured = sample(8, 1.)?;
    assert!((clear - obscured).abs() > 0.1);
    for n in [2, 8] {
        let transmission = (sample(n, 0.02)? - obscured) / (clear - obscured);
        assert!(
            (transmission - (-0.8_f64).exp()).abs() < 0.01,
            "{n} cells per side, T={transmission}"
        );
    }
    Ok(())
}

#[test]
fn visible_weather_matches_the_cpu_through_a_distant_bank() -> Result<(), String> {
    use genos_scene::{
        weather::{Band, Column, WeatherGrid},
        Vec3,
    };
    let mut owner = open(64, 64)?;
    let mut camera = composed_frame_camera();
    camera.far = 1000.0;
    camera.set_pose(Vec3::new(0., 6., 0.), 0., 0.);
    let mut scene = wall_scene(250.);
    // Light the target from the side. Even when the bank is raised over
    // the camera, this test measures only the view ray through it.
    scene.light_mut(0).direction = Vec3::new(-1., -0.1, -1.).normalize();
    scene.fog.enabled = false;
    let mut world = World::from_scene(scene);
    let clear = Column::new(0., 10., 5., [0.; 2]);
    let grid =
        |middle: Column| WeatherGrid::new([-50., -275.], [1, 3], 100., vec![clear, middle, clear]);
    let mut draw = |field: Option<&WeatherGrid>| -> Result<[f64; 2], String> {
        if let Some(field) = field {
            let fine = WeatherGrid::new([-50., -175.], [2, 2], 50., vec![field.columns()[1]; 4])?;
            let mut obscured = clear;
            obscured.layers[0].aerosol_per_m = 1.;
            let parent = grid(obscured)?;
            world.set_nested_weather(&parent, [&fine])?;
            assert!(world.set_nested_weather(&parent, [&fine, &fine]).is_err());
        } else {
            world.set_weather(None)?;
        }
        let pixels =
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera).pixels;
        let image = owner.device.read_scene()?;
        let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        assert!((image.distance_m[i] - 250.).abs() < 1.);
        Ok([image.rgb[3 * i], f64::from(pixels[4 * i])])
    };
    draw(None)?;
    let baseline = draw(None)?;
    let empty = draw(Some(&grid(clear)?))?;
    let mut opaque = clear;
    opaque.layers[0].aerosol_per_m = 1.;
    let haze = draw(Some(&grid(opaque)?))?;
    assert!(
        (empty[0] - haze[0]).abs() > 0.1,
        "clear {empty:?} opaque {haze:?} (guard {WEATHER_GRID})"
    );
    assert!((empty[1] - haze[1]).abs() > 5.);
    let mut bank = clear;
    bank.layers[0].aerosol_per_m = 0.003;
    bank.layers[0].dust_mg_kg = 0.1;
    bank.layers[0].liquid_g_kg = 0.015;
    bank.layers[0].ice_g_kg = 0.02;
    let mut below = 0.;
    for ground in [0., -20.] {
        bank.ground_m = ground;
        let field = grid(bank)?;
        let reference = field
            .optics_between([0., 6., 0.], [0., 6., -250.], field.tick(), Band::Visible)
            .ok_or("CPU ray")?;
        let target = draw(Some(&field))?;
        if ground == 0. {
            below = target[0];
        }
        let transmission = (target[0] - haze[0]) / (empty[0] - haze[0]);
        eprintln!(
            "weather transmission {transmission}, CPU {}",
            reference.transmission
        );
        assert!((transmission - reference.transmission).abs() < 0.01);
    }
    bank.ground_m = 35.;
    let hollow = draw(Some(&grid(bank)?))?;
    assert!((hollow[0] - below).abs() < 0.001);
    assert!((draw(None)?[0] - baseline[0]).abs() < 0.001);
    // A parallel site replaces the right half of a regional fog bank.
    // The view stays to its left. Along this ray the two regional rows
    // should keep their original gradient, even right beside the site.
    let mut unshadowed = wall_scene(250.);
    unshadowed.fog.enabled = false;
    unshadowed.light_mut(0).direction = Vec3::new(0., -1., -1.).normalize();
    let mut world = World::from_scene(unshadowed);
    let mut fog = clear;
    fog.layers[0].liquid_g_kg = 0.045;
    let mut beside = |offset: f64, wet: Column| -> Result<f64, String> {
        let regional = WeatherGrid::new(
            [offset - 512., -732.],
            [2, 2],
            512.,
            vec![wet, clear, clear, clear],
        )?;
        let site = WeatherGrid::new([offset, -732.], [2, 4], 256., vec![clear; 8])?;
        world.set_nested_weather(&regional, [&site])?;
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        Ok(image.rgb[3 * i])
    };
    let interior = beside(256., fog)?;
    let edge = beside(8., fog)?;
    let dry = beside(256., clear)?;
    eprintln!("fog along site interior={interior} edge={edge} dry={dry}");
    assert!((interior - dry).abs() > 0.005);
    assert!(((edge - interior) / (interior - dry)).abs() < 0.01);
    Ok(())
}

#[test]
fn weather_ceiling_includes_high_sites_and_allows_descent() -> Result<(), String> {
    use genos_scene::{
        weather::{Column, WeatherGrid},
        Vec3,
    };
    let mut owner = open(64, 64)?;
    let mut camera = composed_frame_camera();
    camera.far = 1000.;
    let mut scene = wall_scene(250.);
    scene.light_mut(0).direction = Vec3::new(-1., -0.1, -1.).normalize();
    scene.fog.enabled = false;
    let mut world = World::from_scene(scene);
    // The regional atmosphere ends at y=0. The eye starts above it.
    let low = Column::new(-3000., 10., 5., [0.; 2]);
    let parent = WeatherGrid::new([-50., -275.], [1, 3], 100., vec![low; 3])?;
    for pitch in [0.12_f32, -0.12] {
        camera.set_pose(Vec3::new(0., 6., 0.), 0., pitch);
        let mut draw = |ground, extinction| -> Result<f64, String> {
            let mut bank = Column::new(ground, 10., 5., [0.; 2]);
            for layer in &mut bank.layers {
                layer.aerosol_per_m = extinction;
            }
            let site = WeatherGrid::new([-50., -175.], [2, 2], 50., vec![bank; 4])?;
            world.set_nested_weather(&parent, [&site])?;
            let _ =
                PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            let image = owner.device.read_scene()?;
            let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
                .map_err(|e| e.to_string())?;
            assert!((image.distance_m[i] - 252.).abs() < 2.);
            Ok(image.rgb[3 * i])
        };
        let clear = draw(0., 0.)?;
        let opaque = draw(0., 1.)?;
        assert!((clear - opaque).abs() > 0.1);
        for ground in [0., -3000.] {
            let measured = (draw(ground, 0.01)? - opaque) / (clear - opaque);
            // Descending rays enter the low bank before its near face at 75 m.
            let expected = if pitch > 0. && ground < 0. {
                1.
            } else {
                (-1. / f64::from(pitch).cos()).exp()
            };
            assert!(
                (measured - expected).abs() < 0.01,
                "pitch {pitch} ground {ground}: {measured} vs {expected}"
            );
        }
    }
    Ok(())
}

#[test]
fn opaque_cloud_hides_the_far_bank_as_well_as_the_wall() -> Result<(), String> {
    use genos_scene::{
        weather::{Column, WeatherGrid},
        Vec3,
    };
    let mut owner = open(64, 64)?;
    let mut camera = composed_frame_camera();
    camera.far = 1000.;
    camera.set_pose(Vec3::new(0., 6., 0.), 0., 0.);
    let mut scene = wall_scene(250.);
    scene.fog.enabled = false;
    let mut world = World::from_scene(scene);
    // Aim through the deck centre, where both the fringe and the core are opaque.
    let clear = Column::new(-1900., 10., 5., [0.; 2]);
    let mut cloud = clear;
    cloud.layers[4].liquid_g_kg = 0.45;
    let mut draw = |near: Column, far: Column, nested: bool| -> Result<(f64, u8), String> {
        // Place the camera far enough from the grid origin that the regional and
        // fine grids round the shared exit at z = -108 differently.
        let mut columns = vec![far; 77];
        columns[75..].fill(near);
        let field = WeatherGrid::new([-50., -7608.], [1, 77], 100., columns)?;
        if nested {
            let patch = WeatherGrid::new([-50., -108.], [2, 4], 50., vec![near; 8])?;
            world.set_nested_weather(&field, [&patch])?;
        } else {
            world.set_weather(Some(&field))?;
        }
        let pixels =
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera).pixels;
        let image = owner.device.read_scene()?;
        let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        Ok((image.rgb[3 * i], pixels[4 * i]))
    };
    draw(clear, clear, false)?;
    let (wall, visible) = draw(clear, clear, false)?;
    let (_, regional) = draw(clear, cloud, false)?;
    let (_, beyond_patch) = draw(clear, cloud, true)?;
    assert!(visible.abs_diff(regional) > 8, "(guard {WEATHER_GRID})");
    assert!(
        regional.abs_diff(beyond_patch) <= 2,
        "distant bank {regional}, through clear patch {beyond_patch}, clear {visible}"
    );
    let (inside, fogged) = draw(cloud, clear, false)?;
    let mut haze = clear;
    haze.layers[4].aerosol_per_m = 0.2;
    let (behind, distant) = draw(cloud, haze, false)?;
    let (fine, nested) = draw(cloud, haze, true)?;
    eprintln!("opaque cloud regional={inside} fine={fine} fogged={fogged} far={distant} nested={nested}");
    assert!(visible.abs_diff(fogged) > 8, "(guard {WEATHER_GRID})");
    assert!(fogged.abs_diff(distant) <= 2 && fogged.abs_diff(nested) <= 2);
    assert!(
        (fine - inside).abs() < 0.003,
        "fine {fine}, uniform {inside}"
    );
    eprintln!("wall={wall} cloud={inside} cloud with distant haze={behind}");
    assert!((inside - wall).abs() > 0.01);
    assert!((inside - behind).abs() < 0.003);
    // A uniform storm has no visible cell faces. Shift the grid so the
    // first 200 m of humid air and the opaque deck fall in different
    // cells, then in one cell. The sky ray and physical column stay fixed.
    let mut storm = Column::new(0., 24., 18.8, [0.; 2]);
    for (layer, liquid) in storm.layers.iter_mut().zip([0.018, 0.026, 0.045, 4.5, 5.5]) {
        layer.liquid_g_kg = liquid;
    }
    camera.set_pose(Vec3::new(0., 2., 0.), 0., 0.65);
    world.scene.sky = Some(genos_scene::Sky {
        color: [0.37, 0.49, 0.62],
    });
    world.scene.light_mut(0).direction = Vec3::new(0., -0.8, -0.6);
    let mut sky = |offset| -> Result<f64, String> {
        let grid = WeatherGrid::new([-512., -1536. + offset], [4, 8], 256., vec![storm; 32])?;
        world.set_weather(Some(&grid))?;
        let _ = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        Ok(image.rgb[3 * i + 1])
    };
    let baseline = sky(0.)?;
    for offset in [32., 64., 96., 128., 160., 192., 224., 248.] {
        let shifted = sky(offset)?;
        eprintln!("uniform storm green {baseline} shifted {offset} m {shifted}");
        assert!(
            (baseline - shifted).abs() < 0.01,
            "moving grid by {offset} m changed the sky from {baseline} to {shifted}"
        );
    }
    Ok(())
}

#[test]
fn weather_surface_distinguishes_water_snow_and_shelter() -> Result<(), String> {
    use genos_scene::{
        weather::{Column, WeatherGrid},
        Ceiling, Light, Vec3,
    };
    let mut owner = open(192, 128)?;
    // First look under the panel, then at its exposed slope, then remove it.
    for (indoor, mesh) in [(false, false), (true, false), (true, true), (false, true), (false, false)] {
        let above = mesh && !indoor;
        let height = if above { 4. } else { 0. };
        let mut scene = wall_scene(10.).replace_parts(
            vec![],
            vec![],
            vec![Light {
                position: Vec3::new(0., height + 3., 0.),
                direction: Vec3::ZERO,
                color: [0.5; 3],
            }],
        );
        scene.fog.enabled = false;
        scene.floor.color = [0.38, 0.31, 0.22];
        let mut camera = composed_frame_camera();
        camera.set_pose(Vec3::new(0., height + 2.7, 1.), 0., -1.23);
        scene.ceiling = (indoor && !mesh).then_some(Ceiling {
            height: 4.,
            color: [0.5; 3],
        });
        let mut world = World::from_scene(scene.clone());
        if mesh {
            use genos_load::{GltfMesh, GltfScene, MeshInstance, PbrMaterial, Primitive};
            world.add_landscape(&GltfScene {
                meshes: vec![GltfMesh {
                    primitives: vec![Primitive {
                        positions: vec![
                            [-6., 1., -6.], [-6., 1., 6.],
                            [6., 7., 6.], [6., 7., -6.],
                        ],
                        indices: vec![0, 1, 2, 0, 2, 3],
                        normals: vec![[-0.447_214, 0.894_427, 0.]; 4],
                        material: Some(0),
                        ..Primitive::default()
                    }],
                    ..GltfMesh::default()
                }],
                instances: vec![MeshInstance {
                    mesh: 0,
                    transform: genos_render::identity_pose(),
                    node_name: None,
                    skin: None,
                }],
                materials: vec![PbrMaterial {
                    base_color: [0.38, 0.31, 0.22, 1.],
                    metallic: 0.,
                    ..PbrMaterial::default()
                }],
                ..GltfScene::default()
            });
        }
        let bare = Column::new(0., 10., 5., [0.; 2]);
        let mut draw = |c: Column, nested: bool| -> Result<f64, String> {
            if nested {
                let region = WeatherGrid::new([-30., -10.], [2, 1], 20., vec![bare; 2])?;
                let west = WeatherGrid::new([-30., -10.], [2, 2], 10., vec![bare; 4])?;
                let site = WeatherGrid::new([-10.; 2], [2, 2], 10., vec![c; 4])?;
                world.set_nested_weather(&region, [&west, &site])?;
            } else {
                world.set_weather(Some(&WeatherGrid::new([-10.; 2], [1, 1], 20., vec![c])?))?;
            }
            let frame =
                PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            Ok(frame.luma().iter().sum::<f64>()
                / f64::from(owner.device.width() * owner.device.height()))
        };
        draw(bare, false)?;
        let dry = draw(bare, false)?;
        let mut damp = bare;
        damp.material.erodible = 0.8;
        damp.material.soil_capacity_mm = 25.;
        damp.surface.soil_mm = 25.;
        let wet = draw(damp, false)?;
        let mut pond = bare;
        pond.surface.pond_mm = 5.;
        let pooled = draw(pond, false)?;
        let mut snow = bare;
        snow.surface.snow_mm = 12.;
        let white = draw(snow, true)?;
        if !indoor && !mesh {
            // Slide a dry/saturated boundary across the same patch of floor.
            // Far from the boundary both endpoints must retain their contrast.
            let mut patch = |offset: f64| -> Result<f64, String> {
                let grid = WeatherGrid::new([offset - 10., -5.], [2, 1], 10., vec![bare, damp])?;
                world.set_weather(Some(&grid))?;
                let frame = PresentedFrame::from_draw(
                    &mut owner.window,
                    &mut owner.device,
                    &world,
                    &camera,
                );
                let pixels = frame.luma();
                let width = usize::try_from(owner.device.width()).expect("frame width");
                let rows = pixels.chunks_exact(width);
                let mid = rows.len() / 2;
                Ok(rows
                    .skip(mid - 8)
                    .take(16)
                    .map(|row| row[width / 2 - 3..width / 2 + 3].iter().sum::<f64>())
                    .sum::<f64>()
                    / 96.)
            };
            let samples = [patch(-5.)?, patch(-0.2)?, patch(0.2)?, patch(5.)?];
            eprintln!("wet to dry floor {samples:?} (guard {WEATHER_SURFACE})");
            assert!(
                samples[3] > samples[0] + 10.,
                "wet and dry {samples:?} (guard {WEATHER_SURFACE})"
            );
            assert!(
                (samples[2] - samples[1]).abs() < 4.,
                "boundary {samples:?} (guard {WEATHER_SURFACE})"
            );
        }
        let report = format!("indoor {indoor} mesh {mesh} dry {dry} wet {wet} pooled {pooled} snow {white} (guard {WEATHER_SURFACE})");
        eprintln!("{report}");
        if indoor {
            assert!(
                [wet, pooled, white]
                    .iter()
                    .all(|value| (dry - value).abs() < 6.),
                "{report}"
            );
        } else if above {
            assert!(wet + 10. < dry && white > dry + 10., "{report}");
        } else {
            assert!(
                wet + 7.0 < pooled && pooled + 7.0 < dry && white > dry + 15.,
                "{report}"
            );
        }
    }
    Ok(())
}

#[test]
fn cloud_shadow_tracks_receiver_height_and_matches_the_air_column() -> Result<(), String> {
    use genos_render::WEATHER_SHADOWS;
    use genos_scene::{
        weather::{Band, Column, WeatherGrid},
        Vec3,
    };
    // The centre pixel must hit at camera height even 1800 m away.
    let mut owner = open(65, 65)?;
    let mut camera = composed_frame_camera();
    camera.far = 3000.;
    let mut scene = shadow_receiver();
    scene.fog.enabled = false;
    scene.light_mut(0).direction = Vec3::new(0., -1., -1.).normalize();
    let mut world = World::from_scene(scene);
    let mut draw = |height: f32, field: &WeatherGrid| -> Result<f64, String> {
        camera.set_pose(Vec3::new(0., height, 0.), 0., 0.);
        world.set_weather(Some(field))?;
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        assert!((image.distance_m[i] - 1800.).abs() < 2.);
        Ok(image.rgb[3 * i])
    };
    // The transition centres on 200 m terrain plus 800 m AGL. At 45
    // degrees the last ray clips only the feathered base of the cloud.
    for (height, start, shadow) in [
        (6., -750., true),
        (6., -1000., false),
        (300., -1000., true),
        (6., -900., true),
    ] {
        let mut sky = Column::new(200., 12., 4., [0.; 2]);
        let clear = draw(
            height,
            &WeatherGrid::new([-50., start], [1, 1], 100., vec![sky])?,
        )?;
        sky.layers[4].liquid_g_kg = 0.04;
        let field = WeatherGrid::new([-50., start], [1, 1], 100., vec![sky])?;
        let shaded = draw(height, &field)?;
        let y = f64::from(height) + 1800. + start;
        let reference = field
            .optics_between(
                [0., y, start],
                [0., y + 99.999, start + 99.999],
                0,
                Band::Visible,
            )
            .ok_or("sun ray")?;
        eprintln!(
            "height {height} cloud {start} clear {clear} shaded {shaded} expected {}",
            reference.transmission
        );
        assert!(clear > 0.01);
        assert_eq!(reference.transmission < 0.9, shadow);
        assert!(
            (shaded / clear - reference.transmission).abs() < 0.03,
            "(guard {WEATHER_SHADOWS})"
        );
    }
    // The same ray is in the low column's deck but below its uphill
    // neighbour. Slide the cell face through the receiver's solar ray.
    // Above the clear cell's ceiling the ray first passes under the
    // narrower ice edge, then through it when the hillside drops 300 m.
    for (x, base, hill, shadow) in [
        (-0.01, 0., 400., true),
        (0.01, 0., 400., true),
        (-0.01, -2200., 0., false),
        (-0.01, -2200., -300., true),
    ] {
        let mut low = Column::new(base, 12., 4., [0.; 2]);
        let mut high = low;
        high.ground_m = hill;
        let make = |a, b| WeatherGrid::new([-100. - x, -900.], [2, 1], 100., vec![a, b]);
        let clear = draw(6., &make(low, high)?)?;
        if base < 0. {
            high.layers[4].ice_g_kg = 0.12;
        } else {
            low.layers[4].liquid_g_kg = 0.04;
            high.layers[4].liquid_g_kg = 0.04;
        }
        let field = make(low, high)?;
        let shaded = draw(6., &field)?;
        let reference = field
            .optics_between(
                [0., 906., -900.],
                [0., 1005.999, -800.001],
                0,
                Band::Visible,
            )
            .ok_or("slope")?;
        let ratio = shaded / clear;
        eprintln!(
            "slope x={x} base={base} GPU {ratio} CPU {}",
            reference.transmission
        );
        assert_eq!(reference.transmission < 0.9, shadow);
        assert!(
            (ratio - reference.transmission).abs() < 0.01,
            "(guard {WEATHER_SHADOWS})"
        );
    }
    // A single wet column gives a triangular transverse density profile.
    // Its average over each 100 m footprint is 1/8, 3/4, 1/8. The sun
    // travels along z and stays on the constant part of the lower deck.
    let dry = Column::new(500., 12., 4., [0.; 2]);
    let mut wet = dry;
    wet.layers[3].liquid_g_kg = 0.04;
    let reference = WeatherGrid::new([-50., -900.], [1, 1], 100., vec![wet])?
        .optics_between(
            [0., 906., -900.],
            [0., 1005.999, -800.001],
            0,
            Band::Visible,
        )
        .ok_or("filtered sun ray")?;
    for (x, weight) in [(-100., 0.125), (0., 0.75), (100., 0.125)] {
        let make =
            |centre| WeatherGrid::new([-150. - x, -900.], [3, 1], 100., vec![dry, centre, dry]);
        let clear = draw(6., &make(dry)?)?;
        let ratio = draw(6., &make(wet)?)? / clear;
        let expected = (-reference.depth * weight).exp();
        eprintln!("solar filter x={x} measured={ratio} expected={expected}");
        assert!((ratio - expected).abs() < 0.01, "(guard {WEATHER_SHADOWS})");
    }
    // A sparse upper cloud has a cubic shoulder. Integrating smoothstep
    // over the outer half of a cell gives 3/32 on either side.
    let dry = Column::new(-944., 12., 4., [0.; 2]);
    let mut wet = dry;
    wet.layers[4].liquid_g_kg = 0.01;
    let bank = |x, centre| {
        WeatherGrid::new([-150. - x, -900.], [3, 1], 100., vec![dry, centre, dry])
    };
    let depth = bank(0., wet)?
        .optics_between([0., 906., -900.], [0., 1005.999, -800.001], 0, Band::Visible)
        .ok_or("sparse sun ray")?.depth;
    assert!(depth > 0.5);
    for (x, weight) in [(-100., 3. / 32.), (0., 13. / 16.), (100., 3. / 32.)] {
        let clear = draw(6., &bank(x, dry)?)?;
        let ratio = draw(6., &bank(x, wet)?)? / clear;
        let expected = (-depth * weight).exp();
        eprintln!("sparse solar x={x} measured={ratio} expected={expected}");
        assert!((ratio - expected).abs() < 0.01, "(guard {WEATHER_SHADOWS})");
    }
    Ok(())
}

#[test]
fn temporal_history_follows_a_sudden_weather_change() -> Result<(), String> {
    use genos_scene::{
        weather::{Column, WeatherGrid},
        Vec3,
    };
    let mut owner = open(96, 96)?;
    let mut camera = composed_frame_camera();
    camera.far = 1000.;
    camera.set_pose(Vec3::new(0., 6., 0.), 0., 0.);
    let mut scene = wall_scene(250.);
    scene.fog.enabled = false;
    scene.hdr.exposure_mode = genos_scene::ExposureMode::Fixed;
    scene.hdr.ev100 = 0.;
    let mut world = World::from_scene(scene);
    let clear = Column::new(0., 10., 5., [0.; 2]);
    let mut bank = clear;
    bank.layers[0].aerosol_per_m = 0.07;
    let grid = |c| WeatherGrid::new([-50., -275.], [1, 3], 100., vec![clear, c, clear]);
    let air = grid(clear)?;
    let fog = grid(bank)?;
    let mut draw = |grid, mode| -> Result<f64, String> {
        world.set_weather(Some(grid))?;
        owner.device.set_antialias(mode);
        let frame =
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        Ok(frame
            .luma()
            .chunks_exact(96)
            .skip(40)
            .take(16)
            .map(|row| row[40..56].iter().sum::<f64>())
            .sum::<f64>()
            / 256.)
    };
    use genos_render::Antialias::{Off, Taa};
    // Let the renderer settle before comparing two single-frame resolves.
    for _ in 0..96 {
        draw(&air, Off)?;
    }
    draw(&air, Off)?;
    let clear_ref = draw(&air, Taa)?;
    draw(&fog, Off)?;
    let bank_ref = draw(&fog, Taa)?;
    for _ in 0..8 {
        draw(&fog, Taa)?;
    }
    let clearing = draw(&air, Taa)?;
    let closing = draw(&fog, Taa)?;
    eprintln!("fresh {clear_ref} {bank_ref}, switched {clearing} {closing}");
    assert!((clear_ref - bank_ref).abs() > 10.);
    assert!(
        (clearing - clear_ref).abs() < 1. && (closing - bank_ref).abs() < 1.,
        "(guard weather_history)"
    );
    Ok(())
}

#[test]
fn low_fog_face_matches_the_cpu_through_a_cutting() -> Result<(), String> {
    use genos_scene::{
        weather::{Band, Column, WeatherGrid},
        Vec3,
    };
    let mut owner = open(65, 65)?;
    let mut camera = composed_frame_camera();
    camera.far = 1000.;
    camera.set_pose(Vec3::new(0., 6., 0.), 0., 0.);
    let mut scene = wall_scene(250.);
    scene.light_mut(0).direction = Vec3::new(-1., -0.1, -1.).normalize();
    scene.fog.enabled = false;
    let mut world = World::from_scene(scene);
    let mut draw = |field: &WeatherGrid| -> Result<f64, String> {
        world.set_weather(Some(field))?;
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        assert!((image.distance_m[i] - 250.).abs() < 1.);
        Ok(image.rgb[3 * i])
    };
    // The light ray exits the narrow grid before it reaches the bank.
    let clear = Column::new(0., 10., 5., [0.; 2]);
    let make = |x: f64, a, b| {
        WeatherGrid::new(
            [-50. - x, -275.],
            [2, 6],
            50.,
            vec![
                clear, clear, clear, clear, a, b, a, b, clear, clear, clear, clear,
            ],
        )
    };
    let empty = draw(&make(0., clear, clear)?)?;
    let mut opaque = clear;
    opaque.layers[0].aerosol_per_m = 1.;
    let haze = draw(&make(0., opaque, opaque)?)?;
    assert!((empty - haze).abs() > 0.1);
    let mut fog = clear;
    fog.ground_m = 20.;
    fog.layers[0].liquid_g_kg = 0.04;
    for x in [-0.01, 0.01] {
        let grid = make(x, fog, clear)?;
        let ray = grid
            .optics_with_sites([0., 6., 0.], [0., 6., -250.], 0, Band::Visible, &[])
            .ok_or("missing optical query")?;
        let measured = (draw(&grid)? - haze) / (empty - haze);
        eprintln!("fog edge x={x} GPU {measured} CPU {}", ray.transmission);
        assert!((0.6..0.8).contains(&measured));
        assert!((measured - ray.transmission).abs() < 0.01);
    }
    // At 65 m only the mixed bank reaches the ray. The sealed bit must
    // not enter the width calculation, even at a shared column boundary.
    let mut mixed = clear;
    mixed.ground_m = -59.;
    mixed.layers[1].liquid_g_kg = 0.06;
    mixed.layers[2].wind_m_s = [6., 0.];
    let mut stable = mixed;
    stable.layers[2].temperature_c += 5.;
    stable.material.soil_capacity_mm = 0.;
    for (left, right) in [(stable, stable), (mixed, stable), (mixed, mixed)] {
        let grid = make(0., left, right)?;
        let ray = grid
            .optics_with_sites([0., 6., 0.], [0., 6., -250.], 0, Band::Visible, &[])
            .ok_or("missing optical query")?;
        let measured = (draw(&grid)? - haze) / (empty - haze);
        eprintln!("fog top GPU {measured} CPU {}", ray.transmission);
        assert!((measured - ray.transmission).abs() < 0.01);
    }
    Ok(())
}

#[test]
fn projected_cloud_centroid_stays_fixed_when_the_camera_moves() -> Result<(), String> {
    use genos_scene::{
        weather::{Band, Column, WeatherGrid},
        Vec3,
    };

    let mut owner = open(65, 65)?;
    let mut camera = composed_frame_camera();
    camera.far = 3000.;
    let mut scene = shadow_receiver();
    scene.fog.enabled = false;
    scene.light_mut(0).direction = Vec3::new(0., -1., -1.).normalize();
    let mut world = World::from_scene(scene);
    let mut draw = |height: f32, eye_z: f32, field: Option<&WeatherGrid>| -> Result<_, String> {
        camera.set_pose(Vec3::new(0., height, eye_z), 0., 0.);
        world.set_weather(field)?;
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        assert!((image.distance_m[i] - 1800. - f64::from(eye_z)).abs() < 2.);
        Ok((image.rgb[3 * i], owner.device.weather_shadow_age()))
    };
    // The second layer starts tapering in at 8 m above its source terrain.
    // This thin sheet starts at 1 km and has a 40 m equivalent thickness.
    let mut sheet = Column::new(992., 12., 4., [0.; 2]);
    sheet.layers[1].liquid_g_kg = 0.08;
    let pitch = 32.;
    let mut ground = None;
    let mut cached_ground = None;
    for (height, eye_z) in [(0., 0.), (0., 125.), (0., 256.), (300., 0.)] {
        let clear = draw(height, eye_z, None)?.0;
        assert!(clear > 0.01);
        let mut weight = [0.; 3];
        let mut moment = [0.; 3];
        // Scan the shadow along the solar azimuth by translating the
        // isolated sheet relative to the same wall pixel.
        for i in -5..=5 {
            let offset = 1000. - f64::from(height) + pitch * f64::from(i);
            let start = -1800. + offset - 48.;
            let grid = WeatherGrid::new([-48., start], [1, 1], 96., vec![sheet])?;
            let y = f64::from(height) + start + 1800.;
            let reference = grid
                .optics_with_sites(
                    [0., y, start],
                    [0., y + 95.999, start + 95.999],
                    0,
                    Band::Visible,
                    &[],
                )
                .ok_or("sun ray")?;
            let measured = draw(height, eye_z, Some(&grid))?.0 / clear;
            // Cover the identical sheet with enough cells to activate
            // the 64 m shadow grid. Check its centroid across a rebase.
            let tiled = WeatherGrid::new([-48., start], [10, 10], 9.6, vec![sheet; 100])?;
            let (projected, age) = draw(height, eye_z, Some(&tiled))?;
            assert_eq!(age, Some(0));
            assert!(
                (measured - reference.transmission).abs() < 0.03,
                "solar transmission at {offset} m (guard {})",
                genos_render::WEATHER_SHADOWS
            );
            for (j, t) in [reference.transmission, measured, projected / clear]
                .into_iter()
                .enumerate()
            {
                let loss = (1. - t).max(0.);
                weight[j] += loss;
                moment[j] += loss * offset;
            }
        }
        assert!(weight.iter().all(|w| *w > 0.5));
        let [cpu, gpu, cached] = [0, 1, 2].map(|j| moment[j] / weight[j]);
        eprintln!(
            "shadow centroid height={height} eye_z={eye_z} CPU={cpu} GPU={gpu} cached={cached}"
        );
        assert!((gpu - cpu).abs() < pitch);
        assert!((gpu + f64::from(height) - 1000.).abs() < pitch);
        assert!((cached - cpu).abs() < pitch);
        let baseline = *cached_ground.get_or_insert(cached);
        assert!((cached + f64::from(height) - baseline).abs() < pitch);
        let initial = *ground.get_or_insert(gpu);
        assert!((gpu + f64::from(height) - initial).abs() < 2.);
    }
    Ok(())
}

#[test]
fn projected_sunlight_reuses_only_matching_world_rays() -> Result<(), String> {
    use genos_scene::{
        weather::{Column, WeatherGrid},
        Vec3,
    };
    let mut owner = open(65, 65)?;
    let mut camera = composed_frame_camera();
    camera.far = 3000.;
    let mut scene = shadow_receiver();
    scene.fog.enabled = false;
    let mut world = World::from_scene(scene);
    let mut draw = |eye_x: f32,
                    eye_z: f32,
                    height: f32,
                    slope: f32,
                    grid: &WeatherGrid,
                    age: Option<u64>|
     -> Result<f64, String> {
        camera.set_pose(Vec3::new(eye_x, height, eye_z), 0., 0.);
        world.scene.light_mut(0).direction = Vec3::new(0., -1., -slope).normalize();
        world.set_weather(Some(grid))?;
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        assert!((image.distance_m[i] - 1800. - f64::from(eye_z)).abs() < 2.);
        eprintln!(
            "solar cache z={eye_z} y={height} slope={slope} age={:?} red={}",
            owner.device.weather_shadow_age(),
            image.rgb[3 * i]
        );
        assert_eq!(owner.device.weather_shadow_age(), age);
        Ok(image.rgb[3 * i])
    };
    // Identical footprint and air at two resolutions. The single large
    // column uses the direct trace and the tiled version uses the map.
    let mut wet = Column::new(0., 12., 4., [0.; 2]);
    wet.layers[3].liquid_g_kg = 0.014;
    let dry = Column::new(0., 12., 4., [0.; 2]);
    let tiled = |air| WeatherGrid::new([-2560.; 2], [10, 10], 512., vec![air; 100]);
    let direct = WeatherGrid::new([-2560.; 2], [1, 1], 5120., vec![wet])?;
    let cloud = tiled(wet)?;
    let clear = tiled(dry)?;
    let reference = draw(0., 0., 6., 1., &direct, None)?;
    let lit = draw(0., 0., 6., 1., &clear, Some(0))?;
    assert!(lit > reference * 1.5, "(guard weather_shadows)");
    for (z, age) in [(0., 0), (125., 1), (256., 0), (257., 1)] {
        let shaded = draw(0., z, 6., 1., &cloud, Some(age))?;
        assert!((shaded / reference - 1.).abs() < 0.02);
    }
    let steep = draw(0., 257., 6., 0.5, &cloud, Some(0))?;
    let high = draw(0., 257., 500., 0.5, &cloud, Some(1))?;
    for (height, level) in [(6., steep), (500., high)] {
        let traced = draw(0., 257., height, 0.5, &direct, None)?;
        assert!((level / traced - 1.).abs() < 0.02);
    }
    // A bank between the projection plane and the receiver must never
    // shadow a wall above it. Inside it the remaining thickness matters.
    let mut fog = dry;
    fog.layers[1].liquid_g_kg = 0.02;
    let mist = tiled(fog)?;
    let fog_ray = WeatherGrid::new([-2560.; 2], [1, 1], 5120., vec![fog])?;
    for height in [30., 90.] {
        let traced = draw(0., 0., height, 1., &fog_ray, None)?;
        let measured = draw(0., 0., height, 1., &mist, Some(0))?;
        assert!(traced > 0. && (measured / traced - 1.).abs() < 0.02);
        if height > 60. {
            assert!((measured / lit - 1.).abs() < 0.02);
        } else {
            assert!(measured < 0.95 * lit);
        }
    }
    // Sweep a straight cloud front over the wall in 16 m steps.
    // Across a 256 m cell the linear density ramp convolved with the
    // 256 m solar footprint is the CDF of two uniform intervals.
    let mut worst = 0_f64;
    // Include the midpoint between adjacent rays, where interpolation
    // has its largest error. Keep the front relative to the receiver.
    for receiver in [0., 32.] {
        let mut previous = 1.;
        for step in -16..=16 {
            let x = f64::from(step) * 16.;
            let grid = WeatherGrid::new(
                [f64::from(receiver) - 1536. - x, -2560.],
                [12, 12],
                256.,
                (0..144)
                    .map(|i| if i % 12 < 6 { dry } else { wet })
                    .collect(),
            )?;
            let ratio = draw(receiver, 0., 6., 1., &grid, Some(0))? / lit;
            let tail = 0.5 * (1. - x.abs() / 256.).powi(2);
            let weight = if x < 0. { tail } else { 1. - tail };
            let expected = (reference / lit).powf(weight);
            worst = worst.max((ratio - expected).abs());
            assert!(ratio <= previous + 0.001, "front brightened at {x} m");
            previous = ratio;
        }
    }
    eprintln!("moving cloud front peak transmission error {worst}");
    assert!(worst < 0.02, "(guard weather_shadows)");
    Ok(())
}

#[test]
fn descending_across_a_thin_fog_bank_samples_the_occupied_segment() -> Result<(), String> {
    use genos_scene::{
        weather::{Band, Column, WeatherGrid},
        Vec3,
    };
    let mut owner = open(65, 65)?;
    let mut camera = composed_frame_camera();
    camera.far = 1000.;
    camera.set_pose(Vec3::new(0., 256., 0.), 0., -std::f32::consts::FRAC_PI_4);
    let mut scene = wall_scene(250.);
    // Sunlight leaves the eastern boundary immediately at the wall.
    scene.light_mut(0).direction = Vec3::new(-1., -0.1, -1.).normalize();
    scene.fog.enabled = false;
    let mut world = World::from_scene(scene);
    let mut draw = |field: &WeatherGrid| -> Result<f64, String> {
        world.set_weather(Some(field))?;
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        assert!((image.distance_m[i] - 250. * 2_f64.sqrt()).abs() < 1.);
        Ok(image.rgb[3 * i])
    };
    let clear = Column::new(0., 10., 5., [0.; 2]);
    let make = |offset, column| {
        WeatherGrid::new([-255.99, -384. + offset], [1, 2], 256., vec![column, clear])
    };
    let empty = draw(&make(0., clear)?)?;
    let mut opaque = clear;
    opaque.layers[1].aerosol_per_m = 1.;
    let haze = draw(&make(0., opaque)?)?;
    assert!((empty - haze).abs() > 0.1);
    let mut fog = clear;
    fog.layers[1].liquid_g_kg = 0.06;
    let mut stable = fog;
    stable.layers[2].temperature_c += 5.;
    for fog in [stable, fog] {
        for offset in [-40., -8., 0., 8., 40.] {
            let grid = make(offset, fog)?;
            let ray = grid
                .optics_with_sites([0., 256., 0.], [0., 6., -250.], 0, Band::Visible, &[])
                .ok_or("missing optical query")?;
            let measured = (draw(&grid)? - haze) / (empty - haze);
            eprintln!("descent offset={offset} GPU {measured} CPU {}", ray.transmission);
            assert!((measured - ray.transmission).abs() < 0.01);
        }
    }
    Ok(())
}

#[test]
fn moon_phase_stars_and_cloud_occlusion() -> Result<(), String> {
    use genos_scene::weather::{Column, WeatherGrid};
    use genos_scene::{solar_angles, sun_angles, sun_direction, NightSky, Sky, Vec3};
    let mut owner = open(256, 256)?;
    let mut camera = composed_frame_camera();
    let mut scene = wall_scene(5.);
    scene.fog.enabled = false;
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.lighting.atmosphere_per_km = 0.12;
    scene.lighting.clouds[3] = 0.;
    let (az, el) = solar_angles(15., 1., 20.);
    scene.light_mut(0).direction = sun_direction(az, el, 1.);
    let sky = |phase| NightSky::at(15., 1., 20., phase);
    let mut world = World::from_scene(scene);
    let mut draw = |sky: Option<NightSky>,
                    target: Vec3,
                    zoom: f32,
                    cloud: bool|
     -> Result<Vec<f64>, String> {
        let (yaw, pitch) = sun_angles(-target);
        camera.view_tan = zoom;
        camera.set_pose(Vec3::new(0., 20., 0.), yaw.to_radians(), pitch.to_radians());
        world.scene.night_sky = sky;
        let mut column = Column::new(0., 24., 4., [0.; 2]);
        if cloud {
            column.layers[4].liquid_g_kg = 0.3;
        }
        let grid = WeatherGrid::new([-10000., -10000.], [1, 1], 20000., vec![column])?;
        world.set_weather(Some(&grid))?;
        for _ in 0..3 {
            let _ =
                PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        }
        let image = owner.device.read_scene()?;
        Ok(image.rgb.chunks_exact(3).map(|rgb| rgb[1]).collect())
    };
    let full = sky(0.5);
    let quarter = sky(0.25);
    let disc = |pixels: &[f64]| pixels.iter().filter(|&&v| v > 1.5).count();
    let whole = disc(&draw(Some(full), full.moon, 0.015, false)?);
    let half = disc(&draw(Some(quarter), quarter.moon, 0.015, false)?);
    let hidden = disc(&draw(Some(full), full.moon, 0.015, true)?);
    eprintln!("lunar disc pixels full={whole}, quarter={half}, overcast={hidden}");
    // Recover the angular diameter from the lit area of the centred
    // disc using this camera's focal length. The high threshold omits
    // part of the feathered limb.
    let area = f64::from(u32::try_from(whole).map_err(|e| e.to_string())?);
    let radius = (area / std::f64::consts::PI).sqrt();
    let diameter = 2. * (radius * 0.015 / 128.).atan().to_degrees();
    eprintln!("bright lunar diameter {diameter:.3} degrees");
    assert!((0.49..0.55).contains(&diameter));
    assert!((whole * 4 / 10..whole * 6 / 10).contains(&half));
    assert_eq!(hidden, 0);
    let stars = |image: &[f64]| image.iter().filter(|&&v| v > 0.1).count();
    let empty = stars(&draw(None, full.moon, 0.4, false)?);
    let new = stars(&draw(Some(sky(0.)), full.moon, 0.4, false)?);
    eprintln!("stellar pixels legacy={empty} new moon={new}");
    assert_eq!(empty, 0);
    assert!(new > 10);
    Ok(())
}

#[test]
fn moonlight_reaches_an_open_floor() -> Result<(), String> {
    use genos_scene::{solar_angles, sun_direction, Light, LightingSettings, NightSky, Sky, Vec3};
    let mut owner = open(96, 96)?;
    let mut camera = composed_frame_camera();
    camera.set_pose(Vec3::new(0., 3., 2.), 0., -1.);
    let (az, el) = solar_angles(15., 1., 20.);
    let mut scene = composed_frame_scene(false).replace_parts(
        vec![],
        vec![],
        vec![Light {
            position: Vec3::ZERO,
            color: [5.; 3],
            direction: sun_direction(az, el, 1.),
        }],
    );
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.lighting = LightingSettings::default();
    scene.hdr = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::High);
    scene.lighting.atmosphere_per_km = 0.12;
    let mut world = World::from_scene(scene);
    let mut floor = |phase| -> Result<f64, String> {
        world.scene.night_sky = Some(NightSky::at(15., 1., 20., phase));
        owner.device.reset_lighting_cache();
        for _ in 0..6 {
            let _ =
                PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        }
        let image = owner.device.read_scene()?;
        let centre = usize::try_from(image.height / 2 * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        assert!(
            (3.0..4.0).contains(&image.distance_m[centre]),
            "distance {}",
            image.distance_m[centre]
        );
        Ok(image.rgb[3 * centre + 1])
    };
    let (new, quarter, full, set) = (floor(0.)?, floor(0.25)?, floor(0.5)?, floor(0.75)?);
    eprintln!("night floor new={new} quarter={quarter} full={full} below={set}");
    assert!(new > 0. && quarter > 1.2 * new && full > quarter);
    assert!((set - new).abs() < 0.1 * new);
    Ok(())
}

fn pavement_panel(world: &mut World, node: &str, height: f32, tilt: f32) {
    use genos_load::{GltfMesh, GltfScene, MeshInstance, PbrMaterial, Primitive};
    let (s, c) = tilt.sin_cos();
    let point = |x: f32, z: f32| [x, height - z * s, z * c];
    world.add_landscape(&GltfScene {
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![
                    point(-6., -6.),
                    point(-6., 6.),
                    point(6., 6.),
                    point(6., -6.),
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
                normals: vec![[0., c, s]; 4],
                material: Some(0),
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        instances: vec![MeshInstance {
            mesh: 0,
            transform: genos_render::identity_pose(),
            node_name: Some(node.into()),
            skin: None,
        }],
        materials: vec![PbrMaterial {
            base_color: [0.38, 0.31, 0.22, 1.],
            metallic: 0.,
            ..PbrMaterial::default()
        }],
        ..GltfScene::default()
    });
}

#[test]
fn weather_surface_sheds_pools_before_losing_snow_on_steep_ground() -> Result<(), String> {
    let output = std::env::vars_os().find(|(key, _)| key == "GENOS_SLOPE_OUT")
        .map(|(_, value)| std::path::PathBuf::from(value));
    use genos_scene::{
        Light, Vec3,
        weather::{Column, WeatherGrid},
    };

    let mut owner = open(192, 128)?;
    let mut camera = composed_frame_camera();
    let mut cover = Vec::new();
    for degrees in [0_f32, 30., 60., 80.] {
        // Rotate the observer and lamp with the slab. Compare each wet state
        // to its own dry baseline to remove changes in ambient illumination.
        let tilt = degrees.to_radians();
        let (s, c) = tilt.sin_cos();
        let centre = Vec3::new(0., 8., 0.);
        let normal = Vec3::new(0., c, s);
        camera.set_pose(
            centre + normal * 2.7,
            0.,
            tilt - std::f32::consts::FRAC_PI_2,
        );
        let mut scene = wall_scene(10.).replace_parts(
            vec![],
            vec![],
            vec![Light {
                position: centre + normal * 3.,
                direction: Vec3::ZERO,
                color: [0.5; 3],
            }],
        );
        scene.fog.enabled = false;
        scene.hdr.exposure_mode = genos_scene::ExposureMode::Fixed;
        let mut world = World::from_scene(scene);
        pavement_panel(&mut world, "lane.pavement.ground", 8., tilt);
        let mut sample = |water, snow| -> Result<f64, String> {
            let mut column = Column::new(0., 10., 5., [0.; 2]);
            column.surface.paving_mm = [water, 0.];
            column.surface.snow_mm = snow;
            world.set_weather(Some(&WeatherGrid::new(
                [-10.; 2],
                [1, 1],
                20.,
                vec![column],
            )?))?;
            let frame =
                PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            if let Some(dir) = &output {
                let path = dir.join(format!("slope-{degrees}-{water}-{snow}.bgra"));
                std::fs::write(path, &frame.pixels).map_err(|e| e.to_string())?;
            }
            let pixels = frame.luma();
            Ok(pixels.iter().sum::<f64>() / pixel_count(pixels.len()))
        };
        sample(0., 0.)?;
        let dry = sample(0., 0.)?;
        let film = sample(0.2, 0.)?;
        let flood = sample(12., 0.)?;
        let snow = sample(0., 12.)?;
        eprintln!("slope {degrees} dry {dry} film {film} flood {flood} snow {snow}");
        if degrees <= 30. {
            assert!(dry - film > 8., "slope {degrees} dry {dry} film {film} (guard {WEATHER_SURFACE})");
        }
        cover.push((snow - dry, (film - flood).abs()));
    }
    let [flat, gentle, steep, cliff] = cover[..] else {
        unreachable!()
    };
    assert!(
        flat.1 > 5. && gentle.1 < 2. && steep.1 < 2. && cliff.1 < 2.,
        "{cover:?} (guard {WEATHER_SURFACE})"
    );
    assert!(
        flat.0 > 15. && gentle.0 > 15. && steep.0 > cliff.0 + 5. && gentle.0 > steep.0 + 5.,
        "{cover:?} (guard {WEATHER_SURFACE})"
    );
    Ok(())
}

#[test]
fn weather_surface_uses_authored_drains_outside_the_survey() -> Result<(), String> {
    use genos_scene::{
        Light, Vec3,
        weather::{Column, RunoffPatch, WeatherGrid},
    };
    let mut owner = open(320, 240)?;
    let mut camera = composed_frame_camera();
    camera.far = 200.;
    camera.view_tan = scope_fixture::BASE_TAN;
    camera.set_pose(Vec3::new(0., 3.7, 1.), 0., -1.23);
    let mut scene = wall_scene(10.).replace_parts(
        vec![],
        vec![],
        vec![Light {
            position: Vec3::new(0., 4., 0.),
            direction: Vec3::ZERO,
            color: [0.5; 3],
        }],
    );
    scene.fog.enabled = false;
    let bare = Column::new(0., 10., 5., [0.; 2]);
    let region = WeatherGrid::new([-30., -10.], [2, 6], 20., vec![bare; 12])?;
    let west = WeatherGrid::new([-30., -10.], [2, 2], 10., vec![bare; 4])?;
    let remote = RunoffPatch::resolve([-40., 60.], |_, _| None);
    let mut sample = |node: &str, depths, ice, survey: bool, scoped: bool| -> Result<f64, String> {
        let mut world = World::from_scene(scene.clone());
        pavement_panel(&mut world, node, 1., 0.);
        let mut wet = bare;
        wet.surface.paving_mm = depths;
        wet.surface.paving_ice_mm = ice;
        let local = WeatherGrid::new([-10.; 2], [2, 2], 10., vec![wet; 4])?;
        world.set_weather_with_runoff(&region, [&west, &local], survey.then_some(&remote))?;
        if scoped {
            // The eye is above a dry cell, 100 m from the paved surface.
            camera.set_pose(Vec3::new(0., 16., 100.), 0., -0.15_f32.atan());
            owner.device.set_native_scope(true);
            owner.device.set_scope(Some(scope_fixture::acog_view(
                [0.; 3],
                scope_fixture::measure_settings(),
            )));
        }
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        if scoped {
            assert!(owner.device.native_scope_active());
            let i = 120 * 320 + 160;
            assert!(
                (image.distance_m[i] - 101.).abs() < 3.,
                "scope hit {} m",
                image.distance_m[i]
            );
            return Ok(image.rgb[3 * i]);
        }
        Ok(image.rgb.iter().sum::<f64>() / f64::from(3 * image.width * image.height))
    };
    let lane = "lane.asphalt.ground";
    let water = [0.2, 0.];
    let dry = sample(lane, [0.; 2], [0.; 2], false, false)?;
    let wet = sample(lane, water, [0.; 2], false, false)?;
    let drained = sample("lane.drained.pavement.ground", water, [0.; 2], true, false)?;
    let half = sample("lane.drain=50.asphalt.deck", water, [0.; 2], false, false)?;
    let reference = sample(lane, [0.1, 0.], [0.; 2], true, false)?;
    eprintln!("dry {dry} wet {wet} drained {drained} half {half} reference {reference}");
    assert!(wet < dry * 0.9 && (drained - dry).abs() < dry * 0.01);
    assert!(wet < half && half < dry && (half - reference).abs() < dry * 0.025);
    let scoped_dry = sample(lane, [0.; 2], [0.; 2], true, true)?;
    let scoped_wet = sample(lane, water, [0.; 2], true, true)?;
    let scoped_drained = sample("lane.drained.pavement.ground", water, [0.; 2], true, true)?;
    eprintln!("4x dry {scoped_dry} wet {scoped_wet} drained {scoped_drained}");
    assert!(scoped_wet < scoped_dry * 0.9);
    assert!((scoped_drained - scoped_dry).abs() < scoped_dry * 0.01);
    let frozen = sample(lane, [0.; 2], [4., 0.], true, true)?;
    let clear = sample("lane.drained.pavement.ground", [0.; 2], [4., 0.], true, true)?;
    eprintln!("4x frozen {frozen} clear {clear}");
    assert!((frozen - scoped_dry).abs() > scoped_dry * 0.05);
    assert!((clear - scoped_dry).abs() < scoped_dry * 0.01);
    Ok(())
}

#[test]
fn weather_surface_uses_local_water_only_at_its_support() -> Result<(), String> {
    use genos_scene::{
        weather::{Catchment, Column, RunoffPatch, WeatherGrid},
        Light, Vec3,
    };
    let mut owner = open(192, 128)?;
    let mut scene = wall_scene(10.).replace_parts(
        vec![],
        vec![],
        vec![Light {
            position: Vec3::new(0., 3., 0.),
            direction: Vec3::ZERO,
            color: [0.5; 3],
        }],
    );
    scene.fog.enabled = false;
    scene.floor.color = [0.38, 0.31, 0.22];
    let mut camera = composed_frame_camera();
    camera.set_pose(Vec3::new(0., 2.7, 1.), 0., -1.23);
    let mut world = World::from_scene(scene);
    let bare = Column::new(0., 10., 5., [0.; 2]);
    let regional = WeatherGrid::new([-10.; 2], [1, 1], 20., vec![bare])?;
    let fine = WeatherGrid::new([-10.; 2], [2, 2], 10., vec![bare; 4])?;
    let mut sample = |height_m, water_mm| -> Result<f64, String> {
        let patch = RunoffPatch::resolve([-40.; 2], |_, _| {
            Some(Catchment { height_m, water_mm, sealed: true })
        });
        world.set_weather_with_runoff(&regional, [&fine], Some(&patch))?;
        let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        Ok(frame.luma().iter().sum::<f64>() / f64::from(owner.device.width() * owner.device.height()))
    };
    sample(0., 0.)?;
    let dry = sample(0., 0.)?;
    let film = sample(0., 0.2)?;
    let flood = sample(0., 12.)?;
    let below = sample(-2., 12.)?;
    eprintln!("runoff dry {dry} film {film} flood {flood} below {below}");
    assert!(film + 8. < dry, "(guard {WEATHER_SURFACE})");
    assert!((film - flood).abs() > 5.);
    assert!((below - dry).abs() < 6.);
    Ok(())
}

#[test]
fn ground_fog_keeps_near_dark_surfaces_distinct_from_the_horizon() -> Result<(), String> {
    use genos_scene::{
        weather::{Column, WeatherGrid},
        Sky, Vec3,
    };
    let mut owner = open(64, 64)?;
    let mut scene = wall_scene(100.);
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.fog.enabled = false;
    scene.wall_mut(0).color = [0.; 3];
    let mut world = World::from_scene(scene);
    let mut camera = composed_frame_camera();
    let mut air = Column::new(0., 20., 5., [0.; 2]);
    air.layers[0].liquid_g_kg = 1.;
    air.layers[0].liquid_g_kg = 0.1 / air.layers[0].visible_extinction_per_m();
    let grid = WeatherGrid::new([-100., -150.], [1, 1], 200., vec![air])?;
    world.set_weather(Some(&grid))?;
    let mut draw = |distance: f32| -> Result<f64, String> {
        camera.set_pose(Vec3::new(0., 2., distance - 100.), 0., 0.);
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        assert!((image.distance_m[i] - f64::from(distance)).abs() < 0.1);
        Ok(image.rgb[3 * i + 1])
    };
    draw(90.)?;
    let horizon = draw(90.)?;
    assert!(horizon > 0.1);
    for (distance, low, high) in [
        (2., 0.02, 0.09),
        (5., 0.12, 0.24),
        (10., 0.35, 0.5),
        (30., 0.87, 0.96),
    ] {
        let veil = draw(distance)? / horizon;
        eprintln!("ground fog at {distance} m has {veil} of the horizon radiance");
        assert!((low..high).contains(&veil));
    }
    Ok(())
}

#[test]
fn storm_fringe_matches_aircraft_visibility() -> Result<(), String> {
    use genos_scene::{
        weather::{Band, Column, WeatherGrid},
        Vec3,
    };
    let mut owner = open(65, 65)?;
    let mut camera = composed_frame_camera();
    camera.far = 1000.;
    // Leave 275 m between the storm centre and the receiver so the
    // filtered cloud shadow cannot change the reference illumination.
    let mut scene = wall_target(400., 150.);
    scene.fog.enabled = false;
    scene.light_mut(0).direction = Vec3::new(-1., -0.1, -0.25).normalize();
    // Subtract the black target from the white one to cancel cloud
    // radiance, which changes with depth even for a fixed sun direction.
    let mut white = World::from_scene(scene.clone());
    scene.wall_mut(0).color = [0.; 3];
    let mut black = World::from_scene(scene);
    let mut offset_view = |height, liquid, slope: f64, x: f64| -> Result<(f64, f64), String> {
        camera.set_pose(Vec3::new(0., 6., 0.), 0., genos_math::f32_from_f64(slope.atan()));
        let tower = height > 3000.;
        let mut air = Column::new(6. + slope * 125. - height, if tower { 30. } else { 10. }, 5., [0.; 2]);
        if tower {
            let a = &mut air.layers[4];
            a.humidity_g_kg = genos_scene::weather::saturation_g_kg(a.temperature_c, a.pressure_pa);
        }
        let mut cells = vec![air; 35];
        cells[22].layers[4].liquid_g_kg = liquid;
        let field = WeatherGrid::new([-250. - x, -575.], [5, 7], 100., cells)?;
        let ray = field
            .optics_between(
                [0., 6., 0.],
                [0., 6. + slope * 400., -400.],
                0,
                Band::Visible,
            )
            .ok_or("missing storm ray")?;
        let mut target = |world: &mut World, detail: bool| -> Result<f64, String> {
            if detail {
                world.set_nested_weather(&field, [])?;
            } else {
                world.set_weather(Some(&field))?;
            }
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
            let image = owner.device.read_scene()?;
            let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
                .map_err(|e| e.to_string())?;
            Ok(image.rgb[3 * i])
        };
        let uniform = target(&mut white, false)? - target(&mut black, false)?;
        let contrast = target(&mut white, true)? - target(&mut black, true)?;
        assert!(
            (contrast - uniform).abs() < 0.002,
            "cloud detail changed target contrast from {uniform} to {contrast}"
        );
        Ok((uniform, ray.transmission))
    };
    // At three quarters of a cell the cubic shoulder carries 5/32
    // of the centre depth. A linear tent would carry 1/4.
    let clear = offset_view(1900., 0., 0., 75.)?.0;
    let (contrast, expected) = offset_view(1900., 0.01, 0., 75.)?;
    let measured = contrast / clear;
    eprintln!("sparse shoulder measured={measured} expected={expected}");
    assert!((0.1..0.95).contains(&expected) && (measured - expected).abs() < 0.01);
    let mut draw = |height, liquid, slope| offset_view(height, liquid, slope, 0.);
    for slope in [0., -0.32, 0.32] {
        let clear = draw(1900., 0., slope)?.0;
        let opaque = draw(1900., 0.45, slope)?.0;
        assert!(
            clear > 0.01 && opaque.abs() < 0.001,
            "(guard weather_grid) {clear} {opaque}"
        );
        for (height, liquid) in [
            (1580., 0.45),
            (1610., 0.45),
            (2190., 0.45),
            (2220., 0.45),
            (1700., 0.02),
            (2100., 0.02),
            // Saturated rising air extends the upper deck to about 4488 m.
            (4466., 0.93),
            // Cross the cubic crown of an isolated deep cell.
            (11040., 2.15),
        ] {
            let (wall, expected) = draw(height, liquid, slope)?;
            let measured = wall / clear;
            eprintln!(
                "storm height={height} slope={slope} measured={measured} expected={expected}"
            );
            assert!((0.1..0.95).contains(&expected));
            assert!((measured - expected).abs() < 0.01);
        }
    }
    // At 10.5 km the eye sees the anvil, over 3 km downwind from
    // the only wet solver column. Keep the wall beyond the grid.
    let mut wall = wall_target(850., 150.);
    wall.wall_mut(0).base += 10499.;
    wall.fog.enabled = false;
    wall.light_mut(0).direction = Vec3::new(-0.1, -1., -0.25).normalize();
    camera.set_pose(Vec3::new(0., 10500., 0.), 0., 0.);
    let mut bright = World::from_scene(wall.clone());
    wall.wall_mut(0).color = [0.; 3];
    let mut dark = World::from_scene(wall);
    let mut contrast = |water, suspended| -> Result<(f64, f64), String> {
        let mut cells = vec![Column::new(0., 30., 10., [8., 0.]); 61];
        cells[17].anvil_mm = suspended;
        let a = &mut cells[17].layers[4];
        a.humidity_g_kg = genos_scene::weather::saturation_g_kg(a.temperature_c, a.pressure_pa);
        a.liquid_g_kg = water;
        let grid = WeatherGrid::new([-7808., -320.], [61, 1], 256., cells)?;
        let ray = grid.optics_between([0., 10500., -64.001], [0., 10500., -320.], 0, Band::Visible);
        let mut sample = |world: &mut World| -> Result<f64, String> {
            world.set_nested_weather(&grid, [])?;
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
            let frame = owner.device.read_scene()?;
            Ok(frame.rgb[3 * (32 * 65 + 32)])
        };
        Ok((
            sample(&mut bright)? - sample(&mut dark)?,
            ray.ok_or("missing anvil")?.transmission,
        ))
    };
    let base = contrast(0., 0.)?.0;
    for (water, suspended) in [(3., 0.), (0., 0.12)] {
        let (wall, expected) = contrast(water, suspended)?;
        let measured = wall / base;
        eprintln!("downwind anvil water={water} measured={measured} expected={expected}");
        assert!((0.1..0.95).contains(&expected) && (measured - expected).abs() < 0.01);
    }
    // Looking along a clear site's edge, a neighbouring anvil must
    // still enter its empty acceleration bounds. Keep its shadow off the wall.
    let mut crossing = |mm| -> Result<(f64, f64), String> {
        let clear = Column::new(0., 30., 10., [0.; 2]);
        let mut cloudy = clear;
        cloudy.anvil_mm = mm;
        let parent = WeatherGrid::new([-140., -448.], [3, 3], 128., vec![cloudy; 9])?;
        let patch = WeatherGrid::new([-12., -320.], [4, 4], 32., vec![clear; 16])?;
        let path = parent
            .optics_with_sites(
                [0., 10500., -64.001],
                [0., 10500., -448.],
                0,
                Band::Visible,
                &[&patch],
            )
            .ok_or("nested cloud")?;
        let mut sample = |world: &mut World| -> Result<f64, String> {
            world.set_nested_weather(&parent, [&patch])?;
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
            Ok(owner.device.read_scene()?.rgb[3 * (32 * 65 + 32)])
        };
        Ok((sample(&mut bright)? - sample(&mut dark)?, path.transmission))
    };
    let clear = crossing(0.)?.0;
    let (wall, expected) = crossing(0.008)?;
    let measured = wall / clear;
    eprintln!("nested anvil measured={measured} expected={expected}");
    assert!((0.1..0.95).contains(&expected) && (measured - expected).abs() < 0.01);
    Ok(())
}
