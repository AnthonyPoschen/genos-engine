//! Uniform voxel remesh: an even, closed surface at the target edge length
//! that stays on the original surface.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;
use genos_meshkernel::voxel_remesh::VoxelAsk;
use genos_meshkernel::Mesh;

fn ask(edge: f64) -> VoxelAsk {
    VoxelAsk { edge, faces: std::collections::BTreeSet::new(), cap: false, relax: 3, part: None, union: false }
}

/// Each edge's face count, and the signed volume (positive when wound outward).
fn edges_and_volume(mesh: &Mesh) -> (std::collections::BTreeMap<[u64; 2], usize>, f64) {
    let mut edges = std::collections::BTreeMap::new();
    let mut volume = 0.0;
    for f in mesh.model.faces.values() {
        for i in 0..f.len() {
            let (a, b) = (f[i], f[(i + 1) % f.len()]);
            *edges.entry([a.min(b), a.max(b)]).or_insert(0) += 1;
        }
        let p = |v: u64| mesh.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
        for k in 1..f.len() - 1 {
            let (a, b, c) = (p(f[0]), p(f[k]), p(f[k + 1]));
            volume += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0;
        }
    }
    (edges, volume)
}

#[test]
fn a_sphere_remeshes_closed_even_and_on_its_surface() {
    let mut mesh = primitives::uv_sphere(0.5, 48, 32).unwrap_or_default();
    let done = mesh.voxel_remesh(&ask(0.05));
    assert!(done.is_ok(), "{done:?}");
    let Ok(done) = done else { return };
    let (edges, volume) = edges_and_volume(&mesh);
    assert!(edges.values().all(|n| *n == 2), "closed and manifold");
    assert!(volume > 0.0, "wound outward: {volume}");
    let sphere = 4.0 / 3.0 * std::f64::consts::PI * 0.125;
    assert!((volume - sphere).abs() / sphere < 0.05, "volume {volume} vs {sphere}");
    assert!((done.mean_edge - 0.05).abs() < 0.015, "edge {}", done.mean_edge);
    assert!(done.max_gap < 0.005, "on the old surface: {}", done.max_gap);
    assert!(done.mean_gap > 1e-6, "the gap is measured from the old surface to the new: {}", done.mean_gap);
    let quads = mesh.model.faces.values().filter(|f| f.len() == 4).count();
    assert_eq!(quads, mesh.model.faces.len());
    for p in mesh.model.vertices.values() {
        let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        assert!((r - 0.5).abs() < 0.01, "radius {r}");
    }
}

#[test]
fn an_open_surface_needs_cap_and_is_closed_by_it() {
    let mut mesh = primitives::uv_sphere(0.5, 48, 32).unwrap_or_default();
    let top: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, f)| f.iter().all(|v| mesh.model.vertices.get(v).is_some_and(|p| p[1] > 0.4)))
        .map(|(id, _)| *id)
        .collect();
    assert!(mesh.delete_faces(&top).is_ok());
    let mut open = mesh.clone();
    assert!(open.voxel_remesh(&ask(0.05)).is_err(), "an open boundary without cap");
    let done = mesh.voxel_remesh(&VoxelAsk { cap: true, ..ask(0.05) });
    assert!(done.as_ref().is_ok_and(|d| d.capped_loops == 1), "{done:?}");
    let (edges, _) = edges_and_volume(&mesh);
    assert!(edges.values().all(|n| *n == 2), "capped closed");
    let highest = mesh.model.vertices.values().map(|p| p[1]).fold(f64::MIN, f64::max);
    assert!(highest < 0.45, "the cap is flat across the opening: {highest}");
}

#[test]
fn only_the_chosen_faces_are_replaced_and_named_as_a_part() {
    let mut two = primitives::uv_sphere(0.3, 24, 16).unwrap_or_default();
    let big: std::collections::BTreeSet<u64> = two.model.faces.keys().copied().collect();
    let other = primitives::uv_sphere(0.1, 12, 8).unwrap_or_default();
    let change = two.append(&other);
    assert!(two.translate_vertices(&change.added_vertices, [1.0, 0.0, 0.0]).is_ok());
    let done = two.voxel_remesh(&VoxelAsk { faces: big, part: Some("skin".into()), ..ask(0.03) });
    assert!(done.is_ok(), "{done:?}");
    for f in &change.added_faces {
        assert!(two.model.faces.contains_key(f), "the small sphere is untouched");
    }
    let skin = two.part_vertices("skin", false).unwrap_or_default();
    assert_eq!(skin.len(), done.map_or(0, |d| d.vertices));
    assert!(skin.iter().all(|v| two.model.vertices.get(v).is_some_and(|p| p[0] < 0.5)));
}

#[test]
fn the_command_remeshes_named_parts() {
    let mut docs = Documents::new();
    docs.open("s", primitives::uv_sphere(0.3, 24, 16).unwrap_or_default()).ok();
    let run = |docs: &mut Documents, cmd: &str| docs.execute("s", "agent", &parse(cmd).unwrap_or(Value::Null), None);
    assert!(run(&mut docs, r#"{"command":"voxel_remesh","edge":0}"#).is_err());
    let reply = run(&mut docs, r#"{"command":"voxel_remesh","edge":0.03,"part":"skin"}"#).unwrap_or(Value::Null);
    let r = reply.get("reply").unwrap_or(&reply);
    assert!(r.get("vertices").and_then(Value::as_u64).unwrap_or(0) > 300, "{reply:?}");
    let again = run(&mut docs, r#"{"command":"voxel_remesh","edge":0.05,"parts":["skin"]}"#);
    assert!(again.is_ok(), "{again:?}");
}

/// Two overlapping spheres: plain parity hollows the overlap, a union keeps
/// it solid (one closed skin round both).
#[test]
fn a_union_of_overlapping_solids_is_one_closed_skin() {
    let mut two = primitives::uv_sphere(0.3, 32, 16).unwrap_or_default();
    let other = primitives::uv_sphere(0.3, 32, 16).unwrap_or_default();
    let change = two.append(&other);
    assert!(two.translate_vertices(&change.added_vertices, [0.3, 0.0, 0.0]).is_ok());
    let mut plain = two.clone();
    let done = two.voxel_remesh(&VoxelAsk { union: true, ..ask(0.03) });
    assert!(done.is_ok(), "{done:?}");
    let (edges, volume) = edges_and_volume(&two);
    assert!(edges.values().all(|n| *n == 2), "closed and manifold");
    let ball = 4.0 / 3.0 * std::f64::consts::PI * 0.027;
    // Two balls overlapping by half a radius each way: about 1.69 balls.
    assert!(volume > 1.55 * ball && volume < 1.8 * ball, "volume {volume} vs ball {ball}");
    assert!(plain.voxel_remesh(&ask(0.03)).is_ok());
    let (_, hollowed) = edges_and_volume(&plain);
    assert!(hollowed < volume * 0.9, "without union the overlap is lost: {hollowed}");
}
