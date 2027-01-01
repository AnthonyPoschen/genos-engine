use genos_json::{array, encode, float, object, string, Value};
use genos_lighting_tools::{
    args,
    captures::{darker, find, marks, report, rows, save, Row},
    count,
    frame::{depth, error, linear, Frame},
    image, number, option, rounded, Result,
};
use std::{collections::BTreeMap, path::Path};

fn trace(text: &str) -> Vec<Row<'_>> {
    let mut by_frame = BTreeMap::new();
    for row in rows(text, "lightingsc ") {
        if ["near", "full", "rays", "partial", "sets", "extra"]
            .iter()
            .all(|k| row.contains_key(k))
            && by_frame
                .get(&row["frame"])
                .is_none_or(|r: &Row| r["rays"] <= row["rays"])
        {
            by_frame.insert(row["frame"], row);
        }
    }
    by_frame.into_values().collect()
}
fn filled(rows: &[Row], start: usize) -> Value {
    rows.iter()
        .find(|r| {
            r["frame"] < start && r["near"] > 0 && number(r["full"]) >= 0.95 * number(r["near"])
        })
        .map_or(Value::Null, |r| count(r["frame"]))
}
fn window(rows: &[Row], lo: usize, hi: usize) -> Value {
    let rows: Vec<_> = rows
        .iter()
        .filter(|r| (lo..=hi).contains(&r["frame"]))
        .collect();
    if rows.is_empty() {
        return Value::Null;
    }
    let avg = |floor| {
        let mut sum = 0;
        let mut n = 0;
        for r in &rows {
            if r["rays"] >= floor {
                sum += r["rays"];
                n += 1;
            }
        }
        float((number(sum) / number(n.max(1))).round_ties_even())
    };
    let sum = |k: &str| count(rows.iter().map(|r| r[k]).sum());
    object([
        ("frames", count(rows.len())),
        (
            "peak",
            count(rows.iter().map(|r| r["rays"]).max().unwrap_or(0)),
        ),
        ("mean", avg(0)),
        ("mean_above_1k", avg(1000)),
        ("partial", sum("partial")),
        ("sets", sum("sets")),
        ("extra", sum("extra")),
    ])
}
fn summary(still: &[(usize, f64)], rows: &[Row], end: usize) -> Value {
    let closest = |target| {
        still
            .iter()
            .min_by_key(|s| s.0.abs_diff(target))
            .map_or(Value::Null, |&(f, n)| {
                object([
                    ("frame", count(f)),
                    ("near", float(n)),
                    ("asked", count(target)),
                ])
            })
    };
    let summary = object([
        ("frames_to_95_near", filled(rows, end)),
        ("f40", closest(40)),
        ("f80", closest(80)),
        ("f160", closest(160)),
        (
            "still",
            array(
                still
                    .iter()
                    .map(|&(f, n)| object([("frame", count(f)), ("near", float(n))]))
                    .collect(),
            ),
        ),
    ]);
    summary
}
fn score(dir: &Path, reference: &Path, label: &str, log: &Path) -> Result<Value> {
    let text = report(log, dir)?;
    let rows = trace(&text);
    let marks = marks(&text);
    let start = marks.iter().find(|m| m.0 == "move_start").map(|m| m.1);
    let lamp = text
        .lines()
        .filter_map(|l| {
            l.split_once("LAMP3 index=")?
                .1
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .next_back();
    let rgb = image(reference)?;
    let r = Frame::from_rgb(&rgb, linear);
    let colour = Frame::from_rgb(&rgb, |p| {
        f64::from(
            p[..3]
                .iter()
                .zip([28, 36, 48])
                .all(|(&v, target)| v.abs_diff(target) <= 2),
        )
    });
    let mut still = vec![];
    let mut moving = vec![];
    for (tag, f) in marks {
        let prefix = format!("{tag}-f{f:04}");
        let name = format!("{prefix}-full.png");
        let path = dir.join(&name);
        if tag == "albedo" || !path.exists() {
            continue;
        }
        let l = Frame::load(&path, linear)?;
        let dp = dir.join(format!("{prefix}-depth.png"));
        let d = if dp.exists() {
            Frame::load(&dp, depth)?
        } else {
            Frame::make(l.w, l.h, |_, _| 5.)
        };
        let mut sky = colour.clone();
        if d.size() == r.size() {
            for (v, &distance) in sky.v.iter_mut().zip(&d.v) {
                if distance >= 49.5 {
                    *v = 1.;
                }
            }
        }
        let near = rounded(error(&l, &r, Some(&d), &sky, true).0, 4);
        if tag == "still" {
            still.push((f, near));
        } else {
            moving.push(object([
                ("tag", string(tag)),
                ("frame", count(f)),
                ("near", float(near)),
                ("full", string(name)),
            ]));
        }
    }
    let end = start.unwrap_or(usize::MAX);
    let summary = summary(&still, &rows, end);
    let mut fields = vec![
        ("label", string(label)),
        ("still", summary),
        ("move_shots", array(moving)),
        ("lamp_index", lamp.map_or(Value::Null, count)),
        ("trace_rows", count(rows.len())),
        ("move_start", start.map_or(Value::Null, count)),
        ("still_trace", window(&rows, 0, end)),
    ];
    if let Some(f) = start {
        fields.push(("move_trace", window(&rows, f, f + 40)));
        fields.push((
            "move_frames",
            array(
                rows.iter()
                    .filter(|r| (f..=f + 40).contains(&r["frame"]))
                    .map(|r| {
                        object(
                            ["frame", "partial", "sets", "extra", "rays", "near", "full"]
                                .map(|k| (k, count(r[k]))),
                        )
                    })
                    .collect(),
            ),
        ));
    }
    Ok(Value::Object(
        fields.into_iter().map(|(k, v)| (k.into(), v)).collect(),
    ))
}
fn lamp(off: &Path, on: &Path, reference: &str, heat: Option<&Path>) -> Result<Value> {
    let alb = find(on, "albedo", "albedo")?.or(find(off, "albedo", "albedo")?);
    let mut pairs = vec![];
    let mut result = vec![("reference".into(), string(reference))];
    for tag in ["mid", "stop", "after", "hold"] {
        let (Some(a), Some(b)) = (find(on, tag, "full")?, find(off, tag, "full")?) else {
            continue;
        };
        let name = |path: &Path| string(path.file_name().unwrap_or_default().to_string_lossy());
        let replace = |path: &Path, kind: &str| {
            std::path::PathBuf::from(
                path.to_string_lossy()
                    .replace("-full.png", &format!("-{kind}.png")),
            )
        };
        let dist = replace(&a, "depth");
        let heat = heat.filter(|_| tag == "mid");
        let compare = |x: &Path, y: &Path, h| darker(x, y, Some(&dist), alb.as_deref(), None, h);
        let mut item = vec![
            ("tag".into(), string(tag)),
            ("on".into(), name(&a)),
            ("off".into(), name(&b)),
            ("red_box".into(), compare(&a, &b, heat)?),
        ];
        let (x, y) = (replace(&a, "direct"), replace(&b, "direct"));
        if x.exists() && y.exists() {
            item.push(("direct_red_box".into(), compare(&x, &y, None)?));
        }
        if let Some(path) = heat {
            result.push(("heatmap".into(), string(path.to_string_lossy())));
        }
        pairs.push(Value::Object(item));
    }
    result.push(("pairs".into(), array(pairs)));
    Ok(Value::Object(result))
}
fn self_test() {
    let text="MARK still frame=40\nLAMP3 index=3 dist2=0\nlightingsc gfx frame 1 extra 1 partial 0 sets 1 rays 100 near 100 full 10\nlightingsc gfx frame 4 extra 0 partial 3 sets 1 rays 50 near 100 full 96\nlightingsc gfx frame 4 extra 0 partial 0 sets 0 rays 0 near 0 full 0";
    let rows = trace(text);
    assert_eq!(filled(&rows, 5), count(4));
    assert_eq!(filled(&rows, 4), Value::Null);
    assert_eq!(rows[1]["rays"], 50);
    assert_eq!(marks(text), [("still", 40)]);
    assert_eq!(window(&rows, 1, 4).get("partial"), Some(&count(3)));
    let r = Frame::make(32, 32, |_, _| 0.3);
    let d = Frame::make(32, 32, |x, _| if x < 16 { 1. } else { 20. });
    let sky = Frame::make(32, 32, |x, _| f64::from(x >= 28));
    let measure = |near| {
        error(
            &Frame::make(32, 32, |x, _| if (x < 16) == near { 0.45 } else { 0.3 }),
            &r,
            Some(&d),
            &sky,
            true,
        )
        .0
    };
    assert!(measure(true) > 3. * measure(false));
    assert!(error(&r, &r, Some(&d), &sky, true).0 < 1e-6);
    println!("self-test ok");
}
fn main() -> Result {
    let help="fill_curve --self-test | score OUT --reference PNG --label NAME --log LOG --json FILE | lamp OFF_DIR ON_DIR --reference PNG [--heatmap PNG]";
    let Some(mut a) = args(help) else {
        return Ok(());
    };
    if a == ["--self-test"] {
        self_test();
        return Ok(());
    }
    let reference = option(&mut a, "--reference", "")?;
    if reference.is_empty() {
        return Err(help.into());
    }
    let label = option(&mut a, "--label", "")?;
    let log = option(&mut a, "--log", "")?;
    let json = option(&mut a, "--json", "")?;
    let heat = option(&mut a, "--heatmap", "")?;
    let result = match a.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["score", dir] if !label.is_empty() && !log.is_empty() && !json.is_empty() => {
            let r = score(
                Path::new(dir),
                Path::new(&reference),
                &label,
                Path::new(&log),
            )?;
            save(Path::new(&json), format!("{}\n", encode(&r)))?;
            r
        }
        ["lamp", off, on] => lamp(
            Path::new(off),
            Path::new(on),
            &reference,
            (!heat.is_empty()).then(|| Path::new(&heat)),
        )?,
        _ => return Err(help.into()),
    };
    println!("{}", encode(&result));
    Ok(())
}
