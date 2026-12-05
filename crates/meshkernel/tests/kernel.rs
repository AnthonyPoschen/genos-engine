//! The kernel's gate: after every operation the topology check has nothing
//! to name, and the surface still faces out.

use genos_meshcheck::topology::{check, Topology};
use genos_meshkernel::{primitives, Mesh};

fn clean(mesh: &Mesh) -> Topology {
    let found = check(&mesh.model);
    assert!(found.failures().is_empty(), "{:?}", found.failures());
    found
}

/// Signed volume of a closed mesh: positive when the faces point out.
fn volume(mesh: &Mesh) -> f64 {
    let mut total = 0.0;
    for corners in mesh.model.faces.values() {
        let p: Vec<[f64; 3]> = corners
            .iter()
            .filter_map(|c| mesh.model.vertices.get(c).copied())
            .collect();
        for k in 1..p.len() - 1 {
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

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn every_closed_primitive_is_clean_and_faces_out() {
    let cube = primitives::cuboid([2.0, 3.0, 4.0]).unwrap_or_default();
    let tube = primitives::cylinder(1.0, 2.0, 16).unwrap_or_default();
    let ball = primitives::uv_sphere(1.0, 12, 6).unwrap_or_default();
    for mesh in [&cube, &tube, &ball] {
        let found = clean(mesh);
        assert_eq!(found.boundary_edges, 0);
        assert!(volume(mesh) > 0.0, "inside out");
    }
    assert!(close(volume(&cube), 24.0));
    assert_eq!(ball.model.vertices.len(), 2 + 12 * 5);
    assert_eq!(ball.model.faces.len(), 12 * 6);
    assert_eq!(tube.model.faces.len(), 16 + 2);
}

#[test]
fn a_grid_is_one_open_loop_facing_up() {
    let plane = primitives::grid(4.0, 2.0, 4, 2).unwrap_or_default();
    assert_eq!(plane.model.faces.len(), 8);
    let found = check(&plane.model);
    assert_eq!(found.boundary_loops, 1);
    assert_eq!(found.inconsistent_winding.len(), 0);
    let up = plane.model.faces.values().all(|c| {
        let p: Vec<[f64; 3]> = c
            .iter()
            .filter_map(|id| plane.model.vertices.get(id).copied())
            .collect();
        let (u, v) = (
            [p[1][0] - p[0][0], p[1][2] - p[0][2]],
            [p[2][0] - p[1][0], p[2][2] - p[1][2]],
        );
        u[1] * v[0] - u[0] * v[1] > 0.0
    });
    assert!(up);
}

#[test]
fn primitives_refuse_nonsense_by_name() {
    assert!(primitives::cuboid([1.0, 0.0, 1.0]).is_err());
    assert!(primitives::cuboid([1.0, f64::NAN, 1.0]).is_err());
    assert!(primitives::cylinder(1.0, 1.0, 2).is_err());
    assert!(primitives::uv_sphere(1.0, 3, 1).is_err());
    assert!(primitives::grid(1.0, 1.0, 0, 1).is_err());
}

#[test]
fn extruding_a_face_grows_the_volume_and_stays_closed() {
    let mut cube = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let top = 6; // +y
    let change = cube.extrude_faces(&[top], 1.0).unwrap_or_default();
    let found = clean(&cube);
    assert_eq!((found.vertices, found.faces), (12, 10));
    assert_eq!(change.added_vertices.len(), 4);
    assert_eq!(change.added_faces.len(), 4);
    assert_eq!(change.removed_vertices.len(), 0);
    assert!(close(volume(&cube), 8.0 + 4.0));
}

#[test]
fn extruding_a_region_walls_only_its_boundary() {
    let mut plane = primitives::grid(2.0, 2.0, 2, 1).unwrap_or_default();
    let both: Vec<u64> = plane.model.faces.keys().copied().collect();
    let change = plane.extrude_faces(&both, 0.5).unwrap_or_default();
    // The shared edge gets no wall: 6 boundary edges, 6 walls. The old top vertices all
    // stay, because the walls use them.
    assert_eq!(change.added_faces.len(), 6);
    assert_eq!(change.added_vertices.len(), 6);
    let found = check(&plane.model);
    assert_eq!(found.boundary_loops, 1);
    assert!(
        found.failures().iter().all(|f| f.contains("boundary")),
        "{:?}",
        found.failures()
    );
}

#[test]
fn extruding_inward_stays_closed() {
    let mut cube = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    cube.extrude_faces(&[6], -0.5).unwrap_or_default();
    clean(&cube);
    assert!(close(volume(&cube), 8.0 - 2.0));
}

#[test]
fn an_inset_leaves_a_ring_and_keeps_the_surface_closed() {
    let mut cube = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let change = cube.inset_faces(&[6], 0.5).unwrap_or_default();
    let found = clean(&cube);
    assert_eq!((found.vertices, found.faces), (12, 10));
    assert_eq!(change.added_faces.len(), 4);
    assert!(close(volume(&cube), 8.0));
}

#[test]
fn an_inset_then_an_extrude_makes_a_raised_panel() {
    let mut cube = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    cube.inset_faces(&[6], 0.5).unwrap_or_default();
    cube.extrude_faces(&[6], 0.25).unwrap_or_default();
    let found = clean(&cube);
    assert_eq!(found.faces, 6 + 4 + 4);
    // The raised panel is a quarter of the face: 1 by 1, 0.25 high.
    assert!(close(volume(&cube), 8.0 + 0.25));
}

#[test]
fn deleting_a_face_opens_one_loop_and_a_lone_vertex_goes_too() {
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let change = cube.delete_faces(&[1]).unwrap_or_default();
    assert_eq!(change.removed_vertices.len(), 0);
    assert_eq!(check(&cube.model).boundary_loops, 1);
    let mut ball = primitives::uv_sphere(1.0, 8, 4).unwrap_or_default();
    let pole: Vec<u64> = ball
        .model
        .faces
        .iter()
        .filter(|(_, c)| c.len() == 3 && c[0] == 1)
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(pole.len(), 8);
    let change = ball.delete_faces(&pole).unwrap_or_default();
    assert_eq!(change.removed_vertices, vec![1]);
    assert!(!ball.model.vertices.contains_key(&1));
    assert_eq!(check(&ball.model).loose_vertices.len(), 0);
}

#[test]
fn ids_are_never_reused() {
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let last = *cube.model.vertices.keys().next_back().unwrap_or(&0);
    cube.delete_faces(&[1, 2, 3, 4, 5, 6]).unwrap_or_default();
    assert_eq!(cube.model.vertices.len(), 0);
    assert!(cube.add_vertex([0.0; 3]) > last);
}

#[test]
fn welding_joins_two_grids_into_one_surface() {
    let mut left = primitives::grid(1.0, 1.0, 1, 1).unwrap_or_default();
    let mut right = primitives::grid(1.0, 1.0, 1, 1).unwrap_or_default();
    let ids: Vec<u64> = right.model.vertices.keys().copied().collect();
    right
        .translate_vertices(&ids, [1.0, 0.0, 0.0])
        .unwrap_or_default();
    left.append(&right);
    assert_eq!(check(&left.model).boundary_loops, 2);
    let change = left.weld(1e-6).unwrap_or_default();
    assert_eq!(change.removed_vertices.len(), 2);
    assert_eq!(left.model.vertices.len(), 6);
    let found = check(&left.model);
    assert_eq!((found.boundary_loops, found.faces), (1, 2));
    assert!(found.failures().iter().all(|f| f.contains("boundary")));
}

#[test]
fn welding_collapses_a_face_that_shrinks_to_a_line() {
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let ids: Vec<u64> = cube.model.vertices.keys().copied().collect();
    let change = cube.weld(2.0).unwrap_or_default();
    // Seven welded into one, and the one no face uses goes too.
    assert_eq!(cube.model.vertices.len(), 0);
    assert_eq!(change.removed_vertices.len(), 8);
    assert_eq!(change.removed_faces.len(), 6);
    assert_eq!(cube.model.faces.len(), 0);
    assert_eq!(ids.len(), 8);
}

#[test]
fn mirroring_half_a_grid_makes_a_whole_one_facing_the_same_way() {
    let mut half = primitives::grid(2.0, 2.0, 2, 2).unwrap_or_default();
    let ids: Vec<u64> = half.model.vertices.keys().copied().collect();
    half.translate_vertices(&ids, [1.0, 0.0, 0.0])
        .unwrap_or_default();
    let change = half.mirror(0, 1e-6).unwrap_or_default();
    assert_eq!(change.added_faces.len(), 4);
    assert_eq!(change.added_vertices.len(), 6);
    let found = check(&half.model);
    assert_eq!(
        (found.boundary_loops, found.faces, found.vertices),
        (1, 8, 15)
    );
    assert_eq!(found.inconsistent_winding.len(), 0);
    assert_eq!(found.duplicate_faces.len(), 0);
}

#[test]
fn flipping_turns_a_closed_mesh_inside_out_without_opening_it() {
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let all: Vec<u64> = cube.model.faces.keys().copied().collect();
    cube.flip_faces(&all).unwrap_or_default();
    clean(&cube);
    assert!(volume(&cube) < 0.0);
}

#[test]
fn a_bad_id_or_amount_is_refused_and_nothing_changes() {
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let before = cube.clone();
    assert!(cube.delete_faces(&[1, 99]).is_err());
    assert!(cube.flip_faces(&[99]).is_err());
    assert!(cube.translate_vertices(&[1, 99], [1.0; 3]).is_err());
    assert!(cube.extrude_faces(&[], 1.0).is_err());
    assert!(cube.extrude_faces(&[99], 1.0).is_err());
    assert!(cube.inset_faces(&[1], 1.0).is_err());
    assert!(cube.inset_faces(&[1], 0.0).is_err());
    assert!(cube.mirror(3, 0.0).is_err());
    assert!(cube.weld(-1.0).is_err());
    assert!(cube.add_face(vec![1, 2]).is_err());
    assert!(cube.add_face(vec![1, 2, 99]).is_err());
    assert_eq!(cube, before);
}

#[test]
fn extruding_opposite_faces_that_share_nothing_is_fine_but_cancelling_normals_are_refused() {
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    cube.extrude_faces(&[1, 2], 0.5).unwrap_or_default();
    clean(&cube);
    let mut two = Mesh::new();
    let a = two.add_vertex([0.0, 0.0, 0.0]);
    let b = two.add_vertex([1.0, 0.0, 0.0]);
    let c = two.add_vertex([0.0, 0.0, 1.0]);
    let up = two.add_face(vec![a, c, b]).unwrap_or_default();
    let down = two.add_face(vec![a, b, c]).unwrap_or_default();
    assert!(two.extrude_faces(&[up, down], 1.0).is_err());
}

#[test]
fn skin_weights_follow_a_vertex_to_its_extruded_copy() {
    use genos_meshcheck::model::Influence;
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let corners = cube.model.faces.get(&6).cloned().unwrap_or_default();
    for corner in &corners {
        cube.model.weights.insert(
            *corner,
            vec![Influence {
                bone: "spine".into(),
                weight: 1.0,
            }],
        );
    }
    let change = cube.extrude_faces(&[6], 1.0).unwrap_or_default();
    for new in &change.added_vertices {
        assert_eq!(cube.model.weights.get(new).map(Vec::len), Some(1));
    }
}

#[test]
fn a_loop_cut_splits_a_ring_of_quads_and_keeps_a_box_closed() {
    let mut cube = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let change = cube.loop_cut([1, 2], 0.25).unwrap_or_default();
    let found = clean(&cube);
    assert_eq!((found.vertices, found.faces), (12, 10));
    assert_eq!(change.added_vertices.len(), 4);
    assert_eq!(change.added_faces.len(), 4);
    assert!(close(volume(&cube), 8.0));
    // Every cut sits a quarter of the way along x from the side vertex 1 is on.
    for id in &change.added_vertices {
        let x = cube.model.vertices.get(id).map_or(f64::NAN, |p| p[0]);
        assert!(close(x, -0.5), "{x}");
    }
}

#[test]
fn a_loop_cut_stops_where_the_surface_does() {
    let mut plane = primitives::grid(2.0, 3.0, 2, 3).unwrap_or_default();
    let change = plane.loop_cut([1, 2], 0.5).unwrap_or_default();
    assert_eq!(change.added_faces.len(), 2);
    assert_eq!(plane.model.faces.len(), 8);
    let found = check(&plane.model);
    assert_eq!(found.boundary_loops, 1);
    assert_eq!(found.inconsistent_winding.len(), 0);
}

#[test]
fn a_loop_cut_carries_uvs_to_both_halves() {
    let mut quad = primitives::grid(1.0, 1.0, 1, 1).unwrap_or_default();
    let uv = [
        (1, [0.0, 0.0]),
        (2, [0.0, 1.0]),
        (3, [1.0, 0.0]),
        (4, [1.0, 1.0]),
    ];
    quad.model.uvs.insert(1, uv.iter().copied().collect());
    // Vertices 1 and 2 are the edge along z at x = -0.5.
    let change = quad.loop_cut([1, 3], 0.25).unwrap_or_default();
    assert_eq!(change.added_faces.len(), 1);
    for face in quad.model.faces.keys() {
        assert_eq!(
            quad.model
                .uvs
                .get(face)
                .map(std::collections::BTreeMap::len),
            Some(4)
        );
    }
    let cut = change.added_vertices[0];
    let kept = quad.model.uvs.get(&1).and_then(|m| m.get(&cut)).copied();
    assert_eq!(kept, Some([0.25, 0.0]));
}

#[test]
fn a_loop_cut_refuses_triangles_a_missing_edge_and_a_bad_position() {
    let mut ball = primitives::uv_sphere(1.0, 8, 4).unwrap_or_default();
    let before = ball.clone();
    let ring_vertex = ball.model.faces.get(&1).map_or(0, |c| c[1]);
    let err = ball
        .loop_cut([1, ring_vertex], 0.5)
        .err()
        .unwrap_or_default();
    assert!(err.contains("quads only"), "{err}");
    assert!(ball.loop_cut([1, 9999], 0.5).is_err());
    assert!(ball.loop_cut([2, 3], 0.0).is_err());
    assert!(ball.loop_cut([2, 3], 1.0).is_err());
    assert_eq!(ball, before);
}

fn used_unweighted(mesh: &Mesh) -> Vec<u64> {
    mesh.model
        .faces
        .values()
        .flatten()
        .copied()
        .filter(|v| mesh.model.weights.get(v).is_none_or(Vec::is_empty))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn weight_on(mesh: &Mesh, vertex: u64, bone: &str) -> f64 {
    mesh.model
        .weights
        .get(&vertex)
        .into_iter()
        .flatten()
        .find(|influence| influence.bone == bone)
        .map_or(0.0, |influence| influence.weight)
}

/// A loop cut sits on the edge, so its skin is a blend of the two ends at `t`.
#[test]
fn a_loop_cut_blends_skin_weights_along_the_edge() {
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    cube.add_bone("hip", None, [0.0, -0.5, 0.0], Some([0.0, 0.0, 0.0]))
        .unwrap_or_default();
    cube.add_bone("spine", Some("hip"), [0.0, 0.0, 0.0], Some([0.0, 0.5, 0.0]))
        .unwrap_or_default();
    // Bottom ring (y = -0.5): hip. Top ring (y = 0.5): spine.
    let bottom: Vec<u64> = cube
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[1] < 0.0)
        .map(|(id, _)| *id)
        .collect();
    let top: Vec<u64> = cube
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[1] > 0.0)
        .map(|(id, _)| *id)
        .collect();
    cube.set_weights(&bottom, &[("hip".into(), 1.0)])
        .unwrap_or_default();
    cube.set_weights(&top, &[("spine".into(), 1.0)])
        .unwrap_or_default();
    let t = 0.25;
    // Vertices 1 (bottom) and 4 (top) share a vertical edge of the cuboid.
    let change = cube.loop_cut([1, 4], t).unwrap_or_default();
    assert_ne!(change.added_vertices, Vec::<u64>::new());
    for new in &change.added_vertices {
        assert!(
            (weight_on(&cube, *new, "hip") - (1.0 - t)).abs() < 1e-9,
            "vertex {new} hip {}",
            weight_on(&cube, *new, "hip")
        );
        assert!(
            (weight_on(&cube, *new, "spine") - t).abs() < 1e-9,
            "vertex {new} spine {}",
            weight_on(&cube, *new, "spine")
        );
    }
}

/// A 10-segment cylinder has 20 vertices. Extrude, inset and loop cut on a
/// fully weighted, two-bone rig keep every used vertex weighted. A cap
/// extrude (along the bones) also keeps the pose check clean. A side extrude
/// still inherits weights; the pose check can name a stretch over the limit
/// because the new edges sit farther from the bone.
#[test]
fn edits_on_a_rigged_cylinder_keep_every_used_vertex_weighted() {
    let rig = || {
        let mut mesh = primitives::cylinder(0.5, 2.0, 10).unwrap_or_default();
        mesh.add_bone("hip", None, [0.0, -1.0, 0.0], Some([0.0, 0.0, 0.0]))
            .unwrap_or_default();
        mesh.add_bone("spine", Some("hip"), [0.0, 0.0, 0.0], Some([0.0, 1.0, 0.0]))
            .unwrap_or_default();
        mesh.auto_weights(&[], 2).unwrap_or_default();
        mesh
    };
    let cap = |mesh: &Mesh| {
        mesh.model
            .faces
            .iter()
            .find(|(_, corners)| corners.iter().all(|v| mesh.model.vertices[v][1] > 0.0))
            .map_or(0, |(id, _)| *id)
    };
    let side = |mesh: &Mesh| {
        mesh.model
            .faces
            .iter()
            .find(|(_, corners)| corners.len() == 4)
            .map_or(0, |(id, _)| *id)
    };

    let mut mesh = rig();
    assert_eq!(mesh.model.vertices.len(), 20);
    assert_eq!(used_unweighted(&mesh), Vec::<u64>::new());
    mesh.extrude_faces(&[cap(&mesh)], 0.5).unwrap_or_default();
    assert_eq!(used_unweighted(&mesh), Vec::<u64>::new());
    let report = genos_meshcheck::run(&mesh.model, &genos_meshcheck::Options::default());
    assert_eq!(report.failures, Vec::<String>::new());

    let mut mesh = rig();
    mesh.extrude_faces(&[side(&mesh)], 0.5).unwrap_or_default();
    assert_eq!(mesh.model.vertices.len(), 24);
    assert_eq!(used_unweighted(&mesh), Vec::<u64>::new());
    let report = genos_meshcheck::run(&mesh.model, &genos_meshcheck::Options::default());
    assert_eq!(report.skin.failures(), Vec::<String>::new());

    let mut mesh = rig();
    let face = side(&mesh);
    mesh.inset_faces(&[face], 0.3).unwrap_or_default();
    assert_eq!(used_unweighted(&mesh), Vec::<u64>::new());

    let mut mesh = rig();
    let corners = mesh
        .model
        .faces
        .get(&side(&mesh))
        .cloned()
        .unwrap_or_default();
    mesh.loop_cut([corners[0], corners[1]], 0.5)
        .unwrap_or_default();
    assert_eq!(used_unweighted(&mesh), Vec::<u64>::new());
}
