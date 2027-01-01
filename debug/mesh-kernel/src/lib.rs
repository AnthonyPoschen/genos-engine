//! The mesh kernel's scale benchmark: a sculpt master at millions of faces.
//!
//! It drives one native document through the `Documents` store, as an agent
//! does over MCP: load a master, add a sculpt level, run seeded brush
//! strokes, undo some of them, and save. Then it selects on the sculpt level.
//! Last it opens the master again with a live mirror on, adds the sculpt
//! level under the mirror, and runs and undoes mirrored strokes. Each phase
//! reports its wall time and its peak resident memory (`VmHWM`, reset between phases through
//! `/proc/self/clear_refs`). It writes `metrics.json` under
//! `./genos-debug/mesh-scale/` unless `--out` names another directory. It does
//! not open a window.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use genos_json::{array, bool as json_bool, encode, float, int, object, string, Value};
use genos_meshkernel::document::{starting_mesh, Documents};
use genos_meshkernel::Mesh;

/// Arguments for `genos-mesh-scale`.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// The master to load. `None` starts from a primitive sphere.
    pub master: Option<PathBuf>,
    /// Catmull-Clark levels (`subdivide`) on the master before the sculpt
    /// level, so a light master is as dense as a sculpt master.
    pub subdivide: usize,
    /// Subdivision levels for `multires_add`.
    pub levels: usize,
    /// Add a sphere beside the master so the sculpt level has at least this
    /// many faces. 0 adds nothing.
    pub target_faces: usize,
    /// The `max_faces` setting for the document.
    pub max_faces: usize,
    pub strokes: usize,
    pub undo: usize,
    pub radius: f64,
    /// Stroke kinds, used in turn.
    pub kinds: Vec<String>,
    pub seed: u64,
    /// `select` commands on the sculpt level. 0 skips the select phase.
    pub selects: usize,
    /// Brush strokes under a live mirror on x. 0 skips the mirror phases.
    pub mirror_strokes: usize,
    /// Mirrored strokes to undo afterwards.
    pub mirror_undo: usize,
    /// Directory for `metrics.json` and the saved file. `None` is
    /// `./genos-debug/mesh-scale`.
    pub out: Option<PathBuf>,
    /// Keep the saved `.gmesh` and its history file.
    pub keep: bool,
    /// Exit 1 when a limit below is broken.
    pub gate: bool,
    pub gate_stroke_s: f64,
    pub gate_peak_gb: f64,
    pub help: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            master: None,
            subdivide: 0,
            levels: 2,
            target_faces: 0,
            max_faces: genos_meshkernel::settings::DEFAULT_MAX_FACES,
            strokes: 200,
            undo: 50,
            radius: 0.03,
            kinds: ["draw", "inflate", "smooth", "clay", "flatten", "crease"].map(str::to_owned).to_vec(),
            seed: 1,
            selects: 20,
            mirror_strokes: 200,
            mirror_undo: 50,
            out: None,
            keep: false,
            gate: false,
            gate_stroke_s: 0.5,
            gate_peak_gb: 8.0,
            help: false,
        }
    }
}

/// Usage text. `--help` prints this and exits 0.
pub const USAGE: &str = "\
genos-mesh-scale: the mesh kernel's scale benchmark (headless)

Loads a master, adds a sculpt level, runs seeded brush strokes through the
document store, undoes some, saves, and selects on the sculpt level. Then it
opens the master again, turns on a live mirror on x, adds the sculpt level
under it, runs and undoes mirrored strokes, and prints the time and the peak
memory (VmHWM) of each phase.

  --master PATH        load a .gmesh, mesh document .json, native primitive
                       .primitive.json, or project (default: a sphere)
  --subdivide N        subdivide the master N levels (Catmull-Clark) before
                       the sculpt level (default 0)
  --levels N          multires_add levels (default 2)
  --target-faces N     add a sphere beside the master so the sculpt level
                       has at least N faces (default 0: add nothing)
  --max-faces N        the document's max_faces setting (default 10000000)
  --strokes N          brush strokes to run (default 200)
  --undo N             strokes to undo afterwards (default 50)
  --radius R           brush radius (default 0.03)
  --kinds A,B,...      stroke kinds in turn (default
                       draw,inflate,smooth,clay,flatten,crease)
  --seed N             stroke seed (default 1)
  --selects N          select commands on the sculpt level (default 20;
                       0 skips the select phase)
  --mirror-strokes N   strokes under a live mirror on x (default 200;
                       0 skips the mirror phases)
  --mirror-undo N      mirrored strokes to undo afterwards (default 50)
  --out DIR            write metrics.json and the saved file here
                       (default ./genos-debug/mesh-scale)
  --keep               keep the saved .gmesh and its history file
  --gate               exit 1 when a limit is broken: a stroke over
                       --gate-stroke-s (default 0.5), a phase peak over
                       --gate-peak-gb (default 8), or an undo that is not
                       exact (plain or mirrored strokes)
  -h, --help           this text

The 5 million face check: --master assets/test/meshes/test_mannequin.json
--subdivide 1 --levels 2 --target-faces 5000000. Run it under a memory cap,
for example
systemd-run --user --wait -q -p MemoryMax=16G --working-directory=\"$PWD\" -- ...
";

fn value_of(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{flag} needs a value"))
}

fn number<T: std::str::FromStr>(text: &str, flag: &str) -> Result<T, String> {
    text.parse().map_err(|_| format!("{flag} does not take {text}"))
}

/// Parse `args`, the process arguments after the program name.
///
/// # Errors
/// An unknown flag, a missing value, or a value that does not read.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--master" => options.master = Some(PathBuf::from(value_of(&mut args, &flag)?)),
            "--subdivide" => options.subdivide = number(&value_of(&mut args, &flag)?, &flag)?,
            "--levels" => options.levels = number(&value_of(&mut args, &flag)?, &flag)?,
            "--target-faces" => options.target_faces = number(&value_of(&mut args, &flag)?, &flag)?,
            "--max-faces" => options.max_faces = number(&value_of(&mut args, &flag)?, &flag)?,
            "--strokes" => options.strokes = number(&value_of(&mut args, &flag)?, &flag)?,
            "--undo" => options.undo = number(&value_of(&mut args, &flag)?, &flag)?,
            "--radius" => options.radius = number(&value_of(&mut args, &flag)?, &flag)?,
            "--kinds" => options.kinds = value_of(&mut args, &flag)?.split(',').map(str::to_owned).collect(),
            "--seed" => options.seed = number(&value_of(&mut args, &flag)?, &flag)?,
            "--selects" => options.selects = number(&value_of(&mut args, &flag)?, &flag)?,
            "--mirror-strokes" => options.mirror_strokes = number(&value_of(&mut args, &flag)?, &flag)?,
            "--mirror-undo" => options.mirror_undo = number(&value_of(&mut args, &flag)?, &flag)?,
            "--out" => options.out = Some(PathBuf::from(value_of(&mut args, &flag)?)),
            "--keep" => options.keep = true,
            "--gate" => options.gate = true,
            "--gate-stroke-s" => options.gate_stroke_s = number(&value_of(&mut args, &flag)?, &flag)?,
            "--gate-peak-gb" => options.gate_peak_gb = number(&value_of(&mut args, &flag)?, &flag)?,
            "-h" | "--help" => options.help = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if options.kinds.iter().any(String::is_empty) {
        return Err("--kinds is a comma list of brush kinds".into());
    }
    Ok(options)
}

/// One phase: wall time and the peak resident memory during it.
#[derive(Clone, Debug, PartialEq)]
pub struct Phase {
    pub name: String,
    pub seconds: f64,
    /// `VmHWM` at the end of the phase, after a reset at its start.
    pub peak_bytes: u64,
    /// `VmRSS` at the end of the phase.
    pub rss_bytes: u64,
}

/// What a run measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub phases: Vec<Phase>,
    pub low_faces: usize,
    pub high_faces: usize,
    pub high_vertices: usize,
    /// Seconds per stroke, in order.
    pub strokes: Vec<f64>,
    /// Vertices each stroke moved, summed over its dabs (the reply's `touched`).
    pub touched: Vec<u64>,
    /// CPU seconds per stroke on the running thread (`/proc/thread-self/schedstat`):
    /// the work on that thread (not a large dab's helper threads), without the
    /// time other processes held the core.
    pub stroke_cpu: Vec<f64>,
    /// Seconds per undo step, in order.
    pub undos: Vec<f64>,
    /// The vertex positions after undoing matched, bit for bit, the ones
    /// after the stroke the undos went back to.
    pub undo_exact: bool,
    pub saved_bytes: u64,
    pub history_bytes: u64,
    /// Seconds per `select` on the sculpt level, in order.
    pub selects: Vec<f64>,
    /// Faces of the sculpt level added under the live mirror.
    pub mirror_faces: usize,
    /// How `multires_add` kept the live mirror: `snapped` (the ids stay) or
    /// `rebuilt` (the derived half was made again).
    pub mirror_level: String,
    /// Mirrored strokes that moved a vertex across the plane, so they
    /// rebuilt the derived half and kept the whole document.
    pub mirror_rebuilt: usize,
    /// Seconds per stroke under the live mirror, in order.
    pub mirror_strokes: Vec<f64>,
    /// Vertices each mirrored stroke moved (the reply's `touched`).
    pub mirror_touched: Vec<u64>,
    /// Seconds per undo of a mirrored stroke.
    pub mirror_undos: Vec<f64>,
    /// The mirrored undos gave back the vertices bit for bit.
    pub mirror_undo_exact: bool,
    pub out: PathBuf,
}

fn gb(bytes: u64) -> f64 {
    // Exact below 2^53 bytes; memory sizes stay far under that.
    f64::from(u32::try_from(bytes >> 20).unwrap_or(u32::MAX)) / 1024.0
}

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

fn stats(samples: &[f64]) -> (f64, f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mean = sorted.iter().sum::<f64>() / count(sorted.len());
    let at = (sorted.len() * 95).div_ceil(100).saturating_sub(1);
    (mean, sorted[at], sorted[sorted.len() - 1])
}

impl Report {
    /// The phase's peak, in GiB.
    #[must_use]
    pub fn peak_gb(&self) -> f64 {
        self.phases.iter().map(|p| gb(p.peak_bytes)).fold(0.0, f64::max)
    }

    /// The limits `--gate` checks that this run broke.
    #[must_use]
    pub fn failures(&self, options: &Options) -> Vec<String> {
        let mut out = Vec::new();
        for (what, list) in [("stroke", &self.strokes), ("mirrored stroke", &self.mirror_strokes)] {
            let (_, _, slowest) = stats(list);
            if slowest > options.gate_stroke_s {
                out.push(format!("slowest {what} {slowest:.3} s is over {} s", options.gate_stroke_s));
            }
        }
        for phase in &self.phases {
            if gb(phase.peak_bytes) > options.gate_peak_gb {
                out.push(format!("{} peaked at {:.2} GiB, over {} GiB", phase.name, gb(phase.peak_bytes), options.gate_peak_gb));
            }
        }
        if !self.undo_exact {
            out.push("undo did not give back the earlier vertices bit for bit".into());
        }
        if options.mirror_strokes > 0 && !self.mirror_undo_exact {
            out.push("undo of the mirrored strokes did not give back the earlier vertices bit for bit".into());
        }
        out
    }

    /// The report as JSON.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let big = |n: u64| int(i64::try_from(n).unwrap_or(i64::MAX));
        let size = |n: usize| int(i64::try_from(n).unwrap_or(i64::MAX));
        let (mean, p95, max) = stats(&self.strokes);
        let (undo_mean, _, undo_max) = stats(&self.undos);
        object([
            ("low_faces", size(self.low_faces)),
            ("high_faces", size(self.high_faces)),
            ("high_vertices", size(self.high_vertices)),
            (
                "phases",
                array(
                    self.phases
                        .iter()
                        .map(|p| {
                            object([
                                ("name", string(p.name.as_str())),
                                ("seconds", float(p.seconds)),
                                ("peak_bytes", big(p.peak_bytes)),
                                ("rss_bytes", big(p.rss_bytes)),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("peak_gb", float(self.peak_gb())),
            ("stroke_count", size(self.strokes.len())),
            ("stroke_mean_s", float(mean)),
            ("stroke_p95_s", float(p95)),
            ("stroke_max_s", float(max)),
            ("stroke_seconds", array(self.strokes.iter().map(|s| float(*s)).collect())),
            ("stroke_touched", array(self.touched.iter().map(|n| big(*n)).collect())),
            ("stroke_cpu_max_s", float(stats(&self.stroke_cpu).2)),
            ("stroke_cpu_seconds", array(self.stroke_cpu.iter().map(|s| float(*s)).collect())),
            ("undo_count", size(self.undos.len())),
            ("undo_mean_s", float(undo_mean)),
            ("undo_max_s", float(undo_max)),
            ("undo_exact", json_bool(self.undo_exact)),
            ("saved_bytes", big(self.saved_bytes)),
            ("history_bytes", big(self.history_bytes)),
            ("select_count", size(self.selects.len())),
            ("select_mean_s", float(stats(&self.selects).0)),
            ("select_max_s", float(stats(&self.selects).2)),
            ("mirror_faces", size(self.mirror_faces)),
            ("mirror_level", string(self.mirror_level.as_str())),
            ("mirror_rebuilt", size(self.mirror_rebuilt)),
            ("mirror_stroke_count", size(self.mirror_strokes.len())),
            ("mirror_stroke_mean_s", float(stats(&self.mirror_strokes).0)),
            ("mirror_stroke_p95_s", float(stats(&self.mirror_strokes).1)),
            ("mirror_stroke_max_s", float(stats(&self.mirror_strokes).2)),
            ("mirror_stroke_seconds", array(self.mirror_strokes.iter().map(|s| float(*s)).collect())),
            ("mirror_stroke_touched", array(self.mirror_touched.iter().map(|n| big(*n)).collect())),
            ("mirror_undo_count", size(self.mirror_undos.len())),
            ("mirror_undo_mean_s", float(stats(&self.mirror_undos).0)),
            ("mirror_undo_max_s", float(stats(&self.mirror_undos).2)),
            ("mirror_undo_exact", json_bool(self.mirror_undo_exact)),
        ])
    }

    /// A few lines for a person.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut text = String::new();
        let _ = writeln!(text, "faces: low {}, sculpt level {} ({} vertices)", self.low_faces, self.high_faces, self.high_vertices);
        for p in &self.phases {
            let _ = writeln!(text, "{:<12} {:>8.2} s  peak {:>6.2} GiB  rss {:>6.2} GiB", p.name, p.seconds, gb(p.peak_bytes), gb(p.rss_bytes));
        }
        let (mean, p95, max) = stats(&self.strokes);
        let _ = writeln!(text, "strokes: {} (mean {mean:.3} s, p95 {p95:.3} s, max {max:.3} s)", self.strokes.len());
        let (cpu_mean, cpu_p95, cpu_max) = stats(&self.stroke_cpu);
        let _ = writeln!(text, "stroke cpu: mean {cpu_mean:.3} s, p95 {cpu_p95:.3} s, max {cpu_max:.3} s");
        let (undo_mean, _, undo_max) = stats(&self.undos);
        let _ = writeln!(text, "undos: {} (mean {undo_mean:.3} s, max {undo_max:.3} s), exact: {}", self.undos.len(), self.undo_exact);
        let _ = writeln!(text, "saved: {} bytes, history {} bytes", self.saved_bytes, self.history_bytes);
        let (select_mean, _, select_max) = stats(&self.selects);
        let _ = writeln!(text, "selects: {} (mean {select_mean:.3} s, max {select_max:.3} s)", self.selects.len());
        let (mean, p95, max) = stats(&self.mirror_strokes);
        let _ = writeln!(
            text,
            "mirrored strokes: {} on {} faces, level {} (mean {mean:.3} s, p95 {p95:.3} s, max {max:.3} s), {} rebuilt the derived half",
            self.mirror_strokes.len(),
            self.mirror_faces,
            self.mirror_level,
            self.mirror_rebuilt
        );
        let (undo_mean, _, undo_max) = stats(&self.mirror_undos);
        let _ = writeln!(text, "mirrored undos: {} (mean {undo_mean:.3} s, max {undo_max:.3} s), exact: {}", self.mirror_undos.len(), self.mirror_undo_exact);
        let _ = writeln!(text, "peak: {:.2} GiB", self.peak_gb());
        let _ = writeln!(text, "metrics: {}", self.out.join("metrics.json").display());
        text
    }
}

/// A `/proc/self/status` field in bytes (the file gives kB). 0 off Linux.
fn status_bytes(field: &str) -> u64 {
    let Ok(text) = std::fs::read_to_string("/proc/self/status") else {
        return 0;
    };
    text.lines()
        .find_map(|l| l.strip_prefix(field))
        .and_then(|rest| rest.trim().trim_end_matches("kB").trim().parse::<u64>().ok())
        .map_or(0, |kb| kb * 1024)
}

/// Seconds this thread has run on a CPU. 0 off Linux.
fn thread_cpu() -> f64 {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|t| t.split_whitespace().next().and_then(|n| n.parse::<u64>().ok()))
        .map_or(0.0, |ns| std::time::Duration::from_nanos(ns).as_secs_f64())
}

/// Reset `VmHWM` to the current resident size.
fn reset_peak() {
    let _ = std::fs::write("/proc/self/clear_refs", "5");
}

fn phase<T>(report: &mut Report, name: &str, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    reset_peak();
    let start = Instant::now();
    let value = work().map_err(|e| format!("{name}: {e}"))?;
    let done = Phase {
        name: name.to_owned(),
        seconds: start.elapsed().as_secs_f64(),
        peak_bytes: status_bytes("VmHWM:"),
        rss_bytes: status_bytes("VmRSS:"),
    };
    // Progress on stderr, so a run the memory cap kills still says how far it got.
    eprintln!("{:<12} {:>8.2} s  peak {:>6.2} GiB", done.name, done.seconds, gb(done.peak_bytes));
    report.phases.push(done);
    Ok(value)
}

/// `splitmix64`: the stroke seed's next whole number.
fn next_u64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// The stroke seed's next number, 0 to 1.
fn next(state: &mut u64) -> f64 {
    f64::from(u32::try_from(next_u64(state) >> 40).unwrap_or(0)) / f64::from(1_u32 << 24)
}

fn exec(docs: &mut Documents, command: &Value) -> Result<Value, String> {
    docs.execute(NAME, "genos-mesh-scale", command, None)
}

fn command(text: &str) -> Result<Value, String> {
    genos_json::parse(text)
}

const NAME: &str = "scale";

/// A fingerprint of every vertex id and position, bit for bit.
fn fingerprint(docs: &Documents) -> u64 {
    let Ok(mesh) = docs.value(NAME) else { return 0 };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |n: u64| {
        h ^= n;
        h = h.wrapping_mul(0x0100_0000_01b3);
    };
    for (id, p) in &mesh.model.vertices {
        mix(*id);
        for c in p {
            mix(c.to_bits());
        }
    }
    h
}

/// The corners a sphere of `segments` around and `rings` from pole to pole has.
fn sphere_corners(segments: usize, rings: usize) -> usize {
    segments * 6 + segments * rings.saturating_sub(2) * 4
}

/// Add a sphere behind the mesh, with enough corners that `levels` of
/// subdivision make at least `target` faces.
fn grow(docs: &mut Documents, options: &Options) -> Result<(), String> {
    let mesh = docs.value(NAME)?;
    let corners: usize = mesh.model.faces.values().map(Vec::len).sum();
    let per = 4_usize.pow(u32::try_from(options.levels.saturating_sub(1)).unwrap_or(0));
    let want = options.target_faces.div_ceil(per.max(1));
    if want <= corners {
        return Ok(());
    }
    // Square quads: twice as many segments as rings. A sphere of 256
    // segments and a thousand rings had edges a quarter as long one way as
    // the other.
    let mut rings = 3;
    while sphere_corners(rings * 2, rings) < want - corners {
        rings += 1;
    }
    let segments = (rings * 2).max(256);
    // An even count puts a ring on the equator, which lies on the mirror plane.
    rings += rings % 2;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in mesh.model.vertices.values() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let radius = 0.3;
    // On the plane x = 0, behind the mesh, so a live mirror on x keeps it
    // whole. The poles point along x: with a pole on the plane, a sphere of
    // many rings put pole-fan vertices closer than the weld distance to each
    // other there, and the mirror's rebuild joined three faces on one edge.
    let at = [0.0, f64::midpoint(lo[1], hi[1]), hi[2] + radius * 1.5];
    let add = format!(
        r#"[{{"command":"add_primitive","primitive":{{"kind":"uv_sphere","radius":{radius},"segments":{segments},"rings":{rings}}},"rotate":[0,0,90],"at":[{},{},{}]}},{{"command":"select","by":"none"}}]"#,
        at[0], at[1], at[2]
    );
    exec(docs, &command(&add)?)?;
    Ok(())
}

/// The seeded brush strokes: each starts at a vertex of the master (the low
/// mesh's ids live on in the sculpt level) and runs four radii along a
/// seeded direction. Dabs snap to the surface.
fn stroke_command(docs: &Documents, ids: &[u64], options: &Options, at: usize, state: &mut u64) -> Result<Value, String> {
    let mesh = docs.value(NAME)?;
    let len = u64::try_from(ids.len()).unwrap_or(1).max(1);
    let id = ids[usize::try_from(next_u64(state) % len).unwrap_or(0)];
    let p = mesh.model.vertices.get(&id).copied().ok_or_else(|| format!("vertex {id} is gone"))?;
    let d = [next(state) - 0.5, next(state) - 0.5, next(state) - 0.5];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9);
    let reach = options.radius * 4.0 / len;
    let end = [p[0] + d[0] * reach, p[1] + d[1] * reach, p[2] + d[2] * reach];
    let mid = [f64::midpoint(p[0], end[0]), f64::midpoint(p[1], end[1]), f64::midpoint(p[2], end[2])];
    let kind = &options.kinds[at % options.kinds.len()];
    let strength = match kind.as_str() {
        "smooth" | "relax" | "taubin" => 0.5,
        "grab" => 1.0,
        _ => options.radius * 0.05,
    };
    let text = format!(
        r#"{{"command":"brush_stroke","kind":"{kind}","path":[[{},{},{}],[{},{},{}],[{},{},{}]],"radius":{},"strength":{strength},"seed":{at},"delta":[0,{},0]}}"#,
        p[0], p[1], p[2], mid[0], mid[1], mid[2], end[0], end[1], end[2], options.radius, options.radius * 0.2
    );
    command(&text)
}

fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| m.len())
}

/// Run the benchmark.
///
/// # Errors
/// The master does not load, a command is refused, or the output cannot be written.
pub fn run(options: &Options) -> Result<Report, String> {
    let out = options.out.clone().unwrap_or_else(|| PathBuf::from("genos-debug").join("mesh-scale"));
    std::fs::create_dir_all(&out).map_err(|e| format!("could not make {}: {e}", out.display()))?;
    let mut report = Report { out: out.clone(), ..Report::default() };
    let mut docs = Documents::new();
    phase(&mut report, "load", || open_master(&mut docs, options))?;
    let ids: Vec<u64> = docs.value(NAME)?.model.vertices.keys().copied().collect();
    if ids.is_empty() {
        return Err("the master has no vertices".into());
    }
    phase(&mut report, "grow", || grow(&mut docs, options))?;
    let info = phase(&mut report, "multires", || exec(&mut docs, &command(&format!(r#"{{"command":"multires_add","levels":{}}}"#, options.levels))?))?;
    let read = |key: &str| info.get(key).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
    (report.low_faces, report.high_faces, report.high_vertices) = (read("low_faces"), read("high_faces"), read("high_vertices"));
    let back_to = options.strokes.saturating_sub(options.undo);
    let mut expected = (back_to == 0).then(|| fingerprint(&docs));
    let mut times = Vec::with_capacity(options.strokes);
    let mut touched = Vec::with_capacity(options.strokes);
    let mut cpu = Vec::with_capacity(options.strokes);
    phase(&mut report, "strokes", || {
        let mut state = options.seed;
        for at in 0..options.strokes {
            let stroke = stroke_command(&docs, &ids, options, at, &mut state)?;
            let start = Instant::now();
            let on_cpu = thread_cpu();
            let reply = exec(&mut docs, &stroke)?;
            cpu.push(thread_cpu() - on_cpu);
            let took = start.elapsed().as_secs_f64();
            touched.push(reply.get("touched").and_then(Value::as_u64).unwrap_or(0));
            if at < 5 || (at + 1) % 25 == 0 {
                eprintln!("  stroke {:>4} {took:>7.3} s  rss {:>6.2} GiB", at + 1, gb(status_bytes("VmRSS:")));
            }
            times.push(took);
            if at + 1 == back_to {
                expected = Some(fingerprint(&docs));
            }
        }
        Ok(())
    })?;
    report.strokes = times;
    report.touched = touched;
    report.stroke_cpu = cpu;
    let mut undos = Vec::with_capacity(options.undo);
    phase(&mut report, "undo", || {
        for _ in 0..options.undo.min(options.strokes) {
            let start = Instant::now();
            docs.step(NAME, "genos-mesh-scale", 1, false)?;
            undos.push(start.elapsed().as_secs_f64());
        }
        Ok(())
    })?;
    report.undos = undos;
    report.undo_exact = expected == Some(fingerprint(&docs));
    let saved = out.join(format!("{NAME}.gmesh"));
    phase(&mut report, "save", || {
        let save = object([("command", string("save")), ("path", string(saved.to_string_lossy()))]);
        exec(&mut docs, &save).map(|_| ())
    })?;
    let history = PathBuf::from(genos_meshkernel::document::history_path(&saved.to_string_lossy()));
    report.saved_bytes = file_size(&saved);
    report.history_bytes = file_size(&history);
    if !options.keep {
        let _ = std::fs::remove_file(&saved);
        let _ = std::fs::remove_file(&history);
    }
    select_phase(&mut docs, &mut report, &ids, options)?;
    mirror_phases(&mut docs, &mut report, &ids, options)?;
    let metrics = out.join("metrics.json");
    std::fs::write(&metrics, encode(&report.to_json())).map_err(|e| format!("could not write {}: {e}", metrics.display()))?;
    Ok(report)
}

/// Open the master (or a sphere) as the document, with the face ceiling,
/// and subdivide it `--subdivide` levels.
fn open_master(docs: &mut Documents, options: &Options) -> Result<(), String> {
    let mesh = match &options.master {
        Some(path) if path.to_string_lossy().ends_with(".primitive.json") => {
            let text = std::fs::read_to_string(path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
            genos_json::parse(&text)
                .and_then(|primitive| starting_mesh(&object([("primitive", primitive)])))
                .map_err(|e| format!("{}: {e}", path.display()))?
        }
        Some(path) if path.extension().is_some_and(|e| e == "json") && path.is_file() => Mesh::load_file(path)?,
        Some(path) => starting_mesh(&object([("import", string(path.to_string_lossy()))]))?,
        None => starting_mesh(&command(r#"{"primitive":{"kind":"uv_sphere","radius":0.5,"segments":32,"rings":16}}"#)?)?,
    };
    docs.open(NAME, mesh)?;
    exec(docs, &command(&format!(r#"[{{"command":"set_mesh_settings","max_faces":{}}},{{"command":"select","by":"none"}}]"#, options.max_faces))?)?;
    if options.subdivide > 0 {
        exec(docs, &command(&format!(r#"{{"command":"subdivide","levels":{}}}"#, options.subdivide))?)?;
    }
    Ok(())
}

/// `select` by sphere around seeded master vertices on the sculpt level,
/// set then add in turn, and one `selection_save`.
fn select_phase(docs: &mut Documents, report: &mut Report, ids: &[u64], options: &Options) -> Result<(), String> {
    if options.selects == 0 {
        return Ok(());
    }
    let mut times = Vec::with_capacity(options.selects);
    phase(report, "select", || {
        let mut state = options.seed ^ 0x005e_1ec7;
        let len = u64::try_from(ids.len()).unwrap_or(1).max(1);
        for at in 0..options.selects {
            let id = ids[usize::try_from(next_u64(&mut state) % len).unwrap_or(0)];
            let p = docs.value(NAME)?.model.vertices.get(&id).copied().ok_or_else(|| format!("vertex {id} is gone"))?;
            let op = if at % 2 == 0 { "set" } else { "add" };
            let text = format!(
                r#"{{"command":"select","by":"sphere","op":"{op}","center":[{},{},{}],"radius":{}}}"#,
                p[0],
                p[1],
                p[2],
                options.radius * 4.0
            );
            let start = Instant::now();
            exec(docs, &command(&text)?)?;
            times.push(start.elapsed().as_secs_f64());
        }
        let start = Instant::now();
        exec(docs, &command(r#"[{"command":"selection_save","name":"bench"},{"command":"select","by":"none"}]"#)?)?;
        times.push(start.elapsed().as_secs_f64());
        Ok(())
    })?;
    report.selects = times;
    Ok(())
}

/// Mirrored sculpting as a person does it: close the document, open the
/// master again, turn on a live mirror on x (keep +x) on the low mesh, add
/// the sculpt level under it, run seeded strokes that start on the kept
/// side, and undo some of them.
fn mirror_phases(docs: &mut Documents, report: &mut Report, ids: &[u64], options: &Options) -> Result<(), String> {
    if options.mirror_strokes == 0 {
        return Ok(());
    }
    docs.close(NAME)?;
    phase(report, "mirror_setup", || {
        open_master(docs, options)?;
        grow(docs, options)?;
        exec(docs, &command(r#"{"command":"group","op":"live_mirror","axis":"x"}"#)?).map(|_| ())
    })?;
    let info = phase(report, "mirror_multires", || exec(docs, &command(&format!(r#"{{"command":"multires_add","levels":{}}}"#, options.levels))?))?;
    info.get("live_mirror").and_then(Value::as_str).unwrap_or("").clone_into(&mut report.mirror_level);
    report.mirror_faces = docs.value(NAME)?.model.faces.len();
    let mesh = docs.value(NAME)?;
    let kept: Vec<u64> = ids.iter().copied().filter(|id| mesh.model.vertices.get(id).is_some_and(|p| p[0] > options.radius)).collect();
    if kept.is_empty() {
        return Err("no master vertex lies on the kept side (x > radius) of the live mirror".into());
    }
    let back_to = options.mirror_strokes.saturating_sub(options.mirror_undo);
    let mut expected = (back_to == 0).then(|| fingerprint(docs));
    let (mut times, mut touched) = (Vec::with_capacity(options.mirror_strokes), Vec::with_capacity(options.mirror_strokes));
    let mut rebuilt = 0;
    phase(report, "mirror_strokes", || {
        let mut state = options.seed ^ 0x0303_0303;
        for at in 0..options.mirror_strokes {
            let stroke = stroke_command(docs, &kept, options, at, &mut state)?;
            let start = Instant::now();
            let reply = exec(docs, &stroke)?;
            let took = start.elapsed().as_secs_f64();
            touched.push(reply.get("touched").and_then(Value::as_u64).unwrap_or(0));
            if reply.get("live_mirror_rebuilt") == Some(&Value::Bool(true)) {
                rebuilt += 1;
                if rebuilt <= 5 {
                    eprintln!("  mirrored stroke {} rebuilt the derived half: {}", at + 1, encode(&reply));
                }
            }
            if at < 5 || (at + 1) % 25 == 0 {
                eprintln!("  mirrored stroke {:>4} {took:>7.3} s  rss {:>6.2} GiB", at + 1, gb(status_bytes("VmRSS:")));
            }
            times.push(took);
            if at + 1 == back_to {
                expected = Some(fingerprint(docs));
            }
        }
        Ok(())
    })?;
    report.mirror_strokes = times;
    report.mirror_touched = touched;
    report.mirror_rebuilt = rebuilt;
    let mut undos = Vec::with_capacity(options.mirror_undo);
    phase(report, "mirror_undo", || {
        for _ in 0..options.mirror_undo.min(options.mirror_strokes) {
            let start = Instant::now();
            docs.step(NAME, "genos-mesh-scale", 1, false)?;
            undos.push(start.elapsed().as_secs_f64());
        }
        Ok(())
    })?;
    report.mirror_undos = undos;
    report.mirror_undo_exact = expected == Some(fingerprint(docs));
    Ok(())
}
