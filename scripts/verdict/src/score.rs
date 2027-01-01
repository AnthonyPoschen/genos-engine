use crate::{
    absolute, fs, git, image::Image, live, Args, Evidence, Fail, Outcome, Pass, Path, Result, Row,
    Status, Unsure, Value, CAPTURE,
};
use serde_json::json;
use std::fmt::Write as _;
pub const METRICS: [&str; 3] = ["mean_abs", "flip_mean", "blur_rel"];

fn conf(key: &str) -> Result<f64> {
    let text =
        fs::read_to_string(Path::new(crate::ROOT).join("crates/lighting-ref/lighting-ref.conf"))?;
    for line in text.lines() {
        if let Some((name, value)) = line.split('#').next().unwrap_or_default().split_once('=') {
            if name.trim() == key {
                return Ok(value.trim().parse()?);
            }
        }
    }
    Err(format!("thresholds missing {key}").into())
}
pub fn precision(value: f64, digits: usize) -> String {
    let exp = format!("{:.*e}", digits - 1, value);
    let Some((mantissa, power)) = exp.split_once('e') else {
        return exp;
    };
    let power = power.parse::<i32>().unwrap_or(0);
    let trim = |s: &str| s.trim_end_matches('0').trim_end_matches('.').to_owned();
    if power < -4 || power >= i32::try_from(digits).unwrap_or_default() {
        return format!("{}e{power:+03}", trim(mantissa));
    }
    let places = digits.saturating_sub_signed(isize::try_from(power + 1).unwrap_or_default());
    if places == 0 {
        return format!("{value:.0}");
    }
    trim(&format!("{value:.places$}"))
}
fn g(value: f64) -> String {
    precision(value, 4)
}
fn read(path: &Path) -> Result<Vec<Row>> {
    Ok(csv::Reader::from_path(path)?
        .deserialize()
        .collect::<std::result::Result<Vec<Row>, _>>()?)
}
fn write(ev: &Evidence, file: &str, header: &str, rows: &[Row]) -> Result<()> {
    let mut writer = csv::Writer::from_path(ev.dir.join(file))?;
    writer.write_record(header.split(','))?;
    for row in rows {
        writer.write_record(
            header
                .split(',')
                .map(|key| row.get(key).map_or("", String::as_str)),
        )?;
    }
    writer.flush()?;
    Ok(())
}
fn field<'a>(row: &'a Row, key: &str) -> Result<&'a str> {
    row.get(key)
        .map(String::as_str)
        .ok_or_else(|| format!("missing column {key}").into())
}
fn num(row: &Row, key: &str) -> Result<f64> {
    Ok(field(row, key)?.parse()?)
}
fn bounds(values: &[f64]) -> (f64, f64) {
    values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &x| {
            (lo.min(x), hi.max(x))
        })
}
fn line(blur: f64, flip: f64) -> Result<Status> {
    let band = conf("human_band")?;
    let judge = |value: f64, limit: f64| {
        if value <= limit * (1. - band) {
            Pass
        } else if value >= limit * (1. + band) {
            Fail
        } else {
            Unsure
        }
    };
    Ok(judge(blur, conf("fail.blur_rel")?).max(judge(flip, conf("fail.flip_mean")?)))
}

pub fn pose(a: &Args, ev: &Evidence) -> Result<Outcome> {
    if a.dry() {
        if !a.has("scene") || !a.has("checkpoint") {
            return Err("missing --scene or --checkpoint".into());
        }
        a.display()?;
    }
    ev.write("capture.json", CAPTURE)?;
    if a.dry() {
        return ev.dry(a);
    }
    let (before, after) = if let Some(dir) = a.fixture() {
        let before = dir.join("before.png");
        (before.is_file().then_some(before), dir.join("after.png"))
    } else {
        (Some(a.need("before")?.into()), a.need("after")?.into())
    };
    let right = Image::read(&after)?;
    right.save(&ev.dir.join("pose.png"))?;
    let Some(path) = before else {
        return Ok((Unsure, "no previous pose".into()));
    };
    let metrics = Image::read(&path)?.compare(&right, Some(&ev.dir.join("diff.png")))?;
    let [abs, flip, blur] = metrics;
    ev.write(
        "numbers.csv",
        format!(
            "mean_abs,flip_mean,blur_rel\n{}\n",
            metrics.map(|x| precision(x, 6)).join(",")
        ),
    )?;
    ev.record(a)?;
    Ok((
        line(blur, flip)?,
        format!("mean_abs={} flip={} blur={}", g(abs), g(flip), g(blur)),
    ))
}

fn worst(out: &mut Outcome, s: Status, scene: &str, cp: &str, detail: &str) {
    if s > out.0 {
        *out = (s, format!("{scene}/{cp} {detail}"));
    }
}
pub fn checkpoint(a: &Args, ev: &Evidence) -> Result<Outcome> {
    let repeats = a
        .opts
        .get("repeats")
        .map(|v| v.parse::<usize>())
        .transpose()?;
    if repeats == Some(0) {
        return Err("--repeats must be at least 1".into());
    }
    ev.write("references.txt", "reference images are not locked\n")?;
    if a.dry() {
        return ev.dry(a);
    }
    let source = a.fixture().ok_or("pass --fixture")?.join("repeats.csv");
    let mut groups = Vec::<(&str, &str, Vec<f64>, Vec<f64>)>::new();
    let rows = read(&source)?;
    for row in &rows {
        let (s, c) = (field(row, "scene")?, field(row, "checkpoint")?);
        let i = groups
            .iter()
            .position(|(scene, cp, _, _)| *scene == s && *cp == c)
            .unwrap_or_else(|| {
                groups.push((s, c, vec![], vec![]));
                groups.len() - 1
            });
        groups[i].2.push(num(row, "blur_rel")?);
        groups[i].3.push(num(row, "flip_mean")?);
    }
    if groups.is_empty() {
        return Err("no checkpoint rows".into());
    }
    let mut overall = (Pass, format!("{} checkpoints within band", groups.len()));
    let mut scored = vec![];
    for (s, c, blurs, flips) in groups {
        let n = blurs.len();
        if let Some(r) = repeats {
            if n != r {
                return Err(format!("{s}/{c} has {n} repeats, expected {r}").into());
            }
        }
        let (b0, b) = bounds(&blurs);
        let (f0, f) = bounds(&flips);
        let (status, detail) = if n < 2 {
            (Unsure, "one sample".into())
        } else {
            (line(b, f)?, format!("blur={} flip={}", g(b), g(f)))
        };
        worst(&mut overall, status, s, c, &detail);
        scored.push(Row::from([
            ("scene".into(), s.into()),
            ("checkpoint".into(), c.into()),
            ("status".into(), status.name().into()),
            ("detail".into(), detail),
            ("blur_spread".into(), precision(b - b0, 6)),
            ("flip_spread".into(), precision(f - f0, 6)),
            ("repeats".into(), n.to_string()),
        ]));
    }
    ev.record(a)?;
    write(
        ev,
        "checkpoints.csv",
        "scene,checkpoint,status,detail,blur_spread,flip_spread,repeats",
        &scored,
    )?;
    ev.write("numbers.csv", fs::read(source)?)?;
    if ev.dir.join("reference").exists() {
        return Err("refused to keep a reference image".into());
    }
    Ok(overall)
}

fn pictures(rows: &[Row]) -> Result<Value> {
    let mut result = json!({"mean_abs":null,"flip_mean":null,"blur_rel":null});
    if rows.len() < 2
        || rows
            .iter()
            .any(|r| r.get("image").is_none_or(|s| s.trim().is_empty()))
    {
        return Ok(result);
    }
    let first = Image::read(Path::new(&rows[0]["image"]))?;
    let mut samples = [vec![], vec![], vec![]];
    for row in &rows[1..] {
        let other = Image::read(Path::new(&row["image"]))?;
        for (series, x) in samples.iter_mut().zip(first.compare(&other, None)?) {
            series.push(x);
        }
    }
    for (metric, series) in METRICS.into_iter().zip(samples) {
        let (lo, hi) = bounds(&series);
        result[metric] = json!({"min":lo,"max":hi,"spread":hi});
    }
    Ok(result)
}

pub fn summarize(ev: &Evidence, rows: &[Row], limit: u32) -> Result<Outcome> {
    let values = rows
        .iter()
        .map(|r| num(r, "frame_ms"))
        .collect::<Result<Vec<_>>>()?;
    let (lo, hi) = bounds(&values);
    let spread = hi - lo;
    let mean = values.iter().sum::<f64>() / f64::from(u32::try_from(rows.len())?);
    let mut settled = true;
    let mut max = 0_u32;
    let mut numbers = "repeat,frame_ms,settled,settle_frames\n".to_owned();
    for row in rows {
        let count = num(row, "settle_frames")?
            .trunc()
            .to_string()
            .parse::<u32>()?;
        max = max.max(count);
        settled &= matches!(
            field(row, "settled")?.trim().to_lowercase().as_str(),
            "yes" | "1" | "true"
        );
        writeln!(
            numbers,
            "{},{},{},{}",
            field(row, "repeat")?,
            row["frame_ms"],
            row["settled"],
            row["settle_frames"]
        )?;
    }
    let mut payload = pictures(rows)?;
    payload["repeats"] = json!(rows.len());
    payload["settle_limit"] = json!(limit);
    payload["settle_frames_max"] = json!(max);
    payload["frame_ms"] = json!({"min":lo,"max":hi,"mean":mean,"spread":spread});
    ev.write(
        "spread.json",
        serde_json::to_string_pretty(&payload)? + "\n",
    )?;
    ev.write("numbers.csv", numbers + &format!("# spread,{spread}\n"))?;
    write(
        ev,
        "repeats.csv",
        "repeat,frame_ms,settled,settle_frames,image",
        rows,
    )?;
    if !settled || max > limit {
        return Ok((
            Unsure,
            format!("cold start did not settle within {limit} frames"),
        ));
    }
    if rows.len() < 2 {
        return Ok((Unsure, "one sample".into()));
    }
    Ok((Pass, format!("spread frame_ms={}", g(spread))))
}
fn settle(a: &Args) -> Result<u32> {
    let n = a.get("settle-frames", "600").parse()?;
    if n == 0 {
        return Err("settle frames must be at least 1".into());
    }
    Ok(n)
}

pub fn noise(a: &Args, ev: &mut Evidence) -> Result<Outcome> {
    let repeats = a.need("repeats")?.parse::<usize>()?;
    if repeats == 0 {
        return Err("missing --repeats".into());
    }
    let limit = settle(a)?;
    if a.fixture().is_none() {
        a.need("base")?;
        a.need("scene")?;
        a.need("checkpoint")?;
        a.display()?;
    }
    if a.dry() {
        ev.write("capture.json", CAPTURE)?;
        return ev.dry(a);
    }
    let mut sha = a.get("sha", "HEAD").to_owned();
    let mut base = String::new();
    if a.fixture().is_none() || !a.has("sha") {
        git::fetch(a.repo())?;
        sha = git::resolve(a.repo(), &sha)?;
        *ev = Evidence::new(a, "noise-floor", &sha)?;
        ev.refs.push(("sha", sha.clone()));
        if let Some(b) = a.opts.get("base") {
            base = git::resolve(a.repo(), b)?;
            ev.refs.push(("base", base.clone()));
        }
    }
    ev.record(a)?;
    ev.write("capture.json", CAPTURE)?;
    if let Some(dir) = a.fixture() {
        let mut rows = read(&dir.join("repeats.csv"))?;
        if rows.len() != repeats {
            return Err(
                format!("fixture has {} repeats, --repeats is {repeats}", rows.len()).into(),
            );
        }
        for row in &mut rows {
            if let Some(path) = row.get_mut("image").filter(|s| !s.is_empty()) {
                *path = dir.join(path.as_str()).display().to_string();
            }
        }
        return summarize(ev, &rows, limit);
    }
    let digest = match git::before_live(a, ev, &base, &sha, &a.keys)? {
        Ok(d) => d,
        Err(out) => return Ok(out),
    };
    let rows = live::repeat(
        a,
        ev,
        Path::new(a.get("binary", "target/release/genos-lighting")),
        repeats,
        limit,
    )?;
    let out = summarize(ev, &rows, limit)?;
    git::store(a, ev, &sha, &digest, &out)?;
    Ok(out)
}

pub fn metrics(row: &mut Row, ev: &Evidence, left: &Path, right: &Path) -> Result<()> {
    let path = ev.dir.join(format!(
        "{}-{}-diff.png",
        field(row, "scene")?,
        field(row, "checkpoint")?
    ));
    if path.parent() != Some(ev.dir.as_path()) {
        return Err("invalid scene or checkpoint".into());
    }
    let values = Image::read(left)?.compare(&Image::read(right)?, Some(&path))?;
    for (k, v) in METRICS.into_iter().zip(values) {
        row.insert(k.into(), precision(v, 6));
    }
    Ok(())
}

fn views(ev: &Evidence, path: &Path, rows: &[Row]) -> Result<Outcome> {
    if rows.is_empty() {
        return Err("no views".into());
    }
    if !path.is_file() {
        return Err(format!("missing noise floor {}", path.display()).into());
    }
    let floor: Value = serde_json::from_slice(&fs::read(path)?)?;
    let factor = conf("noise_multiple")?;
    let judge = |x: f64, spread: f64| {
        if x <= spread {
            Pass
        } else if spread <= 0. || x < spread * factor {
            Unsure
        } else {
            Fail
        }
    };
    let frame = floor["frame_ms"]["spread"]
        .as_f64()
        .ok_or("noise floor has no frame_ms spread")?;
    let mut overall = (Pass, String::new());
    let mut scenes: Vec<(&str, Status)> = vec![];
    let mut scored = vec![];
    for row in rows {
        let (s, c) = (field(row, "scene")?, field(row, "checkpoint")?);
        let delta = num(row, "head_ms")? - num(row, "base_ms")?;
        let mut status = judge(delta, frame);
        let ms = format!("delta_ms={}", g(delta));
        let mut detail = ms.clone();
        let mut picture = false;
        for key in METRICS {
            let Some(raw) = row.get(key).map(|v| v.trim()).filter(|v| !v.is_empty()) else {
                continue;
            };
            picture = true;
            if let Some(spread) = floor[key]["spread"].as_f64() {
                status = status.max(judge(raw.parse()?, spread));
                write!(detail, " {key}={raw}")?;
            } else {
                status = status.max(Unsure);
                write!(detail, " {key}=no-floor")?;
            }
        }
        if !picture {
            status = status.max(Unsure);
            detail += " no picture";
        }
        if let Some((_, old)) = scenes.iter_mut().find(|(scene, _)| *scene == s) {
            *old = (*old).max(status);
        } else {
            scenes.push((s, status));
        }
        worst(&mut overall, status, s, c, &detail);
        scored.push(Row::from([
            ("scene".into(), s.into()),
            ("checkpoint".into(), c.into()),
            ("status".into(), status.name().into()),
            ("detail".into(), detail),
            ("delta_ms".into(), ms),
        ]));
    }
    if overall.0 == Pass {
        overall.1 = format!("{} scenes within noise", scenes.len());
    }
    let scene_rows = scenes
        .into_iter()
        .map(|(s, status)| {
            Row::from([
                ("scene".into(), s.to_owned()),
                ("status".into(), status.name().into()),
            ])
        })
        .collect::<Vec<_>>();
    write(ev, "scenes.csv", "scene,status", &scene_rows)?;
    write(
        ev,
        "views.csv",
        "scene,checkpoint,status,detail,delta_ms",
        &scored,
    )?;
    write(
        ev,
        "numbers.csv",
        "scene,checkpoint,base_ms,head_ms,mean_abs,flip_mean,blur_rel",
        rows,
    )?;
    Ok(overall)
}

pub fn ab(a: &Args, ev: &mut Evidence) -> Result<Outcome> {
    if !a.has("base") || !a.has("head") {
        return Err("missing BASE or HEAD".into());
    }
    if a.dry() {
        return ev.dry(a);
    }
    let floor = a.opts.get("noise-floor").map(absolute).transpose()?;
    if let Some(dir) = a.fixture() {
        ev.record(a)?;
        let mut rows = read(&dir.join("views.csv"))?;
        for row in &mut rows {
            let stem = format!("{}-{}", field(row, "scene")?, field(row, "checkpoint")?);
            let left = dir.join(format!("{stem}-base.png"));
            let right = dir.join(format!("{stem}-head.png"));
            if left.is_file() && right.is_file() {
                metrics(row, ev, &left, &right)?;
            }
        }
        return views(ev, &floor.unwrap_or_else(|| dir.join("spread.json")), &rows);
    }
    if !a.has("live") {
        return Err("pass --fixture or --live".into());
    }
    a.display()?;
    let repeats = a.get("repeats", "3").parse::<usize>()?;
    if floor.is_none() {
        if repeats < 2 {
            return Err("measured noise floor needs at least 2 repeats".into());
        }
        if a.has("scene") != a.has("checkpoint") {
            return Err("pass both --scene and --checkpoint for the measured noise floor".into());
        }
    }
    let limit = settle(a)?;
    git::fetch(a.repo())?;
    let base = git::resolve(a.repo(), a.need("base")?)?;
    let head = git::resolve(a.repo(), a.get("sha", a.need("head")?))?;
    *ev = Evidence::new(a, "ab", &head)?;
    ev.refs = vec![("base", base.clone()), ("head", head.clone())];
    ev.record(a)?;
    let mut keys = vec![
        format!("ab:{base}"),
        format!("ab:{head}"),
        floor.as_ref().map_or_else(
            || "floor:measured".to_owned(),
            |p| format!("floor:{}", p.display()),
        ),
        if floor.is_some() {
            "repeats:".into()
        } else {
            format!("repeats:{repeats}")
        },
    ];
    keys.extend(a.keys.iter().cloned());
    let digest = match git::before_live(a, ev, &base, &head, &keys)? {
        Ok(d) => d,
        Err(out) => return Ok(out),
    };
    let first = live::build(a, ev, "base", &base)?;
    let path = if let Some(path) = floor {
        path
    } else {
        let measured = Evidence {
            dir: ev.dir.join("noise-floor"),
            refs: vec![],
        };
        let samples = live::repeat(a, &measured, &first, repeats, limit)?;
        let (status, reason) = summarize(&measured, &samples, limit)?;
        measured.write(
            "source.txt",
            format!(
                "base {}\nsha {base}\nscene {}\ncheckpoint {}\nrepeats {repeats}\n",
                a.need("base")?,
                a.get("scene", "stress"),
                a.get("checkpoint", "hall")
            ),
        )?;
        if status != Pass {
            return Ok((status, format!("base noise floor {reason}")));
        }
        measured.dir.join("spread.json")
    };
    let second = live::build(a, ev, "head", &head)?;
    let result = views(ev, &path, &live::capture_views(a, ev, &first, &second)?)?;
    git::store(a, ev, &head, &digest, &result)?;
    Ok(result)
}
