//! A species owns the branch geometry. Every placement instances its branches
//! with the tree's transform, material and wind. Keep these relative until the
//! pool allocates the tree, so eviction never leaves stale child offsets.
use super::{GpuClusterRecord, PoolSlice};

const BRANCH_CLUSTERS: usize = 16;

pub(super) fn partition(clusters: &mut [GpuClusterRecord]) -> Box<[PoolSlice]> {
    // The first word is an exact format tag shared with cluster_cull.comp.
    let compact = |c: &GpuClusterRecord| c.cone_axis_cutoff[0].to_bits() == 2.0_f32.to_bits();
    if clusters.len() < BRANCH_CLUSTERS || !clusters.iter().all(compact) {
        return Box::default();
    }
    let mut branches = Vec::new();
    split(clusters, 0, &mut branches);
    branches.into_boxed_slice()
}

fn split(clusters: &mut [GpuClusterRecord], first: u32, branches: &mut Vec<PoolSlice>) {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for cluster in &*clusters {
        let p = cluster.bounds_center_radius;
        for axis in 0..3 {
            lo[axis] = lo[axis].min(p[axis]);
            hi[axis] = hi[axis].max(p[axis]);
        }
    }
    if clusters.len() > BRANCH_CLUSTERS {
        let width = |i: usize| hi[i] - lo[i];
        let axis = (0..3)
            .max_by(|&a, &b| width(a).total_cmp(&width(b)))
            .unwrap_or(0);
        let count = clusters.len() / 2;
        clusters.select_nth_unstable_by(count, |a, b| {
            a.bounds_center_radius[axis]
                .total_cmp(&b.bounds_center_radius[axis])
                .then_with(|| a.index_offset.cmp(&b.index_offset))
        });
        let (left, right) = clusters.split_at_mut(count);
        split(left, first, branches);
        split(right, first + u32::try_from(count).unwrap_or(0), branches);
        return;
    }

    let [x, y, z] = std::array::from_fn(|i| f32::midpoint(lo[i], hi[i]));
    let mut radius = 0_f32;
    for cluster in &*clusters {
        let [cx, cy, cz, extent] = cluster.bounds_center_radius;
        let offset = genos_math::Vec3::new(cx - x, cy - y, cz - z);
        radius = radius.max(offset.length() + extent);
    }
    let count = u8::try_from(clusters.len()).unwrap_or(0);
    for (offset, cluster) in clusters.iter_mut().enumerate() {
        cluster.parent_bounds_center_radius = [x, y, z, radius.next_up()];
        // The disabled two-sided cone already identifies the compact plant
        // stream. Its third word locates the shared branch within this tree.
        let offset = u8::try_from(offset).unwrap_or(0);
        cluster.cone_axis_cutoff[2] = f32::from(u16::from_le_bytes([offset, count]));
    }
    branches.push(PoolSlice {
        cluster_base: first,
        cluster_count: u32::try_from(clusters.len()).unwrap_or(0),
    });
}

#[test]
fn instanced_branches_keep_every_cluster_under_its_own_root_and_bound() {
    use super::candidates::Candidates;
    use crate::foliage::nanite_foliage::build_foliage_clusters;

    let mut vertices = Vec::new();
    for i in 0..1800_u16 {
        let x = f32::from(i % 60);
        let z = f32::from(i / 60);
        vertices.extend([[x, 0., z], [x + 0.1, 0., z], [x, 1., z]]);
    }
    let mut mesh = build_foliage_clusters(&vertices, &[], &[], 0).with_visibility();
    let n = mesh.clusters.len();
    let mut expected = mesh
        .clusters
        .iter()
        .map(|c| c.index_offset)
        .collect::<Vec<_>>();
    let branches = partition(&mut mesh.clusters);
    assert!(branches.len() > 1);
    let mut candidates = Candidates::default();
    candidates.reserve(n * 15, branches.len(), 0);
    for &branch in &branches {
        candidates.append(5, 15, branch);
    }
    let mut actual = vec![Vec::new(); 15];
    for i in 0..candidates.len() {
        let [root, child] = candidates.decoded(i);
        let cluster = &mesh.clusters[usize::try_from(child).unwrap()];
        actual[usize::try_from(root - 5).unwrap()].push(cluster.index_offset);
        let [a, b, c, r] = cluster.bounds_center_radius;
        let [x, y, z, limit] = cluster.parent_bounds_center_radius;
        assert!(genos_math::Vec3::new(a - x, b - y, c - z).length() + r <= limit);
    }
    expected.sort_unstable();
    for mut tree in actual {
        tree.sort_unstable();
        assert_eq!(tree, expected);
    }
}
