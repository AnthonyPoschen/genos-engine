//! Rig and skin checks: weights, bones, and how the mesh stretches in pose.
//!
//! A pose is a rotation per bone about that bone's rest pivot, as
//! mesh-workbench poses a clip (euler degrees, X then Y then Z, relative to
//! the parent). Skinning uses Dual Quaternion Skinning (Kavan et al., 2008) by
//! default, with an optional per-bone `dqs_blend` factor (1.0 pure DQS, 0.0 LBS),
//! plus pose-space corrective blendshapes. The stress set bends every bone with
//! a parent by 60 degrees each way about each axis, one bone at a time, and
//! reports edge stretch, volume retention, twist retention, and joint edge-loop
//! density. A failure names the vertices and suggests `auto_weights` or
//! `add_bone` when they sit far from the current rig.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{count, cross, dot, length, sub, Bone, BoneDriver, Model};

/// Weights summing within this of 1 are normalised.
const SUM_TOLERANCE: f64 = 1e-3;
/// Most influences a vertex keeps at cook.
const MAX_INFLUENCES: usize = 4;
/// Angle of each stress pose, in degrees.
const STRESS_DEGREES: f64 = 60.0;
const WORST: usize = 5;

/// Per-bone weight figures.
#[derive(Clone, Debug, PartialEq)]
pub struct BoneStat {
    pub name: String,
    /// Vertices with any weight on the bone.
    pub vertices: usize,
    pub peak: f64,
    pub above_half: usize,
    /// Vertices this bone pulls most though it is not one of their two nearest bones.
    pub far_dominated: usize,
}

/// A vertex pulled most by a bone that is not among its two nearest.
#[derive(Clone, Debug, PartialEq)]
pub struct Mismatch {
    pub vertex: u64,
    pub dominant: String,
    pub nearest: [String; 2],
}

/// The weight and bone check.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skin {
    pub bones: usize,
    pub weighted_vertices: usize,
    pub unweighted_vertices: Vec<u64>,
    pub off_sum_vertices: Vec<u64>,
    pub over_influence_vertices: usize,
    pub unknown_bone_references: usize,
    pub unused_bones: Vec<String>,
    pub per_bone: Vec<BoneStat>,
    pub mismatches: Vec<Mismatch>,
    pub bones_outside_bounds: Vec<String>,
    /// Largest distance between a left bone and its mirror, with the pair.
    pub mirror_error: Option<(f64, String, String)>,
}

/// An edge that changed length in a pose.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeStretch {
    pub bone: String,
    pub pose: String,
    pub edge: [u64; 2],
    /// The larger of posed over rest length and its inverse, so 2 means twice as long or half as long.
    pub ratio: f64,
}

/// Volume of the mesh after a stress pose, as a fraction of rest volume.
#[derive(Clone, Debug, PartialEq)]
pub struct VolumeLoss {
    pub bone: String,
    pub pose: String,
    /// Posed signed volume over rest volume. Below 1 is a loss.
    pub ratio: f64,
}

/// A twist about a bone that pulled joint vertices inward (the candy-wrapper).
#[derive(Clone, Debug, PartialEq)]
pub struct TwistLoss {
    pub bone: String,
    /// Rest joint radius over posed joint radius. Above 1 is a collapse.
    pub ratio: f64,
    pub vertices: usize,
}

/// Per-joint volume and twist radius retention ratios.
#[derive(Clone, Debug, PartialEq)]
pub struct JointVolume {
    pub bone: String,
    /// Worst posed-over-rest mesh volume ratio across this bone's stress poses (1.0 = full retention).
    pub volume_retention: f64,
    /// Posed-over-rest joint cross-section radius ratio under a 180-degree twist (1.0 = no collapse).
    pub twist_retention: Option<f64>,
}

/// Edge-loop density around a bend joint (diagnostic, non-breaking).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JointLoop {
    pub bone: String,
    /// Circumferential edge loops found in the joint bend zone.
    pub loops: usize,
    /// True when the joint has at least 3 supporting edge loops.
    pub adequate: bool,
}

/// The pose stress test.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub poses: usize,
    pub edges_over_limit: usize,
    /// The worst edge per bone, worst first, for bones that stretch at all.
    pub worst_per_bone: Vec<EdgeStretch>,
    pub limit: f64,
    pub volume_limit: f64,
    pub volume_rest: f64,
    /// The stress pose that lost the most volume, when rest volume is positive.
    pub worst_volume: Option<VolumeLoss>,
    pub twist_limit: f64,
    /// The bone whose 180-degree twist collapsed the joint radius most.
    pub worst_twist: Option<TwistLoss>,
    /// Per-joint volume and twist radius retention ratios across parented bones.
    pub joint_volume: Vec<JointVolume>,
    /// Non-breaking diagnostic report of supporting edge loops around each bend joint.
    pub joint_loops: Vec<JointLoop>,
    /// Vertices that sit on an edge over the stretch limit, worst first.
    pub over_limit_vertices: Vec<u64>,
    /// What to try when the pose check fails: the vertices, then `auto_weights` or `add_bone`.
    pub hint: Option<String>,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            poses: 0,
            edges_over_limit: 0,
            worst_per_bone: Vec::new(),
            limit: 1.5,
            volume_limit: 0.5,
            volume_rest: 0.0,
            worst_volume: None,
            twist_limit: 2.0,
            worst_twist: None,
            joint_volume: Vec::new(),
            joint_loops: Vec::new(),
            over_limit_vertices: Vec::new(),
            hint: None,
        }
    }
}

type Matrix = [[f64; 4]; 3];
type Segment = ([f64; 3], [f64; 3]);

const IDENTITY: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    let mut out = [[0.0; 4]; 3];
    for r in 0..3 {
        for c in 0..4 {
            out[r][c] =
                (0..3).map(|k| a[r][k] * b[k][c]).sum::<f64>() + if c == 3 { a[r][3] } else { 0.0 };
        }
    }
    out
}

fn apply(m: &Matrix, p: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
}

fn apply_linear(m: &Matrix, v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}

type Quat = [f64; 4];
type DualQuat = (Quat, Quat);

fn quat_dot(a: Quat, b: Quat) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

fn quat_mul(a: Quat, b: Quat) -> Quat {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}

fn quat_conj(q: Quat) -> Quat {
    [q[0], -q[1], -q[2], -q[3]]
}

fn quat_normalize(q: Quat) -> Quat {
    let len = quat_dot(q, q).sqrt();
    if len <= 1e-18 {
        [1.0, 0.0, 0.0, 0.0]
    } else {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    }
}

fn rotate_vec(q: Quat, p: [f64; 3]) -> [f64; 3] {
    let qv = [q[1], q[2], q[3]];
    let uv = cross(qv, p);
    let inner = [
        uv[0] + q[0] * p[0],
        uv[1] + q[0] * p[1],
        uv[2] + q[0] * p[2],
    ];
    let delta = cross(qv, inner);
    [
        p[0] + 2.0 * delta[0],
        p[1] + 2.0 * delta[1],
        p[2] + 2.0 * delta[2],
    ]
}

fn matrix_to_quat(m: &Matrix) -> Quat {
    let trace = m[0][0] + m[1][1] + m[2][2];
    let raw = if trace > 0.0 {
        let s = 2.0 * (trace + 1.0).max(0.0).sqrt();
        [
            0.25 * s,
            (m[2][1] - m[1][2]) / s,
            (m[0][2] - m[2][0]) / s,
            (m[1][0] - m[0][1]) / s,
        ]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = 2.0 * (1.0 + m[0][0] - m[1][1] - m[2][2]).max(1e-18).sqrt();
        [
            (m[2][1] - m[1][2]) / s,
            0.25 * s,
            (m[0][1] + m[1][0]) / s,
            (m[0][2] + m[2][0]) / s,
        ]
    } else if m[1][1] > m[2][2] {
        let s = 2.0 * (1.0 + m[1][1] - m[0][0] - m[2][2]).max(1e-18).sqrt();
        [
            (m[0][2] - m[2][0]) / s,
            (m[0][1] + m[1][0]) / s,
            0.25 * s,
            (m[1][2] + m[2][1]) / s,
        ]
    } else {
        let s = 2.0 * (1.0 + m[2][2] - m[0][0] - m[1][1]).max(1e-18).sqrt();
        [
            (m[1][0] - m[0][1]) / s,
            (m[0][2] + m[2][0]) / s,
            (m[1][2] + m[2][1]) / s,
            0.25 * s,
        ]
    };
    quat_normalize(raw)
}

fn matrix_to_dual_quat(m: &Matrix) -> DualQuat {
    let qr = matrix_to_quat(m);
    let t = [m[0][3], m[1][3], m[2][3]];
    let qt = [0.0, t[0], t[1], t[2]];
    let prod = quat_mul(qt, qr);
    let qd = [0.5 * prod[0], 0.5 * prod[1], 0.5 * prod[2], 0.5 * prod[3]];
    (qr, qd)
}

fn apply_dual_quat(dq: DualQuat, p: [f64; 3]) -> [f64; 3] {
    let (qr, qd) = dq;
    let rot = rotate_vec(qr, p);
    let t = quat_mul(qd, quat_conj(qr));
    [rot[0] + 2.0 * t[1], rot[1] + 2.0 * t[2], rot[2] + 2.0 * t[3]]
}

fn corrective_weight(shape: &BoneDriver, local: &Matrix) -> f64 {
    let len = length(shape.axis);
    if len <= 1e-12 || !shape.trigger_deg.is_finite() || shape.trigger_deg.abs() <= 1e-12 {
        return 0.0;
    }
    let axis = [
        shape.axis[0] / len,
        shape.axis[1] / len,
        shape.axis[2] / len,
    ];
    let mut q = matrix_to_quat(local);
    if q[0] < 0.0 {
        q = [-q[0], -q[1], -q[2], -q[3]];
    }
    let proj = q[1] * axis[0] + q[2] * axis[1] + q[3] * axis[2];
    let angle_deg = (2.0 * proj.atan2(q[0])).to_degrees();
    let (signed, target) = if shape.trigger_deg < 0.0 {
        (-angle_deg, -shape.trigger_deg)
    } else {
        (angle_deg, shape.trigger_deg)
    };
    let falloff = shape.falloff_deg.abs();
    if falloff <= 1e-12 {
        return if signed >= target - 1e-9 { 1.0 } else { 0.0 };
    }
    let start = target - falloff;
    let u = ((signed - start) / falloff).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Rotation by euler degrees (X first), about `pivot`.
fn about(degrees: [f64; 3], pivot: [f64; 3]) -> Matrix {
    let [x, y, z] = degrees.map(f64::to_radians);
    let (sx, cx) = x.sin_cos();
    let (sy, cy) = y.sin_cos();
    let (sz, cz) = z.sin_cos();
    let rx = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, cx, -sx, 0.0],
        [0.0, sx, cx, 0.0],
    ];
    let ry = [
        [cy, 0.0, sy, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [-sy, 0.0, cy, 0.0],
    ];
    let rz = [
        [cz, -sz, 0.0, 0.0],
        [sz, cz, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ];
    let mut m = multiply(&rz, &multiply(&ry, &rx));
    let turned = apply(&m, pivot);
    for k in 0..3 {
        m[k][3] = pivot[k] - turned[k];
    }
    m
}

/// Rotation by `degrees` about `axis` through `pivot`.
#[expect(
    clippy::many_single_char_names,
    reason = "the rotation axis and matrix use short geometric names"
)]
fn about_axis(degrees: f64, axis: [f64; 3], pivot: [f64; 3]) -> Matrix {
    let len = length(axis);
    let k = if len < 1e-12 {
        [0.0, 1.0, 0.0]
    } else {
        [axis[0] / len, axis[1] / len, axis[2] / len]
    };
    let (sin, cos) = degrees.to_radians().sin_cos();
    let t = 1.0 - cos;
    let (x, y, z) = (k[0], k[1], k[2]);
    let mut m = [
        [
            t * x * x + cos,
            t * x * y - sin * z,
            t * x * z + sin * y,
            0.0,
        ],
        [
            t * y * x + sin * z,
            t * y * y + cos,
            t * y * z - sin * x,
            0.0,
        ],
        [
            t * z * x - sin * y,
            t * z * y + sin * x,
            t * z * z + cos,
            0.0,
        ],
    ];
    let turned = apply(&m, pivot);
    for r in 0..3 {
        m[r][3] = pivot[r] - turned[r];
    }
    m
}

fn skinning_local(bones: &[Bone], locals: &BTreeMap<&str, Matrix>) -> BTreeMap<String, Matrix> {
    let mut out: BTreeMap<String, Matrix> = BTreeMap::new();
    for _ in 0..=bones.len() {
        if out.len() == bones.len() {
            break;
        }
        for bone in bones {
            if out.contains_key(&bone.name) {
                continue;
            }
            let parent = match &bone.parent {
                None => IDENTITY,
                Some(name) => match out.get(name) {
                    Some(m) => *m,
                    None if bones.iter().any(|b| &b.name == name) => continue,
                    None => IDENTITY,
                },
            };
            let local = locals.get(bone.name.as_str()).copied().unwrap_or(IDENTITY);
            out.insert(bone.name.clone(), multiply(&parent, &local));
        }
    }
    out
}

/// Add each bone's offset to its local matrix's translation: the turn about
/// the head comes first, then the move. A bone with an offset and no turn
/// gets a pure translation.
fn moved<'a>(mut locals: BTreeMap<&'a str, Matrix>, offsets: &BTreeMap<&'a str, [f64; 3]>) -> BTreeMap<&'a str, Matrix> {
    for (&name, offset) in offsets {
        let m = locals.entry(name).or_insert(IDENTITY);
        for k in 0..3 {
            m[k][3] += offset[k];
        }
    }
    locals
}

fn local_matrices<'a>(
    bones: &[Bone],
    rotations: &BTreeMap<&'a str, [f64; 3]>,
) -> BTreeMap<&'a str, Matrix> {
    rotations
        .iter()
        .map(|(&name, &degrees)| {
            let pivot = bones
                .iter()
                .find(|b| b.name == name)
                .map_or([0.0; 3], |b| b.position);
            (name, about(degrees, pivot))
        })
        .collect()
}

fn distance_to_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let ab = sub(b, a);
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let t = if len2 < 1e-18 {
        0.0
    } else {
        ((sub(p, a)[0] * ab[0] + sub(p, a)[1] * ab[1] + sub(p, a)[2] * ab[2]) / len2)
            .clamp(0.0, 1.0)
    };
    length(sub(
        p,
        [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t],
    ))
}

/// A bone's segments: head to tail, else head to each child, else the head alone.
fn segments(bones: &[Bone]) -> BTreeMap<&str, Vec<Segment>> {
    bones
        .iter()
        .map(|bone| {
            let mut list: Vec<_> = bones
                .iter()
                .filter(|other| other.parent.as_deref() == Some(bone.name.as_str()))
                .map(|child| (bone.position, child.position))
                .collect();
            if let Some(tail) = bone.tail {
                list = vec![(bone.position, tail)];
            }
            if list.is_empty() {
                list.push((bone.position, bone.position));
            }
            (bone.name.as_str(), list)
        })
        .collect()
}

/// Weights, bones and mirror symmetry.
#[must_use]
pub fn check(model: &Model) -> Skin {
    let mut out = Skin {
        bones: model.bones.len(),
        ..Skin::default()
    };
    if model.bones.is_empty() {
        return out;
    }
    let names: BTreeSet<&str> = model.bones.iter().map(|b| b.name.as_str()).collect();
    let segs = segments(&model.bones);
    let used: BTreeSet<u64> = model.faces.values().flatten().copied().collect();
    let mut stats: BTreeMap<&str, BoneStat> = model
        .bones
        .iter()
        .map(|b| {
            (
                b.name.as_str(),
                BoneStat {
                    name: b.name.clone(),
                    vertices: 0,
                    peak: 0.0,
                    above_half: 0,
                    far_dominated: 0,
                },
            )
        })
        .collect();
    for &vertex in &used {
        let Some(&position) = model.vertices.get(&vertex) else {
            continue;
        };
        let Some(list) = model.weights.get(&vertex).filter(|l| !l.is_empty()) else {
            out.unweighted_vertices.push(vertex);
            continue;
        };
        out.weighted_vertices += 1;
        let total: f64 = list.iter().map(|i| i.weight).sum();
        if (total - 1.0).abs() > SUM_TOLERANCE {
            out.off_sum_vertices.push(vertex);
        }
        if list.len() > MAX_INFLUENCES {
            out.over_influence_vertices += 1;
        }
        out.unknown_bone_references += list
            .iter()
            .filter(|i| !names.contains(i.bone.as_str()))
            .count();
        for influence in list {
            if let Some(stat) = stats.get_mut(influence.bone.as_str()) {
                stat.vertices += 1;
                stat.peak = stat.peak.max(influence.weight);
                stat.above_half += usize::from(influence.weight > 0.5);
            }
        }
        let Some(dominant) = list
            .iter()
            .filter(|i| names.contains(i.bone.as_str()))
            .max_by(|a, b| a.weight.total_cmp(&b.weight))
        else {
            continue;
        };
        let mut near: Vec<(f64, &str)> = segs
            .iter()
            .map(|(name, list)| {
                (
                    list.iter()
                        .map(|(a, b)| distance_to_segment(position, *a, *b))
                        .fold(f64::INFINITY, f64::min),
                    *name,
                )
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
        let nearest: Vec<&str> = near.iter().take(2).map(|n| n.1).collect();
        if !nearest.contains(&dominant.bone.as_str()) {
            if let Some(stat) = stats.get_mut(dominant.bone.as_str()) {
                stat.far_dominated += 1;
            }
            out.mismatches.push(Mismatch {
                vertex,
                dominant: dominant.bone.clone(),
                nearest: [
                    nearest.first().copied().unwrap_or("").to_owned(),
                    nearest.get(1).copied().unwrap_or("").to_owned(),
                ],
            });
        }
    }
    out.unused_bones = stats
        .values()
        .filter(|s| s.vertices == 0)
        .map(|s| s.name.clone())
        .collect();
    out.per_bone = stats.into_values().collect();
    bounds_and_mirror(model, &mut out);
    out
}

fn bounds_and_mirror(model: &Model, out: &mut Skin) {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in model.vertices.values() {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    if min[0] > max[0] {
        return;
    }
    let pad = 0.02 * length(sub(max, min));
    for bone in &model.bones {
        if (0..3).any(|k| bone.position[k] < min[k] - pad || bone.position[k] > max[k] + pad) {
            out.bones_outside_bounds.push(bone.name.clone());
        }
    }
    let centre = f64::midpoint(min[0], max[0]);
    for bone in &model.bones {
        let Some(other) = mirror_name(&bone.name) else {
            continue;
        };
        let Some(partner) = model.bones.iter().find(|b| b.name == other) else {
            continue;
        };
        let mirrored = [
            2.0 * centre - bone.position[0],
            bone.position[1],
            bone.position[2],
        ];
        let error = length(sub(mirrored, partner.position));
        if out
            .mirror_error
            .as_ref()
            .is_none_or(|(worst, _, _)| error > *worst)
        {
            out.mirror_error = Some((error, bone.name.clone(), other));
        }
    }
}

/// The right-hand name of a left bone (`_L`, `.L`, `_l`, `.l`, `Left`), if it follows one.
fn mirror_name(name: &str) -> Option<String> {
    for (left, right) in [
        ("_L", "_R"),
        (".L", ".R"),
        ("_l", "_r"),
        (".l", ".r"),
        ("Left", "Right"),
        ("left", "right"),
    ] {
        if let Some(stem) = name.strip_suffix(left) {
            return Some(format!("{stem}{right}"));
        }
        if let Some(at) = name.find(left) {
            if left.len() > 2 {
                return Some(format!(
                    "{}{right}{}",
                    &name[..at],
                    &name[at + left.len()..]
                ));
            }
        }
    }
    None
}

impl Skin {
    /// Compact failures.
    #[must_use]
    pub fn failures(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.bones == 0 {
            return out;
        }
        let mut add = |n: usize, what: &str| {
            if n > 0 {
                out.push(format!("{n} {what}"));
            }
        };
        add(self.unweighted_vertices.len(), "vertices with no weights");
        add(
            self.off_sum_vertices.len(),
            "vertices whose weights do not sum to 1",
        );
        add(
            self.unknown_bone_references,
            "weights naming an unknown bone",
        );
        add(
            self.mismatches.len(),
            "vertices pulled most by a bone that is not one of their two nearest",
        );
        add(self.unused_bones.len(), "bones that weight no vertex");
        add(
            self.bones_outside_bounds.len(),
            "bones outside the mesh bounds",
        );
        out
    }
}

fn list_ids(ids: &[u64]) -> String {
    let shown: Vec<String> = ids.iter().take(20).map(u64::to_string).collect();
    let text = shown.join(", ");
    if ids.len() > 20 {
        format!("{text} and {} more", ids.len() - 20)
    } else {
        text
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn nearest_bone_distance(position: [f64; 3], segs: &BTreeMap<&str, Vec<Segment>>) -> f64 {
    segs.values()
        .flatten()
        .map(|(a, b)| distance_to_segment(position, *a, *b))
        .fold(f64::INFINITY, f64::min)
}

/// Name the vertices that stretched over the limit and suggest `auto_weights`
/// or `add_bone`. Vertices farther than one and a half times the median
/// distance to a bone are treated as outside the current rig.
fn envelope_hint(model: &Model, vertices: &[u64], limit: f64) -> Option<String> {
    if vertices.is_empty() {
        return None;
    }
    let segs = segments(&model.bones);
    if segs.is_empty() {
        return None;
    }
    let used: BTreeSet<u64> = model.faces.values().flatten().copied().collect();
    let all: Vec<f64> = used
        .iter()
        .filter_map(|id| model.vertices.get(id).copied())
        .map(|position| nearest_bone_distance(position, &segs))
        .filter(|distance| distance.is_finite())
        .collect();
    let typical = median(all);
    let far: Vec<u64> = vertices
        .iter()
        .copied()
        .filter(|id| {
            model
                .vertices
                .get(id)
                .is_some_and(|position| nearest_bone_distance(*position, &segs) > typical * 1.5)
        })
        .collect();
    let ids = list_ids(vertices);
    if far.is_empty() {
        Some(format!(
            "vertices {ids} stretch over {limit:.2}x; run auto_weights, or add a bone if they sit far from the current rig"
        ))
    } else {
        Some(format!(
            "vertices {} sit far from the bones; add a bone near them, or run auto_weights",
            list_ids(&far)
        ))
    }
}

/// Run the stress poses and report where edges change length by more than `limit`.
/// Volume and candy-wrapper use the crate defaults (half the rest volume, a 2× joint collapse).
#[must_use]
pub fn stress(model: &Model, limit: f64) -> Pose {
    let defaults = Pose::default();
    stress_limits(model, limit, defaults.volume_limit, defaults.twist_limit)
}

/// Deterministic sampled poses for checks that must hold mid-animation:
/// each parented bone turned half the stress angle each way about each
/// axis. Names are `bone+x` and so on; the positions are skinned.
#[must_use]
pub fn sampled_poses(model: &Model) -> Vec<(String, BTreeMap<u64, [f64; 3]>)> {
    sampled_poses_from(model, &model.vertices)
}

/// As [`sampled_poses`], from `rest` in place of the model's rest positions.
#[must_use]
pub fn sampled_poses_from(model: &Model, rest: &BTreeMap<u64, [f64; 3]>) -> Vec<(String, BTreeMap<u64, [f64; 3]>)> {
    let mut out = Vec::new();
    if model.bones.is_empty() || model.weights.is_empty() {
        return out;
    }
    for bone in model.bones.iter().filter(|b| b.parent.is_some()) {
        for axis in 0..3 {
            for sign in [1.0, -1.0] {
                let mut degrees = [0.0; 3];
                degrees[axis] = sign * STRESS_DEGREES / 2.0;
                let rotations = BTreeMap::from([(bone.name.as_str(), degrees)]);
                let locals = local_matrices(&model.bones, &rotations);
                let matrices = skinning_local(&model.bones, &locals);
                let name = format!(
                    "{}{}{}",
                    bone.name,
                    if sign > 0.0 { "+" } else { "-" },
                    ["x", "y", "z"][axis]
                );
                out.push((name, posed_vertices(model, rest, &matrices, &locals)));
            }
        }
    }
    out
}

/// As [`stress`], with limits for volume loss and a 180-degree twist about each bone.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "stress test loops over poses, edges, volume, twists, and joint loops together"
)]
pub fn stress_limits(model: &Model, limit: f64, volume_limit: f64, twist_limit: f64) -> Pose {
    let mut out = Pose {
        limit,
        volume_limit,
        twist_limit,
        ..Pose::default()
    };
    if model.bones.is_empty() || model.weights.is_empty() {
        out.joint_loops = check_joint_loops(model);
        return out;
    }
    let edges: BTreeSet<(u64, u64)> = model
        .faces
        .values()
        .flat_map(|f| {
            f.iter()
                .enumerate()
                .map(|(i, &a)| (a.min(f[(i + 1) % f.len()]), a.max(f[(i + 1) % f.len()])))
        })
        .filter(|(a, b)| a != b && model.vertices.contains_key(a) && model.vertices.contains_key(b))
        .collect();
    let mut worst: BTreeMap<&str, EdgeStretch> = BTreeMap::new();
    let mut vert_worst: BTreeMap<u64, f64> = BTreeMap::new();
    let mut bone_vol: BTreeMap<String, f64> = BTreeMap::new();
    for bone in model.bones.iter().filter(|b| b.parent.is_some()) {
        bone_vol.insert(bone.name.clone(), 1.0);
        for axis in 0..3 {
            for sign in [1.0, -1.0] {
                let mut degrees = [0.0; 3];
                degrees[axis] = sign * STRESS_DEGREES;
                let pose_name = format!(
                    "{}{}",
                    if sign > 0.0 { "+" } else { "-" },
                    ["x", "y", "z"][axis]
                );
                let rotations = BTreeMap::from([(bone.name.as_str(), degrees)]);
                let locals = local_matrices(&model.bones, &rotations);
                let matrices = skinning_local(&model.bones, &locals);
                let posed = posed_vertices(model, &model.vertices, &matrices, &locals);
                out.poses += 1;
                if let Some(ratio) = record_volume(&mut out, model, &posed, &bone.name, &pose_name)
                {
                    let entry = bone_vol.entry(bone.name.clone()).or_insert(1.0);
                    if ratio < *entry {
                        *entry = ratio;
                    }
                }
                for &(a, b) in &edges {
                    let (rest, now) = (
                        length(sub(model.vertices[&a], model.vertices[&b])),
                        length(sub(posed[&a], posed[&b])),
                    );
                    if rest < 1e-12 {
                        continue;
                    }
                    let ratio = if now > rest {
                        now / rest
                    } else if now > 1e-12 {
                        rest / now
                    } else {
                        f64::INFINITY
                    };
                    if ratio > limit {
                        out.edges_over_limit += 1;
                        for vertex in [a, b] {
                            let entry = vert_worst.entry(vertex).or_insert(0.0);
                            if ratio > *entry {
                                *entry = ratio;
                            }
                        }
                    }
                    if ratio > 1.0 + 1e-9
                        && worst
                            .get(bone.name.as_str())
                            .is_none_or(|w| ratio > w.ratio)
                    {
                        worst.insert(
                            bone.name.as_str(),
                            EdgeStretch {
                                bone: bone.name.clone(),
                                pose: pose_name.clone(),
                                edge: [a, b],
                                ratio,
                            },
                        );
                    }
                }
            }
        }
    }
    let mut list: Vec<EdgeStretch> = worst.into_values().collect();
    list.sort_by(|a, b| b.ratio.total_cmp(&a.ratio).then(a.bone.cmp(&b.bone)));
    out.worst_per_bone = list;
    let twist_retentions = record_twists(model, &mut out);
    out.joint_volume = bone_vol
        .into_iter()
        .map(|(bone, volume_retention)| {
            let twist_retention = twist_retentions.get(&bone).copied();
            JointVolume {
                bone,
                volume_retention,
                twist_retention,
            }
        })
        .collect();
    out.joint_loops = check_joint_loops(model);
    let mut verts: Vec<(u64, f64)> = vert_worst.into_iter().collect();
    verts.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    out.over_limit_vertices = verts.into_iter().map(|(vertex, _)| vertex).collect();
    out.hint = envelope_hint(model, &out.over_limit_vertices, limit);
    out
}

fn signed_volume(
    faces: &std::collections::BTreeMap<u64, Vec<u64>>,
    vertices: &BTreeMap<u64, [f64; 3]>,
) -> f64 {
    let mut total = 0.0;
    for corners in faces.values() {
        let p: Vec<[f64; 3]> = corners
            .iter()
            .filter_map(|c| vertices.get(c).copied())
            .collect();
        for k in 1..p.len().saturating_sub(1) {
            let (a, b, c) = (p[0], p[k], p[k + 1]);
            let cross = [
                b[1] * c[2] - b[2] * c[1],
                b[2] * c[0] - b[0] * c[2],
                b[0] * c[1] - b[1] * c[0],
            ];
            total += (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6.0;
        }
    }
    total
}

fn record_volume(
    out: &mut Pose,
    model: &Model,
    posed: &BTreeMap<u64, [f64; 3]>,
    bone: &str,
    pose: &str,
) -> Option<f64> {
    if out.volume_rest == 0.0 && out.worst_volume.is_none() {
        out.volume_rest = signed_volume(&model.faces, &model.vertices);
    }
    if out.volume_rest <= 1e-12 {
        return None;
    }
    let ratio = signed_volume(&model.faces, posed) / out.volume_rest;
    if out.worst_volume.as_ref().is_none_or(|w| {
        ratio < w.ratio - 1e-12 || ((ratio - w.ratio).abs() <= 1e-12 && bone < w.bone.as_str())
    }) {
        out.worst_volume = Some(VolumeLoss {
            bone: bone.to_owned(),
            pose: pose.to_owned(),
            ratio,
        });
    }
    Some(ratio)
}

fn bone_axis(bone: &Bone, bones: &[Bone]) -> [f64; 3] {
    if let Some(tail) = bone.tail {
        let d = sub(tail, bone.position);
        if length(d) > 1e-12 {
            return d;
        }
    }
    if let Some(parent) = bone.parent.as_deref() {
        if let Some(p) = bones.iter().find(|b| b.name == parent) {
            let d = sub(bone.position, p.position);
            if length(d) > 1e-12 {
                return d;
            }
        }
    }
    if let Some(child) = bones
        .iter()
        .find(|b| b.parent.as_deref() == Some(bone.name.as_str()))
    {
        let d = sub(child.position, bone.position);
        if length(d) > 1e-12 {
            return d;
        }
    }
    [0.0, 1.0, 0.0]
}

fn distance_to_line(p: [f64; 3], origin: [f64; 3], axis: [f64; 3]) -> f64 {
    let d = sub(p, origin);
    let len = length(axis);
    if len < 1e-12 {
        return length(d);
    }
    let k = [axis[0] / len, axis[1] / len, axis[2] / len];
    let along = d[0] * k[0] + d[1] * k[1] + d[2] * k[2];
    length(sub(d, [k[0] * along, k[1] * along, k[2] * along]))
}

fn joint_vertices(model: &Model, bone: &str) -> Vec<u64> {
    model
        .weights
        .iter()
        .filter_map(|(&id, list)| {
            let on_bone = list
                .iter()
                .find(|i| i.bone == bone)
                .is_some_and(|i| i.weight > 0.05);
            let on_other = list.iter().any(|i| i.bone != bone && i.weight > 0.05);
            (on_bone && on_other).then_some(id)
        })
        .collect()
}

fn mean_radius(
    ids: &[u64],
    vertices: &BTreeMap<u64, [f64; 3]>,
    origin: [f64; 3],
    axis: [f64; 3],
) -> Option<f64> {
    let mut sum = 0.0;
    let mut n = 0usize;
    for id in ids {
        let Some(&p) = vertices.get(id) else {
            continue;
        };
        sum += distance_to_line(p, origin, axis);
        n += 1;
    }
    (n >= 3).then_some(sum / count(n))
}

fn record_twists(model: &Model, out: &mut Pose) -> BTreeMap<String, f64> {
    let mut retentions = BTreeMap::new();
    for bone in model.bones.iter().filter(|b| b.parent.is_some()) {
        let ring = joint_vertices(model, &bone.name);
        let axis = bone_axis(bone, &model.bones);
        let Some(rest) = mean_radius(&ring, &model.vertices, bone.position, axis) else {
            continue;
        };
        if rest <= 1e-12 {
            continue;
        }
        let locals = BTreeMap::from([(bone.name.as_str(), about_axis(180.0, axis, bone.position))]);
        let posed = posed_vertices(model, &model.vertices, &skinning_local(&model.bones, &locals), &locals);
        let Some(now) = mean_radius(&ring, &posed, bone.position, axis) else {
            continue;
        };
        retentions.insert(bone.name.clone(), now / rest);
        let ratio = if now > 1e-12 {
            rest / now
        } else {
            f64::INFINITY
        };
        if ratio > 1.0 + 1e-9
            && out.worst_twist.as_ref().is_none_or(|w| {
                ratio > w.ratio + 1e-12 || ((ratio - w.ratio).abs() <= 1e-12 && bone.name < w.bone)
            })
        {
            out.worst_twist = Some(TwistLoss {
                bone: bone.name.clone(),
                ratio,
                vertices: ring.len(),
            });
        }
    }
    retentions
}

/// Count circumferential supporting edge loops around each parented bend joint.
#[must_use]
pub fn check_joint_loops(model: &Model) -> Vec<JointLoop> {
    if model.bones.is_empty() || model.faces.is_empty() {
        return Vec::new();
    }
    let mut edges: BTreeSet<(u64, u64)> = BTreeSet::new();
    for corners in model.faces.values() {
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            if a != b && model.vertices.contains_key(&a) && model.vertices.contains_key(&b) {
                edges.insert((a.min(b), a.max(b)));
            }
        }
    }
    model
        .bones
        .iter()
        .filter(|b| b.parent.is_some())
        .map(|bone| {
            let loops = count_loops_for_bone(model, bone, &edges);
            JointLoop {
                bone: bone.name.clone(),
                loops,
                adequate: loops >= 3,
            }
        })
        .collect()
}

fn count_loops_for_bone(model: &Model, bone: &Bone, edges: &BTreeSet<(u64, u64)>) -> usize {
    let axis_raw = bone_axis(bone, &model.bones);
    let axis_len = length(axis_raw);
    let axis = if axis_len > 1e-12 {
        [
            axis_raw[0] / axis_len,
            axis_raw[1] / axis_len,
            axis_raw[2] / axis_len,
        ]
    } else {
        [0.0, 1.0, 0.0]
    };
    let parent_len = bone
        .parent
        .as_deref()
        .and_then(|p| model.bones.iter().find(|b| b.name == p))
        .map_or(0.0, |p| length(sub(bone.position, p.position)));
    let span = if axis_len > 1e-9 && parent_len > 1e-9 {
        axis_len.min(parent_len)
    } else {
        axis_len.max(parent_len).max(1e-3)
    };
    let has_weights = !model.weights.is_empty();
    let parent_name = bone.parent.as_deref().unwrap_or("");
    let belongs = |vid: u64| -> bool {
        !has_weights
            || model.weights.get(&vid).is_some_and(|list| {
                list.iter()
                    .any(|i| (i.bone == bone.name || i.bone == parent_name) && i.weight > 0.01)
            })
    };
    let radii: Vec<f64> = model
        .vertices
        .iter()
        .filter(|(&vid, &pos)| {
            belongs(vid) && dot(sub(pos, bone.position), axis).abs() <= 0.45 * span
        })
        .map(|(_, &pos)| distance_to_line(pos, bone.position, axis))
        .collect();
    let local_r = median(radii);
    let half_band = if local_r > 1e-9 {
        (local_r * 1.25).clamp(0.15 * span, 0.45 * span)
    } else {
        0.25 * span
    };
    let max_r = if local_r > 1e-9 {
        local_r * 2.5 + 1e-6
    } else {
        f64::INFINITY
    };
    let zone: BTreeSet<u64> = model
        .vertices
        .iter()
        .filter_map(|(&vid, &pos)| {
            if !belongs(vid) {
                return None;
            }
            let along = dot(sub(pos, bone.position), axis).abs();
            let radial = distance_to_line(pos, bone.position, axis);
            (along <= half_band && radial <= max_r).then_some(vid)
        })
        .collect();
    let mut adj: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for &(a, b) in edges {
        if !zone.contains(&a) || !zone.contains(&b) {
            continue;
        }
        let dir = sub(model.vertices[&b], model.vertices[&a]);
        let len = length(dir);
        if len > 1e-12 && (dot(dir, axis) / len).abs() < 0.35 {
            adj.entry(a).or_default().push(b);
            adj.entry(b).or_default().push(a);
        }
    }
    count_loop_components(&adj)
}

fn count_loop_components(adj: &BTreeMap<u64, Vec<u64>>) -> usize {
    let mut visited: BTreeSet<u64> = BTreeSet::new();
    let mut loops = 0usize;
    for &start in adj.keys() {
        if !visited.insert(start) {
            continue;
        }
        let mut stack = vec![start];
        let mut size = 0usize;
        while let Some(u) = stack.pop() {
            size += 1;
            if let Some(nbs) = adj.get(&u) {
                for &v in nbs {
                    if visited.insert(v) {
                        stack.push(v);
                    }
                }
            }
        }
        if size >= 3 {
            loops += 1;
        }
    }
    loops
}

fn skin_vertex_lbs(
    rest: [f64; 3],
    list: &[crate::model::Influence],
    total: f64,
    matrices: &BTreeMap<String, Matrix>,
) -> [f64; 3] {
    let mut sum = [0.0; 3];
    for influence in list {
        if influence.weight <= 0.0 {
            continue;
        }
        if let Some(m) = matrices.get(&influence.bone) {
            let p = apply(m, rest);
            let w = influence.weight / total;
            for k in 0..3 {
                sum[k] += p[k] * w;
            }
        }
    }
    sum
}

fn skin_vertex_dqs(
    rest: [f64; 3],
    list: &[crate::model::Influence],
    total: f64,
    pivot_qr: Quat,
    dqs: &BTreeMap<&str, DualQuat>,
    matrices: &BTreeMap<String, Matrix>,
) -> [f64; 3] {
    let mut sum_r = [0.0; 4];
    let mut sum_d = [0.0; 4];
    for influence in list {
        if influence.weight <= 0.0 {
            continue;
        }
        let Some(&(qr, qd)) = dqs.get(influence.bone.as_str()) else {
            continue;
        };
        let sign = if quat_dot(qr, pivot_qr) < 0.0 {
            -1.0
        } else {
            1.0
        };
        let w = sign * (influence.weight / total);
        for k in 0..4 {
            sum_r[k] += w * qr[k];
            sum_d[k] += w * qd[k];
        }
    }
    let norm = quat_dot(sum_r, sum_r).sqrt();
    if norm <= 1e-18 {
        return skin_vertex_lbs(rest, list, total, matrices);
    }
    let qr = [
        sum_r[0] / norm,
        sum_r[1] / norm,
        sum_r[2] / norm,
        sum_r[3] / norm,
    ];
    let qd_raw = [
        sum_d[0] / norm,
        sum_d[1] / norm,
        sum_d[2] / norm,
        sum_d[3] / norm,
    ];
    let proj = quat_dot(qr, qd_raw);
    let qd = [
        qd_raw[0] - proj * qr[0],
        qd_raw[1] - proj * qr[1],
        qd_raw[2] - proj * qr[2],
        qd_raw[3] - proj * qr[3],
    ];
    apply_dual_quat((qr, qd), rest)
}

fn apply_correctives(
    model: &Model,
    matrices: &BTreeMap<String, Matrix>,
    locals: &BTreeMap<&str, Matrix>,
    posed: &mut BTreeMap<u64, [f64; 3]>,
) {
    for shape in &model.correctives {
        let Some(driver) = shape.bone() else { continue };
        let local = locals.get(driver.bone.as_str()).copied().unwrap_or(IDENTITY);
        let weight = corrective_weight(driver, &local);
        if weight <= 1e-12 {
            continue;
        }
        let parent_m = model
            .bones
            .iter()
            .find(|b| b.name == driver.bone)
            .and_then(|b| b.parent.as_deref())
            .and_then(|p| matrices.get(p))
            .copied()
            .unwrap_or(IDENTITY);
        for (&vid, &delta) in &shape.deltas {
            if let Some(pos) = posed.get_mut(&vid) {
                let offset = apply_linear(&parent_m, delta);
                for k in 0..3 {
                    pos[k] += weight * offset[k];
                }
            }
        }
    }
}

fn posed_vertices(
    model: &Model,
    rest: &BTreeMap<u64, [f64; 3]>,
    matrices: &BTreeMap<String, Matrix>,
    locals: &BTreeMap<&str, Matrix>,
) -> BTreeMap<u64, [f64; 3]> {
    let blend_by_bone: BTreeMap<&str, f64> = model
        .bones
        .iter()
        .map(|b| (b.name.as_str(), b.dqs_blend.clamp(0.0, 1.0)))
        .collect();
    let dqs: BTreeMap<&str, DualQuat> = matrices
        .iter()
        .map(|(name, m)| (name.as_str(), matrix_to_dual_quat(m)))
        .collect();
    let mut posed: BTreeMap<u64, [f64; 3]> = rest
        .iter()
        .map(|(&id, &rest)| {
            let list = model.weights.get(&id).map_or(&[][..], Vec::as_slice);
            let mut total = 0.0;
            let mut alpha_num = 0.0;
            let mut pivot: Option<(f64, Quat)> = None;
            for influence in list {
                if influence.weight <= 0.0 {
                    continue;
                }
                let Some(&dq) = dqs.get(influence.bone.as_str()) else {
                    continue;
                };
                total += influence.weight;
                let blend = blend_by_bone
                    .get(influence.bone.as_str())
                    .copied()
                    .unwrap_or(1.0);
                alpha_num += influence.weight * blend;
                if pivot.is_none_or(|(best, _)| influence.weight > best) {
                    pivot = Some((influence.weight, dq.0));
                }
            }
            if total <= 0.0 {
                return (id, rest);
            }
            let alpha = (alpha_num / total).clamp(0.0, 1.0);
            if alpha <= 1e-12 {
                return (id, skin_vertex_lbs(rest, list, total, matrices));
            }
            let pivot_qr = pivot.map_or([1.0, 0.0, 0.0, 0.0], |(_, q)| q);
            let p_dqs = skin_vertex_dqs(rest, list, total, pivot_qr, &dqs, matrices);
            if alpha >= 1.0 - 1e-12 {
                (id, p_dqs)
            } else {
                let p_lbs = skin_vertex_lbs(rest, list, total, matrices);
                (
                    id,
                    [
                        p_lbs[0] * (1.0 - alpha) + p_dqs[0] * alpha,
                        p_lbs[1] * (1.0 - alpha) + p_dqs[1] * alpha,
                        p_lbs[2] * (1.0 - alpha) + p_dqs[2] * alpha,
                    ],
                )
            }
        })
        .collect();
    if !model.correctives.is_empty() {
        apply_correctives(model, matrices, locals, &mut posed);
    }
    posed
}

/// A bone after a pose: its rest head and tail, transformed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PosedBone {
    pub position: [f64; 3],
    pub tail: Option<[f64; 3]>,
}

/// Vertices and bones after applying per-bone euler rotations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinPose {
    pub vertices: BTreeMap<u64, [f64; 3]>,
    pub bones: BTreeMap<String, PosedBone>,
}

/// Bone-only pose output for GPU skinning: per-bone dual quaternions `(real, dual)`
/// in GLSL `[x, y, z, w]` order plus posed bone endpoints for overlays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BonePosePalette {
    pub dual_quats: Vec<[[f64; 4]; 2]>,
    pub bones: BTreeMap<String, PosedBone>,
}

/// Compute per-bone dual quaternions and posed bone endpoints without CPU vertex skinning.
#[must_use]
pub fn skin_bone_palette(
    model: &Model,
    rotations: &BTreeMap<&str, [f64; 3]>,
) -> BonePosePalette {
    skin_bone_palette_moved(model, rotations, &BTreeMap::new())
}

/// As [`skin_bone_palette`], with `offsets` (bone name to metres in the
/// parent's frame) that move a bone's head, and its children, after its turn.
#[must_use]
pub fn skin_bone_palette_moved(
    model: &Model,
    rotations: &BTreeMap<&str, [f64; 3]>,
    offsets: &BTreeMap<&str, [f64; 3]>,
) -> BonePosePalette {
    let locals = moved(local_matrices(&model.bones, rotations), offsets);
    let matrices = skinning_local(&model.bones, &locals);
    let mut dual_quats = Vec::with_capacity(model.bones.len());
    let mut bones = BTreeMap::new();
    for bone in &model.bones {
        let matrix = matrices.get(&bone.name);
        let (qr, qd) = matrix.map_or(
            ([1.0, 0.0, 0.0, 0.0], [0.0; 4]),
            matrix_to_dual_quat,
        );
        // GLSL BoneDq stores (x, y, z, w).
        dual_quats.push([
            [qr[1], qr[2], qr[3], qr[0]],
            [qd[1], qd[2], qd[3], qd[0]],
        ]);
        let position = matrix.map_or(bone.position, |m| apply(m, bone.position));
        let tail = bone.tail.map(|tip| matrix.map_or(tip, |m| apply(m, tip)));
        bones.insert(bone.name.clone(), PosedBone { position, tail });
    }
    BonePosePalette { dual_quats, bones }
}

/// Skin `model` by `rotations` (bone name to euler degrees, X then Y then Z
/// about the rest pivot), as the pose check and mesh-workbench.
#[must_use]
pub fn skin_pose(model: &Model, rotations: &BTreeMap<&str, [f64; 3]>) -> SkinPose {
    skin_pose_moved_from(model, &model.vertices, rotations, &BTreeMap::new())
}

/// As [`skin_pose`], from `rest` in place of the model's rest positions: the
/// worn rest, with slot shapes on, poses as the model does.
#[must_use]
pub fn skin_pose_from(model: &Model, rest: &BTreeMap<u64, [f64; 3]>, rotations: &BTreeMap<&str, [f64; 3]>) -> SkinPose {
    skin_pose_moved_from(model, rest, rotations, &BTreeMap::new())
}

/// As [`skin_pose`], with `offsets` (bone name to metres in the parent's
/// frame) that move a bone's head, and its children, after its turn.
#[must_use]
pub fn skin_pose_moved(
    model: &Model,
    rotations: &BTreeMap<&str, [f64; 3]>,
    offsets: &BTreeMap<&str, [f64; 3]>,
) -> SkinPose {
    skin_pose_moved_from(model, &model.vertices, rotations, offsets)
}

/// As [`skin_pose_moved`], from `rest` in place of the model's rest positions.
#[must_use]
pub fn skin_pose_moved_from(
    model: &Model,
    rest: &BTreeMap<u64, [f64; 3]>,
    rotations: &BTreeMap<&str, [f64; 3]>,
    offsets: &BTreeMap<&str, [f64; 3]>,
) -> SkinPose {
    let locals = moved(local_matrices(&model.bones, rotations), offsets);
    let matrices = skinning_local(&model.bones, &locals);
    let bones = model
        .bones
        .iter()
        .map(|bone| {
            let matrix = matrices.get(&bone.name);
            let position = matrix.map_or(bone.position, |m| apply(m, bone.position));
            let tail = bone.tail.map(|tip| matrix.map_or(tip, |m| apply(m, tip)));
            (bone.name.clone(), PosedBone { position, tail })
        })
        .collect();
    SkinPose {
        vertices: posed_vertices(model, rest, &matrices, &locals),
        bones,
    }
}

impl Pose {
    /// Compact failures: the bones whose worst edge is over the limit,
    /// then a hint naming the vertices and a next step (`auto_weights` or `add_bone`).
    #[must_use]
    pub fn failures(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .worst_per_bone
            .iter()
            .filter(|w| w.ratio > self.limit)
            .take(WORST)
            .map(|w| {
                format!(
                    "{} {}: edge {}-{} {:.2}x",
                    w.bone, w.pose, w.edge[0], w.edge[1], w.ratio
                )
            })
            .collect();
        if let Some(v) = &self.worst_volume {
            if self.volume_limit.is_finite()
                && self.volume_limit > 0.0
                && v.ratio < self.volume_limit
            {
                out.push(format!(
                    "{} {}: volume {:.2}x, below {:.2}x",
                    v.bone, v.pose, v.ratio, self.volume_limit
                ));
            }
        }
        if let Some(t) = &self.worst_twist {
            if self.twist_limit.is_finite() && t.ratio > self.twist_limit {
                out.push(format!(
                    "{}: candy-wrapper {:.2}x at the joint, over {:.2}x",
                    t.bone, t.ratio, self.twist_limit
                ));
            }
        }
        if let Some(hint) = &self.hint {
            if !out.is_empty() {
                out.push(hint.clone());
            }
        }
        out
    }

    /// The most any edge changed, for a headline.
    #[must_use]
    pub fn worst_ratio(&self) -> f64 {
        self.worst_per_bone.first().map_or(1.0, |w| w.ratio)
    }
}
