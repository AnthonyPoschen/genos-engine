use genos_render::effects::{Effects, Emitter, ForceField, Wind};

#[test]
fn a_moving_source_leaves_its_trail_behind_and_stop_lets_it_clear() -> Result<(), String> {
    let mut effects = Effects::new(2);
    let id = effects.start(Emitter::default(), 4., 42);
    effects.step(0.25, |_| None);
    effects.emitter_mut(id).ok_or("lost source")?.origin = [10., 0., 0.];
    effects.step(0.5, |_| None);
    effects.stop(id);
    let p = effects.particles();
    assert_eq!(p.len(), 2);
    assert!(p[0].center[0].abs() < 0.001 && (p[1].center[0] - 10.).abs() < 0.001);
    assert_eq!(effects.dropped(), 1);
    effects.step(1., |_| None);
    assert_eq!(effects.particles(), []);
    Ok(())
}

#[test]
fn wind_advects_dust_but_heavy_grit_falls_to_the_local_ground() {
    let mut effects = Effects::new(2);
    let mut e = Emitter {
        life: 2.,
        origin: [0., 1., 0.],
        drag: 10.,
        ..Emitter::default()
    };
    effects.burst(e, 1, 5);
    e.drag = 0.;
    e.gravity = 9.81;
    effects.burst(e, 1, 6);
    effects.step_with_wind(0.5, |_| Some(0.125), |_| [5., 0., 0.]);
    let p = effects.particles();
    assert!((p[0].center[0] - 2.0034).abs() < 0.01);
    assert!(p[1].center[0].abs() < 0.001 && (p[1].center[1] - 0.125).abs() < 0.001);
}

#[test]
fn the_same_seed_replays_an_expanding_cloud_in_a_gust() {
    let cloud = |seed| {
        let mut effects = Effects::new(16);
        effects.wind = Wind {
            velocity: [3., 0., 0.],
            gust: 0.5,
            turbulence: 1.,
            seed,
        };
        effects.burst(
            Emitter {
                spread: [1.; 3],
                drag: 2.,
                ..Emitter::default()
            },
            16,
            7,
        );
        effects.step(0.2, |_| None);
        effects.particles()
    };
    assert_eq!(cloud(4), cloud(4));
    assert_ne!(cloud(4), cloud(5));
}

#[test]
fn local_pressure_moves_only_particles_in_range() {
    let mut effects = Effects::new(2);
    effects.fields.push(ForceField {
        center: [0.; 3],
        radius: 2.,
        radial: 10.,
        directional: [0., 1., 0.],
    });
    for x in [1., -3.] {
        effects.burst(
            Emitter {
                origin: [x, 0., 0.],
                ..Emitter::default()
            },
            1,
            0,
        );
    }
    effects.step(0.1, |_| None);
    let p = effects.particles();
    assert!(p[0].center[0] > 1.02 && p[0].center[1] > 0.);
    assert!((p[1].center[0] + 3.).abs() < 0.001);
}

#[test]
fn a_gfx_asset_controls_growth_tint_and_fade() -> Result<(), String> {
    let mut effects = Effects::new(1);
    assert_eq!("shape billow".parse::<Emitter>()?.shape, genos_render::effects::Shape::Billow);
    assert_eq!("shape shard".parse::<Emitter>()?.shape, genos_render::effects::Shape::Shard);
    let asset = "life 2\nradius 0.1 0.35 0.8\nopacity 1 0.2 0\ncolor 1 0 0\nend_color 0 1 0";
    effects.burst(asset.parse()?, 1, 0);
    effects.step(1., |_| None);
    let p = effects.particles()[0];
    assert!((p.radius - 0.35).abs() < 0.001 && (p.opacity - 0.2).abs() < 0.001);
    assert!((p.color[0] - 0.5).abs() < 0.001 && (p.color[1] - 0.5).abs() < 0.001);
    for bad in [
        "shape unknown",
        "shape billow extra",
        "life NaN",
        "drag -1",
        "opacity 0 0",
        "velocity 1 2 3 4",
        "life 2\nlife 1",
        "typo 3",
    ] {
        assert!(bad.parse::<Emitter>().is_err(), "{bad}");
    }
    Ok(())
}
