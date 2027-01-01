use clap::Parser;
use genos_character::{
    layer_gaps::load,
    skin::{mirror, weights, Nearest, FINGERS},
    Result,
};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::PathBuf, process::ExitCode};
/// Check skin normalization, leakage between digits or limbs, rigidity and mirror symmetry.
#[derive(Parser)]
struct Args {
    /// Bound mesh JSON
    bound: PathBuf,
    /// Maximum total bleed into unrelated bones
    #[arg(long, default_value_t = 0.01)]
    limit: f64,
}
fn flip(name: &str) -> String {
    for (from, to) in [("_l", "_r"), ("_r", "_l")] {
        if let Some(base) = name.strip_suffix(from) {
            return format!("{base}{to}");
        }
    }
    name.into()
}
fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let m = load(&args.bound)?;
    let doc: Value = serde_json::from_slice(&fs::read(&args.bound)?)?;
    let w: BTreeMap<_, _> = weights(&doc)?.into_iter().collect();
    let empty = BTreeMap::new();
    let at = |i: usize| w.get(&m.ids[i]).unwrap_or(&empty);
    let max = w.values().map(BTreeMap::len).max().unwrap_or_default();
    let err = w
        .values()
        .map(|v| (v.values().sum::<f64>() - 1.).abs())
        .fold(0., f64::max);
    let missing = m.ids.iter().filter(|id| !w.contains_key(id)).count();
    let mut ok = max <= 4 && err < 1e-6 && missing == 0;
    println!(
        "influences: at most {max} a vertex, sums off by at most {err:.1e}, {missing} unweighted"
    );
    for side in ["l", "r"] {
        let mut bleed = vec![];
        for digit in FINGERS {
            for i in m.direct(&format!("hand_{side}_{digit}"))? {
                let total = at(i)
                    .iter()
                    .filter(|(b, _)| {
                        FINGERS.iter().any(|&f| {
                            f != digit && (1..=3).any(|k| **b == format!("{f}_{k}_{side}"))
                        })
                    })
                    .map(|(_, v)| v)
                    .sum::<f64>();
                bleed.push((total, m.ids[i]));
            }
        }
        for mode in ["finger", "side"] {
            if mode == "side" {
                bleed.clear();
                let other = if side == "l" { "_r" } else { "_l" };
                for name in ["arm", "leg", "hand"] {
                    for i in m.direct(&format!("{name}_{side}"))? {
                        let total = at(i)
                            .iter()
                            .filter(|(b, _)| b.ends_with(other))
                            .map(|(_, v)| v)
                            .sum();
                        bleed.push((total, m.ids[i]));
                    }
                }
            }
            let count = bleed.iter().filter(|(v, _)| *v > args.limit).count();
            let worst = bleed
                .iter()
                .max_by(|args, b| args.0.total_cmp(&b.0))
                .copied()
                .unwrap_or_default();
            ok &= count == 0;
            println!(
                "{mode} bleed {side}: {count} vertices over {}, worst {:.3} (vertex {})",
                args.limit, worst.0, worst.1
            );
        }
    }
    for part in ["ear", "eyeball"] {
        let mut share = vec![];
        for side in ["l", "r"] {
            let name = format!("{part}_{side}");
            if m.parts.contains_key(&name) {
                for i in m.direct(&name)? {
                    share.push(at(i).get("head").copied().unwrap_or_default());
                }
            }
        }
        let off = share.iter().filter(|x| **x < 1. - 1e-9).count();
        ok &= off == 0;
        println!(
            "{part}: {} of {} on head alone",
            share.len() - off,
            share.len()
        );
    }
    ok &= symmetry(&m, at);
    unused(&doc, &w)?;
    println!("{}", if ok { "PASS" } else { "FAIL" });
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
fn symmetry<'a>(
    m: &genos_character::layer_gaps::Mesh,
    at: impl Fn(usize) -> &'a genos_character::skin::Weights,
) -> bool {
    let tree = Nearest::new(&m.pos);
    let mut worst = 0_f64;
    let mut lone = 0;
    for (i, &p) in m.pos.iter().enumerate() {
        let (j, d) = tree.find(mirror(p));
        if d > 1e-6 {
            lone += 1;
            continue;
        }
        for (u, v) in [(i, j), (j, i)] {
            for (b, x) in at(u) {
                worst = worst.max((x - at(v).get(&flip(b)).copied().unwrap_or_default()).abs());
            }
        }
    }
    println!("mirror: largest difference {worst:.1e}, {lone} unpaired");
    worst < 1e-6 && lone == 0
}
fn unused(doc: &Value, w: &BTreeMap<u64, genos_character::skin::Weights>) -> Result<()> {
    let mut share = BTreeMap::new();
    for row in w.values() {
        for (bone, x) in row {
            *share.entry(bone.as_str()).or_insert(0.) += x;
        }
    }
    let zero: Vec<_> = doc["mesh"]["bones"]
        .as_array()
        .ok_or("missing bones")?
        .iter()
        .filter_map(|b| b["name"].as_str())
        .filter(|b| share.get(*b).copied().unwrap_or_default() < 1e-9)
        .collect();
    println!("bones with no weight: {}", zero.join(", "));
    Ok(())
}
