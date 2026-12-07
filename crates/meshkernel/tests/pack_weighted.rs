//! Weighted UV texel density packing and `head_back` seam preset tests.

use std::collections::BTreeMap;

use genos_json::{parse, Value};
use genos_meshcheck::uv;
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Edge, Mesh};

fn all_edges(mesh: &Mesh) -> Vec<Edge> {
    let mut out = Vec::new();
    for corners in mesh.model.faces.values() {
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            out.push([a.min(b), a.max(b)]);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn island_boxes(mesh: &Mesh) -> Vec<([f64; 2], [f64; 2])> {
    let mapped: Vec<u64> = mesh
        .model
        .faces
        .keys()
        .copied()
        .filter(|f| mesh.model.uvs.contains_key(f))
        .collect();
    mesh.islands(&mapped)
        .unwrap_or_default()
        .into_iter()
        .map(|island| {
            let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for uv in island
                .iter()
                .filter_map(|f| mesh.model.uvs.get(f))
                .flat_map(BTreeMap::values)
            {
                for k in 0..2 {
                    low[k] = low[k].min(uv[k]);
                    high[k] = high[k].max(uv[k]);
                }
            }
            (low, high)
        })
        .collect()
}

/// Build a mesh with two separate 1m cuboids: `head` (with child `face` on its
/// front face) and `torso`.
fn head_and_torso_mesh() -> Mesh {
    let mut mesh = Mesh::new();
    let add_box = |mesh: &mut Mesh, center: [f64; 3], half: [f64; 3]| -> (Vec<u64>, Vec<u64>) {
        let [cx, cy, cz] = center;
        let [hx, hy, hz] = half;
        let pts = [
            [cx - hx, cy - hy, cz - hz],
            [cx + hx, cy - hy, cz - hz],
            [cx + hx, cy + hy, cz - hz],
            [cx - hx, cy + hy, cz - hz],
            [cx - hx, cy - hy, cz + hz],
            [cx + hx, cy - hy, cz + hz],
            [cx + hx, cy + hy, cz + hz],
            [cx - hx, cy + hy, cz + hz],
        ];
        let v: Vec<u64> = pts.iter().map(|&p| mesh.add_vertex(p)).collect();
        let quads = [
            [v[0], v[3], v[2], v[1]],
            [v[4], v[5], v[6], v[7]],
            [v[0], v[1], v[5], v[4]],
            [v[2], v[3], v[7], v[6]],
            [v[0], v[4], v[7], v[3]],
            [v[1], v[2], v[6], v[5]],
        ];
        let mut faces = Vec::new();
        for q in quads {
            if let Ok(fid) = mesh.add_face(q.to_vec()) {
                faces.push(fid);
            }
        }
        (v, faces)
    };
    let (head_v, head_f) = add_box(&mut mesh, [0.0, 1.5, 0.0], [0.5, 0.5, 0.5]);
    let (torso_v, _) = add_box(&mut mesh, [0.0, 0.0, 0.0], [0.5, 0.5, 0.5]);
    assert!(mesh.add_part("head", None, &head_v, &[]).is_ok());
    assert!(mesh.add_part("face", Some("head"), &[], &[head_f[1]]).is_ok());
    assert!(mesh.add_part("torso", None, &torso_v, &[]).is_ok());
    let edges = all_edges(&mesh);
    assert!(mesh.mark_seams(&edges, true).is_ok());
    assert_eq!(mesh.unwrap_uvs(&[]), Ok(12));
    mesh
}

#[test]
fn weighted_pack_gives_weighted_part_three_times_texel_density_without_overlap() {
    let mut mesh = head_and_torso_mesh();
    let weights = BTreeMap::from([("head".to_owned(), 3.0)]);
    let gap = 0.005;
    let packed = mesh
        .pack_uvs_weighted(gap, &weights, 1024.0)
        .unwrap_or_default();
    assert_eq!(packed.islands, 12);
    let head_density = packed.texel_density.get("head").copied().unwrap_or(0.0);
    let face_density = packed.texel_density.get("face").copied().unwrap_or(0.0);
    let torso_density = packed.texel_density.get("torso").copied().unwrap_or(0.0);
    assert!(head_density > 0.0 && torso_density > 0.0, "{packed:?}");
    let ratio = head_density / torso_density;
    assert!(
        (ratio - 3.0).abs() < 1e-4,
        "expected head/torso density ratio ~3.0, got {ratio} (head={head_density}, torso={torso_density})"
    );
    assert!(
        (face_density - head_density).abs() < 1e-4,
        "child part `face` inherits parent `head` density: face={face_density}, head={head_density}"
    );
    let check = uv::check(&mesh.model, Some(1024.0));
    assert_eq!(check.out_of_range_faces, 0, "all UVs stay inside [0, 1]");
    let boxes = island_boxes(&mesh);
    assert_eq!(boxes.len(), 12);
    for (low, high) in &boxes {
        assert!(
            low[0] >= gap - 1e-12
                && low[1] >= gap - 1e-12
                && high[0] <= 1.0 - gap + 1e-12
                && high[1] <= 1.0 - gap + 1e-12,
            "island outside unit square with gap: {low:?}..{high:?}"
        );
    }
    for (i, a) in boxes.iter().enumerate() {
        for b in &boxes[i + 1..] {
            let separated = a.1[0] + 2.0 * gap <= b.0[0] + 1e-12
                || b.1[0] + 2.0 * gap <= a.0[0] + 1e-12
                || a.1[1] + 2.0 * gap <= b.0[1] + 1e-12
                || b.1[1] + 2.0 * gap <= a.0[1] + 1e-12;
            assert!(separated, "UV islands overlap: {a:?} vs {b:?}");
        }
    }
}

#[test]
fn weighted_pack_rejects_non_positive_weights_and_exposes_texel_density_in_document_reply() {
    let mut mesh = head_and_torso_mesh();
    let before = mesh.model.uvs.clone();
    for bad in [0.0, -1.5, f64::NAN, f64::INFINITY] {
        let weights = BTreeMap::from([("head".to_owned(), bad)]);
        assert!(
            mesh.pack_uvs_weighted(0.01, &weights, 1024.0).is_err(),
            "non-positive/non-finite weight {bad} must fail"
        );
    }
    assert_eq!(mesh.model.uvs, before, "failed pack leaves UVs untouched");

    let mut docs = Documents::new();
    assert!(docs.open("char", mesh).is_ok());
    let run = |docs: &mut Documents, cmd: &str| {
        let parsed = parse(cmd).unwrap_or(Value::Null);
        docs.execute("char", "agent", &parsed, None)
    };
    assert!(run(
        &mut docs,
        r#"{"command":"pack_uvs","gap":0.005,"weights":{"head":0}}"#
    )
    .is_err());
    assert!(run(
        &mut docs,
        r#"{"command":"pack_uvs","gap":0.005,"weights":{"head":-2.0}}"#
    )
    .is_err());
    let reply = run(
        &mut docs,
        r#"{"command":"pack_uvs","gap":0.005,"texture_size":2048,"weights":{"head":3.0}}"#,
    )
    .unwrap_or(Value::Null);
    let td = reply.get("texel_density").cloned().unwrap_or(Value::Null);
    let head = td.get("head").and_then(Value::as_f64).unwrap_or(0.0);
    let torso = td.get("torso").and_then(Value::as_f64).unwrap_or(0.0);
    assert!(
        head > 0.0 && torso > 0.0 && ((head / torso) - 3.0).abs() < 1e-4,
        "reply texel_density ratio ~3.0: {reply:?}"
    );
}

#[test]
fn head_back_seam_preset_marks_back_meridian_and_unwraps_cleanly() {
    let mut head = primitives::uv_sphere(0.15, 16, 8).unwrap_or_default();
    let all_verts: Vec<u64> = head.model.vertices.keys().copied().collect();
    assert!(head.add_part("head", None, &all_verts, &[]).is_ok());
    assert!(head.mark_seam_preset("bogus", None, true).is_err());
    let seams = head
        .mark_seam_preset("head_back", Some("head"), true)
        .unwrap_or_default();
    assert_eq!(seams.len(), 8, "pole-to-pole back meridian has 8 ring edges");
    for [a, b] in &seams {
        let pa = head.model.vertices[a];
        let pb = head.model.vertices[b];
        let mid_z = f64::midpoint(pa[2], pb[2]);
        assert!(mid_z <= 1e-6, "head_back seam stays on -Z side, got z={mid_z}");
    }
    let islands = head.unwrap_uvs(&[]).unwrap_or(0);
    assert_eq!(islands, 1);
    let packed = head
        .pack_uvs_weighted(0.01, &BTreeMap::from([("head".to_owned(), 3.5)]), 1024.0)
        .unwrap_or_default();
    assert_eq!(packed.islands, 1);
    assert!(packed.texel_density.get("head").copied().unwrap_or(0.0) > 100.0);
    let check = uv::check(&head.model, Some(1024.0));
    assert_eq!(check.mirrored_faces, 0);
    assert_eq!(check.out_of_range_faces, 0);
}
