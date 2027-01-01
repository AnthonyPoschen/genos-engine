use super::{
    math::{add, average, index, mul, number, round, smooth, Point},
    read, Result,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
#[derive(Deserialize, Serialize)]
pub struct Bone {
    pub name: String,
    pub parent: Option<String>,
    pub position: Point,
    pub tail: Point,
    dqs_blend: u8,
}
#[derive(Deserialize)]
pub struct Digits {
    pub fingers: BTreeMap<String, [f64; 7]>,
    stations: Vec<f64>,
    thumb: Vec<f64>,
}
#[derive(Deserialize)]
struct Hand {
    loops: BTreeMap<String, Vec<Vec<usize>>>,
    edges: Vec<[usize; 2]>,
}
pub type Weights = Vec<(String, f64)>;

pub fn field(part: &str, parent: &str, [x, y, z]: Point) -> Result<Weights> {
    let width = x.abs();
    let side = if x >= 0. { "l" } else { "r" };
    let suffix = |name: &str| format!("{name}_{side}");
    let mut weights = Vec::new();
    let mut push = |bone: String, value: f64| {
        if value > 1e-8 {
            weights.push((bone, round(value, 1e8)));
        }
    };
    if matches!(
        part,
        "face" | "ear_l" | "ear_r" | "eye_l" | "eye_r" | "shades"
    ) {
        let neck = smooth((y - 1429.) / 88.);
        let upper = smooth((y - 1462.) / 93.);
        let skull = smooth((y - 1468.) / 105.);
        push("chest".into(), 1. - neck);
        push("neck_1".into(), neck - upper);
        push("neck_2".into(), upper - skull);
        push("head".into(), skull);
    } else if matches!(parent, "field_belt" | "utility") {
        push("pelvis".into(), 1.);
    } else if matches!(parent, "covered_helmet" | "dust_goggles" | "patrol_cap") {
        push("head".into(), 1.);
    } else if matches!(
        parent,
        "woodland_vest" | "left_pouch" | "right_pouch" | "water_pack"
    ) {
        push("chest".into(), 1.);
    } else if part == "shorts"
        || matches!(parent, "field_trousers" | "legs" | "desert_boots" | "socks")
    {
        let thigh = smooth((945. - y) / 236.)
            * (1. - smooth((y - 613.) / 180.) * (1. - smooth(width / 150.)));
        let shin = smooth((622. - y) / 176.);
        let foot = smooth((166. - y) / 103.);
        let toes = smooth((z - 34.) / 60.) * smooth((104. - y) / 50.);
        push("pelvis".into(), 1. - thigh);
        push(suffix("thigh"), thigh - shin);
        push(suffix("shin"), shin - foot);
        push(suffix("foot"), foot - toes);
        push(suffix("toes"), toes);
    } else if matches!(parent, "field_coat" | "undershirt") {
        let rise = smooth((y - 1304.) / 120.);
        let arm = smooth((width - 150. + 25. * rise) / (69. + 75. * rise))
            * smooth((1504. - y) / 112.)
            * smooth((y - 1234.) / 30.);
        let clav = smooth((width - 76.) / 111.) * smooth((y - 1300.) / 120.) * (1. - arm);
        let spine = smooth((y - 995.) / 45.);
        let upper = smooth((y - 1040.) / 32.);
        let chest = smooth((y - 1072.) / 32.);
        push("pelvis".into(), 1. - spine);
        push("spine_1".into(), spine - upper);
        push("spine_2".into(), upper - chest);
        push("chest".into(), chest - arm - clav);
        push(suffix("clavicle"), clav);
        push(suffix("upper_arm"), arm);
    } else if part == "short_sleeves"
        || matches!(parent, "hands" | "leather_gloves" | "long_sleeves")
    {
        let width = if part.starts_with("sleeve_") {
            75.
        } else {
            51.
        };
        let span = 84. + width * smooth((z + 18.) / 64.);
        let elbow = smooth(0.5 + (1153. - y) / (2. * span));
        let twist = elbow.min(smooth((1019. - y) / 71.));
        let hand = smooth((948. - y) / 70.);
        push(suffix("upper_arm"), 1. - elbow);
        push(suffix("forearm"), elbow - twist);
        push(suffix("forearm_twist"), twist - hand);
        push(suffix("hand"), hand);
    } else {
        return Err(format!("missing bind field for {part} ({parent})").into());
    }
    if (weights.iter().map(|w| w.1).sum::<f64>() - 1.).abs() > 1e-6 {
        return Err(format!("invalid weights at {part}").into());
    }
    Ok(weights)
}
pub struct Rig {
    pub bones: Vec<Bone>,
    pub weights: Vec<Weights>,
    pub coords: Vec<[f64; 4]>,
    pub digits: Digits,
}
impl Rig {
    pub fn new() -> Result<Self> {
        Ok(Self {
            bones: read("skeleton")?,
            weights: Vec::new(),
            coords: Vec::new(),
            digits: read("digits")?,
        })
    }
    pub fn bind_hands(
        &mut self,
        parts: &HashMap<String, Vec<usize>>,
        points: &[Point],
    ) -> Result<()> {
        self.coords.resize(points.len(), [0.; 4]);
        for side in ["l", "r"] {
            let mut centres = HashMap::<String, [Point; 4]>::new();
            for kind in ["glove", "hand"] {
                let part = format!("{kind}_{side}");
                let ids = &parts[&part];
                let data: Hand = read(&part)?;
                let mut roots = HashMap::<usize, Vec<String>>::new();
                for digit in ["index", "middle", "ring", "pinky", "thumb"] {
                    let thumb = digit == "thumb";
                    let rows = &data.loops[digit];
                    let pivots = if thumb {
                        [0, 3, 7, rows.len() - 1]
                    } else {
                        [0, 5, 11, rows.len() - 1]
                    };
                    let chain = centres.entry(digit.to_owned()).or_default();
                    for (centre, k) in chain.iter_mut().zip(pivots) {
                        let row = rows[k].iter().map(|&i| points[ids[i]]).collect::<Vec<_>>();
                        *centre = add(*centre, mul(average(&row), 0.5));
                    }
                    let stations = if thumb {
                        &self.digits.thumb
                    } else {
                        &self.digits.stations
                    };
                    for (k, row) in rows.iter().enumerate() {
                        let t = stations.get(k).copied().unwrap_or(1.);
                        let (base, mid, tip) = if thumb {
                            (smooth(t / 0.48), 0.30, 0.61)
                        } else {
                            ([0.55, 0.75, 0.92].get(k).copied().unwrap_or(1.), 0.40, 0.70)
                        };
                        let u = base
                            + smooth((t - mid + 0.095) / 0.19)
                            + smooth((t - tip + 0.085) / 0.17);
                        let bone = index(u);
                        let a = u - number(bone);
                        let parent = if bone == 0 {
                            part.replace("glove", "hand")
                        } else {
                            format!("{digit}_{bone}_{side}")
                        };
                        let mut blend = vec![(parent, round(1. - a, 1e8))];
                        if a > 0. {
                            blend.push((format!("{digit}_{}_{side}", bone + 1), round(a, 1e8)));
                        }
                        for (j, &local) in row.iter().enumerate() {
                            let id = ids[local];
                            self.weights[id].clone_from(&blend);
                            if k == 0 && !thumb {
                                roots
                                    .entry(id)
                                    .or_default()
                                    .push(format!("{digit}_1_{side}"));
                            }
                            if k > 0 {
                                let angle = number(j) * std::f64::consts::PI / 8.
                                    + if thumb { t * 0.58 } else { 0. };
                                let (sine, cosine) = angle.sin_cos();
                                self.coords[id] = if k == rows.len() - 1 {
                                    [1., 0., 0., f64::from(thumb)]
                                } else if thumb {
                                    [t, cosine, sine, 1.]
                                } else {
                                    [t, sine, cosine, 0.]
                                };
                            }
                        }
                    }
                }
                self.bind_edges(ids, &data, roots);
            }
            for (digit, mut chain) in centres {
                if let Some(f) = self.digits.fingers.get(&digit) {
                    chain[0] = [if side == "l" { f[0] } else { -f[0] }, f[1], f[2]];
                }
                for i in 0..3 {
                    let name = format!("{digit}_{}_{side}", i + 1);
                    let bone = self
                        .bones
                        .iter_mut()
                        .find(|b| b.name == name)
                        .ok_or("missing digit joint")?;
                    bone.position = mul(chain[i], 0.001);
                    bone.tail = mul(chain[i + 1], 0.001);
                }
            }
        }
        if self.weights.iter().any(|w| w.len() > 4) {
            return Err("too many influences".into());
        }
        Ok(())
    }
    fn bind_edges(&mut self, ids: &[usize], data: &Hand, roots: HashMap<usize, Vec<String>>) {
        for (id, names) in roots {
            if names.len() > 1 {
                let weight = self.weights[id][1].1 / number(names.len());
                self.weights[id].truncate(1);
                self.weights[id].extend(names.into_iter().map(|name| (name, weight)));
            }
        }
        for (&id, &[a, b]) in ids[ids.len() - data.edges.len()..].iter().zip(&data.edges) {
            let (left, right) = (ids[a], ids[b]);
            let mut mix = Weights::new();
            for (bone, w) in self.weights[left].iter().chain(&self.weights[right]) {
                if let Some(pair) = mix.iter_mut().find(|p| p.0 == *bone) {
                    pair.1 += w / 2.;
                } else {
                    mix.push((bone.clone(), w / 2.));
                }
            }
            self.weights[id] = mix;
            self.coords[id] =
                [0, 1, 2, 3].map(|i| f64::midpoint(self.coords[left][i], self.coords[right][i]));
        }
    }
}
