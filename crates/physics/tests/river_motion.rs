use genos_math::Vec3;
use genos_physics::water::{RiverPoint, Water, WidePos};
use genos_physics::{step, Body, FloatBox, World, GRAVITY};

const DT: f32 = 1. / 60.;

fn channel(piers: &[[f64; 3]]) -> Result<Water, String> {
    let mut river = Water::new();
    let points = [-500., 500.].map(|x| RiverPoint {
        center: WidePos::new(x, 0., 0.),
        width: 140.,
        depth: 3.,
        speed: 1.,
    });
    river.add_river(points.to_vec())?;
    river.enable_river_motion(0, piers)?;
    Ok(river)
}

#[test]
fn moving_water_preserves_the_bed_and_the_eddy_stays_at_the_pier() -> Result<(), String> {
    let mut clear = channel(&[])?;
    let pier = channel(&[[0., 0., 1.]])?;
    assert!(clear.enable_river_motion(0, &[[0., 100., 1.]]).is_err());
    let mut disturbance = 0_f32;
    let mut high = 0_f32;
    let mut low = 0_f32;
    for i in 0..120_u16 {
        let seconds = f32::from(i) * DT;
        let near = WidePos::new(1.5, 0., 0.5);
        let far = WidePos::new(30., 0., 0.);
        let a = clear.sample(near, seconds).ok_or("missing river")?;
        let b = pier.sample(near, seconds).ok_or("pier removed the water")?;
        assert!((b.surface_y - f64::from(b.depth) + 3.).abs() < 1e-6);
        assert_eq!(clear.sample(far, seconds), pier.sample(far, seconds));
        disturbance = disturbance.max((a.displacement - b.displacement).abs());
        high = high.max(a.displacement);
        low = low.min(a.displacement);
    }
    assert!(disturbance > 0.01);
    assert!((0.005..0.05).contains(&(high - low)));
    Ok(())
}

fn launch(world: &mut World, z: f32) -> Result<usize, String> {
    let half = Vec3::new(2., 0.5, 1.);
    let id = world.insert(Body::cuboid(Vec3::new(-20., 0.25, z), 2000., half));
    let mut hull = FloatBox::new(Vec3::ZERO, half);
    hull.drag_area = 0.65;
    world.set_buoyancy(id, vec![hull])?;
    Ok(id)
}

#[test]
fn the_wave_crosses_a_drifting_line_after_its_source_has_gone() -> Result<(), String> {
    let mut world = World::new(GRAVITY);
    world.water = channel(&[])?;
    let quiet = world.water.clone();
    let id = launch(&mut world, 0.)?;
    for _ in 0..180 {
        world.bodies[id].velocity.x = 9.;
        step(&mut world, DT);
    }
    world.remove(id);
    let checkpoint = world.water.clone();
    let mut near = 0_f32;
    let mut far = 0_f32;
    let mut early = 0_f32;
    for tick in 0..540_u16 {
        let t = f32::from(tick) * DT;
        for z in [3., 9.] {
            let point = WidePos::new(1. + f64::from(t), 0., z);
            let seconds = genos_math::f32_from_f64(world.water_seconds);
            let base = quiet.sample(point, seconds).ok_or("missing base")?;
            let wet = world
                .water
                .sample(point, seconds)
                .ok_or("missing surface")?;
            let delta = (wet.displacement - base.displacement).abs();
            if z < 5. && t < 2. {
                near = near.max(delta);
            }
            if z > 5. && t < 1. {
                early = early.max(delta);
            }
            if z > 5. && t > 2. {
                far = far.max(delta);
            }
            if t > 8. {
                assert_eq!(wet, base);
            }
            assert_eq!(Some(wet), checkpoint.sample(point, seconds));
        }
        step(&mut world, DT);
    }
    assert!(
        near > 0.04 && early < 0.001 && far > 0.015 && far < near,
        "{near} {early} {far}"
    );
    assert_eq!(world.water.wake_count(), 0);
    Ok(())
}

#[test]
fn a_flotilla_leaves_a_bounded_trail_and_releases_it() -> Result<(), String> {
    let mut world = World::new(GRAVITY);
    world.water = channel(&[])?;
    let mut hulls = vec![];
    for lane in -5..=5_i16 {
        hulls.push(launch(&mut world, 3.5 * f32::from(lane))?);
    }
    for tick in 0..720 {
        for &id in &hulls {
            world.bodies[id].velocity.x = 8.;
        }
        step(&mut world, DT);
        if tick > 480 {
            assert!(world.water.wake_count() <= 512);
            for &id in &hulls {
                let p = world.bodies[id].position;
                assert!(
                    p.y.is_finite() && p.y.abs() < 1.,
                    "tick {tick} id {id} at {p:?}"
                );
            }
        }
    }
    assert!(world.water.wake_count() > 300);
    for id in hulls {
        world.remove(id);
    }
    for _ in 0..500 {
        step(&mut world, DT);
    }
    assert_eq!(world.water.wake_count(), 0);
    Ok(())
}
