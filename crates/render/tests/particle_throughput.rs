//! GPU timestamps for the simple unlit emitter. This path does not sort
//! translucent world effects, shade smoke, or read back the frame image.
//! Run with cargo test -p genos-render --test `particle_throughput` -- --ignored --nocapture
use genos_render::{Renderer, World};
use genos_scene::{
    Camera, Floor, HdrSettings, LightingPreset, LightingSettings, ParticlePreset, ParticleSettings,
    Scene, Vec3,
};

fn scene(count: u32) -> World {
    let mut scene = Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 4.,
        half_z: 4.,
        color: [0.2; 3],
    });
    scene.lighting = LightingSettings::preset(LightingPreset::Fallback);
    scene.hdr = HdrSettings::legacy_bytes();
    let mut particles = ParticleSettings::preset(ParticlePreset::Custom);
    particles.enabled = true;
    particles.max_particles = count;
    particles.count = count;
    particles.origin = [0., 1., 0.];
    particles.rate = 1_500_000.;
    particles.life = 8.;
    particles.rise = 0.35;
    particles.spread = 1.4;
    particles.size = 0.016;
    particles.depth_collision = false;
    particles.sort = false;
    scene.particles = particles;
    World::from_scene(scene)
}

fn report(count: u32, pass: &str, mut times: [f64; 120]) {
    times.sort_unstable_by(f64::total_cmp);
    eprintln!(
        "particles={count} pass={pass} samples=120 median_ms={:.5} p95_ms={:.5}",
        f64::midpoint(times[59], times[60]),
        times[113],
    );
}

#[test]
#[ignore = "requires a hardware Vulkan device with timestamps"]
fn simple_emitter_at_capacity() -> Result<(), String> {
    let camera = Camera::new(0., 8., 0.);
    for count in [10_000, 100_000, 1_000_000] {
        let mut renderer = Renderer::open_offscreen(1920, 1080)?;
        let world = scene(count);
        let mut draw = || {
            renderer.set_particle_dt(1. / 60.);
            renderer.draw(&world, &camera, false)?;
            Ok::<_, String>(renderer.particle_stats())
        };
        // Fill takes up to 41 frames. Allow extra time for the two
        // frames in flight before reading their completed timestamps.
        for _ in 0..64 {
            draw()?;
        }
        let mut sim = [0.; 120];
        let mut raster = [0.; 120];
        for (s, r) in sim.iter_mut().zip(&mut raster) {
            let stats = draw()?;
            assert_eq!(stats.alive, count);
            assert_eq!(stats.draw_instances, count);
            assert!(
                stats.sim_ms > 0. && stats.draw_ms > 0.,
                "missing GPU timestamps"
            );
            *s = stats.sim_ms;
            *r = stats.draw_ms;
        }
        report(count, "simulation", sim);
        report(count, "draw", raster);
    }
    Ok(())
}
