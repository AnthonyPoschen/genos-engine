//! A terrain scene can park a vehicle at a checkpoint. An explicit drive
//! preview overrides that vehicle for this session. Motion stays transient.
mod linkages;
mod poses;
mod project;
mod replay;
use super::preview::Controls;
use super::road_motion::{RoadCar, Steering, Tuning};
use genos_audio::environment::Drive;
use genos_editor_dock::{Editor, EditorInput};
use genos_input::{InputCode as Key, InputSystem};
use genos_json::Value;
use genos_math::f32_from_f64;
use genos_render::{Bounds, DrawKind, MovingOccluder, World};
use genos_scene::{Mat4, Vec3};
use genos_scene_program::LiveScene;
use genos_terrain::collision::Hull;
use linkages::Linkage;
pub use project::PreviewVehicle;
use std::path::Path;
use std::time::Duration;

/// A rigid glTF model with the same transform and culling bounds as vehicle parts.
pub struct PreviewModel(Vec<Part>);

impl PreviewModel {
    /// # Errors
    /// The model is empty or has no mesh objects.
    pub fn load(world: &mut World, model: &genos_load::GltfScene) -> Result<Self, String> {
        let parts = Part::load(world, model);
        if parts.is_empty() {
            return Err("preview model contains no mesh".into());
        }
        Ok(Self(parts))
    }

    /// # Errors
    /// The scene discarded a transient object.
    pub fn place(&self, world: &mut World, pose: Mat4) -> Result<(), String> {
        for part in &self.0 {
            part.place(world, pose)
                .ok_or("preview mesh is no longer resident")?;
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Part {
    index: usize,
    rest: Mat4,
    bounds: Bounds,
}

impl Part {
    fn take_node(
        world: &mut World,
        body: &mut genos_load::GltfScene,
        name: &str,
    ) -> Option<(Mat4, Vec<Self>)> {
        let i = body
            .instances
            .iter()
            .position(|n| n.node_name.as_deref() == Some(name))?;
        let mut node = body.instances.remove(i);
        let pivot = Mat4::from_cols(node.transform);
        node.transform = Mat4::IDENTITY.cols;
        let rest = std::mem::replace(&mut body.instances, vec![node]);
        let parts = Self::load(world, body);
        body.instances = rest;
        Some((pivot, parts))
    }

    fn load(world: &mut World, model: &genos_load::GltfScene) -> Vec<Self> {
        world
            .add_gltf_instances(model, &Mat4::IDENTITY.cols, false)
            .filter_map(|(_, index)| Self::get(world, index))
            .collect()
    }

    fn get(world: &World, index: usize) -> Option<Self> {
        let object = &world.objects[index];
        let DrawKind::Mesh { pose, .. } = &object.kind else {
            return None;
        };
        Some(Self {
            index,
            rest: Mat4::from_cols(*pose),
            bounds: object.bounds,
        })
    }

    // Wheel instances can share the first import's material atlas regions.
    fn instance(&self, world: &mut World) -> Self {
        let index = world.objects.len();
        world.objects.push(world.objects[self.index].clone());
        Self { index, ..*self }
    }

    fn place(&self, world: &mut World, matrix: Mat4) -> Option<()> {
        let object = world.objects.get_mut(self.index)?;
        let DrawKind::Mesh { pose, .. } = &mut object.kind else {
            return None;
        };
        *pose = (matrix * self.rest).cols;
        let [x, y, z] = self.bounds.center;
        let center = matrix.transform_point(Vec3::new(x, y, z));
        object.bounds.center = [center.x, center.y, center.z];
        object.bounds.half = std::array::from_fn(|row| {
            (0..3)
                .map(|col| matrix.cols[4 * col + row].abs() * self.bounds.half[col])
                .sum()
        });
        Some(())
    }
}

/// The authored node supplies each pivot in the vehicle's local space.
struct Control {
    parts: Vec<Part>,
    pivot: Mat4,
    radians: f32,
    motion: Motion,
}

enum Motion {
    Steering,
    Speedometer(f32),
    Hatch { open: bool, travel: f32 },
}

impl Motion {
    fn hatch(fraction: f32) -> Self {
        // Invert the smoothstep in opening() so manual control resumes at this angle.
        let travel = 0.5 + (((2. * fraction - 1.).asin()) / 3.).sin();
        Self::Hatch {
            open: fraction >= 0.5,
            travel,
        }
    }

    fn advance(&mut self, toggle: bool, dt: f32) {
        if let Self::Hatch { open, travel } = self {
            if toggle {
                *open = !*open;
            }
            let step = dt / 1.1;
            *travel = (*travel + if *open { step } else { -step }).clamp(0., 1.);
        }
    }

    fn opening(&self) -> Option<f32> {
        match *self {
            Self::Hatch { travel: t, .. } => Some(t * t * (3. - 2. * t)),
            Self::Steering | Self::Speedometer(_) => None,
        }
    }
}

fn positive(command: &Value, field: &str) -> Result<f32, String> {
    command
        .get(field)
        .and_then(number)
        .filter(|n| *n > 0.0)
        .ok_or_else(|| format!("vehicle requires positive {field}"))
}

fn setting(config: &Value, key: &str, low: f32, high: f32) -> Result<f32, String> {
    config
        .get(key)
        .and_then(number)
        .filter(|n| (low..=high).contains(n))
        .ok_or_else(|| format!("vehicle {key} must be in {low}..={high}"))
}

// A folding guard is extracted by the pose system before chassis bounds
// are computed. Keep its narrower driving envelope separate from the cab.
fn fit_guard(body: &mut genos_load::GltfScene, impact: &mut Value) -> Option<(Vec3, Vec3)> {
    let name = impact.get("guard_node")?.as_str()?;
    if impact.get("guard_kj").and_then(number) == Some(0.) {
        body.instances
            .retain(|part| part.node_name.as_deref() != Some(name));
        return None;
    }
    let Some(node) = body
        .instances
        .iter()
        .find(|part| part.node_name.as_deref() == Some(name))
    else {
        // A standalone export can omit this optional part altogether.
        if let Value::Object(fields) = impact {
            if let Some((_, capacity)) = fields.iter_mut().find(|(key, _)| key == "guard_kj") {
                *capacity = genos_json::int(0);
            }
        }
        return None;
    };
    let matrix = Mat4::from_cols(node.transform);
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for prim in &body.meshes[node.mesh].primitives {
        for &[x, y, z] in &prim.positions {
            let point = matrix.transform_point(Vec3::new(x, y, z));
            for (i, value) in [point.x, point.y, point.z].into_iter().enumerate() {
                low[i] = low[i].min(value);
                high[i] = high[i].max(value);
            }
        }
    }
    let a = Vec3::new(low[0], low[1], low[2]);
    let b = Vec3::new(high[0], high[1], high[2]);
    low[0].is_finite().then_some(((a + b) * 0.5, (b - a) * 0.5))
}

fn chassis_bounds(chassis: &[Part], command: &Value, track: f32) -> Result<(Vec3, Vec3), String> {
    // The game may exclude projecting mirrors from the rigid chassis.
    // Body coordinates are relative to the axle midpoint.
    let extent = |axis: usize| {
        let (low, high) =
            chassis
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), part| {
                    let mid = part.bounds.center[axis];
                    let half = part.bounds.half[axis];
                    (lo.min(mid - half), hi.max(mid + half))
                });
        (f32::midpoint(low, high), 0.5 * (high - low))
    };
    let [(x, width), (y, height), (z, depth)] = [0, 1, 2].map(extent);
    let (x, width) = if command.get("collision_width_m").is_some() {
        (
            0.,
            0.5 * setting(command, "collision_width_m", track, 2. * width)?,
        )
    } else {
        (x, width)
    };
    // A narrow differential or linkage must not create a full-width
    // skid plate below the sills. Keep the top of the box fixed.
    let (y, height) = if command.get("collision_clearance_m").is_some() {
        let top = y + height;
        let bottom = setting(
            command,
            "collision_clearance_m",
            (y - height).max(0.),
            top - 0.01,
        )?;
        (f32::midpoint(top, bottom), (top - bottom) * 0.5)
    } else {
        (y, height)
    };
    Ok((Vec3::new(x, y, z), Vec3::new(width, height, depth)))
}

fn vehicle_shadows(track: f32, wheelbase: f32, radius: f32) -> [MovingOccluder; 7] {
    let block = |center, half| MovingOccluder {
        pose: Mat4::from_translation(center).cols,
        half,
        cylinder: false,
    };
    let hub = MovingOccluder {
        pose: Mat4::IDENTITY.cols,
        half: [radius * 0.33, radius, radius],
        cylinder: true,
    };
    [
        block(
            Vec3::Y * (radius * 1.52),
            [track * 0.49, radius * 0.54, wheelbase * 0.64],
        ),
        block(
            Vec3::Y * (radius * 2.95),
            [track * 0.48, radius * 0.94, wheelbase * 0.30],
        ),
        block(
            Vec3::new(0., radius * 2.35, wheelbase * 0.45),
            [track * 0.46, radius * 0.66, wheelbase * 0.16],
        ),
        hub,
        hub,
        hub,
        hub,
    ]
}

fn tyre_spring(w: &Value, mass: f32, unsprung: f32) -> Result<super::road_motion::TyreSpring, String> {
    use super::road_motion::TyreSpring;
    let limit = unsprung * 14400.;
    let Some(curve) = w.get("tyre_curve") else {
        return setting(w, "tyre_n_m", mass * 10., limit).map(TyreSpring::linear);
    };
    if w.get("tyre_n_m").is_some() {
        return Err("choose either tyre_curve or tyre_n_m".into());
    }
    let step = positive(curve, "step_m")?;
    let loads = curve.get("loads_n")
        .and_then(Value::as_array)
        .ok_or("tyre_curve requires loads_n")?
        .iter()
        .map(|v| number(v).ok_or("invalid tyre load"))
        .collect::<Result<Vec<_>, _>>()?;
    TyreSpring::sampled(step, &loads, limit)
}

pub(super) fn configured_car(
    command: &Value,
    eye: Vec3,
    yaw: f32,
    ground: &dyn Fn(Vec3) -> Option<f32>,
) -> Result<(RoadCar, f32, f32, f32), String> {
    let track = positive(command, "track")?;
    let wheelbase = positive(command, "wheelbase")?;
    let radius = positive(command, "radius")?;
    let mut car = RoadCar::new(eye, yaw, wheelbase, track, radius, ground)
        .ok_or("vehicle needs resident terrain at spawn and all four wheels")?;
    if let Some(settings) = command.get("steering") {
        car.set_rear_steering(match settings.get("axle") {
            None => false,
            Some(value) => match value.as_str() {
                Some("front") => false,
                Some("rear") => true,
                _ => return Err("steering axle must be front or rear".into()),
            },
        });
        car.set_steering(Steering {
            inner_degrees: setting(settings, "inner_degrees", 1., 70.)?,
            lock_seconds: setting(settings, "lock_seconds", 0.1, 5.)?,
            return_seconds: settings
                .get("return_seconds")
                .map(|_| setting(settings, "return_seconds", 0.05, 5.))
                .transpose()?,
        });
    }
    if let Some(settings) = command.get("suspension") {
        car.suspend(suspension(settings, track, wheelbase, radius)?);
    }
    if let Some(config) = command.get("tyres") {
        if let Some(surfaces) = command.get("surfaces") {
            car.set_rolling(config, surfaces)?;
        } else {
            car.set_tyres(config)?;
        }
    }
    if let Some(config) = command.get("drivetrain") {
        car.set_drive(config)?;
    }
    Ok((car, track, wheelbase, radius))
}

fn suspension(config: &Value, track: f32, wheelbase: f32, radius: f32) -> Result<Tuning, String> {
    let field = |key, low, high| setting(config, key, low, high);
    let mass = field("mass_kg", 20., 100_000.)?;
    let spring = field("spring_n_m", 2. * mass, 100. * mass)?;
    let critical = (mass * spring).sqrt();
    let wheel = if let Some(w) = config.get("wheel") {
        let unsprung = setting(w, "unsprung_kg", mass * 0.005, mass * 0.125)?;
        let friction = |key| {
            w.get(key)
                .map_or(Ok(0.), |_| setting(w, key, 0., mass * 9.81))
        };
        let center = |key| {
            w.get(key)
                .map(|_| setting(w, key, -0.5 * track, 0.5 * track))
                .transpose()
                .map(|height| height.unwrap_or(0.))
        };
        Some(super::road_motion::WheelTuning {
            roll_centers_m: [
                center("front_roll_center_m")?,
                center("rear_roll_center_m")?,
            ],
            friction_n: [friction("front_friction_n")?, friction("rear_friction_n")?],
            unsprung_kg: unsprung,
            rim_radius_m: w.get("rim_radius_m")
                .map(|_| setting(w, "rim_radius_m", 0., radius))
                .transpose()?,
            tyre: tyre_spring(w, mass, unsprung)?,
            tyre_damping_ns_m: w.get("tyre_damping_ns_m").map_or(Ok(0.), |_| {
                setting(w, "tyre_damping_ns_m", 0., unsprung * 120.)
            })?,
            relief_mps: setting(w, "relief_mps", 0.01, 20.)?,
            compression_limit_n: setting(w, "compression_limit_n", 1., mass * 100.)?,
            rebound_limit_n: setting(w, "rebound_limit_n", 1., mass * 100.)?,
        })
    } else {
        None
    };
    let optional = |key, low, high, default| {
        config.get(key).map_or(Ok(default), |_| field(key, low, high))
    };
    let bar_limit = 0.5 * spring * track.powi(2);
    let front = field("anti_roll_nm_rad", 0., bar_limit)?;
    let right = optional("cg_right_m", -track / 2., track / 2., 0.)?;
    let forward = optional("cg_forward_m", -wheelbase / 2., wheelbase / 2., 0.)?;
    let lightest = mass * (0.5 - right.abs() / track) * (0.5 - forward.abs() / wheelbase);
    if lightest <= wheel.map_or(0., |w| w.unsprung_kg) {
        return Err("vehicle centre of gravity leaves a spring unloaded".into());
    }
    Ok(Tuning {
        wheel,
        mass_kg: mass,
        spring_n_m: [
            optional("front_spring_n_m", 2. * mass, 100. * mass, spring)?,
            spring,
        ],
        compression_ns_m: field("compression_ns_m", 0.05 * critical, 1.5 * critical)?,
        bump_damping_ns_m: field("bump_damping_ns_m", 0., 4. * critical)?,
        rebound_ns_m: field("rebound_ns_m", 0.05 * critical, 1.5 * critical)?,
        anti_roll_nm_rad: [
            front,
            optional("rear_anti_roll_nm_rad", 0., bar_limit, front)?,
        ],
        cg_right_m: right,
        cg_forward_m: forward,
        cg_height_m: field("cg_height_m", 0.01, track)?,
        roll_arm_m: field("roll_arm_m", 0., track)?,
        bump_m: field("bump_m", 0.01, track * 0.5)?,
        droop_m: field("droop_m", 0.01, track * 0.5)?,
        grip: field("grip", 0.05, 2.)?,
    })
}

impl Control {
    fn load(
        command: &Value,
        body: &mut genos_load::GltfScene,
        world: &mut World,
    ) -> Result<Vec<Self>, String> {
        let mut controls = Vec::new();
        for (name, key) in [
            ("steering", "steering_degrees"),
            ("speedometer", "speedometer_degrees"),
            ("hatch", "hatch_degrees"),
        ] {
            if command.get(key).is_none() {
                continue;
            }
            let Some((pivot, parts)) = Part::take_node(world, body, name) else {
                return Err(format!("vehicle {key} needs a body node named {name}"));
            };
            let motion = match name {
                "speedometer" => Motion::Speedometer(positive(command, "speedometer_mps")?),
                "hatch" => {
                    let open = command
                        .get("hatch_open")
                        .map_or(Some(false), Value::as_bool)
                        .ok_or("vehicle hatch_open must be a boolean")?;
                    Motion::hatch(if open { 1. } else { 0. })
                }
                _ => Motion::Steering,
            };
            controls.push(Control {
                parts,
                pivot,
                radians: positive(command, key)?.to_radians(),
                motion,
            });
        }
        Ok(controls)
    }

    fn place(&self, car: &RoadCar, world: &mut World) -> bool {
        let (axis, fraction) = match self.motion {
            Motion::Steering => (Vec3::Z, car.steering_lock()),
            Motion::Speedometer(full) => (Vec3::Z, (car.speed().abs() / full).min(1.)),
            Motion::Hatch { .. } => (Vec3::X, self.motion.opening().unwrap_or_default()),
        };
        let rotation = Mat4::from_axis_angle(axis, -fraction * self.radians);
        let pose = Mat4::from_cols(car.body()) * self.pivot * rotation;
        self.parts
            .iter()
            .all(|part| part.place(world, pose).is_some())
    }
}

pub(super) struct Preview {
    world_id: u64,
    exposure: Option<genos_editor_dock::ObjectExposure>,
    tuning: Value,
    spawn: RoadCar,
    car: RoadCar,
    parts: [Vec<Part>; 5],
    controls: Vec<Control>,
    poses: Vec<poses::Group>,
    linkages: Vec<Linkage>,
    shadows: [MovingOccluder; 7],
    driver: Vec3,
    engine: Vec3,
    throttle: f32,
    steer: f32,
    active: bool,
    replay: Option<replay::Replay>,
    cab: bool,
    last_ms: u64,
    drag: Option<[f32; 2]>,
    look: [f32; 2],
}

fn number(value: &Value) -> Option<f32> {
    value.as_f64().map(f32_from_f64).filter(|n| n.is_finite())
}

impl Preview {
    pub(super) fn parked(live: &mut LiveScene) -> Result<Option<Self>, String> {
        let Some((dir, checkpoint, setup)) = live.terrain_vehicle() else {
            return Ok(None);
        };
        let [x, y, z] = checkpoint.eye;
        let command = genos_json::parse(setup).map_err(|err| format!("terrain-vehicle: {err}"))?;
        let dir = dir.to_owned();
        let yaw = checkpoint.yaw;
        Self::load(&command, &dir, Vec3::new(x, y, z), yaw, live).map(Some)
    }

    pub(super) fn open(
        command: &Value,
        editor: &Editor,
        live: &mut LiveScene,
    ) -> Result<Self, String> {
        let (active, cab) = match command.get("view").map(Value::as_str) {
            Some(Some("cab")) => (true, true),
            Some(Some("parked")) => (false, false),
            None | Some(Some("chase")) => (true, false),
            _ => return Err("vehicle view must be chase, cab or parked".into()),
        };
        let replay = replay::parse(command, active)?;
        let mut car = if command.get("body").is_none() && command.get("wheel").is_none() {
            Self::parked(live)?.ok_or("no terrain-vehicle in this scene")?
        } else {
            let camera = editor.camera();
            live.prepare_terrain(camera.eye())?;
            Self::load(command, Path::new("."), camera.eye(), camera.yaw, live)?
        };
        car.active = active;
        car.cab = cab;
        if let Some(mut replay) = replay {
            if replay.ticks_per_frame == 0 {
                replay.advance(&mut car, live);
            }
            if !active {
                car.replay = Some(replay);
            }
        }
        Ok(car)
    }

    fn inspection(
        command: &Value,
    ) -> Result<(Option<genos_editor_dock::ObjectExposure>, Value), String> {
        let exposure = command
            .get("expose")
            .map(|spec| {
                genos_editor_dock::ObjectExposure::parse(
                    spec,
                    &[
                        "motion",
                        "wheels",
                        "suspension",
                        "collision",
                        "damage",
                        "tuning",
                        "poses",
                    ],
                )
            })
            .transpose()?;
        let tuning = Value::Object(
            [
                "wheelbase",
                "track",
                "radius",
                "steering",
                "suspension",
                "tyres",
                "surfaces",
                "drivetrain",
                "impact",
                "collision_width_m",
                "collision_clearance_m",
            ]
            .into_iter()
            .filter_map(|key| command.get(key).map(|v| (key.to_owned(), v.clone())))
            .collect(),
        );
        Ok((exposure, tuning))
    }

    fn load(
        command: &Value,
        dir: &Path,
        eye: Vec3,
        yaw: f32,
        live: &mut LiveScene,
    ) -> Result<Self, String> {
        let load = |field, live: &mut LiveScene| {
            let path = command
                .get(field)
                .and_then(Value::as_str)
                .ok_or_else(|| format!("missing vehicle {field} path"))?;
            live.selected_models().take(&dir.join(path))
                .map_err(|e| format!("vehicle {field} {path}: {e}"))
        };
        let driver = match command.get("driver").and_then(Value::as_array) {
            Some([x, y, z]) => number(x)
                .zip(number(y))
                .zip(number(z))
                .map(|((x, y), z)| Vec3::new(x, y, z)),
            _ => None,
        }
        .ok_or("vehicle driver must be [x,y,z]")?;
        let (mut car, track, wheelbase, radius) = configured_car(command, eye, yaw, &|p| live.terrain_height(p))?;
        let (exposure, tuning) = Self::inspection(command)?;
        let mut body = load("body", live)?;
        if let Some(mut impact) = command.get("impact").cloned() {
            if let Some((center, half)) = fit_guard(&mut body, &mut impact) {
                car.set_guard(center, half);
            }
            car.enable_impacts(&impact)?;
        }
        let wheel = load("wheel", live)?;
        let obstacles = live.terrain_obstacles().cloned();
        let world = live.terrain_world_mut().ok_or("vehicle requires terrain")?;
        let controls = Control::load(command, &mut body, world)?;
        let poses = poses::Group::load(command, dir, &mut body, world)?;
        let (chassis, linkages) = Linkage::load(world, &body)?;
        let tire = Part::load(world, &wheel);
        if chassis.is_empty() || tire.is_empty() {
            return Err("vehicle body and wheel must contain triangles".into());
        }
        let (center, half) = chassis_bounds(&chassis, command, track)?;
        car.set_body(center, half, obstacles);
        let shadows = vehicle_shadows(track, wheelbase, radius);
        let [fr, rl, rr] =
            std::array::from_fn(|_| tire.iter().map(|part| part.instance(world)).collect());
        let parts = [chassis, tire, fr, rl, rr];
        Ok(Self {
            controls,
            poses,
            linkages,
            shadows,
            exposure,
            tuning,
            spawn: car.clone(),
            car,
            parts,
            driver,
            engine: Vec3::new(0., 2. * radius, -0.45 * wheelbase),
            throttle: 0.,
            steer: 0.,
            active: false,
            replay: None,
            world_id: world.identity(),
            cab: false,
            last_ms: 0,
            drag: None,
            look: [0.; 2],
        })
    }

    pub(super) fn exposed(&self) -> Option<genos_editor_dock::ExposedObject> {
        Some(
            self.exposure
                .as_ref()?
                .snapshot("vehicle", |key| match key {
                    "suspension" => self.suspension().map_or(Value::Null, |ride| ride.json()),
                    "tuning" => self.tuning.clone(),
                    "poses" => {
                        genos_json::array(self.poses.iter().map(poses::Group::readout).collect())
                    }
                    _ => self.car.readout(key),
                }),
        )
    }

    pub(super) fn hatch_opening(&self) -> Option<f32> {
        self.controls
            .iter()
            .find_map(|control| control.motion.opening())
    }

    pub(super) fn parked_hull(&self) -> Option<Hull> {
        if self.active {
            None
        } else {
            self.car.hull()
        }
    }

    pub(super) fn suspension(&self) -> Option<genos_editor_dock::SuspensionReadout> {
        let ride = self.car.suspension()?;
        Some(genos_editor_dock::SuspensionReadout {
            steering_deg: self.car.inner_degrees(),
            roll_deg: ride.offset.z.to_degrees(),
            pitch_deg: ride.offset.y.to_degrees(),
            heave_m: ride.offset.x,
            lateral_mps2: ride.lateral,
            longitudinal_mps2: ride.longitudinal,
            travel_m: ride.travel,
            load_n: ride.loads,
        })
    }

    pub(super) fn driving_hit(&self) -> Option<bool> {
        self.active.then_some(self.car.blocked)
    }

    pub(super) fn foliage_steps(&self) -> impl Iterator<Item = (f32, &[genos_foliage::Contact])> {
        self.car.foliage_steps()
    }

    pub(super) fn active(&self) -> bool {
        self.active
    }

    pub(super) fn drive_sound(&self, live: &LiveScene) -> Option<Drive> {
        self.active.then(|| self.engine_sound(live))
    }

    fn engine_sound(&self, live: &LiveScene) -> Drive {
        let body = Mat4::from_cols(self.car.body());
        let engine = body.transform_point(self.engine);
        Drive {
            engine,
            forward: body.transform_vector(-Vec3::Z),
            speed_mps: self.car.speed(),
            throttle: if self.active { self.throttle } else { 0. },
            wind: live.terrain_wind_at(engine),
            cab: self.active && self.cab,
            rpm: None,
            phase: genos_audio::environment::EnginePhase::default(),
        }
    }

    pub(super) fn looking(&self) -> bool {
        self.drag.is_some()
    }

    fn turn_view(&mut self, pointer: &EditorInput, enabled: bool, look: [f32; 2]) {
        if enabled && pointer.buttons[1] {
            let at = [pointer.x, pointer.y];
            let last = self.drag.replace(at).unwrap_or(at);
            let [dx, dy] = pointer.motion.unwrap_or([at[0] - last[0], at[1] - last[1]]);
            self.look[0] += 0.005 * dx;
            self.look[1] = (self.look[1] - 0.005 * dy).clamp(-1., 0.6);
        } else if self.drag.take().is_some() {
            self.look = [0.; 2];
        }
        if enabled {
            self.look[0] += look[0];
            self.look[1] = (self.look[1] + look[1]).clamp(-1., 0.6);
        }
    }

    pub(super) fn in_cab(&self) -> bool {
        self.active && self.cab
    }

    fn camera(&self, live: &LiveScene, parked: &[Hull]) -> (Vec3, f32, f32) {
        let body = Mat4::from_cols(self.car.body());
        let body = if self.car.tumbling() && !self.in_cab() {
            let center = body.transform_point(Vec3::Y);
            Mat4::from_translation(center - Vec3::Y)
                * Mat4::from_axis_angle(Vec3::Y, -self.car.yaw())
        } else {
            body
        };
        let [turn, tilt] = self.look;
        let yaw = self.car.yaw() + turn;
        let (eye, direction) = if self.in_cab() {
            (
                body.transform_point(self.driver),
                body.transform_vector(Vec3::new(0., -0.244, -1.)),
            )
        } else {
            let (sin, cos) = turn.sin_cos();
            let mut eye =
                body.transform_point(Vec3::new(-7.35 * sin, 3.45 - 5. * tilt, 7.35 * cos));
            if let Some(ground) = live.terrain_height(eye) {
                eye.y = eye.y.max(ground + 1.0);
            }
            // Keep the chase eye on the vehicle side of walls, including
            // when the driver backs in or swings the view around a corner.
            let mut aim_height = 1.15;
            if let Some(index) = live.terrain_obstacles() {
                // At a rear wall the lens can be pulled all the way to
                // the pivot. Keep its view clear of the roof at that limit.
                let roof = self.car.roof_height().unwrap_or(1.85);
                let pivot = body.transform_point(Vec3::Y * (roof + 0.26));
                let lens = |at| Hull::new(Mat4::IDENTITY, at, Vec3::new(0.14, 0.14, 0.14));
                if let Some(hit) = index.sweep_with_hulls(lens(pivot), lens(eye), parked) {
                    eye = pivot.lerp(eye, hit.time);
                    aim_height += (roof - aim_height) * (1. - 2. * hit.time).max(0.);
                }
            }
            (
                eye,
                body.transform_point(Vec3::new(2.6 * sin, aim_height, -2.6 * cos)) - eye,
            )
        };
        let pitch = direction.y.atan2(direction.z.hypot(direction.x));
        (eye, yaw, if self.in_cab() { pitch + tilt } else { pitch })
    }

    fn place(&self, live: &mut LiveScene, shadow_depth: Option<usize>) -> bool {
        let Some(world) = live.terrain_world_mut() else {
            return false;
        };
        if world.identity() != self.world_id {
            return false;
        }
        let body = Mat4::from_cols(self.car.body());
        let wheels = self.car.wheels();
        let mut shadows = self.shadows;
        for (i, proxy) in shadows.iter_mut().enumerate() {
            proxy.pose = if i < 3 {
                (body * Mat4::from_cols(proxy.pose)).cols
            } else {
                wheels[i - 3]
            };
        }
        if let Some(depth) = shadow_depth {
            let Some(start) = world.moving_occluders.len().checked_sub(depth) else {
                return false;
            };
            world.moving_occluders[start..start + shadows.len()].copy_from_slice(&shadows);
        } else {
            world.moving_occluders.clear();
            world.moving_occluders.extend(shadows);
        }
        if !self.parts[0].iter().all(|part| part.place(world, body).is_some()) {
            return false;
        }
        for (i, wheel) in wheels.into_iter().enumerate() {
            let hub = Mat4::from_cols(wheel);
            for part in &self.parts[i + 1] {
                // Wheel spin is around local X. Only the outer parts flex.
                let extent = [1, 2].map(|k| part.bounds.center[k].abs() + part.bounds.half[k]);
                let pose = self.car.wheel_part(i, hub, extent[0].max(extent[1]));
                if part.place(world, pose).is_none() {
                    return false;
                }
            }
        }
        self.poses.iter().all(|group| group.place(body, world))
            && self
                .linkages
                .iter()
                .all(|link| link.place(&self.car, world))
            && self
                .controls
                .iter()
                .all(|control| control.place(&self.car, world))
    }

    fn drive(&mut self, live: &mut LiveScene, controls: &Controls<'_>) {
        let command = controls.drive_input(&mut self.steer);
        live.with_terrain_physics(|ground, trees| {
            self.car
                .step_driver(controls.seconds, Some(command), ground, trees);
        });
        self.update_throttle();
    }

    fn advance_drive(
        &mut self,
        live: &mut LiveScene,
        dt: f32,
        throttle: f32,
        steer: f32,
        brake: f32,
    ) {
        live.with_terrain_physics(|ground, trees| {
            self.car
                .step_with_trees(dt, throttle, steer, brake, ground, trees);
        });
        self.update_throttle();
    }

    fn update_throttle(&mut self) {
        let (throttle, brake) = self.car.pedal_pressure();
        self.throttle = if brake == 0. && self.car.speed() * throttle >= 0. {
            throttle.abs()
        } else {
            0.
        };
    }

    pub(super) fn update(
        &mut self,
        live: &mut LiveScene,
        editor: &mut Editor,
        pointer: &mut EditorInput,
        input: &InputSystem,
        focused: bool,
    ) -> bool {
        let dt = Duration::from_millis(pointer.now_ms.saturating_sub(self.last_ms).min(100))
            .as_secs_f32();
        self.last_ms = pointer.now_ms;
        let controls = Controls::sample(dt, focused.then_some(input), [0.; 2]);
        let press = |key| controls.pressed(key);
        let toggle = press(Key::key_h) && !pointer.ctrl && editor.viewport_keys();
        for control in &mut self.controls {
            control.motion.advance(toggle, dt);
        }
        for group in &mut self.poses {
            let enabled =
                (!self.active || group.while_driving) && !pointer.ctrl && editor.viewport_keys();
            group.advance(|key| enabled && press(key), pointer.shift, dt);
        }
        let toggle_drive = press(Key::key_v) || press(Key::gamepad_face_west);
        let leave = self.active && (press(Key::key_escape) || toggle_drive);
        if !self.active && (!toggle_drive || pointer.ctrl || !editor.viewport_keys()) {
            if let Some(mut replay) = self.replay.take() {
                if !replay.advance(self, live) {
                    self.car.stationary_contacts(dt);
                }
                self.replay = Some(replay);
                return self.place(live, None);
            }
            // The camera can stream a more detailed patch under a parked model.
            live.with_terrain_physics(|ground, trees| {
                self.car.step_with_trees(dt, 0., 0., 1., ground, trees);
            });
            live.sync_terrain_damage(dt);
            return self.place(live, None);
        }
        self.replay = None;
        self.active = !leave;
        self.turn_view(pointer, self.active && focused, controls.look);
        if leave {
            self.car.park();
        }
        if press(Key::key_c) || press(Key::gamepad_right_stick_press) {
            self.cab = !self.cab;
        }
        if press(Key::key_r) {
            self.car.reset_damage();
            self.car = self.spawn.clone();
        }
        if focused && !leave {
            self.drive(live, &controls);
        } else {
            self.steer = 0.;
            self.car.release_pedals();
            self.throttle = 0.;
            self.car.stationary_contacts(dt);
        }
        live.sync_terrain_damage(dt);
        if !self.place(live, None) {
            return false;
        }
        pointer.keys.clear();
        pointer.walk = [0.; 3];
        pointer.wheel = 0.;
        pointer.buttons = [false; 3];
        pointer.shift = false;
        pointer.ctrl = false;
        pointer.motion = None;
        let (eye, yaw, pitch) = self.camera(live, &[]);
        editor.look_from(eye, yaw, pitch);
        editor.show_drive(self.active.then_some((self.car.speed(), self.cab)));
        editor.show_condition(self.car.condition());
        editor.show_rear_condition(self.car.rear_condition());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Motion;

    #[test]
    fn driver_resumes_at_the_project_hatch_angle() {
        let mut hatch = Motion::hatch(0.75);
        assert!(matches!(hatch.opening(), Some(f) if (f - 0.75).abs() < 1e-6));
        hatch.advance(true, 0.1);
        assert!(matches!(hatch.opening(), Some(f) if f > 0.5 && f < 0.75));
        let mut open = Motion::hatch(1.);
        open.advance(true, 1.1);
        assert_eq!(open.opening(), Some(0.));
    }

    #[test]
    fn hatch_reverses_mid_swing_and_stops_at_both_limits() {
        let mut hatch = Motion::hatch(0.);
        hatch.advance(true, 0.55);
        assert_eq!(hatch.opening(), Some(0.5));
        hatch.advance(true, 0.1);
        assert!(matches!(hatch.opening(), Some(f) if f > 0. && f < 0.5));
        hatch.advance(false, 1.);
        assert_eq!(hatch.opening(), Some(0.));
        hatch.advance(true, 2.);
        assert_eq!(hatch.opening(), Some(1.));
    }
}
