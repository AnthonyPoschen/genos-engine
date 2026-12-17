mod controls;
mod live;
mod picture;
mod sound;

use genos_math::{f32_from_f64, Vec3};
use genos_physics::{step, WidePos};
use genos_physics_debug::{scenes::add_boat, state_hash, DT};
use genos_scene::{water::WindSea, Camera, Scene, Sky};
use genos_scene_lib::{parse_path, repo_root, scenes_dir, Kind};
use std::process::ExitCode;

const MAX_THRUST: f32 = 10_000.0;

const USAGE: &str = "genos-water   Float a 2,000 kg hull with a loose crate
  --scene river|lake|ocean    Current, calm water or waves (default river)
  --wind MPS DEG FETCH        Ocean only. Replace authored waves with wind at 10 m
                              (0-40 m/s), heading from +X to +Z (0-360 degrees)
                              and distance over open water (1-1000000 m)
  --steps N                   Fixed 60 Hz ticks (default 360, continuous with --play)
  --cargo KG                  Crate mass 0 to 10000 (default 400, 0 removes it)
  --second Z                  Launch another hull 8 m ahead at Z, ±5 m
  --offset M                  Crate offset across the deck, ±0.75 (default 0.55)
  --thrust N                  Forward thrust at the stern, ±10000 (default 0)
  --turn N                    Side force at the stern, ±2000 (default 0)
  --view follow|open|deck|under|dive|bed|surface   Camera (default follow)
  --eye-height M              Height above local waves in surface view (-1.5 to 1.5, default 0)
  --play                      Drive W/S, steer A/D, Esc exits, F1 hides controls
                              1/2/3 river/lake/ocean, R reset, P pause, V view
                              Hear the motor, wake and water from the camera
  --crest-foam                Add foam along compressed ocean crests
  --river-motion              Enable river ripples, pier disturbance and hull waves
  --water-color R G B         Override linear RGB scattering (each 0 to 1)
  --clarity X                 Visibility multiplier (0.05 to 20, scene default)
  --no-water-reflections      Hide reflections of visible geometry
  --caustics off|image        Focus sunlight on submerged surfaces (default image)
  --no-wake                   Hide the visual wake for comparison
  --screenshot                Write the last frame and metrics to <out>/water without sound
  --audio-bank FILE           Project sound bank (default assets/audio.json if present)
  --out DIR                   Output root (default ./genos-debug)
  --game-check                Check ordinary game draws and buoyancy on all scenes (needs Vulkan)
  --thread-check              Pause frame consumption for 250 ms and compare with serial ticks
  --check                     Test flotation, loads, current, waves, steering and contact
  --replay                    Compare two headless runs tick by tick
  -h, --help                  Show this help
A plain run prints the last tick as JSON. Positive turn steers toward +Z.";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Fixed,
    Play,
    Replay,
}

#[derive(Clone, PartialEq)]
struct Options {
    scene: String,
    wind: Option<WindSea>,
    view: String,
    eye_height: f32,
    steps: Option<u32>,
    cargo: f32,
    offset: f32,
    thrust: f32,
    turn: f32,
    second: Option<f32>,
    mode: Mode,
    effects: Effects,
    water_color: Option<[f32; 3]>,
    clarity: Option<f32>,
    wake: bool,
    crest_foam: bool,
    screenshot: bool,
    out: String,
    audio_bank: Option<std::path::PathBuf>,
}

#[derive(Clone, Copy, PartialEq)]
struct Effects {
    river_motion: bool,
    reflections: bool,
    caustics: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            scene: "river".into(),
            wind: None,
            view: "follow".into(),
            eye_height: 0.0,
            steps: None,
            cargo: 400.0,
            offset: 0.55,
            thrust: 0.0,
            turn: 0.0,
            second: None,
            mode: Mode::Fixed,
            effects: Effects {
                river_motion: false,
                reflections: true,
                caustics: true,
            },
            water_color: None,
            clarity: None,
            wake: true,
            crest_foam: false,
            screenshot: false,
            audio_bank: None,
            out: "genos-debug".into(),
        }
    }
}

fn number(text: &str, min: f32, max: f32) -> Result<f32, String> {
    text.parse()
        .ok()
        .filter(|v| (min..=max).contains(v))
        .ok_or_else(|| format!("expected {min} to {max}, got {text}"))
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("missing value for {arg}"))
        };
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--scene" => options.scene = value()?,
            "--view" => options.view = value()?,
            "--eye-height" => options.eye_height = number(&value()?, -1.5, 1.5)?,
            "--wind" => {
                options.wind = Some(WindSea {
                    speed: number(&value()?, 0.0, 40.0)?,
                    heading_degrees: number(&value()?, 0.0, 360.0)?,
                    fetch: number(&value()?, 1.0, 1_000_000.0)?,
                });
            }
            "--steps" => options.steps = Some(value()?.parse().map_err(|_| "invalid step count")?),
            "--cargo" => options.cargo = number(&value()?, 0.0, 10_000.0)?,
            "--offset" => options.offset = number(&value()?, -0.75, 0.75)?,
            "--thrust" => options.thrust = number(&value()?, -MAX_THRUST, MAX_THRUST)?,
            "--turn" => options.turn = number(&value()?, -2000.0, 2000.0)?,
            "--audio-bank" => options.audio_bank = Some(value()?.into()),
            "--out" => options.out = value()?,
            "--crest-foam" => options.crest_foam = true,
            "--river-motion" => options.effects.river_motion = true,
            "--water-color" => {
                let mut channel = || number(&value()?, 0.0, 1.0);
                options.water_color = Some([channel()?, channel()?, channel()?]);
            }
            "--clarity" => options.clarity = Some(number(&value()?, 0.05, 20.0)?),
            "--no-water-reflections" => options.effects.reflections = false,
            "--caustics" => {
                options.effects.caustics = match value()?.as_str() {
                    "off" => false,
                    "image" => true,
                    _ => return Err("expected --caustics off or image".into()),
                }
            }
            "--no-wake" => options.wake = false,
            "--second" => options.second = Some(number(&value()?, -5.0, 5.0)?),
            "--play" | "--replay" if options.mode != Mode::Fixed => {
                return Err("choose one of --play or --replay".into());
            }
            "--play" => options.mode = Mode::Play,
            "--screenshot" => options.screenshot = true,
            "--replay" => options.mode = Mode::Replay,
            "--game-check" => return picture::game_check(),
            "--thread-check" => return live::check(),
            "--check" => return check(),
            _ => return Err(format!("unknown option {arg}\n{USAGE}")),
        }
    }
    if options.wind.is_some() && options.scene != "ocean" {
        return Err("--wind requires --scene ocean".into());
    }
    let mut trial = Trial::new(&options)?;
    if options.mode != Mode::Play {
        let mut replay = (options.mode == Mode::Replay).then(|| trial.camera.physics.clone());
        for tick in 0..options.steps.unwrap_or(360) {
            trial.tick(options.thrust, options.turn);
            if let Some(world) = &mut replay {
                drive(world, trial.hull, options.thrust, options.turn);
                if state_hash(world) != state_hash(&trial.camera.physics) {
                    return Err(format!("replay diverged at tick {tick}"));
                }
            }
        }
    }
    if options.screenshot || options.mode == Mode::Play {
        picture::show(&mut trial, &options)?;
    }
    println!("{}", trial.metrics()?);
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("genos-water: {message}");
            ExitCode::FAILURE
        }
    }
}

#[derive(Clone)]
struct Trial {
    scene: Scene,
    camera: Camera,
    views: Vec<genos_scene_lib::Checkpoint>,
    hull: usize,
    second: Option<usize>,
    ticks: u32,
    wind: Option<WindSea>,
}

impl Trial {
    fn new(options: &Options) -> Result<Self, String> {
        let path = match options.scene.as_str() {
            "river" => "water.scene",
            "lake" => "water-lake.scene",
            "ocean" => "water-ocean.scene",
            other => return Err(format!("unknown water scene {other}")),
        };
        let entry = parse_path(&scenes_dir().join(path))?;
        if options.view != "follow" && entry.checkpoint(&options.view).is_none() {
            return Err("unknown view".into());
        }
        // The physics hash includes the disabled camera capsule. Spawn it in
        // one place for all views. Set the visible camera after launch.
        let view = entry.checkpoint("open").ok_or("missing open view")?;
        let mut camera = Camera::new(view.eye[0], view.eye[2], view.yaw);
        camera.pitch = view.pitch;
        camera.position.y = view.eye[1];
        let Kind::Rhai { path } = entry.kind else {
            return Err("expected a scripted bridge".into());
        };
        let mut scene = genos_scene::load_path(&repo_root().join(path))?;
        scene.debug.set_key("out", &options.out)?;
        scene.sky = Some(Sky {
            color: [0.44, 0.68, 0.87],
        });
        scene.water = entry.water;
        if options.effects.river_motion && options.scene == "river" {
            scene
                .water
                .enable_river_motion(0, &[[0., 7., 0.85], [0., -7., 0.85]])?;
        }
        let mut look = scene.water.appearance(0).ok_or("missing water region")?;
        let wind = options.wind.filter(|_| options.scene == "ocean");
        if let Some(sea) = wind {
            let (level, depth, _) = scene.water.ocean_only().ok_or("expected an open ocean")?;
            scene.water = genos_scene::water::Water::new();
            scene.water.add_ocean(level, depth, sea.waves(depth)?)?;
        }
        if let Some(color) = options.water_color {
            look.color = color;
        }
        if let Some(clarity) = options.clarity {
            look.clarity = clarity;
        }
        scene.water.set_appearance(0, look)?;
        scene.floor.color = [0.30, 0.26, 0.17];
        for i in 0..scene.wall_len() {
            let wall = scene.wall_mut(i);
            wall.color = if wall.half_x > 10.0 {
                [0.21, 0.32, 0.14]
            } else if wall.half_x < 0.2 {
                [0.88, 0.57, 0.12]
            } else {
                [0.4, 0.43, 0.46]
            };
        }
        camera.attach_scene(&scene);
        camera.physics.remove(camera.view);
        let mut launch = |x: f32, z: f32, cargo, offset| {
            let water = scene
                .water
                .sample(WidePos::new(f64::from(x), 0.0, f64::from(z)), 0.0)
                .ok_or("missing water at launch")?;
            let center = Vec3::new(x, f32_from_f64(water.surface_y) + 0.25, z);
            add_boat(&mut camera.physics, center, cargo, offset)
        };
        let hull = launch(-7.0, 0.0, options.cargo, options.offset)?;
        let second = options
            .second
            .map(|z| launch(1.0, z, 0.0, 0.0))
            .transpose()?;
        let mut trial = Self {
            scene,
            camera,
            views: entry.checkpoints,
            hull,
            second,
            ticks: 0,
            wind,
        };
        trial.set_view(options);
        Ok(trial)
    }

    fn set_view(&mut self, options: &Options) -> Vec3 {
        let camera = &mut self.camera;
        if options.view == "follow" {
            let hull = &camera.physics.bodies[self.hull];
            let offset = [-5.0, 2.75, 5.8];
            camera.position = hull.position + Vec3::new(offset[0], offset[1], offset[2]);
            (camera.yaw, camera.pitch) = genos_scene_lib::look_yaw_pitch(offset, [0.0, 0.4, 0.0]);
            return hull.velocity;
        }
        if let Some(view) = self.views.iter().find(|p| p.name == options.view) {
            camera.position = Vec3::new(view.eye[0], view.eye[1], view.eye[2]);
            camera.yaw = view.yaw;
            camera.pitch = view.pitch;
            if options.view == "surface" {
                let [x, y, z] = view.eye.map(f64::from);
                let point = genos_physics::WidePos::new(x, y, z);
                if let Some(sample) = self.scene.water.sample(point, self.scene.water_seconds) {
                    camera.position.y = f32_from_f64(sample.surface_y) + options.eye_height;
                    return Vec3::Y * (sample.velocity.dot(sample.normal) / sample.normal.y);
                }
            }
        }
        Vec3::ZERO
    }

    fn tick(&mut self, thrust: f32, turn: f32) {
        drive(&mut self.camera.physics, self.hull, thrust, turn);
        self.scene.water_seconds = f32_from_f64(self.camera.physics.water_seconds);
        self.scene.water.sync_wakes(&self.camera.physics.water);
        self.ticks += 1;
    }

    fn metrics(&self) -> Result<String, String> {
        let world = &self.camera.physics;
        let body = &world.bodies[self.hull];
        let p = body.position;
        let v = body.velocity;
        let forward = body.orientation.rotate(Vec3::X);
        let side = body.orientation.rotate(Vec3::Z);
        let up = body.orientation.rotate(Vec3::Y);
        let load = world.water_load(self.hull).ok_or("missing water load")?;
        let column = self.scene.water.sample(
            WidePos::new(f64::from(p.x), f64::from(p.y), f64::from(p.z)),
            self.scene.water_seconds,
        );
        let sample = column.map_or_else(
            || "null".into(),
            |s| {
                format!(
                    r#"{{"surface_y":{},"depth":{},"immersion":{},"displacement_m":{},"foam":{},"wake_packets":{},"velocity":[{},{},{}]}}"#,
                    s.surface_y, s.depth, s.immersion,s.displacement,s.foam,world.water.wake_count(), s.velocity.x, s.velocity.y, s.velocity.z
                )
            },
        );
        let wind = self.wind.map_or_else(String::new, |sea| {
            let waves = self.scene.water.ocean_only().map_or(0, |(_, _, w)| w.len());
            format!(
                r#","wind":{{"mps":{},"heading_deg":{},"fetch_m":{},"waves":{waves}}}"#,
                sea.speed, sea.heading_degrees, sea.fetch
            )
        });
        let second = self.second.map_or_else(
            || "null".into(),
            |id| {
                let target = &world.bodies[id];
                let p = target.position;
                let v = target.velocity;
                format!(
                    r#"{{"position":[{},{},{}],"velocity":[{},{},{}]}}"#,
                    p.x, p.y, p.z, v.x, v.y, v.z
                )
            },
        );
        Ok(format!(
            r#"{{"ticks":{},"position":[{},{},{}],"velocity":[{},{},{}],"heel_deg":{},"pitch_deg":{},"displaced_m3":{},"buoyancy_n":{},"wet_columns":{},"contacts":{},"second":{second},"water":{}{wind},"hash":"{:016x}"}}"#,
            self.ticks,
            p.x,
            p.y,
            p.z,
            v.x,
            v.y,
            v.z,
            (-side.y).atan2(up.y).to_degrees(),
            forward.y.atan2(forward.x.hypot(forward.z)).to_degrees(),
            load.volume_m3,
            load.buoyancy_n,
            load.wet_columns,
            world.step_stats.contact_points,
            sample,
            state_hash(world)
        ))
    }
}

fn drive(world: &mut genos_physics::World, hull: usize, thrust: f32, turn: f32) {
    if world
        .water_load(hull)
        .is_some_and(|load| load.wet_columns > 0)
    {
        let body = &mut world.bodies[hull];
        let pose = body.orientation;
        body.apply_impulse(
            pose.rotate(Vec3::new(-1.8, -0.35, 0.0)),
            pose.rotate(Vec3::new(thrust, 0.0, -turn)) * DT,
        );
    }
    step(world, DT);
}

fn check() -> Result<(), String> {
    for (name, kg, thrust, turn, second) in [
        ("lake", 0.0, 0.0, 0.0, None),
        ("lake", 400.0, 0.0, 0.0, None),
        ("river", 400.0, 0.0, 0.0, None),
        ("ocean", 0.0, 0.0, 0.0, None),
        ("lake", 0.0, 3500.0, 120.0, None),
        ("lake", 0.0, 6500.0, 0.0, Some(0.6)),
    ] {
        let options = Options {
            scene: name.into(),
            cargo: kg,
            second,
            ..Options::default()
        };
        let mut trial = Trial::new(&options)?;
        let mut low = f32::MAX;
        let mut high = f32::MIN;
        for tick in 0..480 {
            trial.tick(thrust, turn);
            if tick >= 240 {
                let y = trial.camera.physics.bodies[trial.hull].position.y;
                low = low.min(y);
                high = high.max(y);
            }
        }
        let world = &trial.camera.physics;
        let body = &world.bodies[trial.hull];
        let load = world.water_load(trial.hull).ok_or("missing displacement")?;
        let p = body.position;
        let heel = body.orientation.rotate(Vec3::Y).z;
        let ok = match (name, trial.second) {
            ("river", _) => {
                p.x > 3.0 && body.velocity.x > 1.5 && world.step_stats.contact_points > 0
            }
            ("ocean", _) => high - low > 0.2 && high - low < 1.0,
            (_, Some(id)) => {
                let other = &world.bodies[id];
                other.position.x > 4.0 && (other.position.y - 3.25).abs() < 0.03
            }
            _ if thrust > 0.0 => p.x > -2.0 && p.z > 1.0,
            _ if kg > 0.0 => {
                (load.volume_m3 - 2.4).abs() < 0.03 && heel > 0.1 && high - low < 0.005
            }
            _ => (p.y - 3.25).abs() < 0.001 && high - low < 0.001,
        };
        println!(
            r#"{{"scene":"{name}","cargo_kg":{kg},"thrust_n":{thrust},"turn_n":{turn},"heave_m":{:.4},"pass":{ok},"state":{}}}"#,
            high - low,
            trial.metrics()?
        );
        if !ok {
            return Err(format!("{name} check failed"));
        }
    }
    Ok(())
}

#[test]
fn boat_trials() -> Result<(), String> {
    check()
}
