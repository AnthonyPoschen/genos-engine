use genos_render::{
    effects::{Effects, Emitter, ForceField, GpuEffects, Particle, Wind},
    Renderer, World,
};
use genos_scene::{Camera, Floor, Scene, Vec3};

fn stage() -> World {
    World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 20.,
        half_z: 20.,
        color: [0.3; 3],
    }))
}

fn ordered(renderer: &Renderer) -> Result<Vec<Particle>, String> {
    let mut cloud = renderer.effect_particles()?;
    cloud.sort_by_key(|p| p.seed);
    Ok(cloud)
}

#[test]
fn compute_matches_the_wind_and_terrain_reference_across_draws() -> Result<(), String> {
    let mut renderer = Renderer::open_offscreen(96, 64)?;
    let mut world = stage();
    let camera = Camera::new(0., 4., 0.);
    let mut gpu = GpuEffects::new(131);
    let mut cpu = Effects::new(131);
    gpu.wind = Wind {
        velocity: [-1.2, 0., 0.2],
        gust: 0.45,
        turbulence: 0.32,
        seed: 414,
    };
    cpu.wind = gpu.wind;
    gpu.fields.push(ForceField {
        center: [0., 0., 0.],
        radius: 2.,
        radial: 1.1,
        directional: [0., 0.35, 0.1],
    });
    cpu.fields.clone_from(&gpu.fields);
    let ground = |p: [f32; 3]| Some(0.25 + 0.08 * p[0]);
    gpu.set_ground([0.; 3], 0.5, 33, ground);
    let e = Emitter {
        shape: genos_render::effects::Shape::Billow,
        origin: [0., 0.6, 0.],
        spawn_radius: 0.3,
        velocity: [0., 1., 0.],
        spread: [1., 2., 1.],
        gravity: 6.,
        bounce: 0.2,
        drag: 3.,
        life: 1.5,
        spin: 0.2,
        radius: [0.01, 0.08, 0.15],
        opacity: [0.9, 0.4, 0.],
        color: [1., 0.5, 0.25],
        end_color: Some([0.3; 3]),
        density: 0.6,
        emission: 0.1,
    };
    gpu.burst(e, 140, 7);
    cpu.burst(e, 140, 7);
    for _ in 0..3 {
        for _ in 0..4 {
            gpu.step(0.05);
            cpu.step(0.05, ground);
        }
        gpu.present(&mut world);
        renderer.draw(&world, &camera, true)?;
        let stats = renderer.effect_stats();
        assert_eq!((stats.alive, stats.dropped), (131, 9));
        let actual = ordered(&renderer)?;
        let mut expected = cpu.particles();
        expected.sort_by_key(|p| p.seed);
        assert_eq!(actual.len(), expected.len());
        for (a, b) in actual.iter().zip(expected) {
            assert_eq!(a.seed, b.seed);
            for (x, y) in a.center.into_iter().zip(b.center) {
                assert!((x - y).abs() < 0.002, "GPU {a:?} reference {b:?}");
            }
            for (x, y) in a.color.into_iter().zip(b.color) {
                assert!((x - y).abs() < 0.001);
            }
            assert!((a.radius - b.radius).abs() < 0.001);
            assert!((a.opacity - b.opacity).abs() < 0.001);
            assert!((a.rotation - b.rotation).abs() < 0.001);
        }
        renderer.draw(&world, &camera, true)?;
        assert_eq!(
            actual,
            ordered(&renderer)?,
            "a redraw advanced simulation time"
        );
    }
    Ok(())
}

#[test]
fn a_moving_gpu_source_leaves_particles_behind_and_releases_its_slots() -> Result<(), String> {
    let mut renderer = Renderer::open_offscreen(64, 64)?;
    let mut world = stage();
    let camera = Camera::new(0., 3., 0.);
    let mut fx = GpuEffects::new(32);
    let emitter = Emitter {
        origin: [0., 1.7, 0.],
        ..Emitter::default()
    };
    let id = fx.start(emitter, 20., 1);
    fx.step(0.25);
    fx.emitter_mut(id).ok_or("lost source")?.origin[0] = 30.;
    fx.step(0.25);
    fx.stop(id);
    fx.present(&mut world);
    renderer.draw(&world, &camera, true)?;
    let stats = renderer.effect_stats();
    assert_eq!((stats.alive, stats.visible), (10, 5));
    fx.step(1.1);
    fx.present(&mut world);
    renderer.draw(&world, &camera, true)?;
    assert_eq!(renderer.effect_stats().alive, 0);
    fx.burst(emitter, 32, 42);
    fx.step(0.);
    fx.present(&mut world);
    renderer.draw(&world, &camera, true)?;
    assert_eq!(renderer.effect_stats().visible, 32);
    fx.clear();
    fx.present(&mut world);
    renderer.draw(&world, &camera, true)?;
    assert_eq!(renderer.effect_stats().alive, 0);
    Ok(())
}
