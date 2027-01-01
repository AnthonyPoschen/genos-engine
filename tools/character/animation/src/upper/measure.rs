use super::{
    json, read, rx, ry, write, BTreeMap, Frame, Quat, Result, Rig, Value, Vec3, World, SIDES,
};
use genos_character::{
    document::execute,
    joint_limits::{axes_of, decompose},
    layer_gaps::load,
};
use num_traits::ToPrimitive;
use std::{collections::HashMap, path::Path};
pub const EYE: Vec3 = Vec3::new(-0.032, 1.669, 0.1314);
pub const BUTT: Vec3 = Vec3::new(0., -0.01, -0.272);
pub const AIM_POLE: Vec3 = Vec3::new(-0.9, -0.65, -0.2);
pub const LEFT: Vec3 = Vec3::new(0.15, -1., 0.1);
pub fn head(sk: &Rig, w: &World, n: &str) -> Vec3 {
    sk.point(w, n, sk.head(n))
}
pub fn fold(w: &World) -> f64 {
    let up = w["pelvis"].r.inverse() * w["chest"].r * Vec3::Y;
    up.z.atan2(up.y).to_degrees()
}
pub fn wrap(a: f64) -> f64 {
    (a + 180.).rem_euclid(360.) - 180.
}
pub fn direction(y: f64, p: f64) -> Vec3 {
    ry(y) * rx(-p) * Vec3::Z
}
pub fn excessive(sk: &Rig, n: &str, q: Quat) -> f64 {
    let b = &sk.bones[n];
    b.limit.map_or(0., |l| l.excess(decompose(q, b.axes())))
}
pub fn past(sk: &Rig, w: &World, n: &str) -> f64 {
    let b = &sk.bones[n];
    let parent = b.parent.as_ref().map_or(Quat::IDENTITY, |p| w[p].r);
    let e = excessive(sk, n, parent.inverse() * w[n].r);
    if e > 0.05 {
        e
    } else {
        0.
    }
}
pub fn violations(sk: &Rig, w: &World) -> BTreeMap<String, f64> {
    sk.order
        .iter()
        .filter_map(|n| {
            let e = past(sk, w, n);
            (e > 0.).then(|| (n.clone(), e))
        })
        .collect()
}
pub fn neck_rom(sk: &Rig, w: &World) -> Vec3 {
    let axis = (sk.head("head") - sk.head("neck")).normalize();
    let [a, b] = ["head", "neck"].map(|n| {
        let d = w["chest"].r.inverse() * w[n].r;
        let tw = decompose(d, axes_of(axis)).twist;
        let q = d * Quat::from_axis_angle(axis, -tw.to_radians());
        let s = if q.w < 0. { -q } else { q }.to_scaled_axis();
        Vec3::new(s.x.to_degrees(), s.z.to_degrees(), tw)
    });
    Vec3::select(a.abs().cmpge(b.abs()), a, b)
}
pub fn clavicles(sk: &Rig, w: &World) -> [[f64; 2]; 2] {
    SIDES.map(|(s, flip)| {
        let u = format!("upper_arm_{s}");
        let c = format!("clavicle_{s}");
        let d = w["chest"].r.inverse() * (head(sk, w, &u) - head(sk, w, &c));
        let rest = sk.head(&u) - sk.head(&c);
        [2, 1].map(|i| (d[i].atan2(flip * d.x) - rest[i].atan2(flip * rest.x)).to_degrees())
    })
}
pub fn twists(sk: &Rig, w: &World) -> [f64; 3] {
    let spine = axes_of(sk.head("chest") - sk.head("spine"));
    let chest = axes_of(sk.bones["chest"].tail - sk.head("chest"));
    let t = |a: &str, b: &str, axes| decompose(w[a].r.inverse() * w[b].r, axes).twist;
    [
        t("pelvis", "spine", spine),
        t("spine", "chest", chest),
        t("pelvis", "chest", chest),
    ]
}
#[derive(Debug)]
pub struct Stance {
    pub lateral: f64,
    pub roll: f64,
    pub lean: f64,
    pub shoulders: f64,
}
pub fn stance(sk: &Rig, w: &World, heading: f64) -> Stance {
    let side = |a: &str, b: &str, axis: Vec3| {
        let d = w[a].r.inverse() * w[b].r * axis;
        (d.x.atan2(d.y) - axis.x.atan2(axis.y)).to_degrees()
    };
    let lateral = side("pelvis", "spine", sk.head("chest") - sk.head("spine"))
        + side("spine", "chest", sk.bones["chest"].tail - sk.head("chest"));
    let torso = head(sk, w, "neck") - head(sk, w, "pelvis");
    let rest = sk.head("neck") - sk.head("pelvis");
    let shoulders = ry(-heading) * (head(sk, w, "upper_arm_l") - head(sk, w, "upper_arm_r"));
    Stance {
        lateral,
        roll: (w["head"].r * Vec3::X).y.clamp(-1., 1.).asin().to_degrees(),
        lean: (torso.dot(ry(heading) * Vec3::Z).atan2(torso.y) - rest.z.atan2(rest.y)).to_degrees(),
        shoulders: shoulders.z.atan2(shoulders.x).to_degrees(),
    }
}
pub fn box_gap(p: Vec3, lo: Vec3, hi: Vec3) -> f64 {
    let out = (lo - p).max(p - hi);
    out.max(Vec3::ZERO).length() + out.max_element().min(0.)
}
struct Vertex {
    p: Vec3,
    n: Vec3,
    weights: Vec<(String, f64)>,
}
impl Vertex {
    fn posed(&self, w: &World) -> Vec3 {
        self.weights
            .iter()
            .map(|(n, t)| w[n].point(self.p) * *t)
            .sum()
    }
}
pub struct Skin {
    face: Vec<Vec3>,
    back: Vec<Vertex>,
    top: Vec<Vertex>,
}
impl Skin {
    pub fn load(body: &str, bound: Option<&str>, tool: &str, out: &str) -> Result<Self> {
        let dir = Path::new(out);
        std::fs::create_dir_all(dir)?;
        let tmp = tempfile::tempdir_in(dir)?;
        let export = |src: &str| -> Result<std::path::PathBuf> {
            let name = Path::new(src).file_stem().ok_or("mesh file has no name")?;
            let path = tmp.path().join(name).with_extension("json");
            execute(
                Path::new(src),
                &json!([{"command":"save","path":path}]),
                Some(Path::new(tool)),
            )?;
            Ok(path)
        };
        let raw = load(&export(body)?)?;
        let mut face = vec![];
        for n in ["head", "jaw"] {
            for i in raw
                .parts
                .get(n)
                .and_then(|p| p["vertices"].as_array())
                .ok_or("missing face part")?
            {
                let p = raw.pos[raw.index[&i.as_u64().ok_or("invalid vertex")?]];
                if p.x < 0.01 && p.y > 1.55 && p.y < 1.69 && p.z > 0. {
                    face.push(p);
                }
            }
        }
        if face.is_empty() {
            return Err("no cheek vertices".into());
        }
        write(dir.join("face_points.json"), &face)?;
        let mut skin = Self {
            face,
            back: vec![],
            top: vec![],
        };
        let Some(path) = bound else { return Ok(skin) };
        let file = export(path)?;
        let mesh = load(&file)?;
        let mut doc: Value = read(file)?;
        let weights: Vec<(u64, Vec<(String, f64)>)> =
            serde_json::from_value(doc["mesh"]["weights"].take())?;
        let mut weights: HashMap<_, _> = weights.into_iter().collect();
        let mut normal = vec![Vec3::ZERO; mesh.pos.len()];
        for f in &mesh.faces {
            if f.len() < 3 {
                continue;
            }
            let [a, b, c] = [0, 1, 2].map(|i| mesh.pos[f[i]]);
            let n = (b - a).cross(c - a);
            for &j in f {
                normal[j] += n;
            }
        }
        for (i, &p) in mesh.pos.iter().enumerate() {
            let n = normal[i].normalize_or_zero();
            let back = p.cmpgt(Vec3::new(-0.22, 1.36, -0.20)).all()
                && p.cmplt(Vec3::new(0.06, 1.60, 0.)).all()
                && n.z < -0.3;
            let top = p.cmpgt(Vec3::new(-0.26, 1.36, -0.14)).all()
                && p.cmplt(Vec3::new(-0.08, 1.56, 0.12)).all();
            if !back && !top {
                continue;
            }
            let mut ws = weights.remove(&mesh.ids[i]).unwrap_or_default();
            ws.truncate(4);
            let total = ws.iter().map(|v| v.1).sum::<f64>().max(1e-9);
            for (_, t) in &mut ws {
                *t /= total;
            }
            if back {
                skin.back.push(Vertex {
                    p,
                    n,
                    weights: ws.clone(),
                });
            }
            if top {
                skin.top.push(Vertex { p, n, weights: ws });
            }
        }
        if skin.top.is_empty() || skin.back.is_empty() {
            return Err("bound skin lacks shoulder or back samples".into());
        }
        Ok(skin)
    }
    pub fn cheek(&self, w: &World, rifle: Frame) -> f64 {
        let f = rifle.inverse().then(w["head"]);
        self.face
            .iter()
            .map(|p| {
                box_gap(
                    f.point(*p),
                    Vec3::new(-0.016, -0.066, -0.277),
                    Vec3::new(0.016, 0.067, -0.109),
                )
            })
            .fold(f64::INFINITY, f64::min)
    }
    pub fn shoulder(&self, w: &World) -> f64 {
        w["head"].point(EYE).y
            - self
                .top
                .iter()
                .map(|v| v.posed(w).y)
                .fold(f64::NEG_INFINITY, f64::max)
    }
    pub fn hump(&self, w: &World) -> f64 {
        let inv = w["chest"].inverse();
        self.back
            .iter()
            .map(|v| (inv.point(v.posed(w)) - v.p).dot(v.n))
            .fold(f64::NEG_INFINITY, f64::max)
    }
}
pub type Kit = BTreeMap<String, (Vec3, Vec3, String, String)>;
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
fn radius(upper: bool, skin: bool, x: f64) -> f64 {
    let points: &[(f64, f64)] = match (upper, skin) {
        (true, true) => return 0.053,
        (true, false) => &[(0., 0.067), (0.3, 0.085), (1., 0.068)],
        (false, true) => &[(0., 0.04), (0.9, 0.035), (1., 0.03)],
        (false, false) => &[
            (0., 0.07),
            (0.5, 0.065),
            (0.88, 0.059),
            (0.9, 0.03),
            (1., 0.03),
        ],
    };
    for pair in points.windows(2) {
        let [(a, b), (c, d)] = [pair[0], pair[1]];
        if x <= c {
            return b + (d - b) * (x - a) / (c - a);
        }
    }
    0.03
}
#[expect(
    clippy::many_single_char_names,
    reason = "Local vectors, angles and interpolation parameters in the pose equations"
)]
pub fn clearance(sk: &Rig, w: &World, kit: &Kit, s: &str, skip: bool) -> (f64, String) {
    let inv = w["chest"].inverse();
    let mut worst = (f64::INFINITY, String::new());
    for (bone, end, upper) in [("upper_arm", "forearm", true), ("forearm", "hand", false)] {
        let a = inv.point(head(sk, w, &format!("{bone}_{s}")));
        let b = inv.point(head(sk, w, &format!("{end}_{s}")));
        let count = (a.distance(b) / 0.005).ceil().to_u32().unwrap_or(1).max(1);
        for i in 0..=count {
            let t = f64::from(i) / f64::from(count);
            let x = if upper { 0.25 + 0.75 * t } else { t };
            let p = a.lerp(b, x);
            let sleeve = radius(upper, false, x);
            let arm_radius = radius(upper, true, x);
            for (name, (lo, hi, layer, rule)) in kit {
                if skip
                    && s == "l"
                    && !upper
                    && (name.starts_with("pouch_front")
                        || name == "pouch_admin"
                        || name == "plate_front")
                {
                    continue;
                }
                let distance = box_gap(p, *lo, *hi).max(0.)
                    - if layer == "skin" { arm_radius } else { sleeve }
                    - if rule == "clear" { 0.01 } else { -0.005 };
                if distance < worst.0 {
                    worst = (distance, format!("{bone}_{s}/{name}"));
                }
            }
        }
    }
    worst
}
