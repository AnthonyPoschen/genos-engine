use crate::{read, Result};
pub use genos_character::joint_limits::{euler_of_matrix, qeuler as rot};
use genos_character::{
    joint_limits::{axes_of, compose, decompose, rolled, Axes, Limit, Turn},
    Mat3, Quat, Vec3,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
pub const HEEL: Vec3 = Vec3::new(0., -0.08, -0.060);
pub const BALL: Vec3 = Vec3::new(0.0005, -0.0592, 0.1413);
pub const TOE: Vec3 = Vec3::new(0., -0.08, 0.195);
pub const SIDES: [(&str, f64); 2] = [("l", 1.), ("r", -1.)];
#[must_use]
pub fn rx(d: f64) -> Quat {
    Quat::from_rotation_x(d.to_radians())
}
#[must_use]
pub fn ry(d: f64) -> Quat {
    Quat::from_rotation_y(d.to_radians())
}
#[must_use]
pub fn rz(d: f64) -> Quat {
    Quat::from_rotation_z(d.to_radians())
}
#[must_use]
pub fn euler(q: Quat) -> Vec3 {
    euler_of_matrix(Mat3::from_quat(q))
}
#[must_use]
pub fn turn(v: Vec3) -> Turn {
    Turn {
        flex: v.x,
        side: v.y,
        twist: v.z,
    }
}
#[must_use]
pub fn angles(t: Turn) -> Vec3 {
    Vec3::new(t.flex, t.side, t.twist)
}
#[must_use]
pub fn rounded(n: f64, p: f64) -> f64 {
    (n * p).round_ties_even() / p
}
#[must_use]
pub fn round4(v: Vec3) -> Vec3 {
    v.map(|x| rounded(x, 1e4))
}
#[must_use]
pub fn smooth(x: f64) -> f64 {
    let u = x.clamp(0., 1.);
    u * u * (3. - 2. * u)
}
#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug)]
pub struct Key {
    pub time: f64,
    #[serde(default)]
    pub rotation: Vec3,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<Vec3>,
}
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Track {
    pub bone: String,
    pub keys: Vec<Key>,
}
impl Track {
    #[allow(clippy::many_single_char_names)] // endpoints and interpolation fraction
    #[must_use]
    pub fn at(&self, t: f64) -> Key {
        let i = self.keys.partition_point(|k| k.time < t);
        if i == 0 {
            return self.keys.first().copied().unwrap_or_default();
        }
        let a = self.keys[i - 1];
        let Some(b) = self.keys.get(i) else { return a };
        let f = (t - a.time) / (b.time - a.time);
        Key {
            time: t,
            rotation: a.rotation + (b.rotation - a.rotation) * f,
            offset: a.offset.or(b.offset).map(|_| {
                a.offset
                    .unwrap_or_default()
                    .lerp(b.offset.unwrap_or_default(), f)
            }),
        }
    }
    pub fn unwrap_angles(&mut self) {
        let mut prev = None;
        for k in &mut self.keys {
            if let Some(v) = prev {
                let delta: Vec3 = v - k.rotation;
                k.rotation += 360. * (delta / 360.).map(f64::round_ties_even);
            }
            prev = Some(k.rotation);
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct Clip {
    pub name: String,
    pub duration: f64,
    pub tracks: Vec<Track>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
impl Clip {
    #[must_use]
    pub fn pose(&self, t: f64) -> Pose {
        let mut p = Pose::default();
        for tr in &self.tracks {
            let k = tr.at(t);
            p.r.insert(tr.bone.clone(), k.rotation);
            if let Some(v) = k.offset {
                p.off.insert(tr.bone.clone(), v);
            }
        }
        p
    }
    #[must_use]
    pub fn track(&self, n: &str) -> Option<&Track> {
        self.tracks.iter().find(|tr| tr.bone == n)
    }
    #[must_use]
    pub fn renamed(&self, n: &str) -> Self {
        Self {
            name: n.into(),
            ..self.clone()
        }
    }
    #[must_use]
    pub fn velocity(&self) -> Vec3 {
        self.extra
            .get("velocity")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }
}
#[derive(Serialize, Deserialize)]
pub struct Set {
    pub clips: Vec<Clip>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}
impl Set {
    /// # Errors
    /// Fails if the name is absent from this clip set.
    pub fn get(&self, n: &str) -> Result<&Clip> {
        self.clips
            .iter()
            .find(|c| c.name == n)
            .ok_or_else(|| format!("missing clip {n}").into())
    }
}
pub type Keys = BTreeMap<String, Vec3>;
#[derive(Default, Clone, Debug)]
pub struct Pose {
    pub r: Keys,
    pub off: Keys,
}
impl Pose {
    #[must_use]
    pub fn local(&self, n: &str) -> Quat {
        rot(self.r.get(n).copied().unwrap_or_default())
    }
    pub fn set(&mut self, n: &str, q: Quat) {
        self.r.insert(n.into(), euler(q));
    }
    #[must_use]
    pub fn offset(&self, n: &str) -> Vec3 {
        self.off.get(n).copied().unwrap_or_default()
    }
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Frame {
    pub r: Quat,
    pub t: Vec3,
}
impl Frame {
    #[must_use]
    pub fn point(self, p: Vec3) -> Vec3 {
        self.r * p + self.t
    }
    #[must_use]
    pub fn inverse(self) -> Self {
        Self {
            r: self.r.inverse(),
            t: self.r.inverse() * -self.t,
        }
    }
    #[must_use]
    pub fn then(self, child: Self) -> Self {
        Self {
            r: self.r * child.r,
            t: self.point(child.t),
        }
    }
}
pub type World = HashMap<String, Frame>;
#[derive(Deserialize, Clone)]
pub struct Bone {
    pub name: String,
    pub parent: Option<String>,
    #[serde(rename = "position")]
    pub head: Vec3,
    pub tail: Vec3,
    pub limit: Option<Limit>,
}
impl Bone {
    #[must_use]
    pub fn axes(&self) -> Axes {
        rolled(
            axes_of(self.tail - self.head),
            self.limit.map_or(0., |l| l.roll),
        )
    }
}
#[derive(Deserialize)]
pub struct Share {
    pub name: String,
    pub bones: Vec<String>,
    pub flex: Vec<f64>,
    pub side: Vec<f64>,
    pub twist: Vec<f64>,
}
#[derive(Deserialize)]
struct Document {
    key: String,
    bones: Vec<Bone>,
    #[serde(default)]
    shares: Vec<Share>,
}
pub struct Rig {
    pub key: String,
    pub order: Vec<String>,
    pub bones: HashMap<String, Bone>,
    pub shares: HashMap<String, Share>,
    chains: Vec<Chain>,
}
struct Chain {
    name: &'static str,
    names: [&'static str; 3],
    axes: Axes,
    parts: [Vec3; 3],
    axes_of: [Axes; 3],
    low: [Vec3; 3],
    high: [Vec3; 3],
    full: bool,
}
impl Rig {
    pub fn real_only(&mut self) {
        self.chains.clear();
    }
    /// # Errors
    /// Fails if the skeleton cannot be read or ordered by parent.
    pub fn load(path: &str) -> Result<Self> {
        let mut doc: Document = read(path)?;
        let mut bones = HashMap::new();
        let mut order = vec![];
        while !doc.bones.is_empty() {
            let i = doc
                .bones
                .iter()
                .position(|b| b.parent.as_ref().is_none_or(|n| bones.contains_key(n)))
                .ok_or("cyclic or missing bone parent")?;
            let b = doc.bones.remove(i);
            order.push(b.name.clone());
            bones.insert(b.name.clone(), b);
        }
        let shares: HashMap<_, _> = doc
            .shares
            .into_iter()
            .map(|s| (s.name.clone(), s))
            .collect();
        let mut chains = vec![];
        for (name, names, rule) in [
            ("spine", ["spine_1", "spine_2", "chest"], "torso_turn"),
            ("neck", ["neck_1", "neck_2", "head"], "head_turn"),
        ] {
            let [a, b, top] = names;
            if !bones.contains_key(a) || !bones.contains_key(b) || bones.contains_key(name) {
                continue;
            }
            let mut alias = bones[a].clone();
            alias.name = name.into();
            alias.tail = bones[b].tail;
            bones.insert(name.into(), alias);
            let rule = shares.get(rule);
            let full = rule.is_some_and(|s| s.bones == names) && bones.contains_key(top);
            let axes = axes_of(bones[if full { top } else { b }].tail - bones[a].head);
            let parts = names.map(|n| {
                rule.and_then(|s| {
                    s.bones
                        .iter()
                        .position(|v| v == n)
                        .map(|i| Vec3::new(s.flex[i], s.side[i], s.twist[i]))
                })
                .unwrap_or(Vec3::ONE)
            });
            let band = |i: usize| {
                names.map(|n| {
                    bones
                        .get(n)
                        .and_then(|x| x.limit)
                        .map_or(Vec3::splat([-180., 180.][i]), |l| {
                            Vec3::new(l.flex[i], l.side[i], l.twist[i])
                        })
                })
            };
            chains.push(Chain {
                name,
                names,
                axes,
                parts,
                axes_of: names.map(|n| bones.get(n).map_or(axes, Bone::axes)),
                low: band(0).map(|v| v + 0.25),
                high: band(1).map(|v| v - 0.25),
                full,
            });
        }
        Ok(Self {
            key: doc.key,
            order,
            bones,
            shares,
            chains,
        })
    }
    #[must_use]
    pub fn head(&self, n: &str) -> Vec3 {
        self.bones[n].head
    }
    #[must_use]
    pub fn split(&self, p: &Pose) -> (Pose, BTreeMap<String, f64>) {
        let mut result = p.clone();
        let mut left = BTreeMap::new();
        for c in &self.chains {
            if result.r.remove(c.name).is_some() {
                let top = c.names[2];
                let whole = p.local(c.name) * if c.full { p.local(top) } else { Quat::IDENTITY };
                let curve = if c.name == "neck" {
                    result.r.remove("neck_curve").unwrap_or_default()
                } else {
                    Vec3::ZERO
                };
                let (rs, loss) = c.solve(whole, c.full, curve);
                left.insert(c.name.into(), loss);
                for (n, q) in c.names.iter().zip(rs).take(if c.full { 3 } else { 2 }) {
                    result.set(n, q);
                }
            }
            if let Some(off) = result.off.remove(c.name) {
                result.off.insert(c.names[0].into(), off);
            }
        }
        (result, left)
    }
    #[must_use]
    pub fn pose(&self, p: &Pose) -> World {
        let (real, _) = self.split(p);
        let mut w = World::with_capacity(self.bones.len());
        let local = |n: &str, p: &Pose| {
            let h = self.head(n);
            let r = p.local(n);
            Frame {
                r,
                t: h - r * h + p.offset(n),
            }
        };
        for n in &self.order {
            let parent = self.bones[n]
                .parent
                .as_ref()
                .map_or(Frame::default(), |v| w[v]);
            w.insert(n.clone(), parent.then(local(n, &real)));
        }
        for c in &self.chains {
            let f = if c.full {
                self.bones[c.name]
                    .parent
                    .as_ref()
                    .map_or(Frame::default(), |v| w[v])
                    .then(local(c.name, p))
            } else {
                w[c.names[1]]
            };
            w.insert(c.name.into(), f);
        }
        w
    }
    #[must_use]
    pub fn point(&self, w: &World, n: &str, p: Vec3) -> Vec3 {
        for c in &self.chains {
            if c.name == n {
                let b = &self.bones[n];
                let next = self.head(c.names[1]);
                return w[c.names[usize::from((p - next).dot(b.tail - b.head) >= 0.)]].point(p);
            }
        }
        w[n].point(p)
    }
    pub fn convert(&self, clip: &mut Clip, split: bool) -> BTreeMap<String, f64> {
        let mut worst = BTreeMap::new();
        for c in &self.chains {
            let [a, b, top] = c.names;
            let x = clip.track(if split { c.name } else { a });
            let y = clip
                .track(if split { top } else { b })
                .filter(|_| !split || c.full);
            if x.is_none() && (split || y.is_none()) {
                continue;
            }
            let curve = clip
                .track("neck_curve")
                .filter(|_| split && c.name == "neck");
            let mut times: Vec<_> = x
                .into_iter()
                .chain(y)
                .flat_map(|t| t.keys.iter().map(|k| k.time))
                .collect();
            times.sort_by(f64::total_cmp);
            times.dedup();
            let mut tracks = if split {
                c.names[..if y.is_some() { 3 } else { 2 }].to_vec()
            } else {
                vec![c.name]
            }
            .into_iter()
            .map(|n| Track {
                bone: n.into(),
                keys: vec![],
            })
            .collect::<Vec<_>>();
            let mut max_loss = 0_f64;
            for time in times {
                let first = x.map_or_else(Key::default, |t| t.at(time));
                let whole =
                    rot(first.rotation) * y.map_or(Quat::IDENTITY, |t| rot(t.at(time).rotation));
                let (qs, loss) = if split {
                    c.solve(
                        whole,
                        y.is_some(),
                        curve.map_or(Vec3::ZERO, |t| t.at(time).rotation),
                    )
                } else {
                    ([whole; 3], 0.)
                };
                max_loss = max_loss.max(loss);
                for (i, (tr, q)) in tracks.iter_mut().zip(qs).enumerate() {
                    tr.keys.push(Key {
                        time,
                        rotation: round4(euler(q)),
                        offset: if i == 0 { first.offset } else { None },
                    });
                }
            }
            if split {
                for t in &mut tracks {
                    t.unwrap_angles();
                    for k in &mut t.keys {
                        k.rotation = round4(k.rotation);
                    }
                }
            }
            let keyed = y.is_some();
            let bent = curve.is_some();
            clip.tracks.retain(|t| {
                if split {
                    t.bone != c.name
                        && (!keyed || t.bone != top)
                        && (!bent || t.bone != "neck_curve")
                } else {
                    t.bone != a && t.bone != b
                }
            });
            clip.tracks.extend(tracks);
            worst.insert(c.name.into(), max_loss);
        }
        worst
    }
}
impl Chain {
    // Distribute swing and twist by share, then give residual rotation to the last
    // joint. Send overflow back to earlier joints in proportion to their room.
    fn solve(&self, q: Quat, top: bool, curve: Vec3) -> ([Quat; 3], f64) {
        let last = if top { 2 } else { 1 };
        let whole = angles(decompose(q, self.axes));
        let mut parts = self.parts;
        let sum = parts[..=last]
            .iter()
            .sum::<Vec3>()
            .map(|x| if x == 0. { 1. } else { x });
        let rest = parts[1..=last]
            .iter()
            .sum::<Vec3>()
            .map(|x| if x == 0. { 1. } else { x });
        let curve = Vec3::new(curve.x, curve.z, 0.);
        for (i, p) in parts.iter_mut().take(last).enumerate() {
            *p = whole * *p / sum + if i == 0 { curve } else { -curve * *p / rest };
            if self.full {
                *p = p.clamp(self.low[i], self.high[i]);
            }
        }
        if !self.full {
            let r = compose(turn(parts[0]), self.axes);
            return ([r, r.inverse() * q, Quat::IDENTITY], 0.);
        }
        let mut qs = [Quat::IDENTITY; 3];
        let mut loss = 0.;
        for _ in 0..12 {
            let mut above = Quat::IDENTITY;
            for i in 0..last {
                qs[i] = compose(turn(parts[i]), self.axes_of[i]);
                above *= qs[i];
            }
            let residual = above.inverse() * q;
            let d = angles(decompose(residual, self.axes_of[last]));
            let held = d.clamp(self.low[last], self.high[last]);
            let over = d - held;
            if over.abs().max_element() < 1e-3 {
                qs[last] = residual;
                return (qs, 0.);
            }
            qs[last] = compose(turn(held), self.axes_of[last]);
            loss = qs[last].angle_between(residual).to_degrees();
            let mut moved = false;
            for k in 0..3 {
                let e = over[k];
                if e.abs() < 1e-3 {
                    continue;
                }
                let room: [f64; 3] = std::array::from_fn(|i| {
                    if e > 0. {
                        self.high[i][k] - parts[i][k]
                    } else {
                        parts[i][k] - self.low[i][k]
                    }
                });
                let total = room[..last].iter().sum::<f64>();
                if total < 1e-6 {
                    continue;
                }
                for i in 0..last {
                    parts[i][k] += e.clamp(-total, total) * room[i] / total;
                }
                moved = true;
            }
            if !moved {
                break;
            }
        }
        (qs, loss)
    }
}

impl Rig {
    /// Split an isolated neck or spine turn while preserving the separate head or chest key.
    #[must_use]
    pub fn split_pair(&self, name: &str, rotation: Quat) -> Option<[(&'static str, Quat); 2]> {
        let chain = self.chains.iter().find(|c| c.name == name)?;
        let (rotations, _) = chain.solve(rotation, false, Vec3::ZERO);
        Some(std::array::from_fn(|i| (chain.names[i], rotations[i])))
    }
}

#[test]
fn split_preserves_head_turn_and_offset_while_curving_neck() -> Result {
    let sk = Rig::load(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../assets/rigs/humanoid.skeleton"
    ))?;
    let mut p = Pose::default();
    p.set("neck", rx(6.));
    p.set("head", ry(10.));
    p.off.insert("neck".into(), Vec3::Y * 0.02);
    let (straight, _) = sk.split(&p);
    p.set("neck_curve", rx(4.));
    let (bent, loss) = sk.split(&p);
    assert!(loss["neck"] < 1e-4);
    assert!(
        straight
            .local("neck_1")
            .angle_between(bent.local("neck_1"))
            .to_degrees()
            > 1.
    );
    let turn = bent.local("neck_1") * bent.local("neck_2") * bent.local("head");
    assert!(turn.angle_between(rx(6.) * ry(10.)).to_degrees() < 1e-4);
    assert_eq!(bent.offset("neck_1"), p.offset("neck"));
    Ok(())
}
