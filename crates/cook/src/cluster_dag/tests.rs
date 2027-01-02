use genos_load::{ClusterLimits, Primitive};
use genos_mesh::MeshTriangle;

use super::build_primitive_cluster_dag;

fn chamfered_box() -> Primitive {
    let mut prim = Primitive::default();
    let point = |corner: usize, axis: usize| {
        std::array::from_fn(|i| {
            let side = if corner & (1 << i) == 0 { -1.0 } else { 1.0 };
            if axis == i {
                side
            } else {
                0.98 * side
            }
        })
    };
    let mut face = |mut positions: [[f32; 3]; 3]| {
        let normal = MeshTriangle::flat(positions, 0, false).face_normal();
        if normal
            .iter()
            .zip(positions[0])
            .map(|(a, b)| a * b)
            .sum::<f32>()
            < 0.0
        {
            positions.swap(1, 2);
        }
        let normal = MeshTriangle::flat(positions, 0, false).face_normal();
        for p in positions {
            prim.indices
                .push(u32::try_from(prim.positions.len()).unwrap_or_default());
            prim.positions.push(p);
            prim.normals.push(normal);
            prim.texcoords.push([p[0] + normal[1], p[1] + normal[2]]);
        }
    };
    for i in 0..8 {
        face([point(i, 0), point(i, 1), point(i, 2)]);
    }
    for axis in 0..3 {
        let side_u = (axis + 1) % 3;
        let side_v = (axis + 2) % 3;
        for start in [0, 1 << axis] {
            let a = point(start, axis);
            let b = point(start | (1 << side_u), axis);
            let c = point(start | (1 << side_u) | (1 << side_v), axis);
            let d = point(start | (1 << side_v), axis);
            face([a, b, c]);
            face([c, d, a]);
        }
        for i in (0..8).filter(|i| i & (1 << axis) == 0) {
            let j = i | (1 << axis);
            face([point(i, side_u), point(i, side_v), point(j, side_v)]);
            face([point(j, side_v), point(j, side_u), point(i, side_u)]);
        }
    }
    prim
}

#[test]
fn subpixel_bevels_reduce_without_blending_across_face_seams() {
    let prim = chamfered_box();
    let dag = build_primitive_cluster_dag(&prim, ClusterLimits::LIMITS_64_64);
    let near = dag.select_cut([0., 0., 4.], 1., 1000., 1.);
    let far = dag.select_cut([0., 0., 50.], 1., 1000., 1.);
    assert!(near.len() > far.len());
    assert!(near
        .iter()
        .all(|&i| dag.clusters[usize::try_from(i).unwrap_or_default()].is_leaf));
    let root = &dag.root_page;
    assert!(root.indices.len() < prim.indices.len());
    let error = dag
        .clusters
        .iter()
        .map(|c| c.self_error)
        .fold(0.0_f32, f32::max);
    assert!(error > 0.0 && error < 0.04);
    for (i, &q) in root.positions_q.iter().enumerate() {
        let point = root.dequantize(q);
        assert!(dag.stream_pages.iter().any(|page| {
            page.positions_q.iter().enumerate().any(|(j, &source)| {
                super::dist_sq(point, page.dequantize(source)).sqrt() <= error
                    && page.normals[j].map(f32::to_bits) == root.normals[i].map(f32::to_bits)
                    && page.uvs[j].map(f32::to_bits) == root.uvs[i].map(f32::to_bits)
            })
        }));
    }
    for axis in 0..3 {
        for side in [-1.0_f32, 1.0] {
            assert!(root.normals.iter().any(|n| (n[axis] - side).abs() < 0.0001));
        }
    }
    for p in prim.positions {
        assert!(root
            .positions_q
            .iter()
            .any(|&q| super::dist_sq(p, root.dequantize(q)).sqrt() <= error));
    }
}

#[test]
fn skinning_keeps_bevel_vertices() {
    let mut prim = chamfered_box();
    prim.joints = vec![[0; 4]; prim.positions.len()];
    prim.weights = vec![[1., 0., 0., 0.]; prim.positions.len()];
    let dag = build_primitive_cluster_dag(&prim, ClusterLimits::LIMITS_64_64);
    assert_eq!(dag.root_page.indices.len(), prim.indices.len());
}

#[test]
fn open_bevel_edges_keep_their_positions() {
    let mut prim = chamfered_box();
    prim.indices.drain(..8 * 3);
    let dag = build_primitive_cluster_dag(&prim, ClusterLimits::LIMITS_64_64);
    let root = &dag.root_page;
    for p in prim.positions {
        assert!(root
            .positions_q
            .iter()
            .any(|&q| { super::dist_sq(p, root.dequantize(q)).sqrt() <= dag.quant_step }));
    }
}

#[test]
fn one_cluster_caps_retain_the_perimeter_and_non_linear_uvs() {
    let mut caps = Primitive::default();
    for panel in 0_u16..4 {
        let x = f32::from(panel) * 3.;
        let base = u32::from(panel) * 5;
        for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0.5, 0.5]] {
            caps.positions.push([x + u, v, 0.]);
            caps.normals.push([0., 0., 1.]);
            caps.texcoords.push([u, v]);
        }
        for edge in 0..4 {
            caps.indices
                .extend([base + 4, base + edge, base + (edge + 1) % 4]);
        }
    }
    let reduced = build_primitive_cluster_dag(&caps, ClusterLimits::default());
    assert_eq!(reduced.root_page.indices.len(), 4 * 2 * 3);
    assert_eq!(
        reduced
            .stream_pages
            .iter()
            .map(|page| page.indices.len())
            .sum::<usize>(),
        caps.indices.len()
    );
    for (i, &p) in caps
        .positions
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 5 != 4)
    {
        let root = &reduced.root_page;
        assert!(root.positions_q.iter().enumerate().any(|(j, &q)| {
            super::dist_sq(root.dequantize(q), p).sqrt() <= reduced.quant_step
                && root.uvs[j].map(f32::to_bits) == caps.texcoords[i].map(f32::to_bits)
        }));
    }
    for uv in caps.texcoords.iter_mut().skip(4).step_by(5) {
        *uv = [0., 0.];
    }
    let textured = build_primitive_cluster_dag(&caps, ClusterLimits::default());
    assert_eq!(textured.root_page.indices.len(), caps.indices.len());
}
