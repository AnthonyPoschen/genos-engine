//! Phase 3: GPU Cluster DAG traversal, Visibility Buffer, and 1x1 compute shade binning.
//!
//! Embeds the five Phase 3 SPIR-V shader modules (`cluster_cull.comp`, `vis_hw.vert`,
//! `vis_hw.frag`, `vis_classify.comp`, `vis_shade.comp`), defines the GPU buffer
//! layouts (`GpuClusterRecord`, `GpuPageRequest`), provides the 64-bit reversed-Z
//! [`VisBuffer`], a deterministic CPU reference implementation
//! ([`render_vis_cpu_reference`]), and [`ClusterSizeBenchmark`] for comparing
//! `64v/64t`, `64v/128t`, and `128v/128t` cluster limits.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem::size_of;

use genos_load::{BackfaceCone, BoundingSphere, ClusterDag, ClusterHeader, ClusterPage};
use genos_math::floor_i32;

use crate::gpu_scene::{sphere_in_frustum, HiZPyramid};
use crate::reversed_z::depth_at_distance;

/// Compiled SPIR-V bytecode for `shaders/cluster_cull.comp`.
pub static CLUSTER_CULL_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/cluster_cull.comp.spv"));
/// Compiled SPIR-V bytecode for `shaders/vis_hw.vert`.
pub static VIS_HW_VERT_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/vis_hw.vert.spv"));
/// Compiled SPIR-V bytecode for `shaders/vis_hw.frag`.
pub static VIS_HW_FRAG_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/vis_hw.frag.spv"));
/// Compiled SPIR-V bytecode for `shaders/vis_classify.comp`.
pub static VIS_CLASSIFY_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/vis_classify.comp.spv"));
/// Compiled SPIR-V bytecode for `shaders/vis_shade.comp`.
pub static VIS_SHADE_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/vis_shade.comp.spv"));

/// Sentinel visibility ID for an empty pixel in a 32-bit `R32_UINT` visibility target.
pub const VIS_EMPTY: u32 = u32::MAX;

/// Sentinel ID for absent parent/child references in GPU records.
pub const INVALID_GPU_ID: u32 = u32::MAX;

/// Debug visualization modes for the Visibility Buffer pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VisViewMode {
    Lit,
    Cluster,
    DagLevel,
    Overdraw,
    HiZ,
    VisBins,
}

impl VisViewMode {
    /// Human-readable CLI/HUD label for this view mode.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lit => "lit",
            Self::Cluster => "cluster",
            Self::DagLevel => "dag_level",
            Self::Overdraw => "overdraw",
            Self::HiZ => "hiz",
            Self::VisBins => "vis_bins",
        }
    }
}

/// 96-byte std430 cluster descriptor matching `cluster_cull.comp`, `vis_classify.comp`,
/// and `vis_shade.comp`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuClusterRecord {
    pub bounds_center_radius: [f32; 4],
    pub parent_bounds_center_radius: [f32; 4],
    pub cone_apex_self_error: [f32; 4],
    pub cone_axis_cutoff: [f32; 4],
    pub parent_error: f32,
    pub page_id: u32,
    pub child_page_id: u32,
    pub material_id: u32,
    pub vertex_offset: u32,
    pub index_offset: u32,
    pub triangle_count: u32,
    pub asset_and_mip: u32,
}

const _: () = assert!(size_of::<GpuClusterRecord>() == 96);

impl GpuClusterRecord {
    /// Pack a [`ClusterHeader`] into its GPU std430 representation.
    #[must_use]
    pub fn from_header(header: &ClusterHeader, asset_id: u16, child_page_id: u32) -> Self {
        let parent_error = if header.parent_error.is_finite() {
            header.parent_error
        } else {
            1.0e32
        };
        Self {
            bounds_center_radius: [
                header.bounds.center[0],
                header.bounds.center[1],
                header.bounds.center[2],
                header.bounds.radius,
            ],
            parent_bounds_center_radius: [
                header.parent_bounds.center[0],
                header.parent_bounds.center[1],
                header.parent_bounds.center[2],
                header.parent_bounds.radius,
            ],
            cone_apex_self_error: [
                header.cone.apex[0],
                header.cone.apex[1],
                header.cone.apex[2],
                header.self_error,
            ],
            cone_axis_cutoff: [
                header.cone.axis[0],
                header.cone.axis[1],
                header.cone.axis[2],
                header.cone.cutoff,
            ],
            parent_error,
            page_id: header.page_id,
            child_page_id,
            material_id: header.material_index,
            vertex_offset: header.vertex_offset,
            index_offset: header.triangle_offset.saturating_mul(3),
            triangle_count: u32::from(header.triangle_count),
            asset_and_mip: (u32::from(asset_id) << 16) | u32::from(header.mip_level),
        }
    }
}

/// 16-byte deduplicated streaming page request emitted by `cluster_cull.comp`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuPageRequest {
    pub asset_id: u32,
    pub page_id: u32,
    pub priority: f32,
    pub flags: u32,
}

const _: () = assert!(size_of::<GpuPageRequest>() == 16);

/// Split of visible clusters into hardware-raster and software-raster queues.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RasterQueueSplit {
    pub hw_clusters: Vec<u32>,
    pub sw_clusters: Vec<u32>,
}

/// Pack reversed-Z depth and `(cluster_slot, tri_id)` into a 64-bit Visibility Buffer word.
#[must_use]
pub fn pack_vis(depth: f32, cluster_slot: u32, tri_id: u32) -> u64 {
    let vis_id = (cluster_slot << 8) | (tri_id & 0xFF);
    (u64::from(depth.to_bits()) << 32) | u64::from(vis_id)
}

/// Unpack a 64-bit Visibility Buffer word into `(depth, cluster_slot, tri_id)`.
/// Returns `None` for an empty (`0`) background pixel.
#[must_use]
pub fn unpack_vis(packed: u64) -> Option<(f32, u32, u32)> {
    if packed == 0 {
        return None;
    }
    let depth_bits = u32::try_from(packed >> 32).unwrap_or(0);
    let vis_id = u32::try_from(packed & 0xFFFF_FFFF).unwrap_or(0);
    let depth = f32::from_bits(depth_bits);
    Some((depth, vis_id >> 8, vis_id & 0xFF))
}

/// 64-bit reversed-Z Visibility Buffer storing `(depth_bits << 32) | vis_id`.
#[derive(Clone, Debug)]
pub struct VisBuffer {
    width: u32,
    height: u32,
    pixels: Vec<u64>,
    overdraw: Vec<u32>,
}

impl VisBuffer {
    /// Allocate a cleared Visibility Buffer (`0` = background at reversed-Z infinity).
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        let len = usize::try_from(width)
            .unwrap_or(0)
            .saturating_mul(usize::try_from(height).unwrap_or(0));
        Self {
            width,
            height,
            pixels: vec![0; len],
            overdraw: vec![0; len],
        }
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Clear all visibility and overdraw entries to zero.
    pub fn clear(&mut self) {
        self.pixels.fill(0);
        self.overdraw.fill(0);
    }

    /// Reversed-Z atomic-max-equivalent depth test and write.
    ///
    /// Positive `f32` values preserve ordering as `u32` bit patterns, so `u64` max
    /// resolves the closest fragment (largest reversed-Z depth) in one comparison.
    pub fn write_atomic_max(
        &mut self,
        x: u32,
        y: u32,
        depth: f32,
        cluster_slot: u32,
        tri_id: u32,
    ) -> bool {
        if x >= self.width || y >= self.height || !depth.is_finite() || depth <= 0.0 || depth > 1.0
        {
            return false;
        }
        let idx = self.pixel_index(x, y);
        if let Some(ov) = self.overdraw.get_mut(idx) {
            *ov = ov.saturating_add(1);
        }
        let candidate = pack_vis(depth, cluster_slot, tri_id);
        if let Some(slot) = self.pixels.get_mut(idx) {
            if candidate > *slot {
                *slot = candidate;
                return true;
            }
        }
        false
    }

    #[must_use]
    pub fn get(&self, x: u32, y: u32) -> u64 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        self.pixels.get(self.pixel_index(x, y)).copied().unwrap_or(0)
    }

    #[must_use]
    pub fn decode(&self, x: u32, y: u32) -> Option<(f32, u32, u32)> {
        unpack_vis(self.get(x, y))
    }

    #[must_use]
    pub fn overdraw_at(&self, x: u32, y: u32) -> u32 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        self.overdraw
            .get(self.pixel_index(x, y))
            .copied()
            .unwrap_or(0)
    }

    #[must_use]
    pub fn visible_pixel_count(&self) -> usize {
        self.pixels.iter().filter(|&&v| v != 0).count()
    }

    fn pixel_index(&self, x: u32, y: u32) -> usize {
        let w = usize::try_from(self.width).unwrap_or(0);
        let ux = usize::try_from(x).unwrap_or(0);
        let uy = usize::try_from(y).unwrap_or(0);
        uy.saturating_mul(w).saturating_add(ux)
    }
}

/// Camera and LOD parameters for [`render_vis_cpu_reference`].
#[derive(Clone, Copy, Debug)]
pub struct VisCamera {
    pub view_proj: [f32; 16],
    pub cam_pos: [f32; 3],
    pub width: u32,
    pub height: u32,
    pub tan_half_fov_y: f32,
    pub near: f32,
    pub lod_error_px: f32,
    pub sw_raster_tri_px: f32,
    pub instance_scale: f32,
    pub scope_ppd: f32,
}

/// Culling, residency, and mutation-testing controls for [`render_vis_cpu_reference`].
#[derive(Clone, Copy, Debug)]
pub struct VisCullOptions<'a> {
    pub asset_id: u32,
    pub resident_pages: Option<&'a HashSet<u32>>,
    pub hiz: Option<&'a HiZPyramid>,
    pub enable_backface_cone_cull: bool,
    pub reverse_error_mutation: bool,
}

impl Default for VisCullOptions<'_> {
    fn default() -> Self {
        Self {
            asset_id: 0,
            resident_pages: None,
            hiz: None,
            enable_backface_cone_cull: true,
            reverse_error_mutation: false,
        }
    }
}

/// Reconstructed attributes and analytic screen-space derivatives for one 1x1 shaded pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadedPixel {
    pub x: u32,
    pub y: u32,
    pub material_id: u32,
    pub cluster_id: u32,
    pub tri_id: u32,
    pub bary: [f32; 3],
    pub world_pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub ddx_uv: [f32; 2],
    pub ddy_uv: [f32; 2],
    pub color: [f32; 3],
}

/// Complete output of [`render_vis_cpu_reference`].
#[derive(Clone, Debug)]
pub struct VisRenderOutput {
    pub vis_buffer: VisBuffer,
    pub queues: RasterQueueSplit,
    pub page_requests: Vec<GpuPageRequest>,
    pub material_bins: BTreeMap<u32, Vec<(u32, u32)>>,
    pub shaded_pixels: Vec<ShadedPixel>,
    pub helper_lane_invocations: usize,
}

/// Evaluate projected screen-space error `e * s * H / (2 * d * tan(fov/2))`.
#[must_use]
pub fn projected_error_px(sphere: BoundingSphere, error_m: f32, cam: &VisCamera) -> f32 {
    if error_m <= 0.0 {
        return 0.0;
    }
    if !error_m.is_finite() {
        return f32::INFINITY;
    }
    let scale = cam.instance_scale.abs().max(1.0e-4);
    let cx = sphere.center[0] * scale - cam.cam_pos[0];
    let cy = sphere.center[1] * scale - cam.cam_pos[1];
    let cz = sphere.center[2] * scale - cam.cam_pos[2];
    let dist_center = (cx * cx + cy * cy + cz * cz).sqrt();
    let d = (dist_center - sphere.radius * scale).max(cam.near.max(1.0e-4));
    let denom = 2.0 * d * cam.tan_half_fov_y.max(1.0e-5);
    let height = u32_to_f32(cam.height);
    (error_m * scale * height * cam.scope_ppd.max(1.0e-4)) / denom
}

/// Meshopt-convention cluster backface cone cull test.
#[must_use]
pub fn is_cone_backfacing(cone: BackfaceCone, cam_pos: [f32; 3], scale: f32) -> bool {
    if !cone.cutoff.is_finite() || cone.cutoff >= 0.9999 {
        return false;
    }
    let vx = cone.apex[0] * scale - cam_pos[0];
    let vy = cone.apex[1] * scale - cam_pos[1];
    let vz = cone.apex[2] * scale - cam_pos[2];
    let len = (vx * vx + vy * vy + vz * vz).sqrt();
    if len <= 1.0e-5 {
        return false;
    }
    let dot = (vx * cone.axis[0] + vy * cone.axis[1] + vz * cone.axis[2]) / len;
    dot >= cone.cutoff
}

/// Perspective-correct barycentric coordinates for an NDC point on a clip-space triangle.
#[must_use]
pub fn perspective_barycentrics(
    c0: [f32; 4],
    c1: [f32; 4],
    c2: [f32; 4],
    ndc: [f32; 2],
) -> Option<[f32; 3]> {
    if c0[3] <= 1.0e-6 || c1[3] <= 1.0e-6 || c2[3] <= 1.0e-6 {
        return None;
    }
    let inv_w0 = 1.0 / c0[3];
    let inv_w1 = 1.0 / c1[3];
    let inv_w2 = 1.0 / c2[3];
    let p0 = [c0[0] * inv_w0, c0[1] * inv_w0];
    let p1 = [c1[0] * inv_w1, c1[1] * inv_w1];
    let p2 = [c2[0] * inv_w2, c2[1] * inv_w2];

    let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p2[0] - p0[0]) * (p1[1] - p0[1]);
    if area.abs() <= 1.0e-12 {
        return None;
    }
    let inv_area = 1.0 / area;
    let s0 = ((p1[0] - ndc[0]) * (p2[1] - ndc[1]) - (p2[0] - ndc[0]) * (p1[1] - ndc[1])) * inv_area;
    let s1 = ((p2[0] - ndc[0]) * (p0[1] - ndc[1]) - (p0[0] - ndc[0]) * (p2[1] - ndc[1])) * inv_area;
    let s2 = 1.0 - s0 - s1;

    let q0 = s0 * inv_w0;
    let q1 = s1 * inv_w1;
    let q2 = s2 * inv_w2;
    let q_sum = q0 + q1 + q2;
    if q_sum.abs() <= 1.0e-12 {
        return None;
    }
    Some([q0 / q_sum, q1 / q_sum, q2 / q_sum])
}

/// CPU reference implementation of Phase 3: DAG traversal with residency fallback &
/// deduplicated page feedback, frustum/Hi-Z/backface-cone culling, HW/SW queue split,
/// reversed-Z Visibility Buffer rasterization, and 1x1 compute material shade binning.
#[must_use]
pub fn render_vis_cpu_reference(
    dag: &ClusterDag,
    cam: &VisCamera,
    opts: &VisCullOptions<'_>,
) -> VisRenderOutput {
    let mut vis_buffer = VisBuffer::new(cam.width, cam.height);
    let mut queues = RasterQueueSplit::default();
    let mut page_requests = Vec::new();

    let (cut_clusters, requests) = select_resident_cut(dag, cam, opts);
    page_requests.extend(requests);

    let scale = cam.instance_scale.abs().max(1.0e-4);
    let mut visible_clusters = Vec::new();
    for cluster_idx in cut_clusters {
        let Some(cluster) = dag.clusters.get(cluster_idx) else {
            continue;
        };
        let center = [
            cluster.bounds.center[0] * scale,
            cluster.bounds.center[1] * scale,
            cluster.bounds.center[2] * scale,
        ];
        let radius = cluster.bounds.radius * scale;
        if !sphere_in_frustum(&cam.view_proj, center, radius) {
            continue;
        }
        if opts.enable_backface_cone_cull && is_cone_backfacing(cluster.cone, cam.cam_pos, scale) {
            continue;
        }
        let dx = center[0] - cam.cam_pos[0];
        let dy = center[1] - cam.cam_pos[1];
        let dz = center[2] - cam.cam_pos[2];
        let dist_center = (dx * dx + dy * dy + dz * dz).sqrt();
        if let Some(hiz) = opts.hiz {
            if hiz_sphere_occluded(hiz, &cam.view_proj, center, radius, dist_center, cam.near) {
                continue;
            }
        }

        let near_clip = (dist_center - radius) <= cam.near * 1.5;
        let d = (dist_center - radius).max(cam.near.max(1.0e-4));
        let proj_r_px =
            (radius * u32_to_f32(cam.height)) / (2.0 * d * cam.tan_half_fov_y.max(1.0e-5));
        let tri_area_px = (core::f32::consts::PI * proj_r_px * proj_r_px)
            / f32::from(cluster.triangle_count.max(1));

        if !near_clip && tri_area_px <= cam.sw_raster_tri_px {
            queues.sw_clusters.push(cluster.id);
        } else {
            queues.hw_clusters.push(cluster.id);
        }
        visible_clusters.push(cluster_idx);
    }

    for &cluster_idx in &visible_clusters {
        if let Some(cluster) = dag.clusters.get(cluster_idx) {
            if let Some(page) = dag.page(cluster.page_id) {
                rasterize_cluster(cluster, cluster_idx, page, cam, &mut vis_buffer);
            }
        }
    }

    // 1x1 material classification pass (0 helper-lane waste).
    let mut material_bins: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
    for y in 0..cam.height {
        for x in 0..cam.width {
            if let Some((_, cluster_slot, _)) = vis_buffer.decode(x, y) {
                let idx = usize::try_from(cluster_slot).unwrap_or(0);
                if let Some(cluster) = dag.clusters.get(idx) {
                    material_bins
                        .entry(cluster.material_index)
                        .or_default()
                        .push((x, y));
                }
            }
        }
    }

    // 1x1 compute shade pass per material bin.
    let mut shaded_pixels = Vec::with_capacity(vis_buffer.visible_pixel_count());
    for (&material_id, coords) in &material_bins {
        for &(x, y) in coords {
            if let Some(shaded) = shade_vis_pixel(dag, cam, &vis_buffer, x, y, material_id) {
                shaded_pixels.push(shaded);
            }
        }
    }

    VisRenderOutput {
        vis_buffer,
        queues,
        page_requests,
        material_bins,
        shaded_pixels,
        helper_lane_invocations: 0,
    }
}

fn build_group_parents(dag: &ClusterDag) -> HashMap<u32, Vec<usize>> {
    let mut group_parents: HashMap<u32, Vec<usize>> = HashMap::new();
    for group in &dag.groups {
        let child_mat = group
            .cluster_indices
            .first()
            .and_then(|&id| dag.clusters.get(usize::try_from(id).unwrap_or(0)))
            .map(|c| c.material_index);
        let mut parents = Vec::new();
        for (idx, c) in dag.clusters.iter().enumerate() {
            let same_mat = child_mat.is_none_or(|m| c.material_index == m);
            if same_mat
                && c.mip_level == group.mip_level.saturating_add(1)
                && c.self_error.to_bits() == group.parent_error.to_bits()
            {
                parents.push(idx);
            }
        }
        group_parents.insert(group.id, parents);
    }
    group_parents
}

fn select_resident_cut(
    dag: &ClusterDag,
    cam: &VisCamera,
    opts: &VisCullOptions<'_>,
) -> (Vec<usize>, Vec<GpuPageRequest>) {
    let mut requested_pages: HashSet<u32> = HashSet::new();
    let mut requests: Vec<GpuPageRequest> = Vec::new();

    let is_resident = |page_id: u32| -> bool {
        if page_id == dag.root_page.page_id {
            return true;
        }
        opts.resident_pages
            .is_none_or(|resident| resident.contains(&page_id))
    };

    let group_parents = build_group_parents(dag);

    let mut chosen: HashSet<usize> = HashSet::new();
    let mut replaced_groups: HashSet<u32> = HashSet::new();

    for (idx, cluster) in dag.clusters.iter().enumerate() {
        let self_px = projected_error_px(cluster.bounds, cluster.self_error, cam);
        let parent_px = projected_error_px(cluster.parent_bounds, cluster.parent_error, cam);
        let in_cut = if opts.reverse_error_mutation {
            self_px > cam.lod_error_px && cam.lod_error_px >= parent_px
        } else {
            self_px <= cam.lod_error_px && cam.lod_error_px < parent_px
        };
        if !in_cut {
            continue;
        }

        if is_resident(cluster.page_id) {
            chosen.insert(idx);
        } else {
            if requested_pages.insert(cluster.page_id) {
                requests.push(GpuPageRequest {
                    asset_id: opts.asset_id,
                    page_id: cluster.page_id,
                    priority: parent_px.min(1.0e6),
                    flags: 0,
                });
            }
            // Walk up to the nearest resident ancestor clusters so there are 0 holes.
            let mut work_groups = vec![cluster.group_id];
            let mut seen_groups: HashSet<u32> = HashSet::new();
            let mut fell_back_to_root = false;
            while let Some(cur_group) = work_groups.pop() {
                if cur_group == INVALID_GPU_ID || !seen_groups.insert(cur_group) {
                    continue;
                }
                replaced_groups.insert(cur_group);
                let Some(parents) = group_parents.get(&cur_group) else {
                    fell_back_to_root = true;
                    continue;
                };
                if parents.is_empty() {
                    fell_back_to_root = true;
                    continue;
                }
                for &pi in parents {
                    let Some(p) = dag.clusters.get(pi) else {
                        continue;
                    };
                    if is_resident(p.page_id) {
                        chosen.insert(pi);
                    } else {
                        if requested_pages.insert(p.page_id) {
                            requests.push(GpuPageRequest {
                                asset_id: opts.asset_id,
                                page_id: p.page_id,
                                priority: self_px.min(1.0e6),
                                flags: 0,
                            });
                        }
                        if p.group_id == INVALID_GPU_ID {
                            fell_back_to_root = true;
                        } else {
                            work_groups.push(p.group_id);
                        }
                    }
                }
            }
            if fell_back_to_root {
                for (ri, rc) in dag.clusters.iter().enumerate() {
                    if !rc.parent_error.is_finite() && is_resident(rc.page_id) {
                        chosen.insert(ri);
                    }
                }
            }
        }
    }

    // Remove any child clusters whose group was replaced by a resident ancestor fallback.
    if !replaced_groups.is_empty() {
        chosen.retain(|&idx| {
            dag.clusters
                .get(idx)
                .is_none_or(|c| !replaced_groups.contains(&c.group_id))
        });
    }

    let mut out: Vec<usize> = chosen.into_iter().collect();
    out.sort_unstable();
    (out, requests)
}

fn rasterize_cluster(
    cluster: &ClusterHeader,
    cluster_slot_idx: usize,
    page: &ClusterPage,
    cam: &VisCamera,
    vis_buffer: &mut VisBuffer,
) {
    let cluster_slot = u32::try_from(cluster_slot_idx).unwrap_or(0);
    let scale = cam.instance_scale.abs().max(1.0e-4);
    let vert_base = usize::try_from(cluster.vertex_offset).unwrap_or(0);
    let tri_base = usize::try_from(cluster.triangle_offset).unwrap_or(0);
    let tri_count = usize::from(cluster.triangle_count);
    let w_f = u32_to_f32(cam.width);
    let h_f = u32_to_f32(cam.height);
    let bound_x = i32::try_from(cam.width.saturating_sub(1)).unwrap_or(0);
    let bound_y = i32::try_from(cam.height.saturating_sub(1)).unwrap_or(0);

    for tri in 0..tri_count {
        let i_base = (tri_base + tri) * 3;
        let (Some(&i0), Some(&i1), Some(&i2)) = (
            page.indices.get(i_base),
            page.indices.get(i_base + 1),
            page.indices.get(i_base + 2),
        ) else {
            continue;
        };
        let (Some(&q0), Some(&q1), Some(&q2)) = (
            page.positions_q.get(vert_base + usize::try_from(i0).unwrap_or(0)),
            page.positions_q.get(vert_base + usize::try_from(i1).unwrap_or(0)),
            page.positions_q.get(vert_base + usize::try_from(i2).unwrap_or(0)),
        ) else {
            continue;
        };
        let p0 = scale_vec3(page.dequantize(q0), scale);
        let p1 = scale_vec3(page.dequantize(q1), scale);
        let p2 = scale_vec3(page.dequantize(q2), scale);

        let c0 = mul_mat4_point(&cam.view_proj, p0);
        let c1 = mul_mat4_point(&cam.view_proj, p1);
        let c2 = mul_mat4_point(&cam.view_proj, p2);
        if c0[3] <= 1.0e-6 || c1[3] <= 1.0e-6 || c2[3] <= 1.0e-6 {
            continue;
        }
        let s0 = ndc_to_screen([c0[0] / c0[3], c0[1] / c0[3]], w_f, h_f);
        let s1 = ndc_to_screen([c1[0] / c1[3], c1[1] / c1[3]], w_f, h_f);
        let s2 = ndc_to_screen([c2[0] / c2[3], c2[1] / c2[3]], w_f, h_f);
        let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s2[0] - s0[0]) * (s1[1] - s0[1]);
        if area.abs() <= 1.0e-8 {
            continue;
        }
        let inv_area = 1.0 / area;

        let x_lo = floor_i32(f64::from(s0[0].min(s1[0]).min(s2[0]))).clamp(0, bound_x);
        let x_hi = floor_i32(f64::from(s0[0].max(s1[0]).max(s2[0]))).clamp(0, bound_x);
        let y_lo = floor_i32(f64::from(s0[1].min(s1[1]).min(s2[1]))).clamp(0, bound_y);
        let y_hi = floor_i32(f64::from(s0[1].max(s1[1]).max(s2[1]))).clamp(0, bound_y);
        let tri_id = u32::try_from(tri).unwrap_or(0);

        let z0 = c0[2] / c0[3];
        let z1 = c1[2] / c1[3];
        let z2 = c2[2] / c2[3];

        for py in y_lo..=y_hi {
            let fy = i32_to_f32(py) + 0.5;
            for px in x_lo..=x_hi {
                let fx = i32_to_f32(px) + 0.5;
                let w0 = ((s1[0] - fx) * (s2[1] - fy) - (s2[0] - fx) * (s1[1] - fy)) * inv_area;
                let w1 = ((s2[0] - fx) * (s0[1] - fy) - (s0[0] - fx) * (s2[1] - fy)) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 >= -1.0e-5 && w1 >= -1.0e-5 && w2 >= -1.0e-5 {
                    let depth = w0 * z0 + w1 * z1 + w2 * z2;
                    let ux = u32::try_from(px).unwrap_or(0);
                    let uy = u32::try_from(py).unwrap_or(0);
                    let _ = vis_buffer.write_atomic_max(ux, uy, depth, cluster_slot, tri_id);
                }
            }
        }
    }
}

fn shade_vis_pixel(
    dag: &ClusterDag,
    cam: &VisCamera,
    vis_buffer: &VisBuffer,
    x: u32,
    y: u32,
    material_id: u32,
) -> Option<ShadedPixel> {
    let (_, cluster_slot, tri_id) = vis_buffer.decode(x, y)?;
    let cluster = dag.clusters.get(usize::try_from(cluster_slot).unwrap_or(0))?;
    let page = dag.page(cluster.page_id)?;
    let scale = cam.instance_scale.abs().max(1.0e-4);

    let vert_base = usize::try_from(cluster.vertex_offset).unwrap_or(0);
    let i_base = (usize::try_from(cluster.triangle_offset).unwrap_or(0)
        + usize::try_from(tri_id).unwrap_or(0))
        * 3;
    let i0 = vert_base + usize::try_from(*page.indices.get(i_base)?).unwrap_or(0);
    let i1 = vert_base + usize::try_from(*page.indices.get(i_base + 1)?).unwrap_or(0);
    let i2 = vert_base + usize::try_from(*page.indices.get(i_base + 2)?).unwrap_or(0);

    let p0 = scale_vec3(page.dequantize(*page.positions_q.get(i0)?), scale);
    let p1 = scale_vec3(page.dequantize(*page.positions_q.get(i1)?), scale);
    let p2 = scale_vec3(page.dequantize(*page.positions_q.get(i2)?), scale);
    let n0 = *page.normals.get(i0)?;
    let n1 = *page.normals.get(i1)?;
    let n2 = *page.normals.get(i2)?;
    let uv0 = *page.uvs.get(i0)?;
    let uv1 = *page.uvs.get(i1)?;
    let uv2 = *page.uvs.get(i2)?;

    let c0 = mul_mat4_point(&cam.view_proj, p0);
    let c1 = mul_mat4_point(&cam.view_proj, p1);
    let c2 = mul_mat4_point(&cam.view_proj, p2);
    let w_f = u32_to_f32(cam.width);
    let h_f = u32_to_f32(cam.height);
    let fx = u32_to_f32(x) + 0.5;
    let fy = u32_to_f32(y) + 0.5;

    let bary = perspective_barycentrics(c0, c1, c2, screen_to_ndc([fx, fy], w_f, h_f))?;
    let bary_right =
        perspective_barycentrics(c0, c1, c2, screen_to_ndc([fx + 1.0, fy], w_f, h_f))
            .unwrap_or(bary);
    let bary_down =
        perspective_barycentrics(c0, c1, c2, screen_to_ndc([fx, fy + 1.0], w_f, h_f))
            .unwrap_or(bary);

    let world_pos = interp3(p0, p1, p2, bary);
    let normal = normalize3(interp3(n0, n1, n2, bary));
    let uv = interp2(uv0, uv1, uv2, bary);
    let uv_right = interp2(uv0, uv1, uv2, bary_right);
    let uv_down = interp2(uv0, uv1, uv2, bary_down);
    let duv_x = [uv_right[0] - uv[0], uv_right[1] - uv[1]];
    let duv_y = [uv_down[0] - uv[0], uv_down[1] - uv[1]];

    let light_dir = normalize3([0.4, 0.8, 0.5]);
    let ndotl = (normal[0] * light_dir[0] + normal[1] * light_dir[1] + normal[2] * light_dir[2])
        .max(0.0);
    let lit = 0.2 + 0.8 * ndotl;
    let color = [lit, lit, lit];

    Some(ShadedPixel {
        x,
        y,
        material_id,
        cluster_id: cluster.id,
        tri_id,
        bary,
        world_pos,
        normal,
        uv,
        ddx_uv: duv_x,
        ddy_uv: duv_y,
        color,
    })
}

/// Metrics for one cluster size configuration (`64v/64t`, `64v/128t`, or `128v/128t`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClusterSizeMetrics {
    pub max_vertices: u32,
    pub max_triangles: u32,
    pub total_clusters: usize,
    pub leaf_clusters: usize,
    pub total_vertices: usize,
    pub total_triangles: usize,
    pub vertex_reuse_ratio: f32,
    pub bytes_per_triangle: f32,
}

impl ClusterSizeMetrics {
    /// Measure cluster count, vertex reuse ratio (`indices / vertices`), and bytes/triangle.
    #[must_use]
    pub fn from_dag(dag: &ClusterDag) -> Self {
        let mut total_vertices = dag.root_page.positions_q.len();
        let mut total_indices = dag.root_page.indices.len();
        let mut total_bytes = page_geometry_bytes(&dag.root_page);
        for page in &dag.stream_pages {
            total_vertices = total_vertices.saturating_add(page.positions_q.len());
            total_indices = total_indices.saturating_add(page.indices.len());
            total_bytes = total_bytes.saturating_add(page_geometry_bytes(page));
        }
        let total_triangles = total_indices / 3;
        let vertex_reuse_ratio = if total_vertices > 0 {
            usize_to_f32(total_indices) / usize_to_f32(total_vertices)
        } else {
            0.0
        };
        let bytes_per_triangle = if total_triangles > 0 {
            usize_to_f32(total_bytes) / usize_to_f32(total_triangles)
        } else {
            0.0
        };
        Self {
            max_vertices: dag.limits.max_vertices,
            max_triangles: dag.limits.max_triangles,
            total_clusters: dag.clusters.len(),
            leaf_clusters: dag.clusters.iter().filter(|c| c.is_leaf).count(),
            total_vertices,
            total_triangles,
            vertex_reuse_ratio,
            bytes_per_triangle,
        }
    }
}

/// Side-by-side comparison of `LIMITS_64_64`, `LIMITS_64_128`, and `LIMITS_128_128`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClusterSizeBenchmark {
    pub limits_64_64: ClusterSizeMetrics,
    pub limits_64_128: ClusterSizeMetrics,
    pub limits_128_128: ClusterSizeMetrics,
}

impl ClusterSizeBenchmark {
    #[must_use]
    pub fn compare(
        dag_64_64: &ClusterDag,
        dag_64_128: &ClusterDag,
        dag_128_128: &ClusterDag,
    ) -> Self {
        Self {
            limits_64_64: ClusterSizeMetrics::from_dag(dag_64_64),
            limits_64_128: ClusterSizeMetrics::from_dag(dag_64_128),
            limits_128_128: ClusterSizeMetrics::from_dag(dag_128_128),
        }
    }
}

fn page_geometry_bytes(page: &ClusterPage) -> usize {
    page.positions_q.len().saturating_mul(12)
        + page.normals.len().saturating_mul(12)
        + page.uvs.len().saturating_mul(8)
        + page.indices.len().saturating_mul(4)
}

fn hiz_sphere_occluded(
    hiz: &HiZPyramid,
    vp: &[f32; 16],
    center: [f32; 3],
    radius: f32,
    dist: f32,
    near: f32,
) -> bool {
    if dist - radius <= near {
        return false;
    }
    let mut min_x = 1.0_f32;
    let mut min_y = 1.0_f32;
    let mut max_x = -1.0_f32;
    let mut max_y = -1.0_f32;
    for sx in [-1.0_f32, 1.0] {
        for sy in [-1.0_f32, 1.0] {
            for sz in [-1.0_f32, 1.0] {
                let corner = [
                    center[0] + sx * radius,
                    center[1] + sy * radius,
                    center[2] + sz * radius,
                ];
                let clip = mul_mat4_point(vp, corner);
                if clip[3] <= 1.0e-4 {
                    return false;
                }
                let nx = (clip[0] / clip[3]).clamp(-1.0, 1.0);
                let ny = (clip[1] / clip[3]).clamp(-1.0, 1.0);
                min_x = min_x.min(nx);
                min_y = min_y.min(ny);
                max_x = max_x.max(nx);
                max_y = max_y.max(ny);
            }
        }
    }
    let hiz_min = hiz.sample_min([min_x, min_y], [max_x, max_y]);
    let z_near = depth_at_distance(near, dist - radius);
    z_near < hiz_min
}

fn mul_mat4_point(m: &[f32; 16], p: [f32; 3]) -> [f32; 4] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
        m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15],
    ]
}

fn ndc_to_screen(ndc: [f32; 2], width: f32, height: f32) -> [f32; 2] {
    [(ndc[0] * 0.5 + 0.5) * width, (ndc[1] * 0.5 + 0.5) * height]
}

fn screen_to_ndc(px: [f32; 2], width: f32, height: f32) -> [f32; 2] {
    [(px[0] / width) * 2.0 - 1.0, (px[1] / height) * 2.0 - 1.0]
}

fn scale_vec3(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn interp3(a: [f32; 3], b: [f32; 3], c: [f32; 3], w: [f32; 3]) -> [f32; 3] {
    [
        a[0] * w[0] + b[0] * w[1] + c[0] * w[2],
        a[1] * w[0] + b[1] * w[1] + c[1] * w[2],
        a[2] * w[0] + b[2] * w[1] + c[2] * w[2],
    ]
}

fn interp2(a: [f32; 2], b: [f32; 2], c: [f32; 2], w: [f32; 3]) -> [f32; 2] {
    [
        a[0] * w[0] + b[0] * w[1] + c[0] * w[2],
        a[1] * w[0] + b[1] * w[1] + c[1] * w[2],
    ]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1.0e-8 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

fn u32_to_f32(v: u32) -> f32 {
    let hi = u16::try_from(v >> 16).unwrap_or(0);
    let lo = u16::try_from(v & 0xFFFF).unwrap_or(0);
    f32::from(hi) * 65_536.0 + f32::from(lo)
}

fn i32_to_f32(v: i32) -> f32 {
    let hi = i16::try_from(v >> 16).unwrap_or(0);
    let lo = u16::try_from(v & 0xFFFF).unwrap_or(0);
    f32::from(hi) * 65_536.0 + f32::from(lo)
}

fn usize_to_f32(v: usize) -> f32 {
    u32_to_f32(u32::try_from(v).unwrap_or(u32::MAX))
}
