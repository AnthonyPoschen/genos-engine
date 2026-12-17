use genos_audio::{Barrier, Listener, Surface};
use genos_math::{f32_from_f64, Vec3};
use genos_physics::{step, WidePos, World};
use genos_physics_debug::{scenes::add_boat, DT};
use genos_scene::{look_direction, Camera, Wall};
use genos_scene_lib::{parse_path, repo_root, scenes_dir, Checkpoint, Kind};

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
        let hull = &self.world.bodies[self.hull];
        let volume = &self.world.float_boxes(self.hull)[0];
        let center = hull.position + hull.orientation.rotate(volume.center);
        let projected = |axis| {
            let v = hull.orientation.rotate(axis);
            Vec3::new(v.x.abs(), v.y.abs(), v.z.abs())
        };
        let h = volume.half_extents;
        let half = projected(Vec3::X) * h.x + projected(Vec3::Y) * h.y + projected(Vec3::Z) * h.z;
        let mut surfaces = Vec::with_capacity(self.walls.len() + 1);
        surfaces.extend_from_slice(&self.walls);
        surfaces.push(Surface {
            id: self.walls.last().map_or(1, |wall| wall.id + 1),
            barrier: Barrier {
                min: center - half,
                max: center + half,
                absorption: 0.9,
            },
            cutoff_hz: 850.0,
            reflection: 0.55,
            reflection_hz: 4_000.0,
        });
        surfaces
    }
}

fn wall_surface(id: u32, wall: &Wall) -> Surface {
    let (absorption, cutoff_hz, reflection, reflection_hz) = if wall.half_x > 10.0 {
        (1.4, 600.0, 0.46, 3_000.0)
    } else if wall.half_x < 0.2 {
        (3.8, 2_200.0, 0.8, 8_500.0)
    } else {
        (2.5, 1_050.0, 0.70, 7_000.0)
    };
    let barrier = Barrier {
        min: wall.position + Vec3::new(-wall.half_x, wall.base, -wall.half_z),
        max: wall.position + Vec3::new(wall.half_x, wall.base + wall.height, wall.half_z),
        absorption: if wall.absorption > 0.0 {
            wall.absorption
        } else {
            absorption
        },
    };
    Surface {
        id,
        barrier,
        cutoff_hz,
        reflection,
        reflection_hz,
    }
}
