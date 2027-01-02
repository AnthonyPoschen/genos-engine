#![expect(clippy::unwrap_used, reason = "tests abort on fixture failure")]

use genos_cook::build_primitive_cluster_dag;
use genos_load::{ClusterDag, Primitive, LIMITS_64_64};
use std::collections::{BTreeMap, BTreeSet};

const WIDTH: u16 = 12;
const LENGTH: u16 = 128;

fn strip() -> Primitive {
    let mut mesh = Primitive::default();
    let stride = u32::from(WIDTH + 1);
    for z in 0..=LENGTH {
        for x in 0..=WIDTH {
            let a = u32::from(z) * stride + u32::from(x);
            if x < WIDTH && z < LENGTH {
                let b = a + stride;
                mesh.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
            }
            let (x, z) = (f32::from(x), f32::from(z));
            let y = 0.16 * (0.5 * x).sin() * (0.35 * z).cos();
            mesh.positions.push([x, y, z]);
            mesh.normals.push([0.0, 1.0, 0.0]);
            mesh.texcoords
                .push([x / f32::from(WIDTH), z / f32::from(LENGTH)]);
        }
    }
    mesh
}

type VertexBits = [u32; 3];
type Edge = (VertexBits, VertexBits);

fn directed_edges(dag: &ClusterDag, cut: &[u32], eye: [f32; 3]) -> BTreeMap<Edge, u16> {
    let mut edges = BTreeMap::new();
    let mut twice_area = 0.0;
    for &id in cut {
        let cluster = dag.clusters.iter().find(|c| c.id == id).unwrap();
        let page = dag.page(cluster.page_id).unwrap().decoded().unwrap();
        let first = usize::try_from(cluster.triangle_offset).unwrap() * 3;
        let count = usize::from(cluster.triangle_count) * 3;
        let base = usize::try_from(cluster.vertex_offset).unwrap();
        for tri in page.indices[first..first + count].as_chunks::<3>().0 {
            let positions = tri.map(|i| {
                let pos = page.positions_q[base + usize::try_from(i).unwrap()];
                page.dequantize(pos)
            });
            let [[ax, _, az], [bx, _, bz], [cx, _, cz]] = positions;
            let twice_triangle_area = (bz - az) * (cx - ax) - (bx - ax) * (cz - az);
            assert!(
                twice_triangle_area > 0.0,
                "folded triangle {positions:?} at {eye:?}"
            );
            twice_area += twice_triangle_area;
            let [a, b, c] = positions.map(|p| p.map(f32::to_bits));
            for edge in [(a, b), (b, c), (c, a)] {
                assert_eq!(
                    edges.insert(edge, cluster.mip_level),
                    None,
                    "duplicate edge in {positions:?} at {eye:?}"
                );
            }
        }
    }
    assert_eq!(
        twice_area,
        2.0 * f32::from(WIDTH * LENGTH),
        "strip coverage at {eye:?}"
    );
    edges
}

fn mixed_edges(edges: &BTreeMap<Edge, u16>, eye: [f32; 3]) -> Vec<Edge> {
    let mut near = BTreeSet::new();
    let mut far = BTreeSet::new();
    let mut seams = Vec::new();
    for (&(a, b), &mip) in edges {
        if a[2] == 0 && b[2] == 0 {
            near.insert(mip);
        } else if a[2] == f32::from(LENGTH).to_bits() && b[2] == a[2] {
            far.insert(mip);
        } else if a[0] != b[0] || (a[0] != 0 && a[0] != f32::from(WIDTH).to_bits()) {
            let opposite = edges.get(&(b, a));
            assert!(
                opposite.is_some(),
                "open edge {:?} -> {:?} at {eye:?} mip {mip}",
                a.map(f32::from_bits),
                b.map(f32::from_bits)
            );
            if a < b && opposite != Some(&mip) {
                seams.push((a, b));
            }
        }
    }
    assert!(
        near.last().unwrap() < far.first().unwrap(),
        "near {near:?}, far {far:?} at {eye:?}"
    );
    assert_ne!(seams.len(), 0, "no adjacent mixed levels at {eye:?}");
    seams
}

#[test]
fn mixed_distance_cut_stays_watertight_as_the_camera_moves() {
    let dag = build_primitive_cluster_dag(&strip(), LIMITS_64_64);
    let projection = 1376.0 / (2.0 * (std::f32::consts::FRAC_PI_3 * 0.5).tan());
    let mut previous = None;
    let mut seam_positions = BTreeSet::new();
    for step in 0_u16..=96 {
        let eye = [3.0, 1.7, -2.0 - 0.25 * f32::from(step)];
        let cut = dag.select_cut(eye, 1.0, projection, 1.0);
        if previous.as_ref() != Some(&cut) {
            let edges = directed_edges(&dag, &cut, eye);
            seam_positions.insert(mixed_edges(&edges, eye));
            previous = Some(cut);
        }
    }
    assert!(
        seam_positions.len() > 1,
        "camera movement must shift a mixed-level boundary"
    );
}
