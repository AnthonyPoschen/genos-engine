use genos_json::{array, encode, float, object, parse, string, Value};
use genos_lighting_tools::{
    args, count, files,
    frame::{depth, error, linear, Frame},
    mean, number, rounded, Result,
};
use std::{fs, path::Path};
mod checks;
mod geometry;
const KINDS: [&str; 6] = ["floor", "box_slant", "box_top", "edge", "other", "miss"];
#[derive(Default)]
struct Split {
    metric: f64,
    contrib: [f64; 6],
    pure: [f64; 6],
    mixed: f64,
    pixels: [usize; 6],
    absolute: [f64; 6],
    signed: [f64; 6],
    total: usize,
}
fn attribute(live: &Frame, reference: &Frame, classes: &[usize]) -> Result<Split> {
    let a = live.mid();
    let b = reference.mid();
    let mask = Frame::make(a.w, a.h, |_, _| 0.);
    let metric = error(&a, &b, None, &mask, false).1;
    let tiles = b.tiles(2);
    let diff = a.tiles(2).diff(&tiles, true);
    let den = tiles.v.iter().sum::<f64>() + 1e-6;
    let mut out = Split {
        metric,
        total: diff.v.len() * 4,
        ..Split::default()
    };
    if out.total == 0 {
        return Err("middle half has no complete 2x2 block".into());
    }
    for y in 0..diff.h {
        for x in 0..diff.w {
            let value = diff.at(x, y) / den;
            let mut kinds = [0; 4];
            for (j, kind) in kinds.iter_mut().enumerate() {
                let i = (live.h / 4 + 2 * y + j / 2) * live.w + live.w / 4 + 2 * x + j % 2;
                let k = classes[i];
                *kind = k;
                let delta = live.v[i] - reference.v[i];
                out.signed[k] += delta;
                out.absolute[k] += delta.abs();
                out.pixels[k] += 1;
                out.contrib[k] += value / 4.;
            }
            if kinds.iter().all(|&k| k == kinds[0]) {
                out.pure[kinds[0]] += value;
            } else {
                out.mixed += value;
            }
        }
    }
    if (metric - out.contrib.iter().sum::<f64>()).abs() > 1e-4
        || (metric - out.mixed - out.pure.iter().sum::<f64>()).abs() > 1e-4
    {
        return Err("class contributions do not sum to the middle error".into());
    }
    Ok(out)
}
fn load(root: &Path, name: &str) -> Result<(Vec<Split>, Vec<Value>, &'static str)> {
    let sub = Path::new("oracle").join(name);
    let dir = root.join(&sub);
    let mut paths = if dir.is_dir() {
        files(&dir, "png", false)?
    } else {
        vec![]
    };
    let live = |path: &std::path::PathBuf| {
        path.file_name()
            .is_some_and(|n| n.to_string_lossy().ends_with("-live.png"))
    };
    paths.retain(live);
    if paths.is_empty() {
        paths = files(root, "png", true)?;
        paths.retain(|p| live(p) && p.parent().is_some_and(|d| d.ends_with(&sub)));
    }
    let mut splits = vec![];
    let mut names = vec![];
    let mut depths = 0;
    for path in paths {
        let path_for = |key: &str| {
            std::path::PathBuf::from(
                path.to_string_lossy()
                    .replace("-live.png", &format!("-{key}.png")),
            )
        };
        if !path_for("reference").exists() {
            continue;
        }
        let picture = Frame::load(&path, linear)?;
        let reference = Frame::load(&path_for("reference"), linear)?;
        let distance = path_for("depth")
            .exists()
            .then(|| Frame::load(&path_for("depth"), depth))
            .transpose()?;
        depths += usize::from(distance.is_some());
        if picture.size() != reference.size()
            || distance
                .as_ref()
                .is_some_and(|d| d.size() != picture.size())
        {
            return Err(format!("capture size differs for {}", path.display()).into());
        }
        let classes = geometry::classes(picture.w, picture.h, distance.as_ref());
        let split = attribute(&picture, &reference, &classes)?;
        names.push(object([
            (
                "file",
                string(path.file_name().unwrap_or_default().to_string_lossy()),
            ),
            ("slant_mid_err", float(rounded(split.metric, 6))),
        ]));
        splits.push(split);
    }
    if splits.is_empty() {
        return Err(format!("no oracle/{name} frames under {}", root.display()).into());
    }
    let source = if depths == 0 {
        "projection"
    } else if depths == splits.len() {
        "depth"
    } else {
        "mixed"
    };
    Ok((splits, names, source))
}
fn scene(root: &Path, name: &str, base: Option<&Value>) -> Result<Value> {
    let (splits, names, source) = load(root, name)?;
    let avg = |f: fn(&Split) -> f64| mean(&splits.iter().map(f).collect::<Vec<_>>());
    let metric = avg(|s| s.metric);
    let score = rounded(metric, 4);
    let file = root.join("metrics.json");
    let recorded = if file.exists() {
        parse(&fs::read_to_string(file)?)?
            .get(name)
            .and_then(|v| v.get("slant_mid_err_mean"))
            .cloned()
            .unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    if recorded.as_f64().is_some_and(|v| (v - score).abs() > 5e-5) {
        return Err(format!("{name} score {score} disagrees with metrics.json").into());
    }
    let mut data = vec![];
    let mut total = 0.;
    for (i, kind) in KINDS.iter().enumerate() {
        let field = |f: fn(&Split, usize) -> f64, present: bool| {
            mean(
                &splits
                    .iter()
                    .filter(|s| !present || s.pixels[i] > 0)
                    .map(|s| f(s, i))
                    .collect::<Vec<_>>(),
            )
        };
        let contrib = field(|s, j| s.contrib[j], false);
        let mut entry = vec![
            (
                "pixels".into(),
                float(field(|s, j| number(s.pixels[j]), false)),
            ),
            ("contrib".into(), float(contrib)),
            ("pure_contrib".into(), float(field(|s, j| s.pure[j], false))),
            (
                "proxy_abs_mean".into(),
                float(field(|s, j| s.absolute[j] / number(s.pixels[j]), true)),
            ),
            (
                "signed_mean".into(),
                float(field(|s, j| s.signed[j] / number(s.pixels[j]), true)),
            ),
        ];
        if let Some(master) = base {
            let delta = contrib
                - master
                    .get("classes")
                    .and_then(|v| v.get(kind))
                    .and_then(|v| v.get("contrib"))
                    .and_then(Value::as_f64)
                    .ok_or("missing class")?;
            total += delta;
            entry.push(("contrib_minus_master".into(), float(delta)));
        }
        data.push((kind.to_string(), Value::Object(entry)));
    }
    let mut report = vec![
        ("slant_mid_err_mean", float(score)),
        ("slant_mid_err_mean_full", float(metric)),
        ("frames", array(names)),
        ("class_source", string(source)),
        ("depth_step_m", float(50. / 255.)),
        ("depth_tolerance_m", float(0.25)),
        ("scored_pixels", count(splits[0].total)),
        ("mixed_block_contrib", float(avg(|s| s.mixed))),
        (
            "proxy_abs_mean",
            float(avg(|s| s.absolute.iter().sum::<f64>() / number(s.total))),
        ),
        ("classes", Value::Object(data)),
        ("recorded_metrics_json", recorded),
    ];
    if let Some(master) = base {
        let delta = metric
            - master
                .get("slant_mid_err_mean_full")
                .and_then(Value::as_f64)
                .ok_or("missing score")?;
        if (total - delta).abs() > 1e-4 {
            return Err("class deltas do not sum to metric delta".into());
        }
        report.push(("slant_mid_err_minus_master", float(delta)));
    }
    Ok(Value::Object(
        report.into_iter().map(|(k, v)| (k.into(), v)).collect(),
    ))
}
fn main() -> Result {
    let help = "slant_mid_split [--self-test | MASTER_OUT [CUT_OUT]]";
    let Some(a) = args(help) else {
        return Ok(());
    };
    if a.is_empty() || a == ["--self-test"] {
        return checks::run();
    }
    if a.len() > 2 {
        return Err(help.into());
    }
    let mut report=vec![("premise".into(),string("The ground plane pixel share does not determine its share of the scored numerator.")),("gate".into(),string("slant_mid_err_mean is the mean relative 2x2 block error in the middle half of each picture, rounded to four decimals.")),("acceptance".into(),string("The r14 slant scores are 0.2532 for master and 0.2583 for cut."))];
    let mut master = vec![];
    let mut cut = vec![];
    for name in ["slant", "slant-day"] {
        let value = scene(Path::new(&a[0]), name, None)?;
        if let Some(path) = a.get(1) {
            cut.push((name.into(), scene(Path::new(path), name, Some(&value))?));
        }
        master.push((name.into(), value));
    }
    report.push((
        if cut.is_empty() { "run" } else { "master" }.into(),
        Value::Object(master),
    ));
    if !cut.is_empty() {
        report.push(("cut".into(), Value::Object(cut)));
    }
    println!("{}", encode(&Value::Object(report)));
    Ok(())
}
