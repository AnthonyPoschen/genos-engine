//! Rig and skin checks: weights, bones, and how the mesh stretches in pose.
//!
//! A pose is a rotation per bone about that bone's rest pivot, as
//! mesh-workbench poses a clip (euler degrees, X then Y then Z, relative to
//! the parent). Skinning is linear blend: each vertex follows its bones by
//! weight. The stress set bends every bone with a parent by 60 degrees each
//! way about each axis, one bone at a time, and reports where edges stretch
//! or shrink. Those edges are where a joint needs more geometry. A failure names the vertices and suggests `auto_weights` or `add_bone` when they sit far from the current rig.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{count, length, sub, Bone, Model};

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

/// The skinning matrix of every bone for `rotations` (bone name to euler degrees).
fn skinning(bones: &[Bone], rotations: &BTreeMap<&str, [f64; 3]>) -> BTreeMap<String, Matrix> {
    let locals: BTreeMap<&str, Matrix> = rotations
        .iter()
        .map(|(&name, &degrees)| {
            let pivot = bones
                .iter()
                .find(|b| b.name == name)
                .map_or([0.0; 3], |b| b.position);
            (name, about(degrees, pivot))
        })
        .collect();
    skinning_local(bones, &locals)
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
                let matrices = skinning(&model.bones, &rotations);
                let name = format!("{}{}{}", bone.name, if sign > 0.0 { "+" } else { "-" }, ["x", "y", "z"][axis]);
                out.push((name, posed_vertices(model, &matrices)));
            }
        }
    }
    out
}

/// As [`stress`], with limits for volume loss and a 180-degree twist about each bone.
#[must_use]
pub fn stress_limits(model: &Model, limit: f64, volume_limit: f64, twist_limit: f64) -> Pose {
    let mut out = Pose {
        limit,
        volume_limit,
        twist_limit,
        ..Pose::default()
    };
    if model.bones.is_empty() || model.weights.is_empty() {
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
    for bone in model.bones.iter().filter(|b| b.parent.is_some()) {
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
                let matrices = skinning(&model.bones, &rotations);
                let posed = posed_vertices(model, &matrices);
                out.poses += 1;
                record_volume(&mut out, model, &posed, &bone.name, &pose_name);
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
    record_twists(model, &mut out);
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
) {
    if out.volume_rest == 0.0 && out.worst_volume.is_none() {
        out.volume_rest = signed_volume(&model.faces, &model.vertices);
    }
    if out.volume_rest <= 1e-12 {
        return;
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

fn record_twists(model: &Model, out: &mut Pose) {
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
        let posed = posed_vertices(model, &skinning_local(&model.bones, &locals));
        let Some(now) = mean_radius(&ring, &posed, bone.position, axis) else {
            continue;
        };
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
}

fn posed_vertices(model: &Model, matrices: &BTreeMap<String, Matrix>) -> BTreeMap<u64, [f64; 3]> {
    model
        .vertices
        .iter()
        .map(|(&id, &rest)| {
            let list = model.weights.get(&id).map_or(&[][..], Vec::as_slice);
            let total: f64 = list
                .iter()
                .filter(|i| matrices.contains_key(&i.bone))
                .map(|i| i.weight)
                .sum();
            if total <= 0.0 {
                return (id, rest);
            }
            let mut sum = [0.0; 3];
            for influence in list {
                if let Some(m) = matrices.get(&influence.bone) {
                    let p = apply(m, rest);
                    for k in 0..3 {
                        sum[k] += p[k] * influence.weight / total;
                    }
                }
            }
            (id, sum)
        })
        .collect()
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

/// Skin `model` by `rotations` (bone name to euler degrees, X then Y then Z
/// about the rest pivot), as the pose check and mesh-workbench.
#[must_use]
pub fn skin_pose(model: &Model, rotations: &BTreeMap<&str, [f64; 3]>) -> SkinPose {
    let matrices = skinning(&model.bones, rotations);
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
        vertices: posed_vertices(model, &matrices),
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
