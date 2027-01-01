mod benchmark;
mod boat;
mod compare;
mod controls;
mod field;
mod output;
mod passage;
mod peaks;
mod spatial;
mod studio;
mod threads;
mod voice;

use std::process::ExitCode;
use std::time::Instant;

use genos_audio::{quantize_into, AcousticScene, Barrier, Listener, Propagation, Surface, Vec3};
use genos_json::{array, encode, float, object, string, Value};
use genos_load::{hex, sha256, Pcm};
use genos_scene::DebugSettings;

const RATE: u32 = 48_000;
const HELP: &str = "genos-audio-debug [--scene NAME] [--view NAME] [--out DIR]
  --scene NAME   echo (default) plays three bursts. river, lake and ocean run a six-second boat passage.
                 start, cold, drive, grove and boat run the field sounds through the game mixer.
                 spatial plays six stereo directions then six headphone cues. Answers are in spatial.json.
                 studio exercises the effects rack, signal routing and meters.
                 voice mixes two synthetic talkers without opening the microphone.
                 peaks checks batch rejection, stereo limiting and recovery with two simultaneous bursts.
                 revs plays the running engine alone at idle, light revs and climbing load.
  --view NAME    dip, open, deck, under, dive or aboard (default for boat, otherwise dip).
  --audio-bank FILE   Read project clips and loop speeds for a field scene (default assets/audio.json).
  --solo NAME    Isolate engine, cab, wind, trees, water, outboard or propeller in a field scene.
  --controls FILE Run one looping WAV through pitch, volume, bucket, master, listener filter and stop controls.
  --compare FILE Compare dry, echo, wall and water using the same 16-bit PCM WAV (up to 10 s).
  --threads      Measure 32 voices and a 120 ms frame stall on a paced fake device.
  --bench        Benchmark 32 voices in the echo scene and print timings without writing files.
  --out DIR      Write stereo WAV, waveform PNG and JSON under DIR/audio (default ./genos-debug/audio).
  -h, --help     Show this help.";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut scene = None;
    let mut solo = None;
    let mut bank = None;
    let mut compare = None;
    let mut controls = None;
    let mut bench = false;
    let mut threads = false;
    let mut view = None;
    let mut output = DebugSettings::default();
    output.set_key("out", "genos-debug")?;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--audio-bank" => bank = Some(args.next().ok_or("missing audio bank")?),
            "--solo" => solo = Some(args.next().ok_or("missing bucket")?),
            "--bench" => bench = true,
            "--controls" => controls = Some(args.next().ok_or("missing loop WAV")?),
            "--compare" => compare = Some(args.next().ok_or("missing input WAV")?),
            "--threads" => threads = true,
            "--view" => view = Some(args.next().ok_or("missing view")?),
            "--scene" => scene = Some(args.next().ok_or("missing scene")?),
            "--out" => output.set_key("out", &args.next().ok_or("missing output directory")?)?,
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            _ => return Err(format!("unknown argument {flag}\n{HELP}")),
        }
    }
    if let Some(name @ ("revs" | "start" | "cold" | "drive" | "grove" | "boat")) = scene.as_deref()
    {
        if controls.is_some()
            || threads
            || bench
            || compare.is_some()
            || (view.is_some() && name != "boat")
        {
            return Err(
                "field scenes take --audio-bank, --solo, --out and (for boat) --view".into(),
            );
        }
        return field_capture(
            &output.out,
            name,
            view.as_deref().unwrap_or("aboard"),
            solo.as_deref(),
            bank.as_deref(),
        );
    }
    if bank.is_some() {
        return Err("--audio-bank needs a field scene".into());
    }
    if solo.is_some() {
        return Err("--solo needs a field scene".into());
    }
    if let Some(path) = controls {
        if scene.is_some() || threads || bench || view.is_some() || compare.is_some() {
            return Err("--controls takes a loop WAV and optional --out directory".into());
        }
        let (samples, metrics) = controls::run(&path)?;
        return save(&output.out, "controls", &samples, metrics);
    }
    if let Some(path) = compare {
        if scene.is_some() || threads || bench || view.is_some() {
            return Err("--compare takes a WAV and optional --out directory".into());
        }
        let (samples, metrics) = compare::run(&path)?;
        return save(&output.out, "comparison", &samples, metrics);
    }
    let scene = scene.unwrap_or_else(|| "echo".into());
    if threads {
        if bench || scene != "echo" || view.is_some() {
            return Err("--threads runs a separate echo probe".into());
        }
        println!("{}", encode(&threads::run()?));
        return Ok(());
    }
    if bench {
        if scene != "echo" || view.is_some() {
            return Err("--bench uses the echo scene".into());
        }
        println!("{}", encode(&benchmark::run()?));
        return Ok(());
    }
    render_scene(&output, scene, view.as_deref())
}

fn render_scene(output: &DebugSettings, scene: String, view: Option<&str>) -> Result<(), String> {
    if matches!(
        scene.as_str(),
        "echo" | "peaks" | "spatial" | "studio" | "voice"
    ) && view.is_some()
    {
        return Err("--view needs a boat scene".into());
    }
    if scene == "spatial" {
        let (samples, metrics) = spatial::run()?;
        return save(&output.out, "spatial", &samples, metrics);
    }
    if scene == "studio" {
        let (samples, metrics) = studio::run()?;
        return save(&output.out, "studio", &samples, metrics);
    }
    if scene == "voice" {
        let (samples, metrics) = voice::run();
        return save(&output.out, "voice", &samples, metrics);
    }
    if scene == "peaks" {
        let (samples, metrics) = peaks::run()?;
        return save(&output.out, "peaks", &samples, metrics);
    }
    let (name, capture) = if scene == "echo" {
        (scene, echo()?)
    } else {
        let view = view.unwrap_or("dip");
        (format!("{scene}-{view}"), passage::capture(&scene, view)?)
    };
    let (samples, metrics) = capture.finish(&name);
    save(&output.out, &name, &samples, metrics)
}

fn field_capture(
    root: &str,
    name: &str,
    view: &str,
    solo: Option<&str>,
    bank: Option<&str>,
) -> Result<(), String> {
    let path = std::path::Path::new(bank.unwrap_or(genos_audio::environment::DEFAULT_BANK));
    let (samples, metrics) = field::render(name, view, solo, path)?;
    let mut file = if name == "boat" {
        format!("boat-{view}")
    } else {
        name.to_owned()
    };
    if let Some(bucket) = solo {
        file.push('-');
        file.push_str(bucket);
    }
    save(root, &file, &samples, metrics)
}

fn save(root: &str, name: &str, samples: &[i16], mut metrics: Value) -> Result<(), String> {
    output::save(root, name, samples, &metrics)?;
    if let Value::Object(fields) = &mut metrics {
        fields.retain(|(key, _)| key != "snapshots");
        fields.push(("report".into(), string(format!("{root}/audio/{name}.json"))));
    }
    println!("{}", encode(&metrics));
    Ok(())
}

struct Capture {
    samples: Vec<f32>,
    snapshots: Vec<Value>,
    trace_us: Vec<f64>,
    mix_us: Vec<f64>,
}

impl Capture {
    fn new(frames: usize) -> Self {
        Self {
            samples: vec![0.0; 2 * frames],
            snapshots: Vec::new(),
            trace_us: Vec::new(),
            mix_us: Vec::new(),
        }
    }

    fn finish(self, name: &str) -> (Vec<i16>, Value) {
        let mut samples = vec![0; self.samples.len()];
        quantize_into(&self.samples, &mut samples);
        let bytes: Vec<_> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let metrics = object([
            ("scene", string(name)),
            ("frames", output::number(samples.len() / 2)),
            (
                "frames_per_mix",
                output::number(samples.len() / 2 / self.mix_us.len()),
            ),
            (
                "first_frame",
                output::number(
                    samples
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .position(|pair| *pair != [0, 0])
                        .unwrap_or(samples.len() / 2),
                ),
            ),
            (
                "clipped",
                output::number(self.samples.iter().filter(|s| s.abs() > 32_767.0).count()),
            ),
            ("sha256", string(hex(&sha256(&bytes)))),
            ("trace_us", summary(self.trace_us)),
            ("mix_us", summary(self.mix_us)),
            ("snapshots", array(self.snapshots)),
        ]);
        (samples, metrics)
    }
}

fn summary(mut values: Vec<f64>) -> Value {
    values.sort_unstable_by(f64::total_cmp);
    let len = values.len();
    object([
        ("count", output::number(len)),
        ("median", float(values[len / 2])),
        ("p95", float(values[len * 95 / 100])),
        ("max", float(values[len - 1])),
    ])
}

fn elapsed(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1e6
}

fn echo_walls() -> [Surface; 3] {
    let side = |id, x: f32| Surface {
        id,
        barrier: Barrier {
            min: Vec3::new(x, -5.0, -10.0),
            max: Vec3::new(x + x.signum(), 5.0, 10.0),
            absorption: 2.0,
        },
        reflection: 0.85,
        reflection_hz: 8200.0,
        cutoff_hz: 900.0,
    };
    let screen = Surface {
        id: 3,
        barrier: Barrier {
            min: Vec3::new(0.5, -1.0, -2.0),
            max: Vec3::new(2.0, 1.0, -1.5),
            absorption: 2.0,
        },
        reflection: 0.0,
        reflection_hz: 0.0,
        cutoff_hz: 1700.0,
    };
    [side(1, -28.0), side(2, 17.0), screen]
}

fn echo() -> Result<Capture, String> {
    let walls = echo_walls();
    let scene = AcousticScene::new(&walls)?;
    let listener = Listener {
        position: Vec3::ZERO,
        facing: -Vec3::Z,
        velocity: Vec3::ZERO,
    };
    let source = Vec3::new(3.0, 0.0, -4.0);
    let mut clip = Pcm {
        sample_rate: RATE,
        channels: 1,
        samples: vec![0; 28_800],
    };
    let mut seed = 417_u32;
    for (s, decay) in clip.samples.iter_mut().zip((1..=576).rev()) {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = i16::from_le_bytes([seed.to_le_bytes()[2], seed.to_le_bytes()[3]]);
        *s = i16::try_from(i32::from(noise) * decay / 576).map_err(|e| e.to_string())?;
    }
    let mut capture = Capture::new(clip.samples.len() * 3);
    let mut voice = None;
    for buffer in capture.samples.as_chunks_mut::<960>().0 {
        let start = Instant::now();
        let paths = scene.trace(source, &listener)?;
        capture.trace_us.push(elapsed(start));
        if voice.is_none() {
            capture.snapshots.push(output::snapshot(&paths));
        }
        let start = Instant::now();
        let state = voice.get_or_insert_with(|| Propagation::new(&paths));
        state.update(&paths);
        state.mix_into(buffer, &clip, true, 8.0, RATE);
        capture.mix_us.push(elapsed(start));
    }
    Ok(capture)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_echo_replay_has_five_arrivals_per_burst() -> Result<(), String> {
        let (samples, metrics) = echo()?.finish("echo");
        let mut last = None;
        let mut hits = Vec::new();
        for (i, pair) in samples.as_chunks::<2>().0.iter().enumerate() {
            if *pair != [0, 0] {
                if last.is_none_or(|j| i > j + 100) {
                    hits.push(i);
                }
                last = Some(i);
            }
        }
        assert_eq!(hits.len(), 15);
        assert_eq!(hits[..5], [700, 4374, 8276, 12188, 13027]);
        assert_eq!(
            metrics.get("sha256").and_then(Value::as_str),
            Some("2e53386d3a6936853f911091c0665e5ae23a52b8d847e9abaab65930558315b4")
        );
        Ok(())
    }
}
