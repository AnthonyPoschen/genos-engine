//! `genos-heat`: heat-haze debug binary.

use std::process::ExitCode;

use genos_render::{HeatSource, Renderer, World};
use genos_scene::{
    Camera, ExposureMode, Floor, HdrSettings, LightingPreset, LightingSettings, Scene, Vec3, Wall,
};
use genos_window::{Lifecycle, Window};

const USAGE: &str = "\
genos-heat: heat-haze debug binary

  --list                 print every scene and exit
  --scene NAME           scene to run (default vent)
  --frames N             draws (default 8)
  --screenshot           write <out>/heat/<scene>.png
  --out DIR              screenshot directory root (default ./genos-debug)
  -h, --help             this text
";

struct Options {
    list: bool,
    scene: String,
    frames: u32,
    screenshot: bool,
    out: String,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("genos-heat: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let Some(opts) = parse(std::env::args().skip(1))? else {
        print!("{USAGE}");
        return Ok(());
    };
    if opts.list {
        println!("vent  striped wall and one heat cone");
        println!("cold  striped wall and no source");
        println!("off   vent with heat disabled");
        println!("near  striped wall inside the cone");
        return Ok(());
    }
    let world = scene(&opts.scene)?;
    let camera = Camera::new(0.0, 0.0, 0.0);
    let mut window = Window::open_proof(160, 160)?;
    let frame = window.pump();
    let (renderer, permit) = Renderer::open(
        window.display,
        window.surface,
        frame.width,
        frame.height,
    )?;
    let mut life = Lifecycle::new(window, renderer, permit);
    let mut pixels = None;
    let frames = opts.frames.max(1);
    for index in 0..frames {
        let _ = life.window.pump();
        let read = opts.screenshot && index + 1 == frames;
        pixels = life.device.draw(&world, &camera, read)?;
    }
    let stats = life.device.heat_stats();
    println!(
        "heat.sources={} heat.dispatches={} scene={}",
        stats.sources, stats.dispatches, opts.scene
    );
    if opts.screenshot {
        let pixels = pixels.ok_or_else(|| "screenshot draw returned no picture".to_string())?;
        let path = std::path::PathBuf::from(&opts.out)
            .join("heat")
            .join(format!("{}.png", opts.scene));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        genos_debug::png::write_png(&path, life.device.width(), life.device.height(), &pixels)?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Options>, String> {
    let mut opts = Options {
        list: false,
        scene: "vent".into(),
        frames: 8,
        screenshot: false,
        out: "./genos-debug".into(),
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--list" => opts.list = true,
            "--screenshot" => opts.screenshot = true,
            "--scene" => opts.scene = args.next().ok_or("--scene needs a name")?,
            "--frames" => {
                opts.frames = args
                    .next()
                    .ok_or("--frames needs a count")?
                    .parse()
                    .map_err(|_| "--frames is not a count")?;
            }
            "--out" => opts.out = args.next().ok_or("--out needs a directory")?,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(Some(opts))
}

fn scene(name: &str) -> Result<World, String> {
    let mut world = World::from_scene({
        let wall_z = if name == "near" { -2.0 } else { -4.0 };
        let mut scene = Scene::from_lists(
            Floor {
                position: Vec3::new(0.0, 0.0, 0.0),
                half_x: 8.0,
                half_z: 8.0,
                color: [0.15, 0.15, 0.15],
            },
            stripes(wall_z, if name == "near" { 0.12 } else { 0.11 }),
            Vec::new(),
            Vec::new(),
        );
        scene.ceiling = None;
        scene.sky = None;
        scene.lighting = LightingSettings::preset(LightingPreset::Fallback);
        let mut hdr = HdrSettings::for_preset(LightingPreset::Low);
        hdr.exposure_mode = ExposureMode::Fixed;
        hdr.ev100 = -2.0;
        hdr.bloom = false;
        hdr.legacy_bytes = false;
        scene.hdr = hdr;
        scene
    });
    match name {
        "vent" | "near" => world.heat.push(vent()),
        "cold" => {}
        "off" => {
            world.heat.push(vent());
            world.scene.heat.enabled = false;
        }
        other => return Err(format!("unknown scene {other}")),
    }
    Ok(world)
}

fn stripes(z: f32, half_x: f32) -> Vec<Wall> {
    let mut walls = Vec::new();
    let mut x = -3.84;
    let mut bright = true;
    for _ in 0..33 {
        walls.push(Wall {
            position: Vec3::new(x, 0.0, z),
            half_x,
            half_z: 0.1,
            height: 4.0,
            base: 0.0,
            color: if bright {
                [0.95, 0.95, 0.92]
            } else {
                [0.04, 0.04, 0.05]
            },
            absorption: 0.0,
            reflectance: 0.8,
            color_mix: 1.0,
        });
        x += 0.24;
        bright = !bright;
    }
    walls
}

fn vent() -> HeatSource {
    HeatSource {
        origin: [0.0, 1.7, -1.6],
        direction: [0.0, 0.0, -1.0],
        radius: 0.45,
        length: 1.8,
        strength: 2.0,
    }
}
