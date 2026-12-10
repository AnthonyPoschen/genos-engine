//! Bone heat on a mirrored mesh gives mirrored weights, whatever corner each
//! face starts at.

use std::collections::BTreeMap;

use genos_meshkernel::Mesh;

fn frac(i: usize) -> f64 {
    f64::from(u32::try_from(i).unwrap_or(0))
}

/// A closed tube along X from -1 to 1, its radius wider at the ends, with a
/// ring at x = 0 and every face written from its lower ring index: the
/// mirror image of a face on the -X side starts at a different corner than
/// the face it maps to on the +X side, so a fan triangulation from corner 0
/// cuts the two sides along different diagonals. Returns the mesh and the
/// mirror map (vertex to its mirror across x = 0).
fn tube() -> (Mesh, BTreeMap<u64, u64>) {
    const RINGS: usize = 11;
    const SIDES: usize = 10;
    let mut mesh = Mesh::default();
    let id = |i: usize, j: usize| u64::try_from(1 + i * SIDES + j % SIDES).unwrap_or(0);
    let x_of = |i: usize| -1.0 + 2.0 * frac(i) / frac(RINGS - 1);
    for i in 0..RINGS {
        let x = x_of(i);
        let r = 0.25 + 0.15 * x * x;
        for j in 0..SIDES {
            // A twist that grows with |x|, so the quads are not planar.
            let a = std::f64::consts::TAU * (frac(j) + 0.3 * frac(i.abs_diff(RINGS / 2))) / frac(SIDES);
            mesh.model.vertices.insert(id(i, j), [x, r * a.cos(), r * a.sin() * 0.8]);
        }
    }
    let caps = [u64::try_from(RINGS * SIDES + 1).unwrap_or(0), u64::try_from(RINGS * SIDES + 2).unwrap_or(0)];
    mesh.model.vertices.insert(caps[0], [-1.05, 0.0, 0.0]);
    mesh.model.vertices.insert(caps[1], [1.05, 0.0, 0.0]);
    let mut face = 1_u64;
    for i in 0..RINGS - 1 {
        for j in 0..SIDES {
            mesh.model.faces.insert(face, vec![id(i, j), id(i, j + 1), id(i + 1, j + 1), id(i + 1, j)]);
            face += 1;
        }
    }
    for j in 0..SIDES {
        mesh.model.faces.insert(face, vec![caps[0], id(0, j + 1), id(0, j)]);
        mesh.model.faces.insert(face + 1, vec![caps[1], id(RINGS - 1, j), id(RINGS - 1, j + 1)]);
        face += 2;
    }
    // The mirror: the vertex at the same y and z with x negated.
    let mut mirror = BTreeMap::new();
    for (&v, p) in &mesh.model.vertices {
        let twin = mesh.model.vertices.iter().find(|(_, q)| (q[0] + p[0]).abs() < 1e-12 && (q[1] - p[1]).abs() < 1e-12 && (q[2] - p[2]).abs() < 1e-12).map(|(&w, _)| w);
        if let Some(w) = twin {
            mirror.insert(v, w);
        }
    }
    (mesh, mirror)
}

fn swap(bone: &str) -> String {
    bone.strip_suffix("_l").map(|s| format!("{s}_r")).or_else(|| bone.strip_suffix("_r").map(|s| format!("{s}_l"))).unwrap_or_else(|| bone.to_owned())
}

#[test]
fn bone_heat_on_a_mirrored_mesh_gives_mirrored_weights() {
    let (mut mesh, mirror) = tube();
    assert_eq!(mirror.len(), mesh.model.vertices.len(), "the tube is its own mirror");
    assert!(mesh.add_bone("mid", None, [-0.15, 0.0, 0.0], Some([0.15, 0.0, 0.0])).is_ok());
    assert!(mesh.add_bone("arm_l", Some("mid"), [0.15, 0.0, 0.0], Some([0.55, 0.0, 0.0])).is_ok());
    assert!(mesh.add_bone("hand_l", Some("arm_l"), [0.55, 0.0, 0.0], Some([0.95, 0.0, 0.0])).is_ok());
    assert!(mesh.add_bone("arm_r", Some("mid"), [-0.15, 0.0, 0.0], Some([-0.55, 0.0, 0.0])).is_ok());
    assert!(mesh.add_bone("hand_r", Some("arm_r"), [-0.55, 0.0, 0.0], Some([-0.95, 0.0, 0.0])).is_ok());
    assert!(mesh.auto_weights(&[], 4).is_ok());
    let weight = |v: u64| -> BTreeMap<String, f64> { mesh.model.weights.get(&v).map_or_else(BTreeMap::new, |list| list.iter().map(|i| (i.bone.clone(), i.weight)).collect()) };
    let mut worst = 0.0_f64;
    for (&v, &m) in &mirror {
        let mine = weight(v);
        let theirs: BTreeMap<String, f64> = weight(m).into_iter().map(|(b, w)| (swap(&b), w)).collect();
        for bone in mine.keys().chain(theirs.keys()) {
            let d = (mine.get(bone).copied().unwrap_or(0.0) - theirs.get(bone).copied().unwrap_or(0.0)).abs();
            worst = worst.max(d);
        }
    }
    assert!(worst < 1e-6, "a vertex's weights differ from its mirror's by {worst}");
}
