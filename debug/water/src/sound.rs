use super::{Trial, MAX_THRUST};
use genos_audio::environment::{hull_surface, wall_surface, Environment, Motorboat, Shore};
use genos_audio::{Listener, SpatialFrame, Surface};
use genos_math::Vec3;
use genos_physics::water::Water;
use std::sync::Arc;

pub(super) struct Acoustics {
    water: Arc<Water>,
    walls: Vec<Surface>,
}

impl Acoustics {
    pub fn new(trial: &Trial) -> Self {
        let walls = (1..)
            .zip(trial.scene.walls())
            .map(|(id, wall)| {
                let half = Vec3::new(wall.half_x, 0.5 * wall.height, wall.half_z);
                let center = wall.position + Vec3::Y * (wall.base + half.y);
                let mut surface = wall_surface(id, center, half);
                if wall.absorption > 0.0 {
                    surface.barrier.absorption = wall.absorption;
                }
                surface
            })
            .collect();
        Self {
            water: Arc::new(trial.camera.physics.water.clone()),
            walls,
        }
    }

    pub fn sample(
        &mut self,
        trial: &Trial,
        velocity: Vec3,
        thrust: f32,
    ) -> (SpatialFrame, Environment) {
        let camera = &trial.camera;
        let world = &camera.physics;
        let seconds = trial.scene.water_seconds;
        if self.water.wake_count() != 0 || world.water.wake_count() != 0 {
            self.water = Arc::new(world.water.clone());
        }
        let listener = Listener {
            position: camera.position,
            facing: genos_scene::look_direction(camera.yaw, camera.pitch),
            velocity,
        };
        let mut surfaces = Vec::with_capacity(self.walls.len() + 2);
        surfaces.extend_from_slice(&self.walls);
        for hull in [Some(trial.hull), trial.second].into_iter().flatten() {
            let id = surfaces.last().map_or(1, |s| s.id + 1);
            surfaces.push(hull_surface(id, &world.bodies[hull]));
        }
        let frame = SpatialFrame::new(listener, surfaces, vec![]).with_water(
            Arc::clone(&self.water),
            world.origin,
            seconds,
        );
        let env = Environment {
            boat: Motorboat::sample(world, trial.hull, thrust / MAX_THRUST),
            shore: Shore::near(&self.water, world.origin, seconds, listener.position),
            ..Environment::default()
        };
        (frame, env)
    }
}

#[test]
fn the_boat_passes_below_the_road_while_the_listener_changes_views() -> Result<(), String> {
    use super::Options;
    use genos_audio::{AcousticScene, Medium};

    let mut options = Options {
        thrust: 6500.0,
        wake: false,
        ..Options::default()
    };
    let mut trial = Trial::new(&options)?;
    let mut scene = Acoustics::new(&trial);
    for _ in 0..167 {
        trial.tick(options.thrust, 0.0);
    }
    let velocity = trial.set_view(&options);
    let (follow, env) = scene.sample(&trial, velocity, options.thrust);
    let boat = env.boat.ok_or("missing motorboat")?;
    let shore = env.shore.ok_or("missing river")?;
    let hull = &trial.camera.physics.bodies[trial.hull];
    assert_eq!(follow.listener.velocity, hull.velocity);
    assert!((follow.listener.position - hull.position).dot(follow.listener.facing) < -7.0);
    assert!((shore.current_mps - 2.0).abs() < 0.01);
    assert!(boat.wet && boat.through_water_mps > 1.0);
    assert!((boat.throttle - 0.65).abs() < 0.001);

    options.view = "deck".into();
    let velocity = trial.set_view(&options);
    let (deck, reverse) = scene.sample(&trial, velocity, -5000.0);
    assert!(reverse.boat.ok_or("missing reverse")?.throttle < 0.0);
    let paths = AcousticScene::new(&deck.surfaces)?
        .with_world(&trial.camera.physics)
        .trace(boat.engine, &deck.listener)?;
    assert_eq!(paths.listener_medium, Medium::Air);
    assert_eq!(paths.arrivals()[0].crossings, 1);

    options.view = "under".into();
    let velocity = trial.set_view(&options);
    let (under, _) = scene.sample(&trial, velocity, 0.0);
    let paths = AcousticScene::new(&under.surfaces)?
        .with_world(&trial.camera.physics)
        .trace(boat.propeller, &under.listener)?;
    assert_eq!(paths.listener_medium, Medium::Water);
    assert_eq!(paths.source_medium, Medium::Water);
    Ok(())
}
