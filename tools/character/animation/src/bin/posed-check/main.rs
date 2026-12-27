use clap::Parser;
use genos_character::{author, poses, surface_check, Quat, Vec3};
use genos_character_animation::{
    read,
    rig::{euler, rot, rx, ry, rz, Rig},
    Result,
};
use num_traits::ToPrimitive;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Parser)]
/// Check a dressed character's layers and surfaces across selected pose sets.
struct Args {
    /// Native dressed document.
    doc: PathBuf,
    /// Choose rest, normal, production, extreme, sweep, surface or clips.
    #[arg(
        long,
        value_delimiter = ',',
        default_value = "rest,normal,production,extreme,sweep,surface"
    )]
    sets: Vec<String>,
    /// Production animator's baked clips.
    #[arg(
        long,
        default_value = "genos-debug/soldier/a3/baked/humanoid_baked.clips"
    )]
    production: PathBuf,
    /// Directory for reports and mesh command lists.
    #[arg(long, default_value = "genos-debug/soldier/s3b/posed")]
    out: PathBuf,
    /// Genos mesh executable.
    #[arg(long, default_value = "target/release/examples/mesh_do")]
    mesh_do: PathBuf,
    /// Skeleton used to derive joint axes and virtual bone shares.
    #[arg(long, default_value = "assets/rigs/humanoid.skeleton")]
    skeleton: String,
    /// Write only `pose_clips.json`, including production if available.
    #[arg(long)]
    clips_only: bool,
    /// Number of surface tear patches printed per pose.
    #[arg(long, default_value_t = 3)]
    list: usize,
}
fn track(name: &str, q: Quat) -> Value {
    let angles = euler(q).map(|v| (v * 1e5).round_ties_even() / 1e5);
    json!({"bone":name,"keys":[{"time":0,"rotation":angles}]})
}
fn pose(name: &str, keys: &[(&str, Quat)]) -> Value {
    let mut tracks = vec![];
    for &(bone, q) in keys {
        tracks.push(track(bone, q));
        if let Some(base) = bone.strip_suffix("_l") {
            let mirror = Quat::from_xyzw(q.x, -q.y, -q.z, q.w);
            tracks.push(track(&format!("{base}_r"), mirror));
        }
    }
    json!({"command":"set_clip","name":name,"duration":0,"tracks":tracks})
}
fn split(rig: &Rig, clip: &mut Value) -> Result {
    let mut original = clip["tracks"].take();
    let mut tracks = vec![];
    let mut extra = vec![];
    for entry in original.as_array_mut().ok_or("tracks")? {
        let name = entry["bone"].as_str().ok_or("bone")?;
        if matches!(name, "neck" | "spine") {
            let q = rot(serde_json::from_value(
                entry["keys"][0]["rotation"].clone(),
            )?);
            if let Some(pair) = rig.split_pair(name, q) {
                for (bone, rotation) in pair {
                    extra.push(track(bone, rotation));
                }
                continue;
            }
        }
        tracks.push(entry.take());
    }
    tracks.extend(extra);
    clip["tracks"] = Value::Array(tracks);
    Ok(())
}

fn table(skeleton: &str) -> Result<(Vec<Value>, Vec<Value>)> {
    let rig = Rig::load(skeleton)?;
    let input: Value = read(skeleton)?;
    let bones = input["bones"].as_array().ok_or("bones")?;
    let mut joints = BTreeMap::<&str, Vec3>::new();
    for bone in bones {
        joints.insert(
            bone["name"].as_str().ok_or("bone name")?,
            serde_json::from_value(bone["position"].clone())?,
        );
    }
    let upper = (joints["forearm_l"] - joints["upper_arm_l"]).normalize();
    let lower = (joints["hand_l"] - joints["forearm_l"]).normalize();
    let drop = (-upper.y / upper.truncate().length()).asin().to_degrees();
    let palm = (joints["middle_1_l"] - joints["hand_l"]).normalize();
    let span = joints["index_1_l"] - joints["pinky_1_l"];
    let axis = (span - palm * palm.dot(span)).normalize();
    let normal = palm.cross(axis);
    let palmar = if normal.x < 0. { normal } else { -normal };
    let flex = if (Quat::from_axis_angle(axis, 30_f64.to_radians()) * palm).dot(palmar)
        > palm.dot(palmar)
    {
        1.
    } else {
        -1.
    };
    let wrist = |degrees: f64| Quat::from_axis_angle(axis, degrees.to_radians() * flex);
    let mut base: BTreeMap<String, Value> = poses::commands(bones)?
        .into_iter()
        .map(|c| (c["name"].as_str().unwrap_or_default().to_owned(), c))
        .collect();
    let mut take = |name: &str| base.remove(name).ok_or("missing base pose");
    let mut normal = vec![
        take("pose_shoulder_raise")?,
        take("pose_elbow_120")?,
        take("pose_forearm_twist_90")?,
        take("pose_fist")?,
        pose("pose_hip_flexion_90", &[("thigh_l", rx(-90.))]),
        pose(
            "pose_crouch",
            &[
                ("spine", rx(10.)),
                ("thigh_l", rot(Vec3::new(-90., 0., 8.))),
                ("shin_l", rx(100.)),
                ("foot_l", rx(-10.)),
            ],
        ),
        pose("pose_wrist_flex_60", &[("hand_l", wrist(60.))]),
        pose("pose_wrist_extend_50", &[("hand_l", wrist(-50.))]),
        pose("pose_head_nod_30", &[("neck", rx(15.)), ("head", rx(15.))]),
        pose("pose_head_turn_60", &[("neck", ry(30.)), ("head", ry(30.))]),
    ];
    let mut extreme = vec![
        pose(
            "pose_arms_overhead",
            &[
                ("clavicle_l", rz((drop + 37.) / 3.)),
                ("upper_arm_l", rz(2. * (drop + 37.) / 3.)),
            ],
        ),
        pose(
            "pose_elbow_140",
            &[(
                "forearm_l",
                Quat::from_axis_angle(upper.cross(lower).normalize(), 130_f64.to_radians()),
            )],
        ),
        take("pose_deep_squat")?,
        pose("pose_wrist_flex_80", &[("hand_l", wrist(80.))]),
        pose("pose_wrist_extend_70", &[("hand_l", wrist(-70.))]),
        pose("pose_spine_flex", &[("spine", rx(22.)), ("chest", rx(30.))]),
        pose(
            "pose_spine_extend",
            &[("spine", rx(-8.)), ("chest", rx(-24.))],
        ),
    ];
    for clip in normal.iter_mut().chain(&mut extreme) {
        split(&rig, clip)?;
    }
    Ok((normal, extreme))
}
fn production(path: &Path) -> Result<Vec<Value>> {
    let doc: Value = read(path)?;
    let mut commands = vec![];
    for clip in doc["clips"].as_array().ok_or("clips")? {
        let name = clip["name"].as_str().ok_or("clip name")?;
        let count = match name {
            "carry_walk" | "fire" => 10,
            "carry_run" => 7,
            "carry_crouch_walk" => 9,
            "carry_crouch_idle" | "idle_to_aim" => 1,
            "aim_grid" => 0,
            "reload" => 15,
            "pistol_carry_walk" => 5,
            "pistol_reload" => 8,
            _ => continue,
        };
        let tracks = clip["tracks"].as_array().ok_or("production tracks")?;
        let n = tracks.first().ok_or("empty clip")?["keys"]
            .as_array()
            .ok_or("missing keys")?
            .len();
        let rows: BTreeSet<_> = if count == 0 {
            (0..n).collect()
        } else {
            let last = n
                .checked_sub(1)
                .ok_or("empty keys")?
                .to_f64()
                .ok_or("key count")?;
            (1..=count)
                .filter_map(|i| {
                    (last * f64::from(i) / f64::from(count))
                        .round_ties_even()
                        .to_usize()
                })
                .collect()
        };
        for i in rows {
            let mut keys = vec![];
            for t in tracks {
                let mut key = t["keys"].get(i).ok_or("inconsistent key count")?.clone();
                key["time"] = json!(0.);
                keys.push(json!({"bone":t["bone"],"keys":[key]}));
            }
            commands.push(json!({"command":"set_clip","name":format!("{name}@{i:03}"),"duration":0,"tracks":keys}));
        }
    }
    Ok(commands)
}
fn registry() -> Result<Value> {
    let mut keys = BTreeMap::new();
    for line in fs::read_to_string("asset-registry.jsonl")?.lines() {
        let record: Value = serde_json::from_str(line)?;
        if let Some(path) = record["path"].as_str() {
            keys.insert(path.to_owned(), record["key"].clone());
        }
    }
    let mut refs = vec![];
    for name in [
        "aim",
        "combat",
        "directional",
        "hands",
        "locomotion",
        "pistol",
        "rifle",
    ] {
        let path = format!("assets/test/anims/test_humanoid_{name}.clips");
        let key = keys
            .get(&path)
            .ok_or_else(|| format!("{path} missing from registry"))?;
        refs.push(json!({"path":path,"key":key}));
    }
    Ok(json!({"command":"set_clip_sets","clip_sets":refs}))
}
fn check(args: &Args, name: &str, commands: &[Value]) -> Result<usize> {
    fs::write(
        args.out.join(format!("check_{name}_commands.json")),
        serde_json::to_vec(commands)?,
    )?;
    let results = author::run(&args.mesh_do, &args.doc, commands, false)?;
    let report = results.last().ok_or("layer result")?;
    fs::write(
        args.out.join(format!("{name}.json")),
        serde_json::to_vec_pretty(report)?,
    )?;
    println!(
        "{name}: {} of {} pairs fail over {} poses (clip sets {}, problems {})",
        report["failing"],
        report["checked"],
        report["poses"],
        report["clip_sets"],
        report["problems"].as_array().map_or(0, Vec::len)
    );
    for pair in report["pairs"].as_array().ok_or("layer pairs")? {
        let worst = &pair["worst"];
        println!(
            "   {} under {} rest {} worst {}: {} v, {:.1} mm",
            pair["inner"],
            pair["outer"],
            pair["rest"],
            pair["worst_frame"],
            worst["vertices"],
            1000. * worst["max_depth"].as_f64().unwrap_or_default()
        );
    }
    Ok(serde_json::from_value(report["failing"].clone())?)
}
fn main() -> Result {
    let args = Args::parse();
    fs::create_dir_all(&args.out)?;
    let (normal, extreme) = table(&args.skeleton)?;
    let mut groups = vec![("normal", normal), ("extreme", extreme)];
    if args.clips_only {
        if args.production.exists() {
            groups.push(("production", production(&args.production)?));
        }
        let mut output = json!({});
        for (name, clips) in groups {
            println!("{} {name} poses", clips.len());
            output[name] = Value::Array(clips);
        }
        let path = args.out.join("pose_clips.json");
        fs::write(&path, serde_json::to_vec(&output)?)?;
        println!("wrote {}", path.display());
        return Ok(());
    }
    if args
        .sets
        .iter()
        .any(|s| matches!(s.as_str(), "production" | "surface"))
    {
        groups.insert(1, ("production", production(&args.production)?));
    }
    let mut summary = vec![];
    for name in &args.sets {
        if name == "surface" {
            let totals = surface_check::inspect(
                &args.mesh_do,
                &args.doc,
                &groups,
                &args.out,
                args.list,
                false,
            )?;
            let mut faults = 0;
            for (group, (tears, exposed, small)) in totals {
                if group != "extreme" {
                    faults += tears + exposed;
                }
                println!("surface {group}: {tears} tear patches, {exposed} exposed hidden faces, {small} small patches");
            }
            summary.push(format!("surface {faults}"));
            continue;
        }
        let mut commands = vec![];
        let set = match name.as_str() {
            "rest" => "rest",
            "sweep" => "all",
            "clips" => {
                commands.push(registry()?);
                "clips"
            }
            _ => {
                commands.extend_from_slice(
                    &groups
                        .iter()
                        .find(|g| g.0 == name)
                        .ok_or_else(|| format!("unknown set {name}"))?
                        .1,
                );
                "clips"
            }
        };
        commands.push(json!({"command":"layer_check","poses":set,"summary":true}));
        summary.push(format!("{name} {}", check(&args, name, &commands)?));
    }
    println!("summary: {}", summary.join(", "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrist_pose_mirrors_anatomical_flexion() -> Result {
        let clip = pose("wrist", &[("hand_l", rot(Vec3::new(37., 12., -6.)))]);
        let right = &clip["tracks"][1];
        assert_eq!(right["bone"], "hand_r");
        let angles: Vec3 = serde_json::from_value(right["keys"][0]["rotation"].clone())?;
        assert!(angles.distance(Vec3::new(37., -12., 6.)) < 1e-5);
        Ok(())
    }
}
