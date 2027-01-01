use clap::Parser;
use genos_character::{
    geometry::{bounds, Surface},
    layer_gaps::{load, Mesh},
    Result, Vec3,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::PathBuf, process::ExitCode};
/// Verify rest clearance, symmetry, proportions, bend directions and bone tails.
#[derive(Parser)]
struct Args {
    /// Body mesh JSON
    body: PathBuf,
    /// Skeleton file
    skeleton: PathBuf,
    /// Required transverse clearance (mm)
    #[arg(long, default_value_t = 3.)]
    min_mm: f64,
    /// Measurement report
    #[arg(long, default_value = "genos-debug/soldier/s3a/skeleton_check.json")]
    out: PathBuf,
}
#[derive(Deserialize)]
struct Bone {
    name: String,
    parent: Option<String>,
    position: Vec3,
    tail: Vec3,
}
type Bones = BTreeMap<String, Bone>;
fn measure(s: &Surface, b: &Bones, min: f64, r: &mut Value) -> Result<bool> {
    let mut distances = BTreeMap::new();
    let mut ok = true;
    let mut ranked = vec![];
    for (name, bone) in b {
        if matches!(name.as_str(), "root" | "weapon") {
            continue;
        }
        let p = bone.position;
        let dir = (bone.tail - p).try_normalize().ok_or("empty bone")?;
        let first = dir
            .cross(if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X })
            .normalize();
        let second = dir.cross(first);
        let across = (0..4)
            .map(|i| {
                let (sin, cos) = (f64::from(i) * std::f64::consts::FRAC_PI_4).sin_cos();
                let pair = s.chord(p, cos * first + sin * second);
                pair.0.min(pair.1)
            })
            .fold(f64::INFINITY, f64::min)
            * 1000.;
        let inside = s.inside(p);
        let dist = s.distance(p).0;
        distances.insert(name.to_owned(), dist);
        r["joints"][name] = json!({"inside":inside,"surface_mm":(dist*1e5).round_ties_even()/100.,"across_mm":(across*100.).round_ties_even()/100.});
        if !inside || across < min {
            println!("FAIL {name} inside={inside} across={across:.1} mm");
            ok = false;
        }
        ranked.push((name, across));
    }
    ranked.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (name, mm) in ranked.iter().take(10) {
        println!("{name} across {mm:.1} mm");
    }
    let mut mirror = 0_f64;
    let mut symmetry = 0_f64;
    for (name, bone) in b {
        if let Some(stem) = name.strip_suffix("_l") {
            let other = format!("{stem}_r");
            let pair = b.get(&other).ok_or_else(|| format!("missing {other}"))?;
            let flip = Vec3::new(-1., 1., 1.);
            mirror = mirror
                .max((bone.position * flip - pair.position).abs().max_element())
                .max((bone.tail * flip - pair.tail).abs().max_element());
            symmetry = symmetry.max((distances[name] - distances[&other]).abs());
        }
        if matches!(name.as_str(), "root" | "pelvis" | "chest") {
            continue;
        }
        let kids: Vec<_> = b
            .values()
            .filter(|c| {
                c.parent.as_ref() == Some(name)
                    && !c.name.contains("twist")
                    && c.name != "weapon"
                    && !["thumb", "index", "ring", "pinky"]
                        .iter()
                        .any(|p| c.name.starts_with(p))
            })
            .collect();
        if kids.len() == 1 && kids[0].position.distance(bone.tail) > 1e-6 {
            ok = false;
            println!("FAIL {name} tail off");
        }
    }
    r["mirror_m"] = json!(mirror);
    r["symmetry_mm"] = json!(symmetry * 1000.);
    println!(
        "mirror {mirror:.2e} m, clearance asymmetry {:.3} mm",
        symmetry * 1000.
    );
    Ok(ok && mirror < 1e-6 && symmetry < 0.002)
}
fn lengths(mesh: &Mesh, bones: &Bones, report: &mut Value) -> Result<bool> {
    let scale = bounds(&mesh.pos).1.y / 1.756;
    let (heel, toe) = bounds(&mesh.points("leg_l")?);
    let p = |name: &str| bones[name].position;
    let wrist = p("hand_l");
    let tip = mesh
        .points("hand_l_middle")?
        .into_iter()
        .max_by(|a, b| {
            a.distance_squared(wrist)
                .total_cmp(&b.distance_squared(wrist))
        })
        .ok_or("missing fingertip")?;
    let hand = ["middle_1_l", "middle_2_l", "middle_3_l"]
        .iter()
        .map(|&n| bones[n].tail.distance(p(n)))
        .sum::<f64>()
        + p("middle_1_l").distance(wrist)
        + tip.distance(bones["middle_3_l"].tail);
    let up = p("forearm_l") - p("upper_arm_l");
    let fore = wrist - p("forearm_l");
    let thigh = p("shin_l") - p("thigh_l");
    let shin = p("foot_l") - p("shin_l");
    let refs: BTreeMap<String, (f64, String)> =
        serde_json::from_str(include_str!("../../soldier_s3a/lengths.json"))?;
    let mut ok = true;
    for (name, value) in [
        ("upper_arm", up.length()),
        ("forearm", fore.length()),
        ("hand_length", hand),
        ("thigh", thigh.length()),
        ("shin", shin.length()),
        ("foot_length", toe.z - heel.z),
        ("clavicle", p("upper_arm_l").distance(p("clavicle_l"))),
        (
            "neck",
            p("head").distance(p(if bones.contains_key("neck_1") {
                "neck_1"
            } else {
                "neck"
            })),
        ),
    ] {
        let (reference, what) = &refs[name];
        let target = scale * reference;
        let ratio = value / target;
        let limit = if matches!(name, "clavicle" | "neck") {
            0.15
        } else {
            0.12
        };
        ok &= (ratio - 1.).abs() <= limit;
        report["lengths"][name] = json!({"m":(value*1e4).round_ties_even()/1e4,"reference_m":(target*1e4).round_ties_even()/1e4,"ratio":(ratio*1e3).round_ties_even()/1e3,"what":what});
        println!(
            "{name:12} {value:.3} m ref {target:.3} {:.1} %",
            ratio * 100.
        );
    }
    let elbow = up.angle_between(fore).to_degrees();
    let knee = thigh.angle_between(shin).to_degrees();
    let forward = (thigh - thigh.project_onto(thigh + shin)).z * 1000.;
    report["bend"] = json!({"elbow_deg":elbow,"knee_deg":knee,"knee_forward_mm":forward});
    println!("bend: elbow {elbow:.1}, knee {knee:.1}, forward {forward:.1} mm");
    Ok(ok
        && (3.0..=10.).contains(&elbow)
        && (3.0..=10.).contains(&knee)
        && forward > 0.
        && fore.normalize().z > up.normalize().z)
}
fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let m = load(&args.body)?;
    let s = Surface::skin(&m, None, &["eyeball_l", "eyeball_r"])?;
    let mut doc: Value = serde_json::from_slice(&fs::read(args.skeleton)?)?;
    let bones: Bones = serde_json::from_value::<Vec<Bone>>(doc["bones"].take())?
        .into_iter()
        .map(|b| (b.name.clone(), b))
        .collect();
    let mut report = json!({"joints":{},"lengths":{}});
    let mut ok = measure(&s, &bones, args.min_mm, &mut report)?;
    ok &= lengths(&m, &bones, &mut report)?;
    if let Some(parent) = args.out.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(args.out, serde_json::to_vec_pretty(&report)?)?;
    if ok {
        println!("PASS");
        Ok(ExitCode::SUCCESS)
    } else {
        println!("FAIL");
        Ok(ExitCode::FAILURE)
    }
}
