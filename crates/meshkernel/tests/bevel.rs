//! Bevel: a flat chamfer along chosen edges, checked by what it must leave
//! (a closed, outward surface) and by volumes worked out on paper.

use std::collections::BTreeSet;

use genos_meshcheck::model::Influence;
use genos_meshcheck::topology::check;
use genos_meshkernel::{primitives, Mesh};

fn clean(mesh: &Mesh) {
    let found = check(&mesh.model);
    assert!(found.failures().is_empty(), "{:?}", found.failures());
    assert_eq!(found.boundary_edges, 0);
}

fn volume(mesh: &Mesh) -> f64 {
    let mut total = 0.0;
    for corners in mesh.model.faces.values() {
        let p: Vec<[f64; 3]> = corners.iter().filter_map(|c| mesh.model.vertices.get(c).copied()).collect();
        for k in 1..p.len() - 1 {
            let (a, b, c) = (p[0], p[k], p[k + 1]);
            let cross = [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
            total += (a[0] * cross[0] + a[1] * cross[1] + a[2] * cross[2]) / 6.0;
        }
    }
    total
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// Every edge of the mesh, once.
fn all_edges(mesh: &Mesh) -> Vec<[u64; 2]> {
    let mut seen = BTreeSet::new();
    for corners in mesh.model.faces.values() {
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            seen.insert((a.min(b), a.max(b)));
        }
    }
    seen.into_iter().map(|(a, b)| [a, b]).collect()
}

/// The edges of the face whose corners are all at the highest y.
fn top_rim(mesh: &Mesh) -> Vec<[u64; 2]> {
    let top = mesh.model.vertices.values().map(|p| p[1]).fold(f64::MIN, f64::max);
    let face = mesh.model.faces.values().find(|c| c.iter().all(|v| mesh.model.vertices.get(v).is_some_and(|p| close(p[1], top)))).cloned().unwrap_or_default();
    (0..face.len()).map(|i| [face[i], face[(i + 1) % face.len()]]).collect()
}

#[test]
fn beveling_the_top_of_a_box_removes_exactly_the_chamfer_wedge() {
    let mut mesh = primitives::cuboid([2.0, 3.0, 4.0]).unwrap_or_default();
    let w = 0.5;
    let change = mesh.bevel_edges(&top_rim(&mesh), w).unwrap_or_default();
    clean(&mesh);
    // Each top corner becomes two vertices (the top's and the sides'); four strips join them.
    assert_eq!((mesh.model.vertices.len(), mesh.model.faces.len()), (12, 10));
    assert_eq!((change.added_vertices.len(), change.removed_vertices.len(), change.added_faces.len()), (8, 4, 4));
    // Cross-section at depth s below the top is the rectangle shrunk by (w - s) on each side.
    let removed = (2.0 + 4.0) * w * w - 4.0 * w * w * w / 3.0;
    assert!(close(volume(&mesh), 24.0 - removed), "{} against {}", volume(&mesh), 24.0 - removed);
}

#[test]
fn beveling_every_edge_of_a_cube_gives_corner_caps_and_stays_closed() {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    mesh.bevel_edges(&all_edges(&mesh), 0.5).unwrap_or_default();
    clean(&mesh);
    // 8 corners become 3 vertices each; 6 faces, 12 strips and 8 triangular caps.
    assert_eq!((mesh.model.vertices.len(), mesh.model.faces.len()), (24, 26));
    assert_eq!(mesh.model.faces.values().filter(|c| c.len() == 3).count(), 8);
    assert_eq!(mesh.model.faces.values().filter(|c| c.len() == 4).count(), 18);
    let v = volume(&mesh);
    // More than the chamfer's worst case, less than the prisms alone: 8 - 12 * 0.125 * 1 = 6.5 bounds it above.
    assert!(v > 4.0 && v < 6.5, "{v}");
}

#[test]
fn the_rim_of_a_cylinder_bevels_with_one_vertex_pair_per_corner() {
    let mut tube = primitives::cylinder(1.0, 2.0, 16).unwrap_or_default();
    let before = volume(&tube);
    // The rim at the top, found as the edges of the 16-gon cap that faces up.
    let cap = tube.model.faces.values().find(|c| c.len() == 16 && c.iter().all(|v| tube.model.vertices.get(v).is_some_and(|p| p[1] > 0.0))).cloned().unwrap_or_default();
    let rim: Vec<[u64; 2]> = (0..16).map(|i| [cap[i], cap[(i + 1) % 16]]).collect();
    // Rim edges are 0.39 long, so the width stays under 0.19.
    tube.bevel_edges(&rim, 0.1).unwrap_or_default();
    clean(&tube);
    assert_eq!(tube.model.vertices.len(), 16 + 32);
    assert_eq!(tube.model.faces.len(), 18 + 16);
    // A regular 16-gon of radius 1 has apothem a = cos(pi/16); the section shrinks by (w - s) at depth s.
    let (n, w) = (16.0_f64, 0.1);
    let a = (std::f64::consts::PI / n).cos();
    let removed = n * (std::f64::consts::PI / n).tan() * (a * w * w - w * w * w / 3.0);
    assert!(close(volume(&tube), before - removed), "{} against {}", volume(&tube), before - removed);
}

#[test]
fn a_bevel_of_a_longer_width_removes_more() {
    let wedge = |w: f64| {
        let mut mesh = primitives::cuboid([2.0, 3.0, 4.0]).unwrap_or_default();
        mesh.bevel_edges(&top_rim(&mesh), w).unwrap_or_default();
        24.0 - volume(&mesh)
    };
    assert!(wedge(0.2) < wedge(0.4) && wedge(0.4) < wedge(0.8));
}

#[test]
fn a_bevel_that_makes_no_sense_is_refused_with_the_mesh_unchanged() {
    let cube = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let rim = top_rim(&cube);
    let lone = [all_edges(&cube)[0]];
    let grid = primitives::grid(2.0, 2.0, 2, 2).unwrap_or_default();
    let cases: Vec<(Mesh, Vec<[u64; 2]>, f64, &str)> = vec![
        (cube.clone(), Vec::new(), 0.1, "at least one edge"),
        (cube.clone(), rim.clone(), 0.0, "positive"),
        (cube.clone(), rim.clone(), -1.0, "positive"),
        (cube.clone(), rim.clone(), f64::NAN, "positive"),
        (cube.clone(), rim.clone(), 1.0, "half the shortest edge"),
        (cube.clone(), vec![[1, 99]], 0.1, "exactly one face on each side"),
        (cube.clone(), lone.to_vec(), 0.1, "has to continue"),
        (grid.clone(), vec![all_edges(&grid)[0]], 0.1, "exactly one face on each side"),
    ];
    for (mesh, edges, width, why) in cases {
        let mut edited = mesh.clone();
        let err = edited.bevel_edges(&edges, width).err().unwrap_or_default();
        assert!(err.contains(why), "{err} should say {why}");
        assert_eq!(edited, mesh, "{why}: the mesh moved");
    }
}

#[test]
fn a_bevel_inside_an_open_grid_is_refused_where_the_faces_run_out() {
    let mut grid = primitives::grid(4.0, 4.0, 4, 4).unwrap_or_default();
    // An edge between two interior cells has a face each side, but its ends reach the boundary.
    let inner: Vec<[u64; 2]> = all_edges(&grid).into_iter().filter(|[a, b]| {
        let count = grid.model.faces.values().filter(|c| c.contains(a) && c.contains(b)).count();
        count == 2
    }).collect();
    let before = grid.clone();
    let err = grid.bevel_edges(&inner[..1], 0.05).err().unwrap_or_default();
    assert!(err.contains("edge of the surface") || err.contains("has to continue"), "{err}");
    assert_eq!(grid, before);
}

#[test]
fn skin_weights_and_uvs_follow_the_split_corners() {
    use genos_meshkernel::surface::Projection;
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    for id in mesh.model.vertices.keys().copied().collect::<Vec<_>>() {
        mesh.model.weights.insert(id, vec![Influence { bone: "root".into(), weight: 1.0 }]);
    }
    mesh.project_uvs(&[], Projection::Box, 2.0).ok();
    let faces_before = mesh.model.faces.len();
    let change = mesh.bevel_edges(&top_rim(&mesh), 0.25).unwrap_or_default();
    clean(&mesh);
    for new in &change.added_vertices {
        assert_eq!(mesh.model.weights.get(new).map(Vec::len), Some(1), "vertex {new} lost its weight");
    }
    for id in 1..=u64::try_from(faces_before).unwrap_or(0) {
        let corners = mesh.model.faces.get(&id).cloned().unwrap_or_default();
        let uvs = mesh.model.uvs.get(&id).cloned().unwrap_or_default();
        assert!(corners.iter().all(|c| uvs.contains_key(c)), "face {id} has a corner with no UV");
    }
    // The strips are new and carry none.
    assert!(change.added_faces.iter().all(|f| !mesh.model.uvs.contains_key(f)));
}
