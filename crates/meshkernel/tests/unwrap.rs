//! Seams, islands, unwrap and pack, measured with the UV check: stretch 1
//! keeps shape, and a texel density ratio of 1 is the same density everywhere.

use std::collections::{BTreeMap, BTreeSet};

use genos_meshcheck::uv::{check, Uv};
use genos_meshkernel::{primitives, Edge, Mesh, Pack};

fn close(a: f64, b: f64, by: f64) -> bool {
    (a - b).abs() < by
}

fn measure(mesh: &Mesh) -> Uv {
    check(&mesh.model, Some(1024.0))
}

fn ratio(uv: &Uv) -> f64 {
    uv.density.as_ref().map_or(f64::NAN, |d| d.ratio)
}

fn worst(uv: &Uv) -> f64 {
    uv.worst.first().map_or(f64::NAN, |f| f.stretch)
}

fn all_edges(mesh: &Mesh) -> Vec<Edge> {
    let mut seen = BTreeSet::new();
    for corners in mesh.model.faces.values() {
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            seen.insert([a.min(b), a.max(b)]);
        }
    }
    seen.into_iter().collect()
}

/// A spanning tree of the vertex graph, breadth first from the lowest vertex.
fn vertex_tree(mesh: &Mesh) -> Vec<Edge> {
    let edges = all_edges(mesh);
    let first = mesh.model.vertices.keys().next().copied().unwrap_or(0);
    let (mut reached, mut tree, mut queue) = (BTreeSet::from([first]), Vec::new(), vec![first]);
    while let Some(at) = queue.pop() {
        for e in edges.iter().filter(|e| e.contains(&at)) {
            let other = if e[0] == at { e[1] } else { e[0] };
            if reached.insert(other) {
                tree.push(*e);
                queue.insert(0, other);
            }
        }
    }
    tree
}

/// The bounding box of each island's UVs.
fn boxes(mesh: &Mesh) -> Vec<([f64; 2], [f64; 2])> {
    let islands = mesh.islands(&[]).unwrap_or_default();
    islands
        .iter()
        .map(|island| {
            let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for uv in island.iter().filter_map(|f| mesh.model.uvs.get(f)).flat_map(BTreeMap::values) {
                for k in 0..2 {
                    low[k] = low[k].min(uv[k]);
                    high[k] = high[k].max(uv[k]);
                }
            }
            (low, high)
        })
        .collect()
}

#[test]
fn seams_cut_a_mesh_into_islands_and_a_non_edge_is_refused() {
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    assert_eq!(cube.islands(&[]).map(|i| i.len()), Ok(1), "no seams, one island");
    assert!(cube.mark_seams(&[[1, 99]], true).is_err_and(|e| e.contains("not an edge")));
    assert!(cube.seams().is_empty(), "a refused mark changes nothing");
    let edges = all_edges(&cube);
    assert_eq!(edges.len(), 12);
    assert!(cube.mark_seams(&edges, true).is_ok());
    assert_eq!(cube.islands(&[]).map(|i| i.len()), Ok(6), "every edge cut, one island per face");
    assert!(cube.mark_seams(&edges[..4], false).is_ok());
    assert_eq!(cube.seams().len(), 8);
    let tree = vertex_tree(&cube);
    assert_eq!(tree.len(), 7, "a tree through 8 vertices has 7 edges");
    let mut net = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    assert!(net.mark_seams(&tree, true).is_ok());
    assert_eq!(net.islands(&[]).map(|i| i.len()), Ok(1), "cut along a tree, still one piece");
}

#[test]
fn a_cube_cut_on_every_edge_unwraps_to_six_squares_with_no_stretch_and_one_density() {
    let mut cube = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    assert!(cube.mark_seams(&all_edges(&cube), true).is_ok());
    assert_eq!(cube.unwrap_uvs(&[]), Ok(6));
    let uv = measure(&cube);
    assert_eq!(uv.mapped_faces, 6);
    assert!(close(worst(&uv), 1.0, 1e-6), "stretch max {}", worst(&uv));
    assert!(close(ratio(&uv), 1.0, 1e-6), "texel ratio {}", ratio(&uv));
    assert_eq!(uv.mirrored_faces, 0);
    for (low, high) in boxes(&cube) {
        assert!(close(high[0] - low[0], 2.0, 1e-6) && close(high[1] - low[1], 2.0, 1e-6), "a face of side 2 stays side 2: {low:?} {high:?}");
    }
}

#[test]
fn a_cube_cut_along_a_tree_unfolds_as_one_net_with_no_stretch() {
    let mut cube = primitives::cuboid([1.0, 2.0, 3.0]).unwrap_or_default();
    let tree = vertex_tree(&cube);
    assert!(cube.mark_seams(&tree, true).is_ok());
    assert_eq!(cube.unwrap_uvs(&[]), Ok(1));
    let uv = measure(&cube);
    assert!(close(worst(&uv), 1.0, 1e-4), "stretch max {}", worst(&uv));
    assert!(close(ratio(&uv), 1.0, 1e-4), "texel ratio {}", ratio(&uv));
    assert_eq!(uv.mirrored_faces, 0);
    let area: f64 = cube.model.faces.keys().map(|f| polygon_area(&cube, *f)).sum();
    assert!(close(area, 2.0 * (2.0 + 3.0 + 6.0), 1e-4), "the net covers the surface area 22, got {area}");
}

fn polygon_area(mesh: &Mesh, face: u64) -> f64 {
    let uv = &mesh.model.uvs[&face];
    let points: Vec<[f64; 2]> = mesh.model.faces[&face].iter().map(|v| uv[v]).collect();
    let mut twice = 0.0;
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        twice += a[0] * b[1] - b[0] * a[1];
    }
    (twice * 0.5).abs()
}

#[test]
fn a_cylinder_cut_along_one_side_and_both_rims_unrolls_with_no_stretch() {
    let mut cylinder = primitives::cylinder(1.0, 2.0, 16).unwrap_or_default();
    let faces: Vec<(u64, Vec<u64>)> = cylinder.model.faces.iter().map(|(k, v)| (*k, v.clone())).collect();
    let mut seams: Vec<Edge> = Vec::new();
    for (id, corners) in &faces {
        let rim = corners.len() > 4;
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            if rim && *id > 0 {
                seams.push([a.min(b), a.max(b)]);
            }
        }
    }
    let first = &faces[0].1;
    seams.push([first[0].min(first[1]), first[0].max(first[1])]);
    assert!(cylinder.mark_seams(&seams, true).is_ok());
    assert_eq!(cylinder.islands(&[]).map(|i| i.len()), Ok(3), "side, top cap and bottom cap");
    assert_eq!(cylinder.unwrap_uvs(&[]), Ok(3));
    let uv = measure(&cylinder);
    assert!(close(worst(&uv), 1.0, 1e-4), "stretch max {}", worst(&uv));
    assert!(close(ratio(&uv), 1.0, 1e-4), "texel ratio {}", ratio(&uv));
    assert_eq!(uv.mirrored_faces, 0);
}

#[test]
fn a_sphere_cannot_be_flattened_without_stretch_and_the_check_says_how_much() {
    let mut sphere = primitives::uv_sphere(1.0, 16, 8).unwrap_or_default();
    let edges = all_edges(&sphere);
    // The meridian from pole to pole through +x: edges whose ends both lie in the plane z = 0 on the x >= 0 side.
    let on = |v: &u64| sphere.model.vertices[v][2].abs() < 1e-9 && sphere.model.vertices[v][0] > -1e-9;
    let tree: Vec<Edge> = edges.iter().copied().filter(|[a, b]| on(a) && on(b)).collect();
    assert_eq!(tree.len(), 8, "8 rings of edges from pole to pole");
    assert!(sphere.mark_seams(&tree, true).is_ok());
    assert_eq!(sphere.unwrap_uvs(&[]), Ok(1));
    let uv = measure(&sphere);
    assert_eq!(uv.mirrored_faces, 0, "{} mirrored", uv.mirrored_faces);
    // Measured: mean 1.54, p95 1.90, max 7.43 (at the poles), texel density ratio 9.6.
    assert!(close(uv.stretch_mean, 1.54, 0.05) && close(uv.stretch_p95, 1.90, 0.05), "mean {} p95 {}", uv.stretch_mean, uv.stretch_p95);
    assert!(worst(&uv) > 5.0 && worst(&uv) < 10.0, "the poles pull hardest: {}", worst(&uv));
    assert!(ratio(&uv) > 3.0, "a conformal map does not keep area, so the density ratio is over the plan's 3: {}", ratio(&uv));
}

#[test]
fn packing_fits_every_island_in_the_unit_square_apart_and_keeps_stretch_and_density() {
    let mut cube = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    assert!(cube.mark_seams(&all_edges(&cube), true).is_ok());
    assert_eq!(cube.unwrap_uvs(&[]), Ok(6));
    let before = measure(&cube);
    let packed = cube.pack_uvs(0.01).unwrap_or(Pack { islands: 0, scale: 0.0, used: 0.0 });
    assert_eq!(packed.islands, 6);
    let after = measure(&cube);
    assert!(close(ratio(&after), ratio(&before), 1e-9), "density ratio {} then {}", ratio(&before), ratio(&after));
    assert!(close(worst(&after), worst(&before), 1e-9), "stretch {} then {}", worst(&before), worst(&after));
    assert_eq!(after.out_of_range_faces, 0);
    let placed = boxes(&cube);
    for (low, high) in &placed {
        assert!(low[0] >= 0.01 - 1e-12 && low[1] >= 0.01 - 1e-12 && high[0] <= 0.99 + 1e-12 && high[1] <= 0.99 + 1e-12, "inside with the gap: {low:?} {high:?}");
        assert!(close(high[0] - low[0], 2.0 * packed.scale, 1e-9), "every island at the one scale");
    }
    for (i, a) in placed.iter().enumerate() {
        for b in &placed[i + 1..] {
            let apart = a.1[0] + 0.02 <= b.0[0] + 1e-12 || b.1[0] + 0.02 <= a.0[0] + 1e-12 || a.1[1] + 0.02 <= b.0[1] + 1e-12 || b.1[1] + 0.02 <= a.0[1] + 1e-12;
            assert!(apart, "islands overlap or touch within the gap: {a:?} {b:?}");
        }
    }
    assert!(packed.used > 0.3 && packed.used < 1.0, "six equal squares use {} of the square", packed.used);
    assert!(Mesh::new().pack_uvs(0.01).is_err_and(|e| e.contains("no face has UVs")));
    assert!(cube.pack_uvs(0.3).is_err_and(|e| e.contains("gap")));
}
