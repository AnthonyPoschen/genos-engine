//! Catmull-Clark subdivision, checked by what it must keep (a closed, outward surface, the
//! face and vertex counts) and by values worked out on paper.

use genos_meshcheck::model::Influence;
use genos_meshcheck::topology::check;
use genos_meshkernel::surface::Projection;
use genos_meshkernel::{primitives, Mesh};

type Crease = ([u64; 2], f64);

fn clean(mesh: &Mesh) {
    let found = check(&mesh.model);
    assert!(found.failures().is_empty(), "{:?}", found.failures());
}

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

fn all_edges(mesh: &Mesh) -> Vec<[u64; 2]> {
    let mut seen = std::collections::BTreeSet::new();
    for corners in mesh.model.faces.values() {
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            seen.insert([a.min(b), a.max(b)]);
        }
    }
    seen.into_iter().collect()
}

fn cube() -> Mesh {
    primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default()
}

fn creased(levels: usize, sharpness: f64, edges: &[[u64; 2]]) -> Mesh {
    let mut mesh = cube();
    let list: Vec<([u64; 2], f64)> = edges.iter().map(|e| (*e, sharpness)).collect();
    assert!(mesh.subdivide(levels, &list).is_ok());
    mesh
}

#[test]
fn one_level_of_a_cube_has_the_counts_and_corner_positions_worked_on_paper() {
    let mut mesh = cube();
    let change = mesh.subdivide(1, &[]).unwrap_or_default();
    clean(&mesh);
    // 8 old vertices, 12 edge points and 6 face points; 6 faces of 4 corners become 24 quads.
    assert_eq!(
        (mesh.model.vertices.len(), mesh.model.faces.len()),
        (26, 24)
    );
    assert_eq!(
        (
            change.added_vertices.len(),
            change.removed_faces.len(),
            change.added_faces.len()
        ),
        (18, 6, 24)
    );
    // Euler characteristic of a sphere: V - E + F = 2, with E = 4F / 2.
    assert_eq!(26 - 48 + 24, 2);
    // A cube corner (1,1,1) goes to (F + 2R) / 3 = 5/9 on each axis.
    let corners = mesh.model.vertices.iter().filter(|(id, _)| **id <= 8);
    for (id, p) in corners {
        assert!(
            p.iter().all(|c| (c.abs() - 5.0 / 9.0).abs() < 1e-12),
            "vertex {id} at {p:?}"
        );
    }
}

#[test]
fn volume_falls_with_each_level_and_the_steps_shrink() {
    let mut mesh = cube();
    let mut volumes = vec![volume(&mesh)];
    for _ in 0..4 {
        mesh.subdivide(1, &[]).ok();
        clean(&mesh);
        volumes.push(volume(&mesh));
    }
    assert!(
        volumes.windows(2).all(|pair| pair[1] < pair[0]),
        "{volumes:?}"
    );
    let steps: Vec<f64> = volumes.windows(2).map(|pair| pair[0] - pair[1]).collect();
    assert!(
        steps.windows(2).all(|pair| pair[1] < pair[0] * 0.6),
        "{steps:?}"
    );
    // Four levels in one call make the same mesh as four calls of one.
    let mut once = cube();
    once.subdivide(4, &[]).ok();
    assert!((volume(&once) - volumes[4]).abs() < 1e-12);
    assert_eq!(once.model.faces.len(), 6 * 4_usize.pow(4));
}

#[test]
fn a_cube_creased_on_every_edge_stays_a_cube() {
    let edges = all_edges(&cube());
    for levels in 1..=3 {
        let mesh = creased(levels, 10.0, &edges);
        clean(&mesh);
        assert_eq!(
            mesh.model.faces.len(),
            6 * 4_usize.pow(u32::try_from(levels).unwrap_or(0))
        );
        assert!(
            (volume(&mesh) - 8.0).abs() < 1e-9,
            "level {levels}: {}",
            volume(&mesh)
        );
        assert!(mesh
            .model
            .vertices
            .values()
            .all(|p| p.iter().all(|c| c.abs() <= 1.0 + 1e-12)));
    }
}

#[test]
fn more_sharpness_keeps_more_volume_and_a_crease_wears_off_one_level_at_a_time() {
    let edges = all_edges(&cube());
    let volumes: Vec<f64> = [0.0, 0.5, 1.0, 2.0, 3.0, 10.0]
        .iter()
        .map(|&s| volume(&creased(3, s, &edges)))
        .collect();
    // Strictly more up to the sharpness that lasts all three levels, which is a cube from then on.
    assert!(
        volumes[..5].windows(2).all(|pair| pair[0] < pair[1]),
        "{volumes:?}"
    );
    assert!(
        (volumes[4] - 8.0).abs() < 1e-9 && (volumes[5] - 8.0).abs() < 1e-9,
        "{volumes:?}"
    );
    // Sharpness 1 is sharp for the first level only: after one level it equals the sharp cube; after two it does not.
    assert!((volume(&creased(1, 1.0, &edges)) - 8.0).abs() < 1e-9);
    assert!(volume(&creased(2, 1.0, &edges)) < 8.0 - 1e-3);
    // Sharpness 2 is sharp for two levels.
    assert!((volume(&creased(2, 2.0, &edges)) - 8.0).abs() < 1e-9);
    assert!(volume(&creased(3, 2.0, &edges)) < 8.0 - 1e-4);
}

#[test]
fn creasing_the_top_rim_keeps_the_top_flat() {
    let top = |mesh: &Mesh| {
        mesh.model
            .vertices
            .values()
            .filter(|p| (p[1] - 1.0).abs() < 1e-12)
            .count()
    };
    let rim: Vec<[u64; 2]> = all_edges(&cube())
        .into_iter()
        .filter(|[a, b]| {
            let m = cube();
            m.model.vertices.get(a).is_some_and(|p| p[1] > 0.0)
                && m.model.vertices.get(b).is_some_and(|p| p[1] > 0.0)
        })
        .collect();
    assert_eq!(rim.len(), 4);
    // The top face is a 3 by 3 grid of points after one level when its rim is creased; only its face point is at the top when it is not.
    assert_eq!(top(&creased(1, 10.0, &rim)), 9);
    assert_eq!(top(&creased(1, 0.0, &rim)), 1);
    assert_eq!(top(&creased(2, 10.0, &rim)), 25);
}

#[test]
fn an_open_grid_keeps_its_outline_and_its_uvs_stay_planar() {
    let mut grid = primitives::grid(2.0, 2.0, 2, 2).unwrap_or_default();
    assert!(grid.project_uvs(&[], Projection::Planar(1), 1.0).is_ok());
    let area = |mesh: &Mesh| -> f64 { mesh.model.faces.values().map(|c| quad_area(mesh, c)).sum() };
    let before = area(&grid);
    let corners_before: Vec<[f64; 3]> = grid.model.vertices.values().copied().collect();
    assert!(grid.subdivide(2, &[]).is_ok());
    let found = check(&grid.model);
    assert_eq!(
        (
            found.non_manifold_edges.len(),
            found.inconsistent_winding.len(),
            found.degenerate_faces.len()
        ),
        (0, 0, 0)
    );
    assert_eq!(found.boundary_loops, 1);
    assert_eq!(grid.model.faces.len(), 4 * 16);
    // A flat regular grid with boundary and corner rules does not move: same area, same corner points, still flat.
    assert!((area(&grid) - before).abs() < 1e-9);
    for p in &corners_before {
        assert!(
            grid.model
                .vertices
                .values()
                .any(|q| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-12)),
            "{p:?} moved"
        );
    }
    assert!(grid.model.vertices.values().all(|p| p[1].abs() < 1e-12));
    // Every corner's UV is the planar projection of its position, so the UVs went with the surface.
    let mut checked = 0;
    for (face, uvs) in &grid.model.uvs {
        for (vertex, uv) in uvs {
            let p = grid.model.vertices.get(vertex).copied().unwrap_or_default();
            let again = grid.model.uvs.values().find_map(|m| m.get(vertex));
            assert!(
                (uv[0] - p[0]).abs() < 1e-9 && (uv[1] - p[2]).abs() < 1e-9,
                "face {face}: {uv:?} against {p:?}"
            );
            assert!(again.is_some());
            checked += 1;
        }
    }
    assert_eq!(checked, 4 * 16 * 4);
}

fn quad_area(mesh: &Mesh, corners: &[u64]) -> f64 {
    let p: Vec<[f64; 3]> = corners
        .iter()
        .filter_map(|c| mesh.model.vertices.get(c).copied())
        .collect();
    (1..p.len() - 1)
        .map(|k| {
            let (u, v) = (
                [p[k][0] - p[0][0], p[k][1] - p[0][1], p[k][2] - p[0][2]],
                [
                    p[k + 1][0] - p[0][0],
                    p[k + 1][1] - p[0][1],
                    p[k + 1][2] - p[0][2],
                ],
            );
            let c = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() * 0.5
        })
        .sum()
}

#[test]
fn skin_seams_and_objects_follow_the_new_vertices() {
    let mut mesh = cube();
    mesh.add_bone("a", None, [0.0; 3], None).ok();
    mesh.add_bone("b", None, [0.0, 1.0, 0.0], None).ok();
    let low: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[1] < 0.0)
        .map(|(id, _)| *id)
        .collect();
    let high: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[1] > 0.0)
        .map(|(id, _)| *id)
        .collect();
    mesh.set_weights(&low, &[("a".into(), 1.0)]).ok();
    mesh.set_weights(&high, &[("b".into(), 1.0)]).ok();
    let seam = all_edges(&mesh)[0];
    mesh.mark_seams(&[seam], true).ok();
    assert!(mesh.subdivide(1, &[]).is_ok());
    // Every vertex still sums to one, none has more than four influences, and a point between the halves is shared.
    let mut mixed = 0;
    for weights in mesh.model.weights.values() {
        let sum: f64 = weights.iter().map(|i: &Influence| i.weight).sum();
        assert!(
            (sum - 1.0).abs() < 1e-12 && weights.len() <= 4,
            "{weights:?}"
        );
        mixed += usize::from(weights.len() == 2);
    }
    assert!(mixed > 0, "some new vertex sits between the two bones");
    assert_eq!(mesh.model.weights.len(), mesh.model.vertices.len());
    // The seam is now two edges, end to end through the edge point.
    assert_eq!(mesh.seams().len(), 2);
}

#[test]
fn bad_requests_are_refused_and_the_mesh_does_not_move() {
    let mut mesh = cube();
    let before = mesh.clone();
    let edge = all_edges(&mesh)[0];
    let cases: Vec<(usize, Vec<Crease>, &str)> = vec![
        (0, Vec::new(), "levels"),
        (5, Vec::new(), "levels"),
        (1, vec![([1, 99], 1.0)], "not in the mesh"),
        (1, vec![(edge, -1.0)], "sharpness"),
        (1, vec![(edge, f64::NAN)], "sharpness"),
        (1, vec![(edge, f64::INFINITY)], "sharpness"),
    ];
    for (levels, creases, why) in cases {
        let err = mesh.subdivide(levels, &creases).err().unwrap_or_default();
        assert!(err.contains(why), "{err} should say {why}");
        assert_eq!(mesh, before);
    }
    assert!(Mesh::new()
        .subdivide(1, &[])
        .is_err_and(|e| e.contains("no faces")));
    // Too many faces: a 30 by 30 grid is 900 quads; 4 levels is 230,400, 5 is out of range, so use a bigger grid.
    let mut big = primitives::grid(1.0, 1.0, 100, 100).unwrap_or_default();
    assert!(big.subdivide(3, &[]).is_err_and(|e| e.contains("400000")));
}
