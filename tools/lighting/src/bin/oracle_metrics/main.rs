use genos_json::{encode, float, string, Value};
use genos_lighting_tools::{
    args, count, files,
    frame::{ceiling, depth, error, linear, Frame},
    grid, image, mean, median, number, rounded, Result,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
type Map = BTreeMap<String, Value>;
type Sequence = BTreeMap<usize, Frame>;
fn obj(m: Map) -> Value {
    Value::Object(m.into_iter().collect())
}
fn r(x: f64) -> Value {
    float(rounded(x, 4))
}
fn blur(a: &Frame, s: f64) -> Frame {
    let radius = (0..=a.w)
        .take_while(|&i| number(i + 1) <= 3. * s + 0.5)
        .count();
    let weights: Vec<_> = (0..=radius * 2)
        .map(|i| (-number(i.abs_diff(radius)).powi(2) / (2. * s * s)).exp())
        .collect();
    let sum: f64 = weights.iter().sum();
    let pass = |f: &Frame, vertical| {
        Frame::make(a.w, a.h, |x, y| {
            weights
                .iter()
                .enumerate()
                .map(|(i, w)| {
                    let shift =
                        |v: usize, size: usize| (v + i).saturating_sub(radius).min(size - 1);
                    w * if vertical {
                        f.at(x, shift(y, a.h))
                    } else {
                        f.at(shift(x, a.w), y)
                    }
                })
                .sum::<f64>()
                / sum
        })
    };
    pass(&pass(a, false), true)
}
fn blotch(l: &Frame, reference: &Frame) -> f64 {
    let s = number(l.w) / 80.;
    let e = l.diff(reference, false);
    let base = blur(reference, s);
    let offset = mean(&reference.v) * 0.05;
    let diff = blur(&e, s).diff(&blur(&e, 6. * s), true);
    diff.v
        .iter()
        .zip(base.v)
        .map(|(a, b)| a / (b + offset).max(1e-12))
        .sum::<f64>()
        / number(diff.v.len())
}
fn excess(out: &mut Map, live: &Sequence, refs: &Sequence) {
    let (mut worst, mut at, mut run, mut longest, mut steps) = (0., 0, 0, 0, 0);
    for (&i, cur) in refs {
        let Some(prev) = i.checked_sub(1) else {
            continue;
        };
        let (Some(a), Some(b), Some(ref_prev)) = (live.get(&prev), live.get(&i), refs.get(&prev))
        else {
            run = 0;
            continue;
        };
        let (grid_score, step) = grid::score(a, b);
        let e = if step < 0.002 {
            0.
        } else {
            (grid_score - grid::score(ref_prev, cur).0).max(0.)
        };
        steps += 1;
        run = if e > 0.15 { run + 1 } else { 0 };
        longest = longest.max(run);
        if e > worst {
            at = i;
            worst = e;
        }
    }
    if steps > 0 {
        out.extend([
            ("grid_excess_worst".into(), r(worst)),
            ("grid_excess_frame".into(), count(at)),
            ("grid_excess_longest_run".into(), count(longest)),
            ("grid_excess_steps".into(), count(steps)),
        ]);
    }
}
fn temporal(out: &mut Map, dir: &Path, gi: &str) -> Result<Sequence> {
    let mut tiles = Sequence::new();
    let mut prev: Option<Frame> = None;
    let mut shares = vec![];
    if !dir.exists() {
        return Ok(tiles);
    }
    for path in files(dir, "png", false)? {
        let Some(s) = path
            .file_stem()
            .and_then(|n| n.to_str())
            .and_then(|s| s.strip_prefix("live-"))
        else {
            continue;
        };
        let f = Frame::load(&path, linear)?;
        if let Some(p) = prev {
            let change = f.diff(&p, true).tiles(8);
            shares.push(
                number(change.v.iter().filter(|&&x| x < 1. / 255.).count())
                    / number(change.v.len().max(1)),
            );
        }
        prev = Some(f);
        tiles.insert(s.parse()?, Frame::display(&path)?.tiles(8));
    }
    if tiles.len() >= 2 {
        let stats = grid::analyse(&tiles.values().cloned().collect::<Vec<_>>(), 0.02, 1);
        for k in [
            "frames",
            "grid_worst",
            "grid_worst_frame",
            "grid_longest_run",
        ] {
            out.insert(k.into(), stats.get(k).ok_or("missing grid metric")?.clone());
        }
        let share = rounded(mean(&shares), 4);
        let mut unchanged = vec![("px_share".into(), float(share))];
        let refresh = column(gi, "cache_entries_refreshed");
        if !refresh.is_empty() {
            let avg = mean(&refresh);
            unchanged.extend([
                ("refreshes".into(), float(avg.round_ties_even())),
                (
                    "refreshes_unchanged".into(),
                    float((avg * share).round_ties_even()),
                ),
            ]);
            out.insert(
                "lighting_ms_p50_lavapipe".into(),
                float(rounded(median(&mut column(gi, "lighting_ms")), 1)),
            );
        }
        out.insert("unchanged".into(), Value::Object(unchanged));
    }
    Ok(tiles)
}
fn column(csv: &str, key: &str) -> Vec<f64> {
    let mut lines = csv.lines();
    let Some(i) = lines
        .next()
        .and_then(|line| line.split(',').position(|k| k.trim() == key))
    else {
        return vec![];
    };
    lines
        .filter_map(|line| line.split(',').nth(i)?.trim().parse().ok())
        .collect()
}
fn summary(s: &mut Map, key: &str, v: &[f64]) {
    if v.is_empty() {
        return;
    }
    s.insert(format!("{key}_mean"), r(mean(v)));
    if key == "energy" {
        s.insert(
            "energy_min".into(),
            r(v.iter().copied().fold(f64::INFINITY, f64::min)),
        );
    } else {
        s.insert(
            format!("{key}_worst"),
            r(v.iter().copied().fold(0., f64::max)),
        );
    }
}
fn errors(s: &mut Map, key: &str, per: &[(usize, f64)], switch: bool) {
    let Some(&(last, settled)) = per.last() else {
        return;
    };
    let field = format!("{key}_err_near");
    s.insert(format!("{key}_frames"), count(per.len()));
    let worst = per
        .iter()
        .rev()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or(&per[0]);
    s.insert(format!("{field}_worst_frame"), count(worst.0));
    summary(s, &field, &per.iter().map(|p| p.1).collect::<Vec<_>>());
    if switch {
        s.insert(
            "frames_to_ref".into(),
            count(
                per.iter()
                    .find(|p| p.1 <= 1.1 * settled + 1e-4)
                    .map_or(last, |p| p.0),
            ),
        );
        s.insert(
            format!("{field}_by_frame"),
            Value::Object(per.iter().map(|(i, e)| (i.to_string(), r(*e))).collect()),
        );
    }
}
struct Spec {
    frame: usize,
    l: Frame,
    reference: Frame,
    mask: Vec<bool>,
    depth: Option<Frame>,
}
impl Spec {
    fn error(&self, col: Option<usize>) -> f64 {
        let (mut num, mut den) = (0., 1e-6);
        for (i, &v) in self.reference.v.iter().enumerate() {
            if !self.mask[i]
                || col.is_some_and(|c| {
                    !(c * self.l.w / 5..(c + 1) * self.l.w / 5).contains(&(i % self.l.w))
                })
            {
                continue;
            }
            let w = self.depth.as_ref().map_or(1., |d| 1. / d.v[i].max(0.5));
            num += w * (self.l.v[i] - v).abs();
            den += w * v;
        }
        num / den
    }
}
fn spec(s: &mut Map, name: &str, frames: &[Spec]) {
    let Some(first) = frames.first() else {
        s.insert("spec_mask".into(), string("missing"));
        return;
    };
    errors(
        s,
        "spec",
        &frames
            .iter()
            .map(|f| (f.frame, f.error(None)))
            .collect::<Vec<_>>(),
        name == "gloss-switch",
    );
    let mut union = vec![false; first.mask.len()];
    let mut n = 0;
    for f in frames {
        for (m, &v) in union.iter_mut().zip(&f.mask) {
            *m |= v;
            n += usize::from(v);
        }
    }
    s.insert(
        "spec_mask_share".into(),
        r(number(n) / number(union.len() * frames.len())),
    );
    let pixels: Vec<_> = (0..union.len()).filter(|&i| union[i]).collect();
    let step = |pick: fn(&Spec) -> &Frame| {
        frames
            .windows(2)
            .map(|p| {
                let a = pick(&p[0]);
                let b = pick(&p[1]);
                pixels.iter().map(|&i| (a.v[i] - b.v[i]).abs()).sum::<f64>()
                    / number(pixels.len().max(1))
            })
            .fold(0., f64::max)
    };
    s.insert(
        "spec_pop".into(),
        r(step(|f| &f.l) - step(|f| &f.reference)),
    );
    if name == "gloss-sweep" {
        s.insert(
            "spec_err_near_by_roughness".into(),
            Value::Object(
                ["0.05", "0.2", "0.4", "0.6", "0.9"]
                    .iter()
                    .enumerate()
                    .map(|(i, k)| {
                        (
                            (*k).into(),
                            r(mean(
                                &frames.iter().map(|f| f.error(Some(i))).collect::<Vec<_>>(),
                            )),
                        )
                    })
                    .collect(),
            ),
        );
    }
}
fn energy_ratio(l: &Frame, reference: &Frame, mask: &Frame) -> f64 {
    let sum = |f: &Frame| {
        f.v.iter()
            .zip(&mask.v)
            .filter(|(_, m)| **m == 0.)
            .map(|(v, _)| *v)
            .sum::<f64>()
    };
    if mask.v.iter().all(|&m| m > 0.) {
        1.
    } else {
        sum(l) / sum(reference).max(1e-9)
    }
}
fn reference_stem(path: &Path) -> Option<&str> {
    path.file_stem()?
        .to_str()?
        .strip_suffix("-reference")
        .filter(|s| s.starts_with('f'))
}
fn scenario(root: &Path, name: &str) -> Result<Value> {
    let mut s = Map::new();
    let gi = fs::read_to_string(root.join(format!("gi/{name}-frames.csv"))).unwrap_or_default();
    let live = temporal(&mut s, &root.join("temporal").join(name), &gi)?;
    let dir = root.join("oracle").join(name);
    let mut refs = Sequence::new();
    let (mut per, mut plain, mut blots, mut energy, mut mids, mut specs) =
        (vec![], vec![], vec![], vec![], vec![], vec![]);
    let (mut max_clip, mut frac) = (0, 0f64);
    if dir.exists() {
        for path in files(&dir, "png", false)? {
            let Some(stem) = reference_stem(&path) else {
                continue;
            };
            let frame = stem[1..].parse()?;
            let ref_rgb = image(&path)?;
            refs.insert(
                frame,
                Frame::from_rgb(&ref_rgb, |p| genos_lighting_tools::frame::luma(p) / 255.).tiles(8),
            );
            let sibling = |k: &str| dir.join(format!("{stem}-{k}.png"));
            if !sibling("live").exists() {
                continue;
            }
            let rgb = image(&sibling("live"))?;
            let l = Frame::from_rgb(&rgb, linear);
            let reference = Frame::from_rgb(&ref_rgb, linear);
            let clipped = Frame::from_rgb(&rgb, ceiling);
            let num_clipped = clipped.v.iter().filter(|&&v| v > 0.).count();
            max_clip = max_clip.max(num_clipped);
            frac = frac.max(number(num_clipped) / number(l.v.len()));
            let mut mask = clipped.resize(&reference, true);
            for (m, v) in mask.v.iter_mut().zip(Frame::from_rgb(&ref_rgb, ceiling).v) {
                *m *= v;
            }
            let dist = sibling("depth")
                .exists()
                .then(|| Frame::load(&sibling("depth"), depth))
                .transpose()?;
            let (near, plain_error) = error(&l, &reference, dist.as_ref(), &mask, false);
            per.push((frame, near));
            plain.push(plain_error);
            if l.size() != reference.size() {
                continue;
            }
            blots.push(blotch(&l, &reference));
            energy.push(energy_ratio(&l, &reference, &mask));
            if name.starts_with("slant") {
                mids.push(error(&l.mid(), &reference.mid(), None, &mask.mid(), false).1);
            }
            if name.starts_with("gloss-") && sibling("reference-spec").exists() {
                let sp = Frame::load(&sibling("reference-spec"), linear)?;
                if sp.size() == reference.size() {
                    let selected = reference
                        .v
                        .iter()
                        .enumerate()
                        .map(|(i, &v)| v > 1e-4 && sp.v[i] >= 0.2 * v && mask.v[i] == 0.)
                        .collect();
                    let depth = dist.map(|x| x.resize(&reference, true));
                    specs.push(Spec {
                        frame,
                        l,
                        reference,
                        mask: selected,
                        depth,
                    });
                }
            }
        }
    }
    summary(&mut s, "blotch", &blots);
    summary(&mut s, "energy", &energy);
    summary(&mut s, "slant_mid_err", &mids);
    excess(&mut s, &live, &refs);
    if !per.is_empty() {
        errors(
            &mut s,
            "ref",
            &per,
            matches!(name, "switch" | "lamps-switch"),
        );
        s.extend([
            ("ref_err_mean".into(), r(mean(&plain))),
            ("over_ceiling_px".into(), count(max_clip)),
            ("over_ceiling_frac".into(), r(frac)),
            ("over_ceiling_ok".into(), Value::Bool(max_clip == 0)),
        ]);
    }
    if name.starts_with("gloss-") {
        spec(&mut s, name, &specs);
        let mut times = column(&gi, "spec_ms");
        if !times.is_empty() {
            s.insert(
                "spec_ms_p50_lavapipe".into(),
                float(rounded(median(&mut times), 2)),
            );
        }
    }
    Ok(obj(s))
}
fn score(root: &Path) -> Result<Value> {
    let mut names = BTreeSet::new();
    for folder in ["temporal", "oracle"] {
        let dir = root.join(folder);
        if dir.is_dir() {
            for entry in fs::read_dir(dir)? {
                names.insert(entry?.file_name().to_string_lossy().into_owned());
            }
        }
    }
    let mut out = vec![];
    for n in names {
        let v = scenario(root, &n)?;
        out.push((n, v));
    }
    Ok(Value::Object(out))
}
mod checks;
fn main() -> Result {
    let help = "oracle_metrics OUT | --self-test";
    let Some(a) = args(help) else {
        return Ok(());
    };
    if a == ["--self-test"] {
        return checks::run();
    }
    if a.len() != 1 {
        return Err(help.into());
    }
    println!("{}", encode(&score(Path::new(&a[0]))?));
    Ok(())
}
