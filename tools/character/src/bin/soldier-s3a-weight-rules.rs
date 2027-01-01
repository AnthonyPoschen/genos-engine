use clap::Parser;
use genos_character::{
    layer_gaps::load,
    skin::{batches, smooth, update, weights, Weights, FINGERS},
    Result, Vec3,
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
};
/// Repair skin influences, emitting numbered batches of at most 1000 commands.
#[derive(Parser)]
struct Args {
    /// Auto-weighted mesh JSON
    bound: PathBuf,
    /// Skeleton
    skeleton: PathBuf,
    /// Output prefix
    out: String,
}
fn fade(w: &mut Weights, from: &str, to: &str, t: f64) {
    if let Some(x) = w.get_mut(from) {
        let move_by = *x * t;
        *x -= move_by;
        *w.entry(to.into()).or_default() += move_by;
    }
}
fn free_torso(w: &mut Weights, p: Vec3, root: &[Vec3], side: &str, hip: f64) {
    let pit = root.iter().map(|v| v.y).fold(f64::INFINITY, f64::min);
    let distance = root
        .iter()
        .map(|v| v.distance(p))
        .fold(f64::INFINITY, f64::min);
    let mut freed = 0.;
    for (bone, x) in w.iter_mut() {
        let Some(stem) = bone.strip_suffix(side) else {
            continue;
        };
        let keep = match stem.split('_').next().unwrap_or_default() {
            "upper" | "forearm" | "hand" | "thumb" | "index" | "middle" | "ring" | "pinky" => {
                1. - smooth(0., 0.1, distance)
            }
            "clavicle" => smooth(pit - 0.1, pit, p.y),
            "thigh" => 1. - smooth(hip, hip + 0.1, p.y),
            _ => 1.,
        };
        freed += *x * (1. - keep);
        *x *= keep;
    }
    if freed > 0. {
        let spine = ["chest", "spine", "pelvis", "neck"];
        let total = spine.iter().filter_map(|&n| w.get(n)).sum::<f64>();
        if total > 0. {
            for name in spine {
                if let Some(x) = w.get_mut(name) {
                    *x += freed * *x / total;
                }
            }
        } else {
            *w.entry("chest".into()).or_default() += freed;
        }
    }
}
fn main() -> Result<()> {
    let args = Args::parse();
    let m = load(&args.bound)?;
    let doc: Value = serde_json::from_slice(&fs::read(&args.bound)?)?;
    let skeleton: Value = serde_json::from_slice(&fs::read(&args.skeleton)?)?;
    let mut joints = HashMap::<_, Vec3>::new();
    for b in skeleton["bones"].as_array().ok_or("no bones")? {
        joints.insert(
            b["name"].as_str().ok_or("bone")?,
            serde_json::from_value(b["position"].clone())?,
        );
    }
    let mut sides = HashMap::new();
    let mut digits = HashMap::new();
    let mut rigid = HashSet::new();
    let mut roots = HashMap::new();
    let mut body: HashSet<_> = m.direct("body")?.into_iter().collect();
    let skull: HashSet<_> = m.direct("head")?.into_iter().collect();
    for side in ["l", "r"] {
        for part in ["leg", "arm", "hand"] {
            for v in m.direct(&format!("{part}_{side}"))? {
                sides.insert(v, side);
            }
        }
        for digit in FINGERS {
            for v in m.direct(&format!("hand_{side}_{digit}"))? {
                digits.insert(v, (side, digit));
            }
        }
        for part in ["ear", "eyeball"] {
            let name = format!("{part}_{side}");
            if m.parts.contains_key(&name) {
                rigid.extend(m.direct(&name)?);
            }
        }
        let mut pts = m.points(&format!("arm_{side}"))?;
        pts.truncate(24);
        roots.insert(side, pts);
    }
    for name in m
        .parts
        .keys()
        .filter(|n| ["leg_", "arm_", "hand_"].iter().any(|p| n.starts_with(p)))
    {
        for v in m.direct(name)? {
            body.remove(&v);
        }
    }
    let mut commands = vec![];
    for (id, w) in weights(&doc)? {
        let i = m.index[&id];
        let p = m.pos[i];
        let mut next = w.clone();
        if rigid.contains(&i) {
            next = Weights::from([("head".into(), 1.)]);
        } else if skull.contains(&i) && w.get("neck").is_some_and(|x| *x > 0.) {
            let y = joints["head"].y;
            fade(&mut next, "neck", "head", smooth(y, y + 0.03, p.y));
        } else {
            if let Some(&side) = sides.get(&i) {
                next.retain(|b, _| !b.ends_with(if side == "l" { "_r" } else { "_l" }));
            }
            if let Some(&(side, digit)) = digits.get(&i) {
                let hand = format!("hand_{side}");
                next.retain(|b, _| {
                    b == &hand || (1..=3).any(|k| *b == format!("{digit}_{k}_{side}"))
                });
                if next.is_empty() {
                    next.insert(hand, 1.);
                }
            }
            for side in ["l", "r"] {
                if body.contains(&i) && !skull.contains(&i) {
                    free_torso(&mut next, p, &roots[side], side, joints["thigh_l"].y);
                }
                let toes = format!("toes_{side}");
                let ball = joints[toes.as_str()].z;
                fade(
                    &mut next,
                    &format!("foot_{side}"),
                    &toes,
                    smooth(ball - 0.025, ball + 0.025, p.z),
                );
            }
            if next.is_empty() {
                let (name, _) = w
                    .iter()
                    .max_by(|args, b| args.1.total_cmp(b.1))
                    .ok_or("missing influences")?;
                next.insert(name.clone(), 1.);
            }
        }
        if let Some(cmd) = update(id, &w, &next) {
            commands.push(cmd);
        }
    }
    println!("{} vertices changed", commands.len());
    batches(&args.out, &commands)
}
