//! A species owns the branch geometry. Every placement instances its branches
//! with the tree's transform, material and wind. Keep these relative until the
//! pool allocates the tree, so eviction never leaves stale child offsets.
use super::{
    CachedFoliageMeta, GpuClusterRecord, NaniteFrameUpload, PlantWork, PoolSlice,
    candidates::Candidates,
};

const BRANCH_CLUSTERS: usize = 16;

// A cluster record occupies far more than two bytes. Its index in a
// Vulkan storage buffer cannot use bit 31. Strip it before a pool lookup.
const BRANCH: u32 = 1 << 31;

impl PoolSlice {
    fn branch_token(self) -> Self {
        debug_assert!(self.cluster_base < BRANCH);
        Self {
            cluster_base: self.cluster_base | BRANCH,
            cluster_count: 1,
        }
    }
}

impl CachedFoliageMeta {
    fn group_branches(&self, placements: usize) -> bool {
        // Avoid a run per branch for sparse species.
        placements >= 8 && !self.branches.is_empty()
    }

    pub(super) fn count_candidates(&self, copies: usize, work: &mut PlantWork) -> usize {
        let leaves = copies * usize::try_from(self.tri_slice.cluster_count).unwrap_or(0);
        if self.group_branches(copies) {
            let parents = copies * self.branches.len();
            work.branches += parents;
            work.candidates += parents;
            work.folded += leaves - parents;
            self.branches.len()
        } else {
            work.candidates += leaves;
            1
        }
    }

    pub(super) fn append_candidates(&self, out: &mut Candidates, first: u32, copies: usize) {
        if self.group_branches(copies) {
            for &branch in &self.branches {
                out.append(first, copies, branch.branch_token());
            }
        } else {
            out.append(first, copies, self.tri_slice);
        }
    }
}

impl NaniteFrameUpload {
    // The dispatch counts parents. Every output queue must still fit all
    // children, including the first frame after an occluder disappears.
    pub(crate) fn expanded_candidates(&self) -> u32 {
        u32::try_from(self.candidates.len() + self.plant_work.folded).unwrap_or(u32::MAX)
    }
}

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
    let copies = 256;
    candidates.reserve(branches.len() * copies, branches.len(), 0);
    for &branch in &branches {
        candidates.append(5, copies, branch.branch_token());
    }
    assert!(candidates.len() < n * copies);
    let mut actual = vec![Vec::new(); copies];
    for i in 0..candidates.len() {
        let [root, token] = candidates.decoded(i);
        assert_ne!(token & BRANCH, 0);
        let start = usize::try_from(token & !BRANCH).unwrap();
        let parent = mesh.clusters[start];
        let span = parent.cone_axis_cutoff[2] as usize;
        assert_eq!(span & 255, 0);
        let [x, y, z, limit] = parent.parent_bounds_center_radius;
        for cluster in &mesh.clusters[start..start + (span >> 8)] {
            actual[usize::try_from(root - 5).unwrap()].push(cluster.index_offset);
            let [a, b, c, r] = cluster.bounds_center_radius;
            assert!(genos_math::Vec3::new(a - x, b - y, c - z).length() + r <= limit);
        }
    }
    expected.sort_unstable();
    for mut tree in actual {
        tree.sort_unstable();
        assert_eq!(tree, expected);
    }
}
