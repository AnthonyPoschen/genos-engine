use clap::Parser;
use genos_character::{
    layer_gaps::load,
    neck::{rigid, top},
    skin::{smooth, weights, Weights},
    Result, Vec3,
};
use serde_json::{json, Value};
use std::{fs, path::PathBuf};
#[derive(Parser)]
/// Blend adjacent neck weights on a leaning plane and close gaps in place.
struct Args {
    doc: PathBuf,
    #[arg(long, default_value_t = 0.5)]
    tilt: f64,
    #[arg(long, default_value = "1.40,1.72", value_delimiter = ',')]
    zone: Vec<f64>,
    /// Four rising heights for chest, lower neck, upper neck and head.
    #[arg(
        long,
        env = "NECK_KNOTS",
        default_value = "1.46,1.55,1.65,1.78",
        value_delimiter = ','
    )]
    knots: Vec<f64>,
}
const CHAIN: [&str; 4] = ["chest", "neck_1", "neck_2", "head"];
const INDEX: [f64; 4] = [0., 1., 2., 3.];
fn value(w: &Weights, i: usize) -> f64 {
    w.get(CHAIN[i]).copied().unwrap_or_default()
}
fn active(w: &Weights, threshold: f64) -> Vec<usize> {
    (0..4).filter(|&i| value(w, i) > threshold).collect()
}
fn gap(w: &Weights) -> bool {
    active(w, 1e-4).windows(2).any(|p| p[1] > p[0] + 1)
}
fn shift(w: &mut Weights, i: usize, j: usize) {
    let v = w.remove(CHAIN[i]).unwrap_or_default();
    *w.entry(CHAIN[j].into()).or_default() += v;
}
fn order(w: &mut Weights) {
    while gap(w) {
        let on = active(w, 1e-4);
        let lo = on[0];
        let hi = on[on.len() - 1];
        let center = on.iter().map(|&i| INDEX[i] * value(w, i)).sum::<f64>()
            / on.iter().map(|&i| value(w, i)).sum::<f64>();
        if center - INDEX[lo] > INDEX[hi] - center {
            shift(w, lo, lo + 1);
        } else {
            shift(w, hi, hi - 1);
        }
    }
}
fn redistribute(w: &mut Weights, p: Vec3, tilt: f64, zone: &[f64], knots: &[f64]) {
    if value(w, 3) < 0.999 {
        let h = p.y + tilt * (p.z - 0.04);
        let lo = knots.partition_point(|&k| k < h).saturating_sub(1).min(2);
        let f = ((h - knots[lo]) / (knots[lo + 1] - knots[lo])).clamp(0., 1.);
        let total = (0..4).map(|i| value(w, i)).sum::<f64>();
        let mut target = [0.; 4];
        target[lo] = total * (1. - f);
        target[lo + 1] = total * f;
        let fade = smooth(0., 0.025, (p.y - zone[0]).min(zone[1] - p.y));
        for (i, x) in target.into_iter().enumerate() {
            w.insert(CHAIN[i].into(), (1. - fade) * value(w, i) + fade * x);
        }
    }
    w.retain(|_, x| *x > 1e-7);
    order(w);
    if w.len() > 4 {
        let on = active(w, 0.);
        if let Some(&i) = on
            .iter()
            .min_by(|&&a, &&b| value(w, a).total_cmp(&value(w, b)))
        {
            let dest = if i * on.len() < on.iter().sum::<usize>() {
                i + 1
            } else {
                i.saturating_sub(1)
            };
            shift(w, i, dest);
            order(w);
        }
    }
}
fn main() -> Result<()> {
    let args = Args::parse();
    let knots = args.knots;
    if knots.len() != 4 || knots.windows(2).any(|p| p[0] >= p[1]) || args.zone.len() != 2 {
        return Err("expected four increasing knots and two zone heights".into());
    }
    let mesh = load(&args.doc)?;
    let fixed = rigid(&mesh)?;
    let mut doc: Value = serde_json::from_slice(&fs::read(&args.doc)?)?;
    let (mut before, mut after, mut changed, mut worst) = (0, 0, 0, 0_f64);
    for (row, (id, old)) in weights(&doc)?.into_iter().enumerate() {
        let point = mesh.pos[mesh.index[&id]];
        if fixed.contains(&id)
            || point.y < args.zone[0]
            || point.y > args.zone[1]
            || !(old.contains_key("neck_1") || old.contains_key("neck_2"))
        {
            continue;
        }
        before += i32::from(gap(&old));
        let mut w = old.clone();
        redistribute(&mut w, point, args.tilt, &args.zone, &knots);
        let sorted = top(&w);
        let new: Weights = sorted.iter().cloned().collect();
        after += i32::from(gap(&new));
        let delta = old
            .keys()
            .chain(new.keys())
            .map(|k| (old.get(k).unwrap_or(&0.) - new.get(k).unwrap_or(&0.)).abs())
            .fold(0., f64::max);
        if delta > 1e-9 {
            changed += 1;
            worst = worst.max(delta);
            doc["mesh"]["weights"][row][1] = json!(sorted);
        }
    }
    fs::write(args.doc, serde_json::to_vec(&doc)?)?;
    println!("neck weights: {changed} vertices changed (largest weight change {worst:.2}); vertices with a gap in the chain {before} -> {after}");
    Ok(())
}
