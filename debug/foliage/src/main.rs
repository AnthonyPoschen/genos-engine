mod biome;
mod export;
mod field;
mod flight;
mod view;

use field::{Field, Trial};
use genos_foliage::grass::Stroke;
use genos_json::{encode, parse};
use genos_math::Vec3;
use genos_scene::EngineSettings;
use std::{path::PathBuf, process::ExitCode};

const HELP: &str = "genos-foliage-view   Step a tree and a painted field at 60 Hz.
  --export-plant ID       Export unit-height triangles as JSON. Optional --seed N
  --catalogue             Print species, model coverage and versioned recipes as JSON
  --biome ID              Measure instancing for 10,000 sites and exit (see --catalogue)
  --flight                Cross a 16 km grassland at nine heights. --steps sets
                          ticks per leg, --play draws every tick, --screenshot
                          saves each waypoint and metrics to <out>/foliage.
  --scene meadow|bare     Default meadow. Bare starts without paint.
  --view tree|grass|paint Select the opening checkpoint (default tree)
  --load-paint FILE       Replace the initial paint with a terrain grass file
  --rock-grade RISE/RUN   Probe a rock zone on a uniform grade (0 to 4).
                          Requires --load-paint FILE and --rock-zone JSON.
  --rock-zone JSON        Draft polygon and formation controls without plants.
                          --dump includes the baked rock sites.
  --stroke JSON           Apply a stroke. Repeat in paint order. Density 0 erases.
  --wind MPS              Signed X wind component (-100 to 100)
  --gust FRACTION         Wind modulation (0 to 1)
  --hit JOINT NS          Strike the middle of a segment along X. Repeat for damage.
  --sweep                 Roll a contact across the grass for the first 3 seconds
  --steps N               Ticks (default 90, continuous with --play)
  --replay                Check two identical fixed runs including every guide
  --dump                  Print patch offsets and tree segments, or blade statistics on export
  --play                  Interactive. Click ground to paint. R resets, V changes
                          checkpoint, P pauses, 1/2 switch scenes, H hides the panel.
  --mcp-port PORT         Serve the command catalogue during play (0 selects a free port)
  --screenshot            Save the last picture and metrics in <out>/foliage
  --guides                Draw guides and tree joints, colored by bend and damage
  --save-paint            Write terrain paint to <out>/foliage/grass.json
  --out DIR               Output root (default ./genos-debug)
  -h, --help              Print this help
Plain runs print metrics without opening a window.";

#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Fixed,
    Play,
    Replay,
}

#[derive(Default)]
enum Workload {
    #[default]
    Field,
    Flight,
    Catalogue,
    Export(usize),
    Biome(String),
}

#[derive(Default)]
struct Options {
    workload: Workload,
    seed: Option<u32>,
    scene: String,
    view: String,
    load: Option<PathBuf>,
    strokes: Vec<Stroke>,
    rock_grade: Option<f32>,
    rock_zone: Option<genos_json::Value>,
    hits: Vec<(usize, f32)>,
    wind: Option<String>,
    gust: Option<String>,
    steps: Option<u32>,
    sweep: bool,
    mode: Mode,
    port: Option<u16>,
    guides: bool,
    output: Output,
}

#[derive(Default)]
struct Output {
    dump: bool,
    screenshot: bool,
    save: bool,
    out: String,
}

impl Options {
    fn parse() -> Result<Option<Self>, String> {
        let mut options = Self {
            scene: "meadow".into(),
            view: "tree".into(),
            output: Output {
                out: "genos-debug".into(),
                ..Output::default()
            },
            ..Self::default()
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .ok_or_else(|| format!("missing value for {arg}"))
            };
            match arg.as_str() {
                "-h" | "--help" => return Ok(None),
                "--export-plant" | "--catalogue" | "--biome" | "--flight"
                    if !matches!(options.workload, Workload::Field) =>
                {
                    return Err(
                        "select only one of --export-plant, --catalogue, --biome or --flight"
                            .into(),
                    );
                }
                "--export-plant" => {
                    options.workload =
                        Workload::Export(value()?.parse().map_err(|_| "invalid recipe id")?);
                }
                "--seed" => options.seed = Some(value()?.parse().map_err(|_| "invalid seed")?),
                "--catalogue" => options.workload = Workload::Catalogue,
                "--biome" => options.workload = Workload::Biome(value()?),
                "--flight" => options.workload = Workload::Flight,
                "--scene" => options.scene = value()?,
                "--view" => options.view = value()?,
                "--load-paint" => options.load = Some(value()?.into()),
                "--rock-grade" => {
                    options.rock_grade = Some(value()?.parse().map_err(|_| "invalid grade")?);
                }
                "--rock-zone" => options.rock_zone = Some(parse(&value()?)?),
                "--stroke" => options.strokes.push(Stroke::from_json(&parse(&value()?)?)?),
                "--wind" => options.wind = Some(value()?),
                "--gust" => options.gust = Some(value()?),
                "--hit" => {
                    let index = value()?.parse().map_err(|_| "invalid joint")?;
                    let force: f32 = value()?.parse().map_err(|_| "invalid impulse")?;
                    if !force.is_finite() {
                        return Err("expected a finite impulse".into());
                    }
                    options.hits.push((index, force));
                }
                "--steps" => options.steps = Some(value()?.parse().map_err(|_| "invalid steps")?),
                "--sweep" => options.sweep = true,
                "--dump" => options.output.dump = true,
                "--play" | "--replay" if options.mode != Mode::Fixed => {
                    return Err("select one playback mode".into())
                }
                "--play" => options.mode = Mode::Play,
                "--replay" => options.mode = Mode::Replay,
                "--guides" => options.guides = true,
                "--mcp-port" => options.port = Some(value()?.parse().map_err(|_| "invalid port")?),
                "--screenshot" => options.output.screenshot = true,
                "--save-paint" => options.output.save = true,
                "--out" => options.output.out = value()?,
                _ => return Err(format!("unknown argument {arg}\n{HELP}")),
            }
        }
        if !matches!(options.scene.as_str(), "meadow" | "bare")
            || !matches!(options.view.as_str(), "tree" | "grass" | "paint")
        {
            return Err("unknown scene or checkpoint".into());
        }
        if options.port.is_some() && options.mode != Mode::Play {
            return Err("--replay runs headless and --mcp-port requires --play".into());
        }
        Ok(Some(options))
    }

    fn initial(&self) -> Result<Field, String> {
        let mut field = Field::new(&self.scene)?;
        if let Some(path) = &self.load {
            field.grass = field::read_paint(path)?;
        }
        for &stroke in &self.strokes {
            field.grass.apply(stroke, |_, _| Some(0.0))?;
        }
        for (key, value) in [("x", &self.wind), ("gust", &self.gust)] {
            if let Some(value) = value {
                field.wind.set_key(key, value)?;
            }
        }
        for &(i, force) in &self.hits {
            let bone = field.tree.segments().get(i).ok_or("joint out of range")?;
            let point = bone.start.lerp(bone.end, 0.5);
            field
                .tree
                .hit(point, Vec3::X * force)
                .ok_or("joint already detached")?;
        }
        field.sweep = self.sweep;
        Ok(field)
    }
}

fn rock_probe(options: &Options) -> Result<(), String> {
    use genos_foliage::grass::Grass;
    use genos_json::{float, int, object, Value};
    let grade = options
        .rock_grade
        .filter(|g| (0.0..=4.).contains(g))
        .ok_or("expected --rock-grade between 0 and 4")?;
    let path = options.load.as_ref().ok_or("expected --load-paint FILE")?;
    let mut zone = options
        .rock_zone
        .clone()
        .ok_or("expected --rock-zone JSON")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let field = Grass::terrain_from_json(&parse(&text)?, Vec3::ZERO, |_, _| None)?;
    let name = zone
        .get("template")
        .and_then(Value::as_str)
        .ok_or("expected rock template")?;
    let defaults = field
        .rock_formation(name)
        .ok_or("choose a rock formation")?;
    let count = field.plant_zone(&mut zone, None, 0., defaults.diameter, |_, z, _| {
        Some(z * grade)
    })?;
    if !options.output.dump {
        if let Value::Object(entries) = &mut zone {
            entries.retain(|(key, _)| key != "plants");
        }
    }
    println!(
        "{}",
        encode(&object([
            ("grade", float(grade.into())),
            (
                "sites",
                int(i64::try_from(count).map_err(|_| "too many sites")?)
            ),
            ("zone", zone),
        ]))
    );
    Ok(())
}

fn run() -> Result<(), String> {
    let Some(options) = Options::parse()? else {
        println!("{HELP}");
        return Ok(());
    };
    if options.seed.is_some() && !matches!(options.workload, Workload::Export(_)) {
        return Err("--seed requires --export-plant".into());
    }
    if options.rock_zone.is_some() || options.rock_grade.is_some() {
        if !matches!(options.workload, Workload::Field) {
            return Err("rock probes run independently of other workloads".into());
        }
        return rock_probe(&options);
    }
    match &options.workload {
        Workload::Export(id) => return export::plant(*id, options.seed, options.output.dump),
        Workload::Catalogue => {
            println!("{}", encode(&genos_debug::foliage::catalogue()));
            return Ok(());
        }
        Workload::Biome(id) => {
            println!("{}", encode(&biome::measure(id, 10_000)?));
            return Ok(());
        }
        Workload::Flight => return flight::run(&options),
        Workload::Field => {}
    }
    let mut trial = Trial::new(&options)?;
    if options.mode != Mode::Play {
        let mut other = (options.mode == Mode::Replay)
            .then(|| options.initial())
            .transpose()?;
        for _ in 0..options.steps.unwrap_or(90) {
            trial.tick();
            if let Some(replay) = &mut other {
                replay.tick();
                if replay.tree.segments() != trial.field.tree.segments()
                    || !replay
                        .grass
                        .batches()
                        .map(genos_foliage::strand::Batch::offsets)
                        .eq(trial
                            .field
                            .grass
                            .batches()
                            .map(genos_foliage::strand::Batch::offsets))
                {
                    return Err(format!("replay diverged at tick {}", trial.field.tick));
                }
            }
        }
    }
    if options.mode == Mode::Play || options.output.screenshot {
        view::show(&mut trial, &options)?;
    }
    if options.output.save {
        trial.save_paint()?;
    }
    println!("{}", encode(&trial.stats(options.output.dump)));
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("genos-foliage-view: {message}");
            ExitCode::FAILURE
        }
    }
}
