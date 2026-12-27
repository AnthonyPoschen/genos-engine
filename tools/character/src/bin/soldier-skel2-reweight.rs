use clap::Parser;
use genos_character::{
    layer_gaps::{load, Mesh},
    neck::{rigid, top},
    skin::{smooth, weights, Weights},
    Result, Vec3,
};
use serde_json::{json, Value};
use std::{collections::HashMap, fs, path::PathBuf};
#[derive(Parser)]
/// Split the spine and neck, including corrective drivers, in a bound mesh export.
struct Args {
    doc: PathBuf,
    #[arg(long, default_value = "assets/rigs/humanoid.skeleton")]
    skeleton: PathBuf,
    #[arg(long, default_value_t = 0.015)]
    neck_blend: f64,
    /// Gaussian radius in metres. Zero skips the neck field.
    #[arg(long, default_value_t = 0.012)]
    neck_smooth: f64,
    #[arg(long, default_value_t = 0.04)]
    spine_blend: f64,
}
const FIELD: [&str; 6] = [
    "neck_1",
    "neck_2",
    "head",
    "chest",
    "clavicle_l",
    "clavicle_r",
];
fn field(doc: &mut Value, mesh: &Mesh, sigma: f64) -> Result<()> {
    let fixed = rigid(mesh)?;
    let rows = weights(doc)?;
    let pos = |id| mesh.pos[mesh.index[&id]];
    let mut skin = vec![];
    for key in ["body", "head", "jaw", "neck_ring"] {
        if mesh.parts.contains_key(key) {
            skin.extend(mesh.direct(key)?.iter().map(|&i| mesh.ids[i]));
        }
    }
    skin.sort_unstable();
    skin.dedup();
    let map: HashMap<_, _> = rows.iter().map(|(id, w)| (*id, w)).collect();
    let radius = 3. * sigma;
    skin.retain(|id| {
        !fixed.contains(id)
            && map.contains_key(id)
            && (1.42 - radius..=1.64 + radius).contains(&pos(*id).y)
    });
    let mut count = 0;
    for (row, (id, w)) in rows.iter().enumerate() {
        let p = pos(*id);
        if fixed.contains(id)
            || p.y <= 1.42
            || p.y >= 1.64
            || w.get("head").is_some_and(|&x| x >= 0.999)
            || !(w.contains_key("neck_1") || w.contains_key("neck_2"))
        {
            continue;
        }
        let mut mask = Weights::new();
        for &other in &skin {
            let dist = p.distance_squared(pos(other));
            if dist > radius * radius {
                continue;
            }
            let factor = (-dist / (2. * sigma * sigma)).exp();
            for (name, x) in map[&other] {
                if FIELD.contains(&name.as_str()) {
                    *mask.entry(name.clone()).or_default() += factor * x;
                }
            }
        }
        let total = mask.values().sum::<f64>();
        if total <= 0. {
            continue;
        }
        let own = w
            .iter()
            .filter(|(b, _)| FIELD.contains(&b.as_str()))
            .map(|(_, x)| x)
            .sum::<f64>();
        let fade = smooth(0., 0.025, (p.y - 1.42).min(1.64 - p.y));
        let mut mixed = w.clone();
        for key in FIELD {
            mixed.insert(
                key.into(),
                (1. - fade) * w.get(key).unwrap_or(&0.)
                    + fade * mask.get(key).unwrap_or(&0.) / total * own,
            );
        }
        doc["mesh"]["weights"][row][1] = json!(top(&mixed));
        count += 1;
    }
    println!(
        "neck field: {count} vertices (sigma {:.1} cm)",
        sigma * 100.
    );
    Ok(())
}
fn point(bone: &Value, k: &str) -> Result<Vec3> {
    Ok(serde_json::from_value(bone[k].clone())?)
}
fn split(doc: &mut Value, sk: &Value, mesh: &Mesh, key: &str, blend: f64, tilt: f64) -> Result<()> {
    let first = format!("{key}_1");
    let second = format!("{key}_2");
    let bones = sk["bones"].as_array().ok_or("bones")?;
    let bone = |s: &str| {
        bones
            .iter()
            .find(|b| b["name"] == s)
            .ok_or("missing split joint")
    };
    let one = bone(&first)?;
    let two = bone(&second)?;
    let mut updated = vec![];
    for b in doc["mesh"]["bones"]
        .as_array()
        .ok_or("missing mesh bones")?
    {
        let mut item = b.clone();
        if b["name"] == key {
            item["name"] = json!(first);
            item["tail"] = one["tail"].clone();
            updated.push(item);
            item = json!({"name":second,"parent":first,"position":two["position"],"tail":two["tail"],"dqs_blend":b["dqs_blend"].as_f64().unwrap_or(1.)});
        } else if b["parent"] == key {
            item["parent"] = json!(second);
        }
        updated.push(item);
    }
    doc["mesh"]["bones"] = json!(updated);
    let head = point(one, "position")?;
    let axis = point(two, "tail")? - head;
    let cut = (point(one, "tail")? - head).dot(axis.normalize());
    let mut count = 0;
    for (row, (id, mut w)) in weights(doc)?.into_iter().enumerate() {
        if let Some(x) = w.remove(key) {
            let delta = mesh.pos[mesh.index[&id]] - head;
            let along = delta.dot(axis.normalize()) + tilt * (delta.z - axis.normalize().z * cut);
            let t = smooth(cut - blend, cut + blend, along);
            *w.entry(first.clone()).or_default() += x * (1. - t);
            *w.entry(second.clone()).or_default() += x * t;
            count += 1;
        }
        doc["mesh"]["weights"][row][1] = json!(top(&w));
    }
    println!("split {key}: {count}");
    if let Some(corrections) = doc["mesh"]["correctives"].as_array_mut() {
        for c in corrections.iter_mut().filter(|c| c["bone"] == key) {
            let axis = point(c, "axis")?.abs();
            let k = if axis.x >= axis.y.max(axis.z) {
                "flex"
            } else if axis.y >= axis.z {
                "twist"
            } else {
                "side"
            };
            let mut share = 0.5;
            if let Some(s) = sk["shares"].as_array().and_then(|a| {
                a.iter().find(|r| {
                    r["name"]
                        == if key == "neck" {
                            "head_turn"
                        } else {
                            "torso_turn"
                        }
                })
            }) {
                let portion = |name: &str| {
                    s["bones"]
                        .as_array()?
                        .iter()
                        .position(|b| b == name)
                        .and_then(|i| s[k][i].as_f64())
                };
                let x = portion(&first).ok_or("missing first share")?;
                let y = portion(&second).ok_or("missing second share")?;
                if x + y > 0. {
                    share = x / (x + y);
                }
            }
            c["bone"] = json!(if share >= 0.5 { &first } else { &second });
            for prop in ["trigger_deg", "falloff_deg"] {
                let v = c[prop].as_f64().ok_or("missing angle")? * share.max(1. - share);
                c[prop] = json!((v * 1000.).round_ties_even() / 1000.);
            }
            println!("corrective {}: {key} -> {}", c["name"], c["bone"]);
        }
    }
    Ok(())
}
fn main() -> Result<()> {
    let args = Args::parse();
    let mesh = load(&args.doc)?;
    let mut doc: Value = serde_json::from_slice(&fs::read(&args.doc)?)?;
    if doc["mesh"]["bones"]
        .as_array()
        .ok_or("missing bones")?
        .iter()
        .any(|b| b["name"] == "neck_1")
    {
        println!("already split");
        return Ok(());
    }
    let sk: Value = serde_json::from_slice(&fs::read(args.skeleton)?)?;
    split(&mut doc, &sk, &mesh, "spine", args.spine_blend, 0.)?;
    split(&mut doc, &sk, &mesh, "neck", args.neck_blend, 0.47)?;
    if args.neck_smooth > 0. {
        field(&mut doc, &mesh, args.neck_smooth)?;
    }
    fs::write(args.doc, serde_json::to_vec(&doc)?)?;
    Ok(())
}
