use genos_audio::environment::{self, Environment, Motorboat, Shore};
use genos_audio::{Listener, SpatialFrame, Surface};
use genos_math::{f32_from_f64, Vec3};
use genos_physics::{step, WidePos, World};
use genos_physics_debug::{scenes::add_boat, DT};
use genos_scene::{look_direction, Camera, Wall};
use genos_scene_lib::{parse_path, repo_root, scenes_dir, Checkpoint, Kind};
use std::sync::Arc;

pub struct Boat {
    world: World,
    hull: usize,
    walls: Vec<Surface>,
    views: Vec<Checkpoint>,
}

impl Boat {
    pub fn new(scene: &str) -> Result<Self, String> {
        let file = match scene {
            "river" => "water.scene",
            "lake" => "water-lake.scene",
            "ocean" => "water-ocean.scene",
            other => return Err(format!("unknown water scene {other}")),
        };
        let entry = parse_path(&scenes_dir().join(file))?;
        let Kind::Rhai { path } = entry.kind else {
            return Err(format!("expected a scripted bridge in {file}"));
        };
        let mut scene = genos_scene::load_path(&repo_root().join(path))?;
        scene.water = entry.water;
        entry.overrides.apply(&mut scene)?;
        let mut camera = Camera::opening();
        camera.attach_scene(&scene);
        let mut world = camera.physics;
        world.remove(camera.view);
        let launch = WidePos::new(-7.0, 0.0, 0.0);
        let water = world
            .water
            .sample(launch, f32_from_f64(world.water_seconds))
            .ok_or("missing water at launch")?;
        let center = Vec3::new(
            f32_from_f64(launch.x),
            f32_from_f64(water.surface_y) + 0.25,
            0.0,
        );
        let hull = add_boat(&mut world, center, 0.0, 0.0)?;
        world.bodies[hull].motor = true;
        world.bodies[hull].wish = Vec3::X * 2.5;
        let walls = (1..)
            .zip(scene.walls())
            .map(|(id, wall)| wall_surface(id, wall))
            .collect();
        Ok(Self {
            world,
            hull,
            walls,
            views: entry.checkpoints,
        })
    }

    pub fn tick(&mut self) {
        step(&mut self.world, DT);
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    /// Engine and propeller in the physics world's local frame.
    pub fn sources(&self) -> [Vec3; 2] {
        let hull = &self.world.bodies[self.hull];
        [Vec3::Y * 1.1, Vec3::new(-2.25, -1.0, 0.0)]
            .map(|offset| hull.position + hull.orientation.rotate(offset))
    }

    pub fn listener(&self, view: &str) -> Result<Listener, String> {
        if view == "dip" {
            let seconds = f32_from_f64(self.world.water_seconds);
            let water = self
                .world
                .water
                .sample(WidePos::new(0.0, 0.0, 3.0), seconds)
                .ok_or("missing water under the bridge")?;
            let rate = std::f32::consts::TAU / 6.0;
            let (sin, cos) = (seconds * rate).sin_cos();
            let rise = water.velocity.dot(water.normal) / water.normal.y;
            return Ok(Listener {
                position: Vec3::new(0.0, f32_from_f64(water.surface_y) + 0.6 * cos, 3.0),
                facing: -Vec3::Z,
                velocity: Vec3::Y * (rise - 0.6 * rate * sin),
            });
        }
        let checkpoint = self
            .views
            .iter()
            .find(|v| v.name == view)
            .ok_or_else(|| format!("unknown listener view {view}"))?;
        let [x, y, z] = checkpoint.eye;
        Ok(Listener {
            position: Vec3::new(x, y, z),
            facing: look_direction(checkpoint.yaw, checkpoint.pitch),
            velocity: Vec3::ZERO,
        })
    }

    pub fn surfaces(&self) -> Vec<Surface> {
        let mut surfaces = Vec::with_capacity(self.walls.len() + 1);
        surfaces.extend_from_slice(&self.walls);
        let id = self.walls.last().map_or(1, |wall| wall.id + 1);
        surfaces.push(environment::hull_surface(id, &self.world.bodies[self.hull]));
        surfaces
    }

    pub fn passage(
        &mut self,
        throttle: f32,
        view: &str,
    ) -> Result<(SpatialFrame, Environment), String> {
        let body = &mut self.world.bodies[self.hull];
        body.motor = false;
        if self
            .world
            .water_load(self.hull)
            .is_some_and(|w| w.wet_columns > 0)
        {
            let body = &mut self.world.bodies[self.hull];
            body.apply_impulse(
                body.orientation.rotate(Vec3::new(-1.8, -0.35, 0.0)),
                body.orientation.rotate(Vec3::X) * (throttle * 10_000.0 * DT),
            );
        }
        self.tick();
        let body = &self.world.bodies[self.hull];
        let listener = if view == "aboard" {
            Listener {
                position: body.position + body.orientation.rotate(Vec3::new(-1.1, 1.8, 0.0)),
                velocity: body.velocity,
                facing: body.orientation.rotate(Vec3::X),
            }
        } else {
            self.listener(view)?
        };
        let seconds = f32_from_f64(self.world.water_seconds);
        let shore = Shore::near(
            &self.world.water,
            self.world.origin,
            seconds,
            listener.position,
        );
        let boat = Motorboat::sample(&self.world, self.hull, throttle);
        let frame = SpatialFrame::new(listener, self.surfaces(), vec![]).with_water(
            Arc::new(self.world.water.clone()),
            self.world.origin,
            seconds,
        );
        Ok((
            frame,
            Environment {
                boat,
                shore,
                ..Environment::default()
            },
        ))
    }
}

fn wall_surface(id: u32, wall: &Wall) -> Surface {
    let half = Vec3::new(wall.half_x, 0.5 * wall.height, wall.half_z);
    let mut surface =
        environment::wall_surface(id, wall.position + Vec3::Y * (wall.base + half.y), half);
    if wall.absorption > 0.0 {
        surface.barrier.absorption = wall.absorption;
    }
    surface
}
