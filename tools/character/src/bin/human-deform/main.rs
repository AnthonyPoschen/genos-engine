//! Inspect the original surface in native clip samples, using private copies.
use clap::{ArgGroup, Parser};
use genos_character::{
    deformation::{DeformationScan, Groups, Limits, Peaks},
    deformation_map::Map,
    document::batch,
    Result, Vec3,
};
use num_traits::ToPrimitive;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};
/// Print worst surface deformations as JSON. Exit 1 for failed limits or 2 for invalid input.
#[derive(Parser)]
#[command(group(ArgGroup::new("source").required(true).args(["rest","clip","all_clips"])))]
struct Args {
    /// Native .gmesh or JSON document.
    document: PathBuf,
    /// External `mesh_do` executable instead of the linked kernel.
    #[arg(long)]
    mesh_do: Option<PathBuf>,
    /// External .clips file instead of inline clips.
    #[arg(long, conflicts_with = "rest")]
    clips: Option<PathBuf>,
    /// Name of one clip to inspect.
    #[arg(long)]
    clip: Option<String>,
    /// Report each clip separately.
    #[arg(long)]
    all_clips: bool,
    /// Measure only the bind surface.
    #[arg(long)]
    rest: bool,
    /// Select a whole mesh part.
    #[arg(long)]
    part: Option<String>,
    /// Report separate regional peaks.
    #[arg(long,value_parser=["bone","part"])]
    group_by: Option<String>,
    /// Require positive weight on a listed bone (repeatable).
    #[arg(long)]
    bone: Vec<String>,
    /// Keep whole faces in these bind-space bounds in metres.
    #[arg(long,num_args=6,allow_hyphen_values=true,value_names=["XMIN","YMIN","ZMIN","XMAX","YMAX","ZMAX"],value_parser=finite)]
    bounds: Vec<f64>,
    /// Sample only these times in seconds (repeatable).
    #[arg(long,conflicts_with_all=["fps","rest"],value_parser=finite)]
    time: Vec<f64>,
    /// Add regularly spaced samples to all keys and endpoints.
    #[arg(long,conflicts_with="rest",value_parser=finite)]
    fps: Option<f64>,
    /// Repeat to check stretch, compression, `area_loss`, `area_gain`, `shear_deg`,
    /// `fold_deg`, `twist_deg`, crowding, aspect, `bend_deg` or `corner_deg`.
    #[arg(long, value_name = "METRIC=MAX")]
    limit: Vec<String>,
    /// Save wireframe PNGs with `ImageMagick`.
    #[arg(long)]
    heatmap: bool,
    /// Select the peak frame by this metric (default stretch).
    #[arg(long, requires = "heatmap")]
    peak: Option<String>,
    /// Camera yaw and pitch in degrees (default -58 -10).
    #[arg(long,num_args=2,allow_hyphen_values=true,value_names=["YAW","PITCH"],requires="heatmap",value_parser=finite)]
    view: Vec<f64>,
    /// Heatmap directory (default genos-debug/deformation).
    #[arg(long, requires = "heatmap")]
    out: Option<PathBuf>,
}
fn finite(s: &str) -> std::result::Result<f64, String> {
    s.parse()
        .ok()
        .filter(|v: &f64| v.is_finite())
        .ok_or_else(|| "expected a finite number".into())
}
fn limits(args: &Args) -> Result<Limits> {
    let mut out = Limits::new();
    for spec in &args.limit {
        let (name, s) = spec.split_once('=').ok_or("Use METRIC=MAX")?;
        let v = finite(s)?;
        if name.is_empty() || out.insert(name.into(), v).is_some() {
            return Err("Supply each limit once as METRIC=MAX".into());
        }
        if v < 0. {
            return Err(format!("Negative limit for {name}").into());
        }
    }
    Ok(out)
}
fn select(source: &Value, name: Option<&str>) -> Result<Vec<Value>> {
    let clips = source.as_array().ok_or("Expected a list of clips")?;
    if let Some(n) = name {
        let found: Vec<_> = clips.iter().filter(|c| c["name"] == n).cloned().collect();
        if found.len() != 1 {
            return Err(
                format!("Expected one clip named {n}. Use --clips for an external set.").into(),
            );
        }
        return Ok(found);
    }
    if clips.is_empty() {
        return Err("No clips to inspect. Use --clips for an external set.".into());
    }
    let mut seen = HashSet::new();
    for clip in clips {
        let n = clip["name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Each clip needs a name")?;
        if !seen.insert(n) {
            return Err(format!("Duplicate clip name {n}").into());
        }
    }
    Ok(clips.clone())
}
fn load(args: &Args, path: &Path) -> Result<Value> {
    if !args.document.is_file() {
        return Err(format!("Missing mesh {}", args.document.display()).into());
    }
    let external = if let Some(file) = &args.clips {
        let doc: Value = serde_json::from_slice(&fs::read(file)?)?;
        select(&doc["clips"], args.clip.as_deref())?
    } else {
        vec![]
    };
    let mut jobs:Vec<_>=external.iter().map(|c|json!({"command":"set_clip","name":c["name"],"tracks":c["tracks"],"duration":c["duration"]})).collect();
    jobs.push(json!({"command":"save","path":path}));
    batch(&args.document, &jobs, args.mesh_do.as_deref())?;
    let mut doc: Value = serde_json::from_slice(&fs::read(path)?)?;
    if !args.rest {
        let clips = &doc["mesh"]["clips"];
        let selected = if external.is_empty() {
            select(clips, args.clip.as_deref())?
        } else {
            let mut selected = vec![];
            for clip in external {
                selected.extend(select(clips, clip["name"].as_str())?);
            }
            selected
        };
        doc["mesh"]["clips"] = Value::Array(selected);
    }
    Ok(doc)
}
struct Schedule {
    keys: std::iter::Peekable<std::vec::IntoIter<f64>>,
    grid: std::ops::Range<u64>,
    fps: f64,
}
impl Iterator for Schedule {
    type Item = f64;
    fn next(&mut self) -> Option<f64> {
        let Some(index) = self.grid.clone().next() else {
            return self.keys.next();
        };
        let time = index.to_f64()? / self.fps;
        if self.keys.peek().is_some_and(|&k| k < time) {
            return self.keys.next();
        }
        if self
            .keys
            .peek()
            .is_some_and(|&k| k.total_cmp(&time).is_eq())
        {
            self.keys.next();
        }
        self.grid.next();
        Some(time)
    }
}
fn schedule(args: &Args, clip: &Value) -> Result<impl Iterator<Item = f64>> {
    let duration = clip["duration"].as_f64().ok_or("Missing duration")?;
    let mut keys = args.time.clone();
    if keys.is_empty() {
        keys.extend([0., duration]);
        for track in clip["tracks"].as_array().into_iter().flatten() {
            for k in track["keys"].as_array().into_iter().flatten() {
                keys.push(k["time"].as_f64().ok_or("Missing key time")?);
            }
        }
    }
    if keys.iter().any(|&v| v < 0. || v > duration) {
        return Err(format!(
            "Choose times from 0 to {duration} seconds for {}",
            clip["name"]
        )
        .into());
    }
    keys.sort_by(f64::total_cmp);
    keys.dedup();
    let fps = args.fps.unwrap_or(1.);
    if fps <= 0. {
        return Err("--fps must be positive".into());
    }
    let count = if args.fps.is_some() {
        (duration * fps)
            .ceil()
            .to_u64()
            .ok_or("Invalid frame count")?
    } else {
        0
    };
    let source = Schedule {
        keys: keys.into_iter().peekable(),
        grid: 0..count,
        fps,
    };
    Ok(source)
}
fn slug(s: &str) -> String {
    let mut out = String::new();
    let mut separator = false;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
            if separator {
                out.push('-');
                separator = false;
            }
            out.push(c);
        } else {
            separator = true;
        }
    }
    let text: String = out.trim_matches('-').chars().take(80).collect();
    if text.is_empty() {
        "clip".into()
    } else {
        text
    }
}
struct Screen<'a> {
    args: &'a Args,
    scan: DeformationScan,
    limits: Limits,
    regions: Option<Groups>,
    path: &'a Path,
    batch_size: usize,
}
#[derive(Default)]
struct Report {
    metrics: serde_json::Map<String, Value>,
    samples: usize,
    peaks: Peaks,
    peak_pose: Option<Vec<Vec3>>,
}

impl Screen<'_> {
    fn peak(&self) -> &str {
        self.args.peak.as_deref().unwrap_or("stretch")
    }
    fn add(&self, report: &mut Report, points: &[Vec3], time: Option<f64>) -> Result<()> {
        let fields = self.scan.fields(points)?;
        for name in self.limits.keys() {
            if !fields.contains_key(name.as_str()) {
                return Err(format!("Unknown limit {name}").into());
            }
        }
        if self.args.heatmap && !fields.contains_key(self.peak()) {
            return Err(format!("Unknown --peak {}", self.peak()).into());
        }
        let measured = self.scan.findings(&fields, &self.limits);
        report.samples += 1;
        if self.regions.is_some() || self.args.heatmap {
            report.peaks.update(&fields, time);
        }
        for (name, finding) in measured.as_object().ok_or("Missing measurements")? {
            let row = report
                .metrics
                .entry(name)
                .or_insert_with(|| json!({"value":null,"measured":0,"over_limit":0}));
            let Some(v) = finding["value"].as_f64() else {
                continue;
            };
            row["measured"] = json!(row["measured"].as_u64().unwrap_or_default() + 1);
            if self.limits.get(name).is_some_and(|&limit| v > limit) {
                row["over_limit"] = json!(row["over_limit"].as_u64().unwrap_or_default() + 1);
            }
            if row["value"].as_f64().is_none_or(|prior| v > prior) {
                for (key, value) in finding.as_object().ok_or("Missing finding")? {
                    row[key] = value.clone();
                }
                row["time"] = json!(time);
                if self.args.heatmap && name == self.peak() {
                    report.peak_pose = Some(points.to_vec());
                }
            }
        }
        Ok(())
    }
    fn finish(&self, clip: Option<&str>, index: usize, report: Report) -> Result<Value> {
        let args = self.args;
        let failures: Vec<_> = args
            .limit
            .iter()
            .filter_map(|item| item.split_once('=').map(|p| p.0))
            .filter(|&name| {
                report.metrics[name]["measured"] == 0 || report.metrics[name]["over_limit"] != 0
            })
            .collect();
        let mut result = json!({"clip":clip,"samples":report.samples,"vertices":self.scan.vertex_ids.len(),"limits":self.limits,"metrics":report.metrics,"failures":failures});
        if let Some(groups) = &self.regions {
            result["group_by"] = json!(args.group_by);
            result["groups"] = self
                .scan
                .group_report(groups, &report.peaks, &self.limits)?;
        }
        if args.heatmap {
            let pose = report
                .peak_pose
                .ok_or_else(|| format!("No measurements for --peak {}", self.peak()))?;
            let mut path = args
                .out
                .clone()
                .unwrap_or_else(|| "genos-debug/deformation".into());
            if args.all_clips {
                path.push(format!("{index:03}-{}", slug(clip.unwrap_or_default())));
            }
            let map = Map {
                clip,
                time: report.metrics[self.peak()]["time"].as_f64(),
                metric: self.peak(),
                view: args.view.as_slice().try_into().unwrap_or([-58., -10.]),
                limits: &self.limits,
                peaks: (report.samples > 1).then_some(&report.peaks.values),
            };
            result["heatmap"] = map.save(&self.scan, &pose, &path.join("deformation.png"))?;
        }
        Ok(result)
    }
    fn sample(
        &self,
        name: &str,
        index: usize,
        mut times: impl Iterator<Item = f64>,
    ) -> Result<Value> {
        let mut report = Report::default();
        loop {
            let chunk: Vec<_> = times.by_ref().take(self.batch_size).collect();
            if chunk.is_empty() {
                break;
            }
            let commands: Vec<_> = chunk
                .iter()
                .map(|t| json!({"command":"sample_clip","name":name,"time":t}))
                .collect();
            let replies = batch(self.path, &commands, self.args.mesh_do.as_deref())?;
            for (t, sample) in chunk.into_iter().zip(replies) {
                self.scan
                    .points(&sample)
                    .and_then(|points| self.add(&mut report, &points, Some(t)))
                    .map_err(|e| format!("{name} at {t} s, {e}"))?;
            }
        }
        self.finish(Some(name), index, report)
    }
}
fn run(args: &Args) -> Result<Value> {
    let tmp = tempfile::tempdir()?;
    let path = tmp
        .path()
        .join(args.document.file_name().ok_or("Expected file name")?)
        .with_extension("json");
    let limits = limits(args)?;
    let mut doc = load(args, &path)?;
    let bounds = (!args.bounds.is_empty()).then(|| {
        [
            Vec3::from_slice(&args.bounds),
            Vec3::from_slice(&args.bounds[3..]),
        ]
    });
    let scan = DeformationScan::new(&doc["mesh"], args.part.as_deref(), &args.bone, bounds)?;
    let regions = args
        .group_by
        .as_deref()
        .map(|by| scan.groups(by))
        .transpose()?;
    if !args.rest {
        genos_character::deformation::sampling_copy(&mut doc, &scan.vertex_ids);
        serde_json::to_writer(fs::File::create(&path)?, &doc)?;
    }
    let count = doc["mesh"]["vertices"]
        .as_array()
        .ok_or("Missing vertices")?
        .len()
        .max(1);
    let screen = Screen {
        args,
        scan,
        limits,
        regions,
        path: &path,
        batch_size: (150_000 / count).clamp(1, 64),
    };
    if args.rest {
        let mut report = Report::default();
        screen
            .add(&mut report, &screen.scan.rest, None)
            .map_err(|e| format!("Bind pose, {e}"))?;
        return screen.finish(None, 1, report);
    }
    let mut jobs = vec![];
    for clip in doc["mesh"]["clips"].as_array().ok_or("No clips")? {
        jobs.push((
            clip["name"].as_str().ok_or("Missing clip name")?.to_owned(),
            schedule(args, clip)?,
        ));
    }
    drop(doc);
    let mut reports = vec![];
    let mut failures = vec![];
    for (index, (name, times)) in jobs.into_iter().enumerate() {
        let report = screen.sample(&name, index + 1, times)?;
        if !args.all_clips {
            return Ok(report);
        }
        if report["failures"] != json!([]) {
            failures.push(name);
        }
        reports.push(report);
    }
    Ok(json!({"clips":reports,"failures":failures}))
}
fn main() -> ExitCode {
    match run(&Args::parse()) {
        Ok(report) => {
            println!("{report:#}");
            if report["failures"] == json!([]) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
