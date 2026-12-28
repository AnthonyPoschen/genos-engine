use clap::Parser;
use genos_character::{
    joint_limits::{axes_of, decompose, qeuler, rolled, Limit},
    skin::mirror,
    Quat, Result, Vec3,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::PathBuf};
#[derive(Parser)]
/// Split spine and neck joints and derive anatomical limits from the rest pose.
struct Args {
    #[arg(long = "in", default_value = "assets/rigs/humanoid.skeleton")]
    src: PathBuf,
    /// Replace the humanoid skeleton.
    #[arg(long)]
    write: bool,
    /// Export a single spine and neck for binding.
    #[arg(long)]
    merged: Option<PathBuf>,
    #[arg(long, default_value = "assets/rigs/humanoid.skeleton")]
    out: PathBuf,
}
type Bones = BTreeMap<String, Value>;
fn at(b: &Value, k: &str) -> Result<Vec3> {
    Ok(serde_json::from_value(b[k].clone())?)
}
fn split(doc: &mut Value, merge: bool) -> Result<()> {
    let list = doc["bones"].as_array().ok_or("missing bones")?;
    let mut updated = vec![];
    for b in list {
        let mut bone = b.clone();
        let name = b["name"].as_str().ok_or("missing name")?;
        if merge {
            bone.as_object_mut()
                .ok_or("bone")?
                .retain(|k, _| matches!(k.as_str(), "name" | "parent" | "tail" | "position"));
        }
        let mut skip = false;
        for (key, fraction) in [("neck", 4. / 6.5), ("spine", 10. / 24.3)] {
            let first = format!("{key}_1");
            let second = format!("{key}_2");
            if merge {
                if b["parent"] == second {
                    bone["parent"] = json!(key);
                }
                if name == first {
                    bone["name"] = json!(key);
                    bone["tail"] = list
                        .iter()
                        .find(|r| r["name"] == second)
                        .ok_or("missing distal bone")?["tail"]
                        .clone();
                }
                skip |= name == second;
            } else {
                if b["parent"] == key {
                    bone["parent"] = json!(second);
                }
                if name == key {
                    let head = at(b, "position")?;
                    let tail = at(b, "tail")?;
                    let round = |v: Vec3| v.map(|x| (x * 1e6).round_ties_even() / 1e6);
                    let mid = round(head + (tail - head) * fraction);
                    updated.push(json!({"name":first,"parent":b["parent"],"position":round(head),"tail":mid}));
                    bone = json!({"name":second,"parent":first,"position":mid,"tail":round(tail)});
                }
            }
        }
        if !skip {
            updated.push(bone);
        }
    }
    doc["bones"] = json!(updated);
    if merge {
        doc["groups"] = json!({});
        doc["shares"] = json!([]);
    } else {
        for group in doc["groups"]
            .as_object_mut()
            .ok_or("missing groups")?
            .values_mut()
        {
            for key in ["spine", "neck"] {
                if let Some(w) = group.as_object_mut().ok_or("invalid group")?.remove(key) {
                    group[format!("{key}_1")] = w.clone();
                    group[format!("{key}_2")] = w;
                }
            }
        }
        doc["shares"] = serde_json::from_str(include_str!("../../soldier_skel2/shares.json"))?;
    }
    Ok(())
}
fn limit(by: &Bones, name: &str, spec: &Value, side: &str) -> Result<Value> {
    let bone = &by[name];
    let base = axes_of(at(bone, "tail")? - at(bone, "position")?);
    let axis = base.twist;
    let world = |v: &Value| -> Result<Vec3> {
        let p = serde_json::from_value(v.clone())?;
        Ok(if side == "r" { mirror(p) } else { p })
    };
    if spec[1] == "elbow" {
        let upper = by.get(&format!("upper_arm_{side}")).ok_or("missing upper arm")?;
        let arm = at(upper, "tail")? - at(upper, "position")?;
        let hinge = arm.cross(axis).try_normalize().ok_or("elbow needs a bent rest pose")?;
        let bend = arm.angle_between(axis).to_degrees();
        let [min, max]: [f64; 2] = serde_json::from_value(spec[3].clone())?;
        if !(min <= bend && bend < max) {
            return Err(format!("{name}: rest bend {bend} outside range {min}..{max}").into());
        }
        let roll = hinge.dot(base.side).atan2(hinge.dot(base.flex)).to_degrees();
        let round = |v: f64| (v * 1000.).round_ties_even() / 1000.;
        let twist: [f64; 2] = serde_json::from_value(spec[5].clone())?;
        // Off-plane IK still needs the forward swing allowance. The local
        // extension budget ends at straight and does not consume axial twist.
        let reach = round(max - bend);
        return Ok(json!({"shape":spec[0], "roll":round(roll), "flex":[round(min-bend), reach],
                         "side":[-reach,reach], "twist":twist}));
    }
    let mut roll = 0.;
    let mut direction = None;
    if !spec[1].is_null() {
        let k = if spec[1] == "palm" {
            let point = |n: &str, k: &str| at(&by[&format!("{n}_{side}")], k);
            let start = |n: &str| point(n, "position");
            let hand = (point("hand", "tail")? - start("hand")?).normalize();
            let thumb = (start("index_1")? - start("pinky_1")?)
                .reject_from_normalized(hand)
                .normalize();
            direction = Some(thumb);
            let curl = point("middle_3", "tail")? - start("middle_1")?;
            let across = if thumb.cross(hand).dot(curl) > 0. {
                thumb
            } else {
                -thumb
            };
            across.reject_from_normalized(axis).normalize()
        } else {
            direction = Some(world(&spec[2])?);
            axis.cross(world(&spec[1])?).normalize()
        };
        roll = k.dot(base.side).atan2(k.dot(base.flex)).to_degrees();
    }
    if roll <= -179.999_999_999 {
        roll = 180.;
    }
    let oriented = rolled(base, roll);
    let moved = |v| Quat::from_axis_angle(v, 10_f64.to_radians()) * axis - axis;
    if spec[1].is_array() && moved(oriented.flex).dot(world(&spec[1])?) <= 0. {
        return Err(format!("{name}: flex sign").into());
    }
    let mut limits: [f64; 2] = serde_json::from_value(spec[4].clone())?;
    if direction.map_or(side == "r", |d| moved(oriented.side).dot(d) < 0.) {
        limits = [-limits[1], -limits[0]];
    }
    let twist: [f64; 2] = serde_json::from_value(spec[5].clone())?;
    let bound = twist[0].abs().max(twist[1].abs());
    Ok(
        json!({"shape":spec[0],"roll":(roll*1000.).round_ties_even()/1000.,"flex":spec[3],"side":limits,"twist":[-bound,bound]}),
    )
}
fn report(by: &Bones) -> Result<()> {
    let mut worst = 0_f64;
    let probe = |b: &Value, q| -> Result<_> {
        let lim: Limit = serde_json::from_value(b["limit"].clone())?;
        let t = decompose(
            q,
            rolled(axes_of(at(b, "tail")? - at(b, "position")?), lim.roll),
        );
        Ok((t, lim.excess(t)))
    };
    for (name, bone) in by {
        let lim = &bone["limit"];
        if lim.is_null() || name.ends_with("_r") {
            continue;
        }
        println!("{name:18} {lim}");
        if let Some(key) = name.strip_suffix("_l") {
            let other = &by[&format!("{key}_r")];
            if lim["flex"] != other["limit"]["flex"] {
                return Err(format!("{name} flex mismatch").into());
            }
            let (left, a) = probe(bone, qeuler(Vec3::new(23., -17., 31.)))?;
            let (right, b) = probe(other, qeuler(Vec3::new(23., 17., -31.)))?;
            worst = worst
                .max((left.flex - right.flex).abs())
                .max((left.side + right.side).abs())
                .max((left.twist + right.twist).abs())
                .max((a - b).abs());
        }
    }
    println!("mirror: worst difference {worst:.4} deg");
    Ok(())
}
fn main() -> Result<()> {
    let args = Args::parse();
    let mut doc: Value = serde_json::from_slice(&fs::read(args.src)?)?;
    split(&mut doc, args.merged.is_some())?;
    if let Some(path) = args.merged {
        fs::write(path, serde_json::to_vec_pretty(&doc)?)?;
        return Ok(());
    }
    let specs: BTreeMap<String, Value> =
        serde_json::from_str(include_str!("../../soldier_skel2/limits.json"))?;
    let list = doc["bones"].as_array_mut().ok_or("bones")?;
    let mut by: Bones = list
        .iter()
        .map(|b| (b["name"].as_str().unwrap_or_default().to_owned(), b.clone()))
        .collect();
    for b in list {
        b.as_object_mut().ok_or("bone")?.remove("limit");
        let name = b["name"].as_str().ok_or("name")?.to_owned();
        let key = name
            .strip_suffix("_r")
            .map_or_else(|| name.clone(), |k| format!("{k}_l"));
        if let Some(spec) = specs.get(&key) {
            b["limit"] = limit(
                &by,
                &name,
                spec,
                name.rsplit('_').next().unwrap_or_default(),
            )?;
        }
        by.insert(name, b.clone());
    }
    report(&by)?;
    if args.write {
        fs::write(args.out, serde_json::to_vec_pretty(&doc)?)?;
    }
    Ok(())
}
