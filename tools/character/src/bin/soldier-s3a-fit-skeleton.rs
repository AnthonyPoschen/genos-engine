use clap::Parser;
use genos_character::{
    geometry::{axis, bounds, edges, mean, meet, Surface},
    joint_limits::{euler_of_matrix, qeuler},
    layer_gaps::{load, Mesh},
    Mat3, Result, Vec3,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    fs,
    path::PathBuf,
};
type Joints = HashMap<String, Vec3>;
/// Fit the soldier skeleton to anatomical sections, arm axes and finger rings.
#[derive(Parser)]
struct Args {
    /// Body mesh JSON
    body: PathBuf,
    /// Skeleton file, preserving an existing key
    out: PathBuf,
    /// Source of bone groups and right-hand socket frame
    #[arg(long, default_value = "assets/test/rigs/test_humanoid.skeleton")]
    groups_from: PathBuf,
}
fn midline(s: &Surface, y: f64) -> Result<(f64, f64)> {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for [a, b] in s.slice_plane(Vec3::Y * y, Vec3::Y) {
        if (a.x < 0.) != (b.x < 0.) {
            let z = a.z + (b.z - a.z) * (a.x / (a.x - b.x));
            low = low.min(z);
            high = high.max(z);
        }
    }
    if !low.is_finite() {
        return Err(format!("missing midline at {y}").into());
    }
    Ok((low, high))
}
fn ear(m: &Mesh) -> Result<Vec3> {
    if !m.parts.contains_key("ear_l") {
        return Ok(mean(
            &m.points("head")?
                .into_iter()
                .filter(|p| p.y > 1.58 && p.y < 1.72 && p.x > 0.072)
                .collect::<Vec<_>>(),
        ));
    }
    let mut ids: BTreeSet<_> = m.direct("ear_l")?.into_iter().collect();
    for name in ["ear_root_l", "ear_skin_l"] {
        if m.parts.contains_key(name) {
            for i in m.direct(name)? {
                ids.remove(&i);
            }
        }
    }
    let mut points: Vec<_> = ids.iter().map(|&i| m.pos[i]).collect();
    let x = bounds(&points).0.x;
    points.retain(|p| p.x < x + 0.002);
    Ok(mean(&points))
}
fn torso(m: &Mesh, s: &Surface, j: &mut Joints) -> Result<()> {
    let leg = |y| {
        bounds(
            &s.slice_plane(Vec3::Y * y, Vec3::Y)
                .into_iter()
                .flatten()
                .filter(|p| p.x > 0.012)
                .collect::<Vec<_>>(),
        )
    };
    let (lo, hi) = leg(0.49);
    let (back, front) = midline(s, 0.9)?;
    let x = lo.x.midpoint(hi.x);
    j.insert("thigh".into(), Vec3::new(x, 0.9, back.midpoint(front)));
    j.insert("shin".into(), Vec3::new(x, 0.49, lo.z.midpoint(hi.z)));
    let (low, high) = leg(0.08);
    j.insert("foot".into(), (low + high) * 0.5);
    let (left, right) = bounds(
        &s.slice_plane(Vec3::Z * 0.145, Vec3::Z)
            .into_iter()
            .flatten()
            .filter(|p| p.x > 0.02 && p.y < 0.2)
            .collect::<Vec<_>>(),
    );
    let toes = (left + right) * 0.5;
    j.insert("toes".into(), toes);
    j.insert(
        "toes_tail".into(),
        Vec3::new(
            toes.x,
            toes.y - 0.006,
            bounds(&m.points("leg_l")?).1.z - 0.012,
        ),
    );
    j.insert("root".into(), Vec3::Z * j["thigh"].z);
    let (base, tip) = midline(s, 0.95)?;
    j.insert(
        "pelvis".into(),
        Vec3::new(0., 0.95, base.midpoint(tip) - 0.02),
    );
    for (name, y, depth) in [
        ("spine", 1.08, 0.065),
        ("chest", 1.29, 0.075),
        ("neck", 1.53, 0.060),
    ] {
        j.insert(name.into(), Vec3::new(0., y, midline(s, y)?.0 + depth));
    }
    let canal = ear(m)?;
    j.insert("head".into(), Vec3::new(0., canal.y - 0.03, canal.z - 0.01));
    j.insert(
        "head_tail".into(),
        Vec3::new(0., bounds(&m.points("head")?).1.y, j["head"].z),
    );
    println!("ear {canal:.6}");
    Ok(())
}
fn arms(m: &Mesh, s: &Surface, j: &mut Joints) -> Result<()> {
    let rings: Vec<_> = m.points("arm_l")?.chunks(24).map(mean).collect();
    if rings.len() < 18 {
        return Err("missing arm rings".into());
    }
    let (center, dir) = axis(&rings[2..8]);
    let (lower, fore) = axis(&rings[9..18]);
    let y = s
        .slice_plane(Vec3::Z * center.z, Vec3::Z)
        .into_iter()
        .flatten()
        .filter(|p| p.y > 1.38 && (p.x - 0.2155).abs() < 0.004)
        .map(|p| p.y)
        .max_by(f64::total_cmp)
        .ok_or("missing acromion")?;
    let tip = Vec3::new(0.2155, y, center.z);
    println!("acromion {tip:.6}");
    let estimate = tip - Vec3::new(0.018, 0.03, 0.);
    let upper = center + dir * (estimate - center).dot(dir);
    let elbow = meet(center, dir, lower, fore);
    let hand = mean(&m.points("hand_l_wrist_ring")?);
    let sc = Vec3::new(0.025, 1.445, 0.);
    j.insert(
        "clavicle".into(),
        sc + Vec3::Z * (s.ray(sc, Vec3::Z) - 0.018),
    );
    j.insert("upper_arm".into(), upper);
    j.insert("forearm".into(), elbow);
    j.insert("hand".into(), hand);
    j.insert("upper_arm_twist".into(), (upper + elbow) * 0.5);
    j.insert("forearm_twist".into(), (elbow + hand) * 0.5);
    Ok(())
}
const DIGITS: [&str; 5] = ["thumb", "index", "middle", "ring", "pinky"];
fn fingers(m: &Mesh, s: &Surface, j: &mut Joints) -> Result<()> {
    let mut adj = vec![vec![]; m.pos.len()];
    for (a, b) in edges(&s.faces) {
        adj[a].push(b);
        adj[b].push(a);
    }
    for name in DIGITS {
        let ids: BTreeSet<_> = m.direct(&format!("hand_l_{name}"))?.into_iter().collect();
        let mut seen = BTreeSet::new();
        let mut queue = VecDeque::new();
        for &i in &ids {
            if adj[i].iter().any(|v| !ids.contains(v)) {
                seen.insert(i);
                queue.push_back((i, 0));
            }
        }
        let mut rings: HashMap<usize, Vec<Vec3>> = HashMap::new();
        while let Some((i, level)) = queue.pop_front() {
            rings.entry(level).or_default().push(m.pos[i]);
            for &v in &adj[i] {
                if ids.contains(&v) && seen.insert(v) {
                    queue.push_back((v, level + 1));
                }
            }
        }
        let levels = if name == "thumb" {
            [0, 6, 14, 20]
        } else {
            [1, 12, 18, 24]
        };
        for (suffix, k) in ["1", "2", "3", "tail"].into_iter().zip(levels) {
            j.insert(
                format!("{name}_{suffix}"),
                mean(
                    rings
                        .get(&k)
                        .ok_or_else(|| format!("missing {name} ring {k}"))?,
                ),
            );
        }
    }
    let base = j["thumb_2"];
    j.insert(
        "thumb_1".into(),
        base - (base - j["thumb_1"]).normalize() * 0.046,
    );
    Ok(())
}
fn frame([wrist, middle, index, pinky]: [Vec3; 4]) -> Mat3 {
    let along = (middle - wrist).normalize();
    let across = (index - pinky).reject_from_normalized(along).normalize();
    Mat3::from_cols(along, across, along.cross(across))
}
fn mirror(p: Vec3) -> Vec3 {
    Vec3::new(-p.x, p.y, p.z)
}
fn socket(j: &Joints, fixture: &Value) -> Result<(Vec3, Vec3)> {
    let mut positions = Joints::new();
    for b in fixture["bones"].as_array().ok_or("missing fixture bones")? {
        positions.insert(
            b["name"].as_str().ok_or("bone name")?.to_owned(),
            serde_json::from_value(b["position"].clone())?,
        );
    }
    let names = ["hand", "middle_1", "index_1", "pinky_1"];
    let mut original = [Vec3::ZERO; 4];
    for (p, name) in original.iter_mut().zip(names) {
        *p = *positions
            .get(&format!("{name}_r"))
            .ok_or("missing right hand bone")?;
    }
    let new = frame(names.map(|name| mirror(j[name])));
    let head = mirror(j["hand"]) + new * Vec3::new(0.095, -0.012, -0.025);
    let rotation =
        new * frame(original).transpose() * Mat3::from_quat(qeuler(Vec3::new(22., 16., 0.)));
    println!(
        "weapon socket {head:.6}, rotation {:.3}",
        euler_of_matrix(rotation)
    );
    Ok((head, head + 0.25 * rotation.z_axis))
}
fn bones(j: &Joints, weapon: (Vec3, Vec3)) -> Vec<Value> {
    let mut out = vec![];
    let rounded = |p: Vec3| p.map(|x| (x * 1e6).round_ties_even() / 1e6);
    let mut add = |name: &str, parent: &str, p, q| {
        out.push(json!({"name":name,"parent":(!parent.is_empty()).then_some(parent),"position":rounded(p),"tail":rounded(q)}));
    };
    add("root", "", j["root"], j["root"] + 0.15 * Vec3::Z);
    for (parent, name, tail) in [
        ("root", "pelvis", "spine"),
        ("pelvis", "spine", "chest"),
        ("spine", "chest", "neck"),
        ("chest", "neck", "head"),
        ("neck", "head", "head_tail"),
    ] {
        add(name, parent, j[name], j[tail]);
    }
    for side in ["l", "r"] {
        let point = |name: &str| {
            if side == "l" {
                j[name]
            } else {
                mirror(j[name])
            }
        };
        let mut limb = |parent: &str, name: &str, tail: &str| {
            let parent = if matches!(parent, "chest" | "pelvis") {
                parent.into()
            } else {
                format!("{parent}_{side}")
            };
            add(&format!("{name}_{side}"), &parent, point(name), point(tail));
        };
        for (parent, name, tail) in [
            ("chest", "clavicle", "upper_arm"),
            ("clavicle", "upper_arm", "forearm"),
            ("upper_arm", "upper_arm_twist", "forearm"),
            ("upper_arm", "forearm", "hand"),
            ("forearm", "forearm_twist", "hand"),
            ("forearm", "hand", "middle_1"),
        ] {
            limb(parent, name, tail);
        }
        for f in DIGITS {
            limb("hand", &format!("{f}_1"), &format!("{f}_2"));
            limb(&format!("{f}_1"), &format!("{f}_2"), &format!("{f}_3"));
            limb(&format!("{f}_2"), &format!("{f}_3"), &format!("{f}_tail"));
        }
        for (parent, name, tail) in [
            ("pelvis", "thigh", "shin"),
            ("thigh", "shin", "foot"),
            ("shin", "foot", "toes"),
            ("foot", "toes", "toes_tail"),
        ] {
            limb(parent, name, tail);
        }
    }
    add("weapon", "hand_r", weapon.0, weapon.1);
    out
}
fn main() -> Result<()> {
    let args = Args::parse();
    let fixture: Value = serde_json::from_slice(&fs::read(args.groups_from)?)?;
    let m = load(&args.body)?;
    let s = Surface::skin(&m, None, &["eyeball_l", "eyeball_r"])?;
    let mut j = Joints::new();
    torso(&m, &s, &mut j)?;
    arms(&m, &s, &mut j)?;
    fingers(&m, &s, &mut j)?;
    let weapon = socket(&j, &fixture)?;
    if j.values().any(|p| !p.is_finite()) || !weapon.0.is_finite() || !weapon.1.is_finite() {
        return Err("missing landmark".into());
    }
    let key = if args.out.exists() {
        serde_json::from_slice::<Value>(&fs::read(&args.out)?)?["key"].clone()
    } else {
        Value::Null
    };
    let doc = json!({"format":"genos-skeleton","version":1,"key":key,"bones":bones(&j,weapon),"groups":fixture["groups"]});
    fs::write(args.out, serde_json::to_vec_pretty(&doc)?)?;
    Ok(())
}
