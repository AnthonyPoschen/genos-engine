//! The shared humanoid skeleton (`assets/rigs/humanoid.skeleton`, soldier v2
//! stage S3a) on the soldier body: the standard bones, an exact mirror, and a
//! bone-heat bind that keeps the arm and knee volume under dual quaternion
//! skinning at the extreme poses of the S3 gate.

#![expect(clippy::expect_used, reason = "tests fail by panicking")]
#![allow(clippy::many_single_char_names, reason = "rotation and volume formulas read as written")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use genos_json::Value;
use genos_meshcheck::skin::skin_pose;
use genos_meshkernel::Mesh;

/// A pose case: label, the bone rotations, the left joint band, the right joint band.
type Case<'a> = (&'a str, BTreeMap<String, [f64; 3]>, BTreeSet<u64>, BTreeSet<u64>);

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Bone {
    name: String,
    parent: Option<String>,
    head: [f64; 3],
    tail: [f64; 3],
}

fn point(v: Option<&Value>) -> [f64; 3] {
    let a: Vec<f64> = v.and_then(Value::as_array).expect("a point").iter().filter_map(Value::as_f64).collect();
    [a[0], a[1], a[2]]
}

fn skeleton() -> (Vec<Bone>, Value) {
    let text = std::fs::read_to_string(root().join("assets/rigs/humanoid.skeleton")).expect("the humanoid skeleton");
    let doc = genos_json::parse(&text).expect("skeleton json");
    let bones = doc
        .get("bones")
        .and_then(Value::as_array)
        .expect("bones")
        .iter()
        .map(|b| Bone {
            name: b.get("name").and_then(Value::as_str).expect("name").to_owned(),
            parent: b.get("parent").and_then(Value::as_str).map(str::to_owned),
            head: point(b.get("position")),
            tail: point(b.get("tail")),
        })
        .collect();
    (bones, doc)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn unit(a: [f64; 3]) -> [f64; 3] {
    let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    [a[0] / n, a[1] / n, a[2] / n]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A turn of `deg` about `axis` as the kernel's Euler degrees (R = Rz Ry Rx).
fn euler(axis: [f64; 3], deg: f64) -> [f64; 3] {
    let [x, y, z] = unit(axis);
    let (s, c) = deg.to_radians().sin_cos();
    let t = 1.0 - c;
    let r = [[c + x * x * t, x * y * t - z * s, x * z * t + y * s], [y * x * t + z * s, c + y * y * t, y * z * t - x * s], [z * x * t - y * s, z * y * t + x * s, c + z * z * t]];
    let ey = (-r[2][0]).clamp(-1.0, 1.0).asin();
    let ex = r[2][1].atan2(r[2][2]);
    let ez = r[1][0].atan2(r[0][0]);
    [ex.to_degrees(), ey.to_degrees(), ez.to_degrees()]
}

/// The closed volume of the faces whose corners are all in `keep`, each open
/// border closed by a fan from its centroid.
fn band_volume(mesh: &Mesh, verts: &BTreeMap<u64, [f64; 3]>, keep: &BTreeSet<u64>) -> f64 {
    let mut vol = 0.0;
    let mut edges: BTreeSet<(u64, u64)> = BTreeSet::new();
    for f in mesh.model.faces.values() {
        if !f.iter().all(|v| keep.contains(v)) {
            continue;
        }
        for k in 1..f.len() - 1 {
            vol += dot(verts[&f[0]], cross(verts[&f[k]], verts[&f[k + 1]])) / 6.0;
        }
        for k in 0..f.len() {
            edges.insert((f[k], f[(k + 1) % f.len()]));
        }
    }
    let next: BTreeMap<u64, u64> = edges.iter().filter(|(a, b)| !edges.contains(&(*b, *a))).map(|(a, b)| (*a, *b)).collect();
    let mut seen = BTreeSet::new();
    for &start in next.keys() {
        if seen.contains(&start) {
            continue;
        }
        let mut lp = Vec::new();
        let mut a = start;
        while seen.insert(a) {
            lp.push(a);
            a = next[&a];
        }
        let n = f64::from(u32::try_from(lp.len()).expect("loop length"));
        let mut c = [0.0; 3];
        for v in &lp {
            for k in 0..3 {
                c[k] += verts[v][k] / n;
            }
        }
        for i in 0..lp.len() {
            let (u, w) = (lp[i], lp[(i + 1) % lp.len()]);
            vol += dot(c, cross(verts[&w], verts[&u])) / 6.0;
        }
    }
    vol.abs()
}

/// The 24-vertex lathe rings of a limb part, in vertex id order.
fn rings(mesh: &Mesh, part: &str, count: usize) -> Vec<Vec<u64>> {
    let ids: Vec<u64> = mesh.part_vertices(part, false).expect("limb part").into_iter().collect();
    ids.chunks(24).take(count).map(<[u64]>::to_vec).collect()
}

#[test]
fn the_humanoid_skeleton_has_the_standard_bones_and_is_an_exact_mirror() {
    let (bones, doc) = skeleton();
    assert_eq!(bones.len(), 59, "26 body bones (the neck and the spine split in two), 30 finger bones, 2 toe bones and weapon");
    let names_of: BTreeSet<&str> = bones.iter().map(|b| b.name.as_str()).collect();
    for split in ["spine_1", "spine_2", "neck_1", "neck_2"] {
        assert!(names_of.contains(split), "{split}");
    }
    let names: BTreeSet<&str> = bones.iter().map(|b| b.name.as_str()).collect();
    for stem in ["clavicle", "upper_arm", "upper_arm_twist", "forearm", "forearm_twist", "hand", "thigh", "shin", "foot", "toes"] {
        for side in ["l", "r"] {
            assert!(names.contains(format!("{stem}_{side}").as_str()), "{stem}_{side}");
        }
    }
    for finger in ["thumb", "index", "middle", "ring", "pinky"] {
        for k in 1..=3 {
            assert!(names.contains(format!("{finger}_{k}_l").as_str()) && names.contains(format!("{finger}_{k}_r").as_str()));
        }
    }
    let weapon = bones.iter().find(|b| b.name == "weapon").expect("weapon bone");
    assert_eq!(weapon.parent.as_deref(), Some("hand_r"));
    let rootb = bones.iter().find(|b| b.name == "root").expect("root");
    assert!(rootb.parent.is_none() && rootb.head[1].abs() < 1e-9, "the root is on the floor");
    for b in bones.iter().filter(|b| b.name.ends_with("_l")) {
        let r = bones.iter().find(|o| o.name == format!("{}_r", &b.name[..b.name.len() - 2])).expect("right twin");
        for (p, q) in [(b.head, r.head), (b.tail, r.tail)] {
            assert!((p[0] + q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9 && (p[2] - q[2]).abs() < 1e-9, "{} is not mirrored", b.name);
        }
    }
    let groups = doc.get("groups").expect("groups");
    for g in ["upper_body", "lower_body", "head", "hand_l", "hand_r"] {
        assert!(groups.get(g).is_some(), "bone group {g}");
    }
}

#[test]
fn the_soldier_body_bound_by_bone_heat_keeps_its_volume_at_the_extreme_poses() {
    let body = root().join("assets/source/soldier/body_cage.gmesh");
    if std::fs::read(&body).map_or(true, |b| b.starts_with(b"version https://git-lfs")) {
        return; // A clone without the LFS bytes has no body.
    }
    let (bones, _) = skeleton();
    let mut mesh = Mesh::load_file(&body).expect("body");
    for b in &bones {
        mesh.add_bone(&b.name, b.parent.as_deref(), b.head, Some(b.tail)).expect("add bone");
        mesh.set_bone_dqs_blend(&b.name, 1.0).expect("dqs");
    }
    mesh.auto_weights(&[], 4).expect("bone heat");
    // The body is an exact mirror, so its weights are too (`_l` and `_r` swapped).
    let swap = |b: &str| b.strip_suffix("_l").map(|s| format!("{s}_r")).or_else(|| b.strip_suffix("_r").map(|s| format!("{s}_l"))).unwrap_or_else(|| b.to_owned());
    let mut by_place: BTreeMap<[i64; 3], u64> = BTreeMap::new();
    let key = |p: [f64; 3]| p.map(|c| (c * 1e7).round().clamp(-1e12, 1e12)).map(|c| format!("{c:.0}").parse::<i64>().unwrap_or(0));
    for (&v, &p) in &mesh.model.vertices {
        by_place.insert(key(p), v);
    }
    let weights = |v: u64| -> BTreeMap<String, f64> { mesh.model.weights.get(&v).map_or_else(BTreeMap::new, |l| l.iter().map(|i| (i.bone.clone(), i.weight)).collect()) };
    let mut worst = 0.0_f64;
    for (&v, &p) in &mesh.model.vertices {
        let m = [-p[0], p[1], p[2]];
        // A coordinate on a rounding boundary misses the key: take the nearest vertex then.
        let twin = by_place.get(&key(m)).copied().unwrap_or_else(|| {
            let near = mesh.model.vertices.iter().map(|(&o, &q)| (o, dist(q, m))).min_by(|a, b| a.1.total_cmp(&b.1)).expect("vertices");
            assert!(near.1 < 1e-9, "every vertex has a mirror twin");
            near.0
        });
        let (mine, theirs) = (weights(v), weights(twin));
        for (bone, w) in &mine {
            worst = worst.max((w - theirs.get(&swap(bone)).copied().unwrap_or(0.0)).abs());
        }
    }
    assert!(worst < 1e-6, "bone heat on the mirrored body: a weight differs from its mirror's by {worst}");
    let at = |n: &str| bones.iter().find(|b| b.name == n).expect(n).head;
    let upper = sub(at("forearm_l"), at("upper_arm_l"));
    let fore = sub(at("hand_l"), at("forearm_l"));
    let elbow_axis = cross(upper, fore);
    let mirrored = |e: [f64; 3]| [e[0], -e[1], -e[2]];
    let pose = |list: &[(&str, [f64; 3])]| {
        let mut out: BTreeMap<String, [f64; 3]> = BTreeMap::new();
        for (bone, e) in list {
            out.insert((*bone).to_owned(), *e);
            if let Some(stem) = bone.strip_suffix("_l") {
                out.insert(format!("{stem}_r"), mirrored(*e));
            }
        }
        out
    };
    let arm_l = rings(&mesh, "arm_l", 19);
    let arm_r = rings(&mesh, "arm_r", 19);
    let leg_l = rings(&mesh, "leg_l", 21);
    let leg_r = rings(&mesh, "leg_r", 21);
    let band = |r: &[Vec<u64>], a: usize, b: usize| r[a..=b].iter().flatten().copied().collect::<BTreeSet<u64>>();
    let cases: Vec<Case> = vec![
        ("elbow 120", pose(&[("forearm_l", euler(elbow_axis, 120.0))]), band(&arm_l, 3, 13), band(&arm_r, 3, 13)),
        ("forearm twist 90", pose(&[("hand_l", euler(fore, 90.0)), ("forearm_twist_l", euler(fore, 45.0))]), band(&arm_l, 9, 18), band(&arm_r, 9, 18)),
        ("deep squat knee", pose(&[("thigh_l", [-120.0, 0.0, 12.0]), ("shin_l", [140.0, 0.0, 0.0]), ("foot_l", [-20.0, 0.0, 0.0])]), band(&leg_l, 6, 16), band(&leg_r, 6, 16)),
    ];
    for (label, rotations, left, right) in cases {
        let rot: BTreeMap<&str, [f64; 3]> = rotations.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let posed = skin_pose(&mesh.model, &rot).vertices;
        let (l, r) = (band_volume(&mesh, &posed, &left) / band_volume(&mesh, &mesh.model.vertices, &left), band_volume(&mesh, &posed, &right) / band_volume(&mesh, &mesh.model.vertices, &right));
        assert!(l > 0.95 && r > 0.95, "{label}: the joint keeps {l:.3} (left) and {r:.3} (right) of its rest volume");
        assert!((l - r).abs() < 0.03, "{label}: the mirrored pose keeps {l:.3} on the left and {r:.3} on the right");
    }
}
