use crate::{Args, Fail, Pass, Result, Status, Unsure};
use regex::Regex;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

const PIN: &str = "528754908f83b9dd016687d2493b723155028529";
const METRICS: [(&str, usize, f64, f64); 4] = [
    ("mid_luma", 4, 0.01, 0.03),
    ("overall_luma", 4, 0.01, 0.03),
    ("long_run_energy", 2, 2., 8.),
    ("lighting_ms", 3, 0.05, 0.10),
];
#[derive(Default)]
struct Capture {
    samples: [Vec<f64>; 4],
    gpu: Vec<f64>,
    sizes: BTreeSet<(u32, u32)>,
    frame: u64,
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        if item.file_type()?.is_dir() {
            files(&path, out)?;
        } else if path.is_file()
            && item.file_name() != "verdict.txt"
            && !matches!(
                path.extension()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .to_str(),
                Some("png" | "jpg" | "jpeg" | "webp" | "bin" | "exr" | "hdr" | "gif" | "wasm")
            )
        {
            out.push(path);
        }
    }
    Ok(())
}

fn read(dir: &Path) -> Result<Capture> {
    let mut capture = Capture::default();
    let bands = Regex::new(
        r"bands top ([0-9.]+) mid ([0-9.]+) bottom ([0-9.]+) left [0-9.]+ right [0-9.]+",
    )?;
    let energy = Regex::new(r"fill energy: frame (\d+) sRGB luma all ([0-9.]+) mid [0-9.]+")?;
    let gpu = Regex::new(
        r"GPU_MS\s+frames=\d+\s+size=(\d+)x(\d+)\s+.*?lighting=([0-9.]+)\b.*?fps=[0-9.]+",
    )?;
    let mut paths = vec![];
    files(dir, &mut paths)?;
    for path in paths {
        let bytes = fs::read(path)?;
        if bytes.iter().take(1024).any(|&c| c == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        if text
            .lines()
            .next()
            .is_some_and(|line| line.contains("lighting_span_ms"))
        {
            let mut reader = csv::ReaderBuilder::new()
                .flexible(true)
                .from_reader(text.as_bytes());
            if let Some(i) = reader
                .headers()?
                .iter()
                .position(|x| x == "lighting_span_ms")
            {
                for row in reader.records() {
                    if let Some(n) = row?
                        .get(i)
                        .and_then(|s| s.trim().parse::<f64>().ok())
                        .filter(|n| n.is_finite())
                    {
                        capture.samples[3].push(n);
                    }
                }
            }
        }
        for line in text.lines() {
            if let Some(m) = bands.captures(line) {
                let mid = m[2].parse::<f64>()?;
                capture.samples[0].push(mid);
                capture.samples[1].push((m[1].parse::<f64>()? + mid + m[3].parse::<f64>()?) / 3.);
            }
            if let Some(m) = energy.captures(line) {
                let frame = m[1].parse::<u64>()?;
                if frame > capture.frame {
                    capture.samples[2].clear();
                    capture.frame = frame;
                }
                if frame == capture.frame {
                    capture.samples[2].push(m[2].parse()?);
                }
            }
            if let Some(m) = gpu.captures(line) {
                capture.sizes.insert((m[1].parse()?, m[2].parse()?));
                capture.gpu.push(m[3].parse()?);
            }
        }
    }
    if capture.samples[3].is_empty() {
        capture.samples[3] = std::mem::take(&mut capture.gpu);
    }
    for series in capture.samples.iter_mut().chain([&mut capture.gpu]) {
        series.sort_by(f64::total_cmp);
    }
    Ok(capture)
}
fn median(values: &[f64]) -> Option<f64> {
    let mid = values.len() / 2;
    Some(values.get(mid)?.midpoint(values[(values.len() - 1) / 2]))
}
fn noise(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.;
    }
    if values.len() == 2 {
        return (values[1] - values[0]) / 2.;
    }
    let percentile = |p: usize| {
        let index = p * (values.len() - 1);
        let low = index / 10;
        let frac = f64::from(u32::try_from(index % 10).unwrap_or_default()) / 10.;
        values[low] * (1. - frac) + values[low + 1] * frac
    };
    (percentile(9) - percentile(1)) / 2.
}

fn table(candidate: &Capture, reference: &Capture, label: &str) -> (Status, String) {
    let mut rows = vec![[
        "metric",
        "candidate",
        "reference",
        "delta",
        "pass_tol",
        "fail_tol",
        "noise",
        "verdict",
    ]
    .map(String::from)];
    let mut reasons = vec![];
    let mut overall = Pass;
    for (i, (name, digits, pass, fail)) in METRICS.iter().copied().enumerate() {
        let observed = median(&candidate.samples[i]);
        let pin = median(&reference.samples[i]);
        let spread = noise(&candidate.samples[i]) + noise(&reference.samples[i]);
        let scale = pin.map(|n| if i == 3 { n.abs() } else { 1. });
        let (status, reason) = match (observed, pin, scale) {
            (Some(c), Some(r), Some(s)) => {
                let gpu = median(&candidate.gpu);
                if i == 3 && candidate.sizes.union(&reference.sizes).count() > 1 {
                    (Unsure, "picture size differs")
                } else if i == 3
                    && gpu.is_some_and(|v| {
                        ((v * 10000.).round_ties_even() / 10000. - c).abs() > pass * s
                    })
                {
                    (Unsure, "profile-passes and GPU_MS disagree")
                } else if c + spread <= r + pass * s && c - spread >= r - pass * s {
                    (Pass, "within tolerance")
                } else if c - spread > r + fail * s || c + spread < r - fail * s {
                    (Fail, "outside tolerance")
                } else {
                    (Unsure, "noise band crosses the tolerance")
                }
            }
            (None, None, _) => (Unsure, "missing candidate and reference"),
            (None, _, _) => (Unsure, "missing candidate"),
            _ => (Unsure, "missing reference"),
        };
        overall = overall.max(status);
        reasons.push((status, format!("{name} {reason}")));
        let cell = |x: Option<f64>| x.map_or_else(|| "missing".into(), |v| format!("{v:.digits$}"));
        let delta = observed
            .zip(pin)
            .map_or_else(|| "n/a".into(), |(c, r)| format!("{:+.digits$}", c - r));
        rows.push([
            name.into(),
            cell(observed),
            cell(pin),
            delta,
            cell(scale.map(|v| v * pass)),
            cell(scale.map(|v| v * fail)),
            cell(Some(spread)),
            status.name().into(),
        ]);
    }
    let widths: [usize; 8] =
        std::array::from_fn(|i| rows.iter().map(|r| r[i].len()).max().unwrap_or_default());
    rows.insert(1, widths.map(|w| "-".repeat(w)));
    let mut lines: Vec<_> = rows
        .iter()
        .map(|row| {
            row.iter()
                .zip(widths)
                .map(|(v, w)| format!("{v:w$}"))
                .collect::<Vec<_>>()
                .join("  ")
        })
        .collect();
    let reason = if overall == Pass {
        "all metrics within tolerance".into()
    } else {
        reasons
            .into_iter()
            .filter_map(|(s, m)| (s == overall).then_some(m))
            .collect::<Vec<_>>()
            .join("; ")
    };
    lines.push(format!("{} {reason} reference={label}", overall.name()));
    (overall, lines.join("\n") + "\n")
}

pub fn run(args: &Args) -> Result<Status> {
    let [results] = args.positionals.as_slice() else {
        return Err("bad arguments".into());
    };
    let token = args.get("reference", "52875490");
    let mut path = PathBuf::from(token);
    let direct = path.is_dir();
    if !direct {
        path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("refs")
            .join(token);
    }
    if !path.is_dir() {
        return Err(format!("reference not found reference={token}").into());
    }
    let label = if (!direct && token == "52875490")
        || fs::read_to_string(path.join("source.txt")).is_ok_and(|t| t.contains(PIN))
    {
        PIN
    } else {
        token
    };
    let results = Path::new(results);
    let (status, text) = if results.is_dir() {
        table(&read(results)?, &read(&path)?, label)
    } else {
        (
            Unsure,
            format!("UNSURE results not found reference={label}\n"),
        )
    };
    let out = Path::new(args.get("out", "genos-debug/verdict/4070"));
    fs::create_dir_all(out)?;
    fs::write(out.join("verdict.txt"), &text)?;
    print!("{text}");
    Ok(status)
}
