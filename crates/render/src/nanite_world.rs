//! Cached World -> Nanite compiler for rigid opaque scene geometry.
//!
//! Compiles rigid opaque `PackedDraw::Shape` entries (floors, ceilings, walls, solids,
//! un-cooked glTFs, terrain patches, and shader heightfields) into cached `128v/128t`
//! `GpuClusterRecord` clusters, converts cooked `.gcook` v3 [`genos_load::ClusterDag`]s
//! once with multi-primitive deduplication, and merges them with explicit
//! `world.nanite_batches` into a frame upload payload with geometry-hash caching.

mod terrain;
pub(crate) use terrain::FixedTerrainInstance;

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hash, Hasher};

#[derive(Default)]
struct FastFxHasher(u64);

impl Hasher for FastFxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        let (chunks, rem) = bytes.as_chunks::<8>();
        for c in chunks {
            let word = u64::from_ne_bytes(*c);
            h = (h.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        for &b in rem {
            h = (h.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        self.0 = h;
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(i)).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        let v = u64::try_from(i).unwrap_or(u64::MAX);
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastFxHasher>>;
type FastSet<K> = HashSet<K, BuildHasherDefault<FastFxHasher>>;

use genos_load::ClusterStreamStats;
use genos_scene::{GeometrySettings, RasterPath};

use crate::budget::FrameMemory;
use crate::foliage::nanite_foliage::{
    build_foliage_clusters, build_wind_bone_palettes, mul_mat4, plant_model_matrix,
    wind_bucket_base, NANITE_INST_FLAG_TWO_SIDED, NANITE_INST_FLAG_WIND_MAT4,
    WIND_BONES_PER_CHAIN,
};
use crate::nanite_pool::{FreeListSpanAllocator, NanitePoolDelta, PendingPoolWrites, PoolSpan};
use crate::nanite_scene::{
    build_runtime_clusters, build_runtime_clusters_skinned, build_runtime_clusters_terrain,
    build_runtime_clusters_with_occ, GpuVoxelBrick, NaniteScenePack,
};
use crate::nanite_skin::SkinnedClusterBounds;
use crate::nanite_stream::{NaniteStreamManager, RootPrefetch, UPLOAD_TARGET};
use crate::nanite_vis::{
    GpuClusterRecord, GpuInstanceTransform, GpuPageRequest, NaniteMaterialDesc, INVALID_GPU_ID,
};
use crate::nanite_worker::{
    build_direct_mesh_clusters, build_direct_skinned_clusters, build_direct_terrain_clusters,
    prepare_visible_clusters, BgJob, BgJobKind, NaniteWarmupWorker, PreparedVisibleClusters,
};
use crate::pack::{build_shape, pack_draw, CopyRanges, PackedDraw, ShapeSource};
use crate::world::{BoneDualQuat, Bounds, DrawKind, Object, World, MAT_BASE, MAT_PBR, MAT_TERRAIN};
use crate::NaniteClusterVertex;

const NANITE_INST_FLAG_SKIN_DQS: u32 = 4;
const NANITE_INST_FLAG_SKIN_CORRECTIVE: u32 = 8;
const NANITE_INST_FLAG_STAT_TRACKED: u32 = 16;
const NANITE_INST_FLAG_VIEWMODEL: u32 = 32;

/// True when a `PackedDraw::Shape` with `(material_flags, cutoff)` routes through Nanite
/// rather than the legacy `gbuffer.frag` specialty path (`MAT_STRAND`, foreground `MAT_REFINED` vertex displacement, `apply_finish`).
pub(crate) const fn packed_shape_is_nanite_eligible(material_flags: u32, _cutoff: f32) -> bool {
    (material_flags & crate::foliage::MAT_STRAND) == 0
        && (material_flags & (1 << 30)) == 0
        && (material_flags & 128) == 0
}

/// True when a `World::objects` entry is rendered by Nanite and should skip legacy `gpu_shapes` warmup.
pub(crate) fn object_is_nanite_eligible(world: &World, object: &Object) -> bool {
    match &object.kind {
        DrawKind::Terrain { surface, .. } => {
            world.surfaces.get(*surface).is_none_or(|s| {
                s.glass.is_none() && packed_shape_is_nanite_eligible(s.material_flags, s.cutoff)
            })
        }
        DrawKind::Mesh { surface, .. } => match *surface {
            None => true,
            Some(slot) => {
                world.plants.contains_key(&slot)
                    || world.surfaces.get(slot).is_none_or(|s| {
                        s.glass.is_none()
                            && packed_shape_is_nanite_eligible(s.material_flags, s.cutoff)
                    })
            }
        },
        DrawKind::SkinnedMesh { .. } => true,
        DrawKind::Fixed(_) | DrawKind::Particles { .. } | DrawKind::Shader { .. } => false,
    }
}

/// Near geometry stays in the depth occluder set; distant rigid objects are tracked for Hi-Z stats.
pub(crate) fn distant_rigid(object: &Object, eye: [f32; 3], flags: u32) -> bool {
    if flags & crate::world::MAT_VIEWMODEL != 0
        || !matches!(object.kind, DrawKind::Mesh { .. })
    {
        return false;
    }
    let Bounds { center, half } = object.bounds;
    let radius = half.iter().copied().fold(0.0_f32, f32::max);
    let range = (radius * 4.0).max(32.0);
    (0..3).any(|axis| (center[axis] - eye[axis]).abs() > range)
}

/// Hybrid HW+SW raster threshold (triangle projected area in square pixels) for rigid world shapes:
/// large walls/floors/rooms route to HW `VisBuffer` (`vis_hw`), micro-triangles to SW compute.
const WORLD_SW_RASTER_TRI_PX: f32 = 32.0;
const DEFAULT_RUNTIME_POOL_BUDGET_BYTES: u64 = 2048 << 20;
const MIN_RUNTIME_POOL_BUDGET_BYTES: u64 = 512 << 20;
const MAX_AUTO_RUNTIME_POOL_BUDGET_BYTES: u64 = 2176 << 20;
/// Keep the vertex SSBO below 1984 MiB (`< 2 GiB`) so GLSL `vertices.length()` never wraps signed 32-bit int.
const MAX_POOL_VERTEX_BYTES: u64 = 1920 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TerrainKind {
    None,
    Regional,
    Morphed,
}

#[derive(Clone, Debug)]
pub(crate) struct CachedClusters {
    pub(crate) clusters: Vec<GpuClusterRecord>,
    pub(crate) vertices: Vec<NaniteClusterVertex>,
    pub(crate) indices: Vec<u32>,
    pub(crate) skin_bounds: Vec<SkinnedClusterBounds>,
}

impl CachedClusters {
    pub(crate) const fn empty() -> Self {
        Self {
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            skin_bounds: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum PoolKey {
    Shape(u64),
    Skinned(u64),
    FoliageTri(u64),
    FoliageVoxel(u64),
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PoolSlice {
    pub(crate) cluster_base: u32,
    pub(crate) cluster_count: u32,
}

#[derive(Clone, Copy, Debug, Default)]
struct PoolEntry {
    slice: PoolSlice,
    vertex_span: PoolSpan,
    index_span: PoolSpan,
    bytes: u64,
    last_used_frame: u64,
    pinned: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct AllocatedSpans {
    slice: PoolSlice,
    vertex_span: PoolSpan,
    index_span: PoolSpan,
}

// Keep one pose per resident mesh. Multiple instances can submit different
// poses in one frame, so submissions own their sphere snapshot.
struct PoseBounds {
    palette: Vec<BoneDualQuat>,
    corrective: Option<std::sync::Weak<crate::CorrectiveTable>>,
    spheres: std::sync::Arc<[[f32; 4]]>,
}

struct CachedSkinnedMeta {
    pose: Option<PoseBounds>,
    slice: PoolSlice,
    bind_spheres: Vec<[f32; 4]>,
    skin_bounds: Vec<SkinnedClusterBounds>,
}

struct CachedFoliageMeta {
    tri_slice: PoolSlice,
    voxel_cluster_idx: Option<u32>,
    voxel_brick: crate::nanite_raster::VoxelBrick,
    avg_color: [f32; 3],
}

struct CachedExplicit {
    cluster_slice: PoolSlice,
    vertex_span: PoolSpan,
    index_span: PoolSpan,
    instances: Vec<GpuInstanceTransform>,
    materials: Vec<NaniteMaterialDesc>,
    bone_matrices: Vec<[f32; 16]>,
    candidates: Vec<[u32; 2]>,
    voxel_bricks: Vec<GpuVoxelBrick>,
    color_atlas_rgba: Option<(Vec<u8>, u32, u32)>,
    atlas_pending: bool,
    lod_error_px: f32,
    sw_raster_tri_px: f32,
}

#[derive(Clone, Copy)]
struct ShapeSubmission {
    copies: terrain::Copies,
    leader: Option<usize>,
    cache_key: u64,
    slice: PoolSlice,
    model: [f32; 16],
    object_id: u32,
    mat_idx: u32,
    two_sided: bool,
    tracked: bool,
    viewmodel: bool,
    grass_cover: u32,
}

struct SkinnedSubmission {
    cache_key: u64,
    slice: PoolSlice,
    model: [f32; 16],
    object_id: u32,
    mat_idx: u32,
    two_sided: bool,
    viewmodel: bool,
    skin_base: u32,
    skin_count: u32,
    expanded_spheres: std::sync::Arc<[[f32; 4]]>,
}

struct CookedSubmission {
    slice: PoolSlice,
    model: [f32; 16],
    object_id: u32,
    two_sided: bool,
    viewmodel: bool,
    materials: Vec<NaniteMaterialDesc>,
}

struct PlantPlacement {
    root: [f32; 3],
    height: f32,
    cos_yaw: f32,
    sin_yaw: f32,
    wind_base: u32,
    settled: bool,
}

struct PlantBatchSubmission {
    cache_key: u64,
    object_id: u32,
    material: NaniteMaterialDesc,
    tri_placements: Vec<PlantPlacement>,
    voxel_placements: Vec<PlantPlacement>,
}

/// Inputs for one instanced plant `PackedDraw::Shape` pushed into [`NaniteWorldCompiler`].
pub(crate) struct NanitePlantInput<'a> {
    pub key: u64,
    pub object_id: u32,
    pub color: [f32; 3],
    pub emission: [f32; 3],
    pub roughness: f32,
    pub metallic: f32,
    pub material_flags: u32,
    pub obj_index: Option<usize>,
    pub placements: &'a [BoneDualQuat],
    pub branches: CopyRanges,
    pub eye: [f32; 3],
}

/// Inputs for one rigid opaque `PackedDraw::Shape` pushed into [`NaniteWorldCompiler`].
pub(crate) struct NaniteRigidInput<'a> {
    pub key: u64,
    pub model: [f32; 16],
    pub object_id: u32,
    pub color: [f32; 3],
    pub emission: [f32; 3],
    pub color_rect: [f32; 4],
    pub normal_rect: [f32; 4],
    pub cutoff: f32,
    pub roughness: f32,
    pub metallic: f32,
    pub material_flags: u32,
    pub two_sided: bool,
    pub tracked: bool,
    pub grass_cover: u32,
    pub obj_index: Option<usize>,
    pub source: &'a ShapeSource,
}

/// Inputs for one `PackedDraw::Shape` (rigid or skinned) dispatched from `gpu.rs`.
pub(crate) struct NanitePackedShape<'a> {
    pub copies: &'a [usize],
    pub grouped: bool,
    pub draw: &'a crate::pack::PackedDraw,
    pub object_id: u32,
    pub obj_index: Option<usize>,
    pub skin_base: u32,
    pub skin_count: u32,
    pub opaque_batch_track: bool,
    pub eye: [f32; 3],
}

/// Inputs for one GPU-skinned `DrawKind::SkinnedMesh` pushed into [`NaniteWorldCompiler`].
pub(crate) struct NaniteSkinnedInput<'a> {
    pub key: u64,
    pub model: [f32; 16],
    pub object_id: u32,
    pub color: [f32; 3],
    pub emission: [f32; 3],
    pub color_rect: [f32; 4],
    pub normal_rect: [f32; 4],
    pub cutoff: f32,
    pub roughness: f32,
    pub metallic: f32,
    pub material_flags: u32,
    pub two_sided: bool,
    pub skin_base: u32,
    pub skin_count: u32,
    pub skin_slot: usize,
    pub hidden: &'a [[u32; 2]],
    pub source: &'a ShapeSource,
}

/// Per-frame merged Nanite payload consumed by `Gpu::record_nanite_vis_and_depth`.
#[derive(Default)]
#[expect(clippy::struct_excessive_bools, reason = "frame upload carries independent pass feature flags")]
pub(crate) struct NaniteFrameUpload {
    pub pool_epoch: u64,
    pub pool_delta: Option<NanitePoolDelta>,
    pub pool_delta_spare: Option<NanitePoolDelta>,
    pub residency_words: Option<Vec<u32>>,
    pub stream_active: bool,
    pub hiz_enabled: bool,
    pub total_pages: u32,
    pub total_groups: u32,
    pub color_atlas_override: Option<(Vec<u8>, u32, u32)>,
    pub has_color_override: bool,
    pub lod_error_px: f32,
    pub sw_raster_tri_px: f32,
    pub instances_hash: u64,
    pub instances: Vec<GpuInstanceTransform>,
    pub materials: Vec<NaniteMaterialDesc>,
    pub candidates: Vec<[u32; 2]>,
    pub voxel_bricks: Vec<GpuVoxelBrick>,
    pub bone_matrices: Vec<[f32; 16]>,
    pub grass_cover: Vec<BoneDualQuat>,
    pub dyn_spheres: Vec<[f32; 4]>,
    pub has_work: bool,
    pub tracked_candidates: usize,
    pub tracked_batches: usize,
    pub pool_free_bytes: u64,
    pub pool_evictions: u64,
    pub bg_ready: u64,
    pub page_reqs: u32,
    pub stream_bytes: u64,
    pub relative_z: f32,
    pub parallel_half: f32,
    pub view_forward: [f32; 3],
}

impl NaniteFrameUpload {
    /// Reset per-frame slices while retaining heap capacities across frames to avoid
    /// per-frame `mmap`/`munmap` page faults on large `candidates` / `instances` buffers.
    pub(crate) fn clear_preserving_capacity(&mut self) {
        if let Some(mut delta) = self.pool_delta.take() {
            delta.clear_preserving_capacity();
            self.pool_delta_spare = Some(delta);
        }
        self.residency_words = None;
        self.stream_active = false;
        self.hiz_enabled = true;
        self.color_atlas_override = None;
        self.has_color_override = false;
        self.instances_hash = 0;
        self.instances.clear();
        self.materials.clear();
        self.candidates.clear();
        self.voxel_bricks.clear();
        self.bone_matrices.clear();
        self.grass_cover.clear();
        self.dyn_spheres.clear();
        self.has_work = false;
        self.tracked_candidates = 0;
        self.tracked_batches = 0;
        self.pool_free_bytes = 0;
        self.pool_evictions = 0;
        self.bg_ready = 0;
        self.page_reqs = 0;
        self.stream_bytes = 0;
    }
}

/// Persistent free-list GPU pool directory (with zero-stall LRU eviction) and
/// per-frame World -> Nanite scene assembler.
pub(crate) struct NaniteWorldCompiler {
    pool_epoch: u64,
    frame_seq: u64,
    pool_evictions: u64,
    runtime_budget_bytes: u64,
    geometry_settings: GeometrySettings,
    pool_map: FastMap<PoolKey, PoolEntry>,
    skin_meta_cache: FastMap<u64, CachedSkinnedMeta>,
    foliage_meta_cache: FastMap<u64, CachedFoliageMeta>,
    explicit_revision: Option<u64>,
    explicit_cache: Option<CachedExplicit>,
    cluster_alloc: FreeListSpanAllocator,
    vertex_alloc: FreeListSpanAllocator,
    index_alloc: FreeListSpanAllocator,
    pool_pages_len: u32,
    pool_groups_len: u32,
    pending_writes: PendingPoolWrites,
    idle_upload_frames: u64,
    stream: NaniteStreamManager,
    precomputed: PreparedVisibleClusters,
    warmup: NaniteWarmupWorker,
    growth_bytes: u64,
    prefetched_root_bytes: u64,
    frame_shapes: Vec<ShapeSubmission>,
    fixed_copies: Vec<usize>,
    frame_skinned: Vec<SkinnedSubmission>,
    frame_cooked: Vec<CookedSubmission>,
    frame_cooked_map: FastMap<(usize, [u32; 16]), usize>,
    frame_plants: Vec<PlantBatchSubmission>,
    frame_grass_cover: Vec<BoneDualQuat>,
    frame_materials: Vec<NaniteMaterialDesc>,
    frame_material_map: FastMap<[u32; 24], u32>,
    last_material: Option<([u32; 24], u32)>,
    frame_tracked_keys: FastSet<u64>,
    frame_build_deadline: Option<std::time::Instant>,
    frame_built_uncooked: usize,
}

impl Default for NaniteWorldCompiler {
    fn default() -> Self {
        Self {
            pool_epoch: 1,
            frame_seq: 0,
            pool_evictions: 0,
            runtime_budget_bytes: DEFAULT_RUNTIME_POOL_BUDGET_BYTES,
            geometry_settings: GeometrySettings::default(),
            pool_map: FastMap::default(),
            skin_meta_cache: FastMap::default(),
            foliage_meta_cache: FastMap::default(),
            explicit_revision: None,
            explicit_cache: None,
            cluster_alloc: FreeListSpanAllocator::default(),
            vertex_alloc: FreeListSpanAllocator::default(),
            index_alloc: FreeListSpanAllocator::default(),
            pool_pages_len: 0,
            pool_groups_len: 0,
            pending_writes: PendingPoolWrites::default(),
            idle_upload_frames: 0,
            stream: NaniteStreamManager::default(),
            precomputed: PreparedVisibleClusters::default(),
            warmup: NaniteWarmupWorker::default(),
            growth_bytes: u64::MAX,
            prefetched_root_bytes: 0,
            frame_shapes: Vec::new(),
            fixed_copies: Vec::new(),
            frame_skinned: Vec::new(),
            frame_cooked: Vec::new(),
            frame_cooked_map: FastMap::default(),
            frame_plants: Vec::new(),
            frame_grass_cover: Vec::new(),
            frame_materials: Vec::new(),
            frame_material_map: FastMap::default(),
            last_material: None,
            frame_tracked_keys: FastSet::default(),
            frame_build_deadline: None,
            frame_built_uncooked: 0,
        }
    }
}

// Account for texture uploads submitted after the heap query and leave room
// for growth of the backing buffers, transfer staging and lighting targets.
fn geometry_growth(vram: genos_load::VramBudget, texture_transfer: u64) -> u64 {
    let used = vram.heap_usage.max(vram.non_texture);
    vram.ceiling().saturating_sub(used).saturating_sub(texture_transfer) / 2
}

struct Prediction {
    eye: [f32; 3],
    forward: [f32; 3],
    moving: bool,
}

impl Prediction {
    fn new(
        eye: [f32; 3],
        look: [f32; 3],
        previous: Option<([f32; 3], [f32; 3])>,
        dt: f32,
        radius: f32,
    ) -> Self {
        let stationary = Self { eye, forward: look, moving: false };
        let Some((old_eye, old_look)) = previous else { return stationary };
        if !(0.001..=0.25).contains(&dt) {
            return stationary;
        }
        let delta: [f32; 3] = std::array::from_fn(|i| eye[i] - old_eye[i]);
        let speed = delta.iter().map(|x| x * x).sum::<f32>().sqrt() / dt;
        if speed > 150.0 {
            return stationary;
        }
        // Look ahead 150 ms into a turn and 600 ms along the travel
        // direction. Clamp displacement so reversing never loses the spawn ring.
        let lead = (radius * 0.4 / speed.max(0.01)).min(0.6) / dt;
        let forward: [f32; 3] = std::array::from_fn(|i| look[i] + (look[i] - old_look[i]) * (0.15 / dt));
        let norm = forward.iter().map(|x| x * x).sum::<f32>().sqrt().max(1.0);
        Self {
            eye: std::array::from_fn(|i| eye[i] + delta[i] * lead),
            forward: forward.map(|x| x / norm),
            moving: speed > 1.0 || norm > 1.001,
        }
    }

    fn score(&self, center: [f32; 3], frame: u64) -> f32 {
        let delta: [f32; 3] = std::array::from_fn(|i| center[i] - self.eye[i]);
        let distance = delta.iter().map(|x| x * x).sum::<f32>().sqrt();
        // Sweep all directions while stationary and every fourth moving frame.
        if !self.moving || frame.is_multiple_of(4) {
            return distance;
        }
        let projected = delta.into_iter().zip(self.forward).map(|(a, b)| a * b).sum::<f32>();
        distance - projected * 0.75
    }
}

impl NaniteWorldCompiler {
    /// Live (non-evicted) pooled geometry bytes across clusters, vertices, and indices.
    pub(crate) fn pool_live_bytes(&self) -> u64 {
        u64::from(self.cluster_alloc.live_elems())
            .saturating_mul(112)
            .saturating_add(u64::from(self.vertex_alloc.live_elems()).saturating_mul(48))
            .saturating_add(u64::from(self.index_alloc.live_elems()).saturating_mul(4))
    }

    /// Free-list + cooling recyclable bytes inside the persistent pool buffers.
    pub(crate) fn pool_free_bytes(&self) -> u64 {
        let c = u64::from(
            self.cluster_alloc
                .free_elems()
                .saturating_add(self.cluster_alloc.cooling_elems()),
        );
        let v = u64::from(
            self.vertex_alloc
                .free_elems()
                .saturating_add(self.vertex_alloc.cooling_elems()),
        );
        let i = u64::from(
            self.index_alloc
                .free_elems()
                .saturating_add(self.index_alloc.cooling_elems()),
        );
        c.saturating_mul(112)
            .saturating_add(v.saturating_mul(48))
            .saturating_add(i.saturating_mul(4))
    }

    /// True when at least one cooked `.gcook` v3 DAG with streamable pages is admitted.
    pub(crate) fn has_streamed_dags(&self) -> bool {
        self.stream.has_stream_pages()
    }

    /// Live cooked-DAG [`ClusterStreamStats`] telemetry.
    pub(crate) fn stream_stats(&self) -> ClusterStreamStats {
        self.stream.stats()
    }

    /// Override the cooked-DAG [`genos_load::ClusterStreamBudget`].
    pub(crate) fn set_stream_budget(&mut self, budget: genos_load::ClusterStreamBudget) {
        self.stream.set_budget(budget);
    }

    /// Update active [`GeometrySettings`] and dynamic runtime pool budget from GPU VRAM ceiling.
    pub(crate) fn configure_frame(
        &mut self,
        settings: GeometrySettings,
        vram: genos_load::VramBudget,
        texture_transfer: u64,
    ) {
        let vram_ceiling = vram.ceiling();
        self.growth_bytes = geometry_growth(vram, texture_transfer);
        self.geometry_settings = settings;
        self.stream.sync_settings(settings);
        let setting_bytes = u64::from(settings.max_resident_cluster_mb.max(1)) << 20;
        self.runtime_budget_bytes = if settings.max_resident_cluster_mb < 512 {
            setting_bytes
        } else if vram_ceiling > 0 {
            let auto_bytes = (vram_ceiling / 4)
                .clamp(MIN_RUNTIME_POOL_BUDGET_BYTES, MAX_AUTO_RUNTIME_POOL_BUDGET_BYTES);
            setting_bytes.max(auto_bytes)
        } else {
            setting_bytes.max(DEFAULT_RUNTIME_POOL_BUDGET_BYTES)
        };
        // Preserve the existing live set below the 90% LRU trigger. Visible
        // draws can still evict cold meshes as the active set moves.
        let live = self.pool_live_bytes();
        let ceiling = live.saturating_add(self.growth_bytes).max(live.saturating_mul(10) / 9 + 1);
        self.runtime_budget_bytes = self.runtime_budget_bytes.min(ceiling);
    }

    /// Ingest post-fence GPU [`GpuPageRequest`] feedback into the cooked `.gcook` v3 stream pool.
    pub(crate) fn process_gpu_feedback(&mut self, feedback: &[GpuPageRequest]) {
        let saved = self.stream.limit_uploads(self.growth_bytes);
        self.stream.process_feedback(
            feedback,
            self.warmup.threads(),
            self.frame_seq,
            &mut self.vertex_alloc,
            &mut self.index_alloc,
            &mut self.pending_writes,
        );
        self.stream.set_budget(saved);
        self.growth_bytes = self.growth_bytes.saturating_sub(self.stream.stats().bytes_uploaded_this_frame);
    }

    /// Re-attach an unconsumed `NaniteFrameUpload` (e.g. after a skipped `OUT_OF_DATE` resize
    /// frame) so its `pool_delta` is never lost before reaching the GPU.
    pub(crate) fn reclaim_unconsumed_frame(&mut self, mut frame: NaniteFrameUpload) -> NaniteFrameUpload {
        if let Some(delta) = frame.pool_delta.take() {
            if frame.pool_epoch == self.pool_epoch {
                self.pending_writes.prepend_delta(delta);
            }
        }
        frame.clear_preserving_capacity();
        frame
    }

    /// Evict coldest unreferenced runtime pool entries into the deferred free-list
    /// until `pool_live_bytes() <= target_bytes`. Never evicts entries used on the
    /// current frame or pinned entries, and never triggers a `pool_epoch` stall.
    pub(crate) fn evict_lru_to_target(&mut self, target_bytes: u64) -> u64 {
        let mut live = self.pool_live_bytes();
        if live <= target_bytes {
            return 0;
        }
        let mut victims: Vec<(u64, u64, PoolKey)> = self
            .pool_map
            .iter()
            .filter_map(|(&key, entry)| {
                if entry.pinned || entry.last_used_frame >= self.frame_seq {
                    return None;
                }
                Some((entry.last_used_frame, entry.bytes, key))
            })
            .collect();
        if victims.is_empty() {
            return 0;
        }
        victims.sort_unstable_by_key(|&(last_used, bytes, _)| (last_used, std::cmp::Reverse(bytes)));

        let mut freed_bytes = 0_u64;
        for (_, _, key) in victims {
            if live <= target_bytes {
                break;
            }
            let Some(entry) = self.pool_map.remove(&key) else {
                continue;
            };
            self.free_entry_spans(entry);
            freed_bytes = freed_bytes.saturating_add(entry.bytes);
            live = live.saturating_sub(entry.bytes);
            self.pool_evictions = self.pool_evictions.saturating_add(1);
            match key {
                PoolKey::Skinned(k) => {
                    self.skin_meta_cache.remove(&k);
                }
                PoolKey::FoliageTri(k) => {
                    self.foliage_meta_cache.remove(&k);
                    if let Some(v_entry) = self.pool_map.remove(&PoolKey::FoliageVoxel(k)) {
                        self.free_entry_spans(v_entry);
                        freed_bytes = freed_bytes.saturating_add(v_entry.bytes);
                        live = live.saturating_sub(v_entry.bytes);
                    }
                }
                PoolKey::FoliageVoxel(k) => {
                    self.foliage_meta_cache.remove(&k);
                    if let Some(t_entry) = self.pool_map.remove(&PoolKey::FoliageTri(k)) {
                        self.free_entry_spans(t_entry);
                        freed_bytes = freed_bytes.saturating_add(t_entry.bytes);
                        live = live.saturating_sub(t_entry.bytes);
                    }
                }
                PoolKey::Shape(_) => {}
            }
        }
        freed_bytes
    }

    fn free_entry_spans(&mut self, entry: PoolEntry) {
        self.cluster_alloc.free_deferred(
            PoolSpan {
                offset: entry.slice.cluster_base,
                len: entry.slice.cluster_count,
            },
            self.frame_seq,
        );
        self.vertex_alloc
            .free_deferred(entry.vertex_span, self.frame_seq);
        self.index_alloc
            .free_deferred(entry.index_span, self.frame_seq);
    }

    /// Explicit batch revisions are local to a world. Rebind them on return,
    /// while content-keyed meshes and cooked pages follow normal eviction.
    pub(crate) fn switch_layer(&mut self) {
        self.explicit_revision = None;
    }

    /// Drop all pooled geometry metadata and bump the pool epoch on a world switch.
    pub(crate) fn clear(&mut self) {
        self.pool_epoch = self.pool_epoch.wrapping_add(1).max(1);
        self.pool_map.clear();
        self.skin_meta_cache.clear();
        self.foliage_meta_cache.clear();
        self.explicit_revision = None;
        self.explicit_cache = None;
        self.cluster_alloc.clear();
        self.vertex_alloc.clear();
        self.index_alloc.clear();
        self.pool_pages_len = 0;
        self.pool_groups_len = 0;
        self.pending_writes.clear();
        self.idle_upload_frames = 0;
        self.stream.clear();
        self.prefetched_root_bytes = 0;
        self.precomputed.shapes.clear();
        self.precomputed.skinned.clear();
        self.precomputed.plants.clear();
        self.warmup.reset();
        self.frame_shapes.clear();
        self.fixed_copies.clear();
        self.frame_skinned.clear();
        self.frame_cooked.clear();
        self.frame_cooked_map.clear();
        self.frame_plants.clear();
        self.frame_grass_cover.clear();
        self.frame_materials.clear();
        self.frame_material_map.clear();
        self.last_material = None;
        self.frame_tracked_keys.clear();
    }

    fn append_clusters_to_pool(
        &mut self,
        clusters: &[GpuClusterRecord],
        vertices: &[NaniteClusterVertex],
        indices: &[u32],
        preserve_local_material: bool,
    ) -> AllocatedSpans {
        if clusters.is_empty() {
            return AllocatedSpans::default();
        }
        let needed_bytes = cluster_payload_bytes(clusters.len(), vertices.len(), indices.len());
        let add_vertex_bytes = u64::try_from(vertices.len()).unwrap_or(0).saturating_mul(48);
        let vertex_high_bytes = u64::from(self.vertex_alloc.high_water()).saturating_mul(48);
        let over_budget = self.pool_live_bytes().saturating_add(needed_bytes) > self.runtime_budget_bytes;
        let over_vertex_ssbo = vertex_high_bytes.saturating_add(add_vertex_bytes) > MAX_POOL_VERTEX_BYTES;
        if over_budget || over_vertex_ssbo {
            let target = if over_budget {
                self.runtime_budget_bytes.saturating_sub(needed_bytes)
            } else {
                self.pool_live_bytes()
                    .saturating_sub(needed_bytes.max(64 << 20))
            };
            self.evict_lru_to_target(target);
        }

        let cluster_count = u32::try_from(clusters.len()).unwrap_or(0);
        let vert_count = u32::try_from(vertices.len()).unwrap_or(0);
        let idx_count = u32::try_from(indices.len()).unwrap_or(0);

        let cluster_span = self.cluster_alloc.allocate(cluster_count);
        let vertex_span = self.vertex_alloc.allocate(vert_count);
        let index_span = self.index_alloc.allocate(idx_count);

        let page_base = self.pool_pages_len;
        let group_base = self.pool_groups_len;

        let mut max_page = 0_u32;
        let mut max_group = 0_u32;
        let mut any_group = false;
        let v_off = vertex_span.offset;
        let i_off = index_span.offset;
        self.pending_writes.push_clusters_iter(
            cluster_span.offset,
            clusters.len(),
            clusters.iter().map(|&orig| {
                max_page = max_page.max(orig.page_id);
                let mut rec = orig;
                rec.vertex_offset = rec.vertex_offset.saturating_add(v_off);
                rec.index_offset = rec.index_offset.saturating_add(i_off);
                if !preserve_local_material {
                    rec.material_id = 0;
                }
                rec.page_id = rec.page_id.saturating_add(page_base);
                if rec.child_group_id != INVALID_GPU_ID {
                    max_group = max_group.max(orig.child_group_id);
                    any_group = true;
                    rec.child_group_id = rec.child_group_id.saturating_add(group_base);
                }
                rec
            }),
        );
        self.pending_writes.push_vertices(vertex_span.offset, vertices);
        self.pending_writes.push_indices(index_span.offset, indices);

        self.pool_pages_len = self.pool_pages_len.saturating_add(max_page.saturating_add(1));
        if any_group {
            self.pool_groups_len = self.pool_groups_len.saturating_add(max_group.saturating_add(1));
        }

        AllocatedSpans {
            slice: PoolSlice {
                cluster_base: cluster_span.offset,
                cluster_count: cluster_span.len,
            },
            vertex_span,
            index_span,
        }
    }

    /// Reset per-frame staging lists, reclaim cooled free-list spans, and proactively
    /// evict coldest unused runtime entries if live bytes approach the VRAM budget.
    #[cfg(test)]
    pub(crate) fn begin_frame(&mut self) {
        self.begin_frame_with_budget(None);
    }

    pub(crate) fn begin_frame_with_budget(&mut self, budget: Option<std::time::Duration>) {
        self.frame_build_deadline = budget.and_then(|d| std::time::Instant::now().checked_add(d));
        self.frame_built_uncooked = 0;
        self.frame_seq = self.frame_seq.saturating_add(1);
        self.cluster_alloc.tick(self.frame_seq);
        self.vertex_alloc.tick(self.frame_seq);
        self.index_alloc.tick(self.frame_seq);
        let high_water_mark = self.runtime_budget_bytes.saturating_mul(90) / 100;
        if self.pool_live_bytes() > high_water_mark {
            let low_water_mark = self.runtime_budget_bytes.saturating_mul(78) / 100;
            self.evict_lru_to_target(low_water_mark);
        }
        self.frame_shapes.clear();
        self.fixed_copies.clear();
        self.frame_skinned.clear();
        self.frame_cooked.clear();
        self.frame_cooked_map.clear();
        self.frame_plants.clear();
        self.frame_grass_cover.clear();
        self.frame_materials.clear();
        self.frame_material_map.clear();
        self.last_material = None;
        self.frame_tracked_keys.clear();
        self.precomputed.shapes.clear();
        self.precomputed.skinned.clear();
        self.precomputed.plants.clear();
    }

    /// Rigid shapes that required runtime cluster construction this frame.
    pub(crate) fn uncooked_builds(&self) -> usize {
        self.frame_built_uncooked
    }

    /// Reuse the packing workers to cluster newly visible geometry
    /// before the serial draw loop inserts them in deterministic draw order.
    pub(crate) fn prepare_visible_misses(
        &mut self,
        world: &World,
        draws: &[PackedDraw],
        draw_objects: &[usize],
        draw_skins: &[(u32, u32)],
        ranges: &[CopyRanges],
        memory: &mut FrameMemory,
    ) {
        let threads = self.warmup.threads();
        let pool_map = &self.pool_map;
        let skin_cache = &self.skin_meta_cache;
        let foliage_cache = &self.foliage_meta_cache;
        self.precomputed = prepare_visible_clusters(
            world,
            draws,
            draw_objects,
            draw_skins,
            ranges,
            memory,
            |key| pool_map.contains_key(&PoolKey::Shape(key)),
            |skey| skin_cache.contains_key(&skey),
            |pkey| foliage_cache.contains_key(&pkey),
            threads,
            self.frame_build_deadline,
        );
        self.frame_built_uncooked += self.precomputed.shapes.len();
        self.stream.prepare_roots(
            draw_objects.iter().filter_map(|&index| world.cooked_dag(index)),
            threads,
        );
    }

    /// Background scenery warmup for approaching offscreen Nanite meshes and terrain patches.
    /// Drains ready results into the free-list pool within a per-frame speculative cap and
    /// enqueues new jobs off-thread within a 1 ms render-thread budget and VRAM headroom.
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "background warmup requires world, camera/matrix, radius, memory, shape keys, and VRAM budget"
    )]
    pub(crate) fn warm_scenery(
        &mut self,
        world: &World,
        eye: [f32; 3],
        radius: f32,
        matrix: &[f32; 16],
        memory: &mut FrameMemory,
        shape_keys: &mut [Option<u64>],
        frame_dt: f32,
    ) {
        if radius <= 0.0 || world.objects.is_empty() {
            return;
        }
        let world_id = world.identity();
        let look = [matrix[3], matrix[7], matrix[11]];
        let previous = self.warmup.previous_view.replace((eye, look));
        let prediction = Prediction::new(eye, look, previous, frame_dt, radius);
        // Roots cannot be evicted individually. Limit speculative roots over
        // the entire world lifetime, even when the player travels continuously.
        let root_cap = (self.runtime_budget_bytes / 16).min(64 << 20);
        let spec_cap_bytes = self.runtime_budget_bytes.saturating_mul(80) / 100;
        if self.growth_bytes < 128 << 20 || self.pool_live_bytes() >= spec_cap_bytes {
            return;
        }
        let per_frame_spec = if self.runtime_budget_bytes <= 2 << 30 {
            6 << 20
        } else {
            24 << 20
        };

        let spare = UPLOAD_TARGET.saturating_sub(self.pending_writes.upload_bytes());
        if spare == 0 {
            return;
        }
        // Step 1: drain completed background jobs without blocking.
        let mut ready_batch = Vec::new();
        let live_start = self.pool_live_bytes();
        let mut projected_live = live_start;
        self.warmup.drain_ready(world_id, spare.min(per_frame_spec), |ready| {
            if projected_live.saturating_add(ready.bytes) > spec_cap_bytes.min(live_start.saturating_add(per_frame_spec)) {
                return false;
            }
            projected_live = projected_live.saturating_add(ready.bytes);
            ready_batch.push(ready);
            true
        });
        for ready in ready_batch {
            let pool_key = PoolKey::Shape(ready.key);
            if let Some(slot) = shape_keys.get_mut(ready.object_index) {
                *slot = Some(ready.key);
            }
            if self.pool_map.contains_key(&pool_key) || ready.built.clusters.is_empty() {
                continue;
            }
            let alloc = self.append_clusters_to_pool(
                &ready.built.clusters,
                &ready.built.vertices,
                &ready.built.indices,
                false,
            );
            self.pool_map.insert(
                pool_key,
                PoolEntry {
                    slice: alloc.slice,
                    vertex_span: alloc.vertex_span,
                    index_span: alloc.index_span,
                    bytes: ready.bytes,
                    last_used_frame: self.frame_seq,
                    pinned: false,
                },
            );
        }

        // Step 2: scan rotating window and enqueue approaching unseen Nanite objects.
        let limit = spec_cap_bytes.min(live_start.saturating_add(per_frame_spec));
        if self.pool_live_bytes() >= limit || self.pending_writes.upload_bytes() >= UPLOAD_TARGET {
            return;
        }

        let start = std::time::Instant::now();
        let scan_count = world.objects.len().min(4096);
        let mut candidates: Vec<(f32, usize)> = Vec::with_capacity(64);
        for _ in 0..scan_count {
            let index = self.warmup.scan_cursor % world.objects.len();
            if index == 0 {
                self.stream.begin_root_scan();
            }
            self.warmup.scan_cursor = index + 1;
            // Copies request the same root page. One fixed member per
            // primitive is enough for the speculative walk.
            if let Some(&prototype) = world.terrain_prototypes.get(index) {
                if prototype != usize::MAX && prototype != index
                    && world.fixed_scenery[index].is_some() && world.fixed_scenery[prototype].is_some()
                {
                    continue;
                }
            }
            let object = &world.objects[index];
            if object.hidden {
                continue;
            }
            if shape_keys
                .get(index)
                .copied()
                .flatten()
                .is_some_and(|k| {
                    self.pool_map.contains_key(&PoolKey::Shape(k)) || self.warmup.is_in_flight(k)
                })
            {
                continue;
            }
            let b = object.bounds;
            if (0..3).any(|i| (b.center[i] - prediction.eye[i]).abs() > radius + b.half[i]) {
                continue;
            }
            if !matches!(
                &object.kind,
                DrawKind::Mesh { .. } | DrawKind::Terrain { .. }
            ) || !object_is_nanite_eligible(world, object)
            {
                continue;
            }
            if let DrawKind::Mesh { surface, .. } = &object.kind {
                if surface.is_some_and(|slot| world.plants.contains_key(&slot)) {
                    continue;
                }
            }
            let score = prediction.score(b.center, self.frame_seq);
            let priority = if let Some(dag) = world.cooked_dag(index) {
                // Drain completed work before distance-ordered candidates
                // exhaust the time slice. All upload limits still apply.
                match self.stream.prefetch_root(dag) {
                    RootPrefetch::Ready => -1.,
                    RootPrefetch::Small if self.prefetched_root_bytes < root_cap => score * 0.5,
                    RootPrefetch::Small | RootPrefetch::Skip => continue,
                }
            } else if matches!(&object.kind, DrawKind::Mesh { vertices, .. } if vertices.len() >= 32_768) {
                // A large uncooked mesh can take the entire visible build
                // window on its own. Queue it ahead of small nearby work.
                -0.5
            } else {
                score
            };
            candidates.push((priority, index));
        }
        candidates.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));

        while start.elapsed() < std::time::Duration::from_millis(1) {
            let Some((_, index)) = candidates.pop() else {
                break;
            };
            if let Some(dag) = world.cooked_dag(index) {
                // Prefetch must price a compact root without expanding it on every frame.
                let mut bytes = cluster_payload_bytes(dag.clusters.len(), 0, 0);
                for h in dag.clusters.iter().filter(|h| h.page_id == dag.root_page.page_id) {
                    bytes += cluster_payload_bytes(0, usize::from(h.vertex_count), 3 * usize::from(h.triangle_count));
                }
                if self.pending_writes.upload_bytes() < UPLOAD_TARGET
                    && !self.stream.contains(dag)
                    && self.pool_live_bytes().saturating_add(bytes) <= limit
                    && self.prefetched_root_bytes.saturating_add(bytes) <= root_cap
                {
                    self.prefetched_root_bytes += bytes;
                    self.stream.get_or_admit_dag(
                        dag,
                        self.frame_seq,
                        &mut self.cluster_alloc,
                        &mut self.vertex_alloc,
                        &mut self.index_alloc,
                        &mut self.pending_writes,
                        &mut self.pool_pages_len,
                        &mut self.pool_groups_len,
                    );
                }
                continue;
            }
            if !self.warmup.has_room() {
                continue;
            }
            let Some(object) = world.objects.get(index) else {
                continue;
            };
            let Some(PackedDraw::Shape {
                key,
                cutoff,
                material_flags,
                source,
                ..
            }) = pack_draw(world, index, object, eye, None, [1.0; 3], memory)
            else {
                continue;
            };
            if !packed_shape_is_nanite_eligible(material_flags, cutoff) {
                continue;
            }
            if let Some(slot) = shape_keys.get_mut(index) {
                *slot = Some(key);
            }
            if self.pool_map.contains_key(&PoolKey::Shape(key)) || self.warmup.is_in_flight(key) {
                continue;
            }
            let job_kind = match &object.kind {
                DrawKind::Terrain { patch, .. } => BgJobKind::Terrain {
                    patch: patch.clone(),
                    morphed: !patch.is_regional(),
                },
                DrawKind::Mesh { .. } => {
                    let ShapeSource::MeshRef { shade, .. } = source else {
                        continue;
                    };
                    let has_occlusion = (material_flags & (1 << 26)) != 0;
                    BgJobKind::Mesh {
                        kind: object.kind.clone(),
                        shade,
                        occlusion: world.mesh_occlusion(&object.kind).cloned(),
                        has_occlusion,
                    }
                }
                DrawKind::Fixed(_)
                | DrawKind::SkinnedMesh { .. }
                | DrawKind::Particles { .. }
                | DrawKind::Shader { .. } => continue,
            };
            let _ = self.warmup.send(BgJob {
                world_id,
                key,
                object_index: index,
                kind: job_kind,
            });
        }
    }

    #[inline]
    fn intern_frame_material(&mut self, mat: NaniteMaterialDesc) -> u32 {
        let key = material_key(mat);
        if let Some((last_key, last_idx)) = self.last_material {
            if last_key == key {
                return last_idx;
            }
        }
        let idx = if let Some(&existing) = self.frame_material_map.get(&key) {
            existing
        } else {
            let new_idx = u32::try_from(self.frame_materials.len()).unwrap_or(0);
            self.frame_materials.push(mat);
            self.frame_material_map.insert(key, new_idx);
            new_idx
        };
        self.last_material = Some((key, idx));
        idx
    }

    /// True when any terrain shape submitted this frame references a `grass_cover` disc index.
    pub(crate) fn needs_grass_cover(&self) -> bool {
        self.frame_shapes.iter().any(|s| s.grass_cover != 0)
    }

    /// The cover index is shared by all terrain patches. Upload only that tree,
    /// not unrelated placements and skeletons sharing the legacy palette.
    pub(crate) fn set_grass_cover(&mut self, nodes: &[BoneDualQuat]) {
        self.frame_grass_cover.clear();
        self.frame_grass_cover.extend_from_slice(nodes);
        for shape in &mut self.frame_shapes {
            if shape.grass_cover != 0 {
                shape.grass_cover = 1;
            }
        }
    }

    /// Push one instanced foliage/plant species batch into Nanite (near/mid `128v/128t`
    /// clusters with 4-bone skeletal dynamic wind + distant 4x4x4 `GpuVoxelBrick`s).
    /// Returns the number of placements accepted.
    pub(crate) fn push_plant_batch(&mut self, world: &World, input: &NanitePlantInput<'_>) -> usize {
        if input.placements.is_empty() {
            return 0;
        }
        let Some(DrawKind::Mesh {
            vertices,
            normals,
            colors,
            surface,
            ..
        }) = input.obj_index.and_then(|i| world.objects.get(i)).map(|o| &o.kind)
        else {
            return 0;
        };
        if vertices.is_empty() {
            return 0;
        }

        let material = NaniteMaterialDesc::from_world_surface(
            input.color,
            input.emission,
            [0.0; 4],
            [0.0; 4],
            input.roughness,
            input.metallic,
            input.material_flags | MAT_BASE | MAT_PBR,
            true,
            0.0,
        );

        let grass = surface.and_then(|slot| world.plants.get(&slot)).is_some_and(|b| b.grass);
        let is_branched = input.branches.head > 0 || input.branches.tail > 0;
        let total = input.placements.len();
        if !is_branched {
            return self.push_plant_slice(
                input.key,
                vertices,
                normals,
                colors,
                input.object_id,
                material,
                input.placements,
                input.eye,
                grass,
            );
        }

        let alt_count = usize::try_from(input.branches.alternate).unwrap_or(0).min(total);
        let orig_count = total.saturating_sub(alt_count);
        let head = usize::try_from(input.branches.head).unwrap_or(0).min(vertices.len());
        let tail = usize::try_from(input.branches.tail).unwrap_or(0).min(vertices.len());
        let orig_end = vertices.len().saturating_sub(tail);

        let mut accepted = 0_usize;
        if orig_count > 0 && orig_end > 0 {
            accepted += self.push_plant_slice(
                input.key ^ 0x51A0_0001,
                &vertices[..orig_end],
                &normals[..orig_end.min(normals.len())],
                &colors[..orig_end.min(colors.len())],
                input.object_id,
                material,
                &input.placements[..orig_count],
                input.eye,
                grass,
            );
        }
        if alt_count > 0 && head < vertices.len() {
            accepted += self.push_plant_slice(
                input.key ^ 0x51A0_0002,
                &vertices[head..],
                &normals[head.min(normals.len())..],
                &colors[head.min(colors.len())..],
                input.object_id,
                material,
                &input.placements[orig_count..],
                input.eye,
                grass,
            );
        }
        accepted
    }

    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "internal helper caches one foliage species slice and splits near clusters vs distant voxels"
    )]
    fn push_plant_slice(
        &mut self,
        cache_key: u64,
        vertices: &[[f32; 3]],
        normals: &[[f32; 3]],
        colors: &[[f32; 3]],
        object_id: u32,
        material: NaniteMaterialDesc,
        placements: &[BoneDualQuat],
        eye: [f32; 3],
        grass: bool,
    ) -> usize {
        if self.foliage_meta_cache.contains_key(&cache_key) {
            if let Some(entry) = self.pool_map.get_mut(&PoolKey::FoliageTri(cache_key)) {
                entry.last_used_frame = self.frame_seq;
            }
            if let Some(entry) = self.pool_map.get_mut(&PoolKey::FoliageVoxel(cache_key)) {
                entry.last_used_frame = self.frame_seq;
            }
        } else {
            let built = self
                .precomputed
                .plants
                .remove(&cache_key)
                .unwrap_or_else(|| build_foliage_clusters(vertices, normals, colors, 0));
            let tri_alloc = self.append_clusters_to_pool(
                &built.clusters,
                &built.vertices,
                &built.indices,
                false,
            );
            let voxel_alloc = if built.voxel_brick.occupied_count() > 0 {
                Some(self.append_clusters_to_pool(&[built.voxel_cluster], &[], &[], false))
            } else {
                None
            };
            let tri_bytes = cluster_payload_bytes(
                built.clusters.len(),
                built.vertices.len(),
                built.indices.len(),
            );
            self.pool_map.insert(
                PoolKey::FoliageTri(cache_key),
                PoolEntry {
                    slice: tri_alloc.slice,
                    vertex_span: tri_alloc.vertex_span,
                    index_span: tri_alloc.index_span,
                    bytes: tri_bytes,
                    last_used_frame: self.frame_seq,
                    pinned: false,
                },
            );
            let voxel_cluster_idx = voxel_alloc.map(|va| {
                self.pool_map.insert(
                    PoolKey::FoliageVoxel(cache_key),
                    PoolEntry {
                        slice: va.slice,
                        vertex_span: va.vertex_span,
                        index_span: va.index_span,
                        bytes: 112,
                        last_used_frame: self.frame_seq,
                        pinned: false,
                    },
                );
                va.slice.cluster_base
            });
            self.foliage_meta_cache.insert(
                cache_key,
                CachedFoliageMeta {
                    tri_slice: tri_alloc.slice,
                    voxel_cluster_idx,
                    voxel_brick: built.voxel_brick,
                    avg_color: built.avg_color,
                },
            );
        }
        let Some(meta) = self.foliage_meta_cache.get(&cache_key) else {
            return 0;
        };
        let has_clusters = meta.tri_slice.cluster_count > 0;
        let has_voxels = meta.voxel_cluster_idx.is_some();
        if !has_clusters && !has_voxels {
            return 0;
        }

        let mut tri_placements = Vec::with_capacity(placements.len());
        let mut voxel_placements = Vec::new();
        for rec in placements {
            let root = [rec.real[0], rec.real[1], rec.real[2]];
            let height = rec.real[3].max(1.0e-3);
            let cos_yaw = rec.dual[0];
            let sin_yaw = rec.dual[1];
            let dx = root[0] - eye[0];
            let dy = root[1] - eye[1];
            let dz = root[2] - eye[2];
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            // Wide grass patches already have sparse, coarse triangle LODs.
            // Cubic crown voxels would turn those blades into solid walls.
            let use_voxel = !grass && has_voxels && {
                let voxel_switch_m = (220.0 * height).max(80.0);
                dist > voxel_switch_m
            };
            let item = PlantPlacement {
                root,
                height,
                cos_yaw,
                sin_yaw,
                settled: grass && dist > 260.,
                wind_base: wind_bucket_base(root, cos_yaw, sin_yaw),
            };
            if use_voxel {
                voxel_placements.push(item);
            } else if has_clusters {
                tri_placements.push(item);
            } else if has_voxels {
                voxel_placements.push(item);
            }
        }
        let accepted = tri_placements.len() + voxel_placements.len();
        if accepted == 0 {
            return 0;
        }
        self.frame_plants.push(PlantBatchSubmission {
            cache_key,
            object_id,
            material,
            tri_placements,
            voxel_placements,
        });
        accepted
    }

    /// Route an eligible rigid or skinned `PackedDraw::Shape` into Nanite. Returns `true` if accepted.
    pub(crate) fn push_packed_shape(&mut self, world: &World, input: &NanitePackedShape<'_>) -> bool {
        let crate::pack::PackedDraw::Shape {
            key,
            model,
            color,
            emission,
            color_rect,
            normal_rect,
            cutoff,
            roughness,
            metallic,
            material_flags,
            source,
        } = input.draw
        else {
            return false;
        };
        if !packed_shape_is_nanite_eligible(*material_flags, *cutoff) {
            return false;
        }
        let two_sided = match source {
            ShapeSource::MeshRef { shade, .. } | ShapeSource::Refined { shade, .. } => *shade > 1.15,
            ShapeSource::Baked(verts) => verts.first().is_some_and(|v| v.shade > 1.15),
            ShapeSource::Floor { .. }
            | ShapeSource::Ceiling { .. }
            | ShapeSource::Box { .. }
            | ShapeSource::Cylinder { .. } => false,
        };
        let object = input.obj_index.and_then(|i| world.objects.get(i));
        if let Some(DrawKind::SkinnedMesh { skin, hidden, .. }) = object.map(|o| &o.kind) {
            self.push_skinned_shape(
                world,
                &NaniteSkinnedInput {
                    key: *key,
                    model: *model,
                    object_id: input.object_id,
                    color: *color,
                    emission: *emission,
                    color_rect: *color_rect,
                    normal_rect: *normal_rect,
                    cutoff: *cutoff,
                    roughness: *roughness,
                    metallic: *metallic,
                    material_flags: *material_flags,
                    two_sided,
                    skin_base: input.skin_base,
                    skin_count: input.skin_count,
                    skin_slot: *skin,
                    hidden,
                    source,
                },
            );
            return true;
        }
        let tracked = input.opaque_batch_track
            && object.is_some_and(|o| distant_rigid(o, input.eye, *material_flags));
        let first = self.frame_shapes.len();
        self.push_rigid_shape(
            world,
            &NaniteRigidInput {
                key: *key,
                model: *model,
                object_id: input.object_id,
                color: *color,
                emission: *emission,
                color_rect: *color_rect,
                normal_rect: *normal_rect,
                cutoff: *cutoff,
                roughness: *roughness,
                metallic: *metallic,
                material_flags: *material_flags,
                two_sided,
                tracked,
                grass_cover: if input.skin_count == 0 && (*material_flags & MAT_TERRAIN) != 0 {
                    input.skin_base
                } else {
                    0
                },
                obj_index: input.obj_index,
                source,
            },
        );
        if let Some(&source) = self.frame_shapes.get(first) {
            let start = self.fixed_copies.len();
            self.fixed_copies.reserve(input.copies.len());
            let slots = if input.copies.is_empty() { &[][..] } else { &world.scenery_index().slots };
            for &index in input.copies {
                let slot = slots[index];
                if slot != usize::MAX {
                    self.fixed_copies.push(slot);
                    continue;
                }
                let object = &world.objects[index];
                let DrawKind::Mesh { pose, .. } = &object.kind else { continue };
                self.frame_shapes.push(ShapeSubmission {
                    model: *pose,
                    tracked: input.opaque_batch_track && distant_rigid(object, input.eye, *material_flags),
                    ..source
                });
            }
            let shape = &mut self.frame_shapes[first];
            shape.copies = terrain::Copies {
                start, end: self.fixed_copies.len(),
                track: input.opaque_batch_track && !shape.viewmodel,
            };
            if input.grouped {
                shape.leader = input.obj_index;
            }
        }
        true
    }

    /// Push one eligible rigid opaque or alpha-masked `PackedDraw::Shape` for the current frame.
    #[expect(clippy::too_many_lines, reason = "rigid submission handles cooked streaming, terrain morph, and time-sliced un-cooked paths")]
    pub(crate) fn push_rigid_shape(&mut self, world: &World, input: &NaniteRigidInput<'_>) {
        let has_occlusion = (input.material_flags & (1 << 26)) != 0;
        let occlusion_rect = if has_occlusion {
            input
                .obj_index
                .and_then(|i| world.objects.get(i))
                .and_then(|o| world.mesh_occlusion(&o.kind))
                .map_or([0.0; 4], |m| m.rect.map(f32::from))
        } else {
            [0.0; 4]
        };
        let material = NaniteMaterialDesc::from_world_surface(
            input.color,
            input.emission,
            input.color_rect,
            input.normal_rect,
            input.roughness,
            input.metallic,
            input.material_flags,
            input.two_sided,
            input.cutoff,
        )
        .with_occlusion_rect(occlusion_rect);

        let viewmodel = (input.material_flags & crate::world::MAT_VIEWMODEL) != 0;
        // Fast path: cooked `.gcook` v3 ClusterDag attached to this object (root-first streaming).
        if let Some(dag) = input.obj_index.and_then(|i| world.cooked_dag(i)) {
            let dag_addr = std::ptr::from_ref(dag.as_ref()).addr();
            let model_bits = input.model.map(f32::to_bits);
            if let Some(&slot) = self.frame_cooked_map.get(&(dag_addr, model_bits)) {
                if let Some(existing) = self.frame_cooked.get_mut(slot) {
                    existing.materials.push(material);
                    existing.two_sided |= input.two_sided;
                    existing.viewmodel |= viewmodel;
                }
                return;
            }
            let slice = self.stream.get_or_admit_dag(
                dag,
                self.frame_seq,
                &mut self.cluster_alloc,
                &mut self.vertex_alloc,
                &mut self.index_alloc,
                &mut self.pending_writes,
                &mut self.pool_pages_len,
                &mut self.pool_groups_len,
            );
            if slice.cluster_count == 0 {
                return;
            }
            // A terrain batch owns one primitive DAG. Its instances need
            // one material each, independent of coincident node transforms.
            if input.obj_index.and_then(|i| world.terrain_prototypes.get(i)).is_some_and(|&id| id != usize::MAX) {
                let mat_idx = self.intern_frame_material(material);
                self.frame_shapes.push(ShapeSubmission {
                    copies: terrain::Copies::default(), leader: None,
                    cache_key: input.key, slice, model: input.model, object_id: input.object_id,
                    mat_idx, two_sided: input.two_sided, tracked: input.tracked, viewmodel,
                    grass_cover: input.grass_cover,
                });
                return;
            }
            let slot = self.frame_cooked.len();
            self.frame_cooked.push(CookedSubmission {
                slice,
                model: input.model,
                object_id: input.object_id,
                two_sided: input.two_sided,
                viewmodel,
                materials: vec![material],
            });
            self.frame_cooked_map.insert((dag_addr, model_bits), slot);
            return;
        }

        // Runtime-clustered path: Fixed floors/ceilings/walls/solids, un-cooked glTFs, terrain, shaders.
        // Terrain morphs dynamically on the GPU (`vis_hw.vert`, `cluster_sw_raster.comp`, `vis_shade.comp`)
        // via `material.normal_atlas_rect.w = -blend`, so each terrain patch is pooled ONCE by `input.key`.
        let terrain_kind = if (input.material_flags & MAT_TERRAIN) != 0 {
            input
                .obj_index
                .and_then(|i| world.objects.get(i))
                .map_or(TerrainKind::None, |o| match &o.kind {
                    DrawKind::Terrain { patch, .. } => {
                        if patch.is_regional() {
                            TerrainKind::Regional
                        } else {
                            TerrainKind::Morphed
                        }
                    }
                    DrawKind::Fixed(_)
                    | DrawKind::Mesh { .. }
                    | DrawKind::SkinnedMesh { .. }
                    | DrawKind::Shader { .. }
                    | DrawKind::Particles { .. } => TerrainKind::None,
                })
        } else {
            TerrainKind::None
        };
        let cache_key = input.key;
        let pool_key = PoolKey::Shape(cache_key);
        let slice = if let Some(existing) = self.pool_map.get_mut(&pool_key) {
            existing.last_used_frame = self.frame_seq;
            existing.slice
        } else {
            let built = if let Some(ready) = self.precomputed.shapes.remove(&cache_key) {
                ready
            } else {
                if terrain_kind == TerrainKind::None
                    && self.frame_built_uncooked > 0
                    && self.frame_build_deadline.is_some_and(|d| std::time::Instant::now() >= d)
                {
                    return;
                }
                self.frame_built_uncooked += 1;
                build_cached_shape(world, input.source, terrain_kind, has_occlusion)
            };
            let bytes = cluster_payload_bytes(
                built.clusters.len(),
                built.vertices.len(),
                built.indices.len(),
            );
            let alloc = self.append_clusters_to_pool(
                &built.clusters,
                &built.vertices,
                &built.indices,
                false,
            );
            self.pool_map.insert(
                pool_key,
                PoolEntry {
                    slice: alloc.slice,
                    vertex_span: alloc.vertex_span,
                    index_span: alloc.index_span,
                    bytes,
                    last_used_frame: self.frame_seq,
                    pinned: false,
                },
            );
            alloc.slice
        };
        if slice.cluster_count == 0 {
            return;
        }
        let mat_idx = self.intern_frame_material(material);
        self.frame_shapes.push(ShapeSubmission {
            copies: terrain::Copies::default(), leader: None,
            cache_key,
            slice,
            model: input.model,
            object_id: input.object_id,
            mat_idx,
            two_sided: input.two_sided,
            tracked: input.tracked,
            viewmodel,
            grass_cover: input.grass_cover,
        });
    }

    /// Push one eligible GPU-skinned `DrawKind::SkinnedMesh` for the current frame.
    pub(crate) fn push_skinned_shape(&mut self, world: &World, input: &NaniteSkinnedInput<'_>) {
        let material = NaniteMaterialDesc::from_world_surface(
            input.color,
            input.emission,
            input.color_rect,
            input.normal_rect,
            input.roughness,
            input.metallic,
            input.material_flags,
            input.two_sided,
            input.cutoff,
        );
        let cache_key = fold_hidden_key(input.key, input.hidden);
        if !self.skin_meta_cache.contains_key(&cache_key) {
            let built = self
                .precomputed
                .skinned
                .remove(&cache_key)
                .unwrap_or_else(|| build_cached_skinned_shape(world, input.source, input.hidden));
            let bytes = cluster_payload_bytes(
                built.clusters.len(),
                built.vertices.len(),
                built.indices.len(),
            );
            let alloc = self.append_clusters_to_pool(
                &built.clusters,
                &built.vertices,
                &built.indices,
                false,
            );
            let bind_spheres: Vec<[f32; 4]> =
                built.clusters.iter().map(|c| c.bounds_center_radius).collect();
            self.pool_map.insert(
                PoolKey::Skinned(cache_key),
                PoolEntry {
                    slice: alloc.slice,
                    vertex_span: alloc.vertex_span,
                    index_span: alloc.index_span,
                    bytes,
                    last_used_frame: self.frame_seq,
                    pinned: false,
                },
            );
            self.skin_meta_cache.insert(
                cache_key,
                CachedSkinnedMeta {
                    pose: None,
                    slice: alloc.slice,
                    bind_spheres,
                    skin_bounds: built.skin_bounds,
                },
            );
        } else if let Some(entry) = self.pool_map.get_mut(&PoolKey::Skinned(cache_key)) {
            entry.last_used_frame = self.frame_seq;
        }
        let Some(meta) = self.skin_meta_cache.get_mut(&cache_key) else {
            return;
        };
        if meta.slice.cluster_count == 0 {
            return;
        }
        let slice = meta.slice;
        let expanded_spheres = pose_spheres(
            meta,
            world.skins.get(input.skin_slot).map(Vec::as_slice),
            world.correctives.get(&input.skin_slot),
        );
        let mat_idx = self.intern_frame_material(material);
        self.frame_skinned.push(SkinnedSubmission {
            cache_key,
            slice,
            model: input.model,
            object_id: input.object_id,
            mat_idx,
            two_sided: input.two_sided,
            viewmodel: (input.material_flags & crate::world::MAT_VIEWMODEL) != 0,
            skin_base: input.skin_base,
            skin_count: input.skin_count,
            expanded_spheres,
        });
    }

    /// Assemble the lightweight per-frame upload payload and drain any incremental
    /// pool append delta for newly-seen geometry.
    #[expect(clippy::too_many_lines, reason = "frame assembly merges rigid, skinned, cooked, foliage, and explicit batches")]
    pub(crate) fn finish_frame(
        &mut self,
        world: &World,
        eye: [f32; 3],
        relative_z: f32,
        parallel_half: f32,
        view_forward: [f32; 3],
        recycle: Option<NaniteFrameUpload>,
    ) -> NaniteFrameUpload {
        let mut out = recycle.unwrap_or_default();
        out.clear_preserving_capacity();
        out.pool_epoch = self.pool_epoch;
        out.total_pages = self.pool_pages_len;
        out.total_groups = self.pool_groups_len;
        out.lod_error_px = 1.0;
        out.sw_raster_tri_px = WORLD_SW_RASTER_TRI_PX;
        out.relative_z = relative_z;
        out.parallel_half = parallel_half;
        out.view_forward = view_forward;

        let has_explicit = !world.nanite_batches.is_empty();
        let has_plants = !self.frame_plants.is_empty();
        let has_skinned = !self.frame_skinned.is_empty();
        let has_rigid =
            !self.frame_shapes.is_empty() || has_skinned || !self.frame_cooked.is_empty() || has_plants;
        if !has_rigid && !has_explicit {
            return out;
        }

        if has_explicit && self.explicit_revision != Some(world.nanite_revision) {
            if let Some(old) = self.explicit_cache.take() {
                // Explicit batch revision mutated in place: release old spans after GPU cooldown.
                self.cluster_alloc.free_deferred(
                    PoolSpan {
                        offset: old.cluster_slice.cluster_base,
                        len: old.cluster_slice.cluster_count,
                    },
                    self.frame_seq,
                );
                self.vertex_alloc
                    .free_deferred(old.vertex_span, self.frame_seq);
                self.index_alloc
                    .free_deferred(old.index_span, self.frame_seq);
            }
            let pack = NaniteScenePack::from_batches(&world.nanite_batches);
            let alloc = self.append_clusters_to_pool(
                &pack.clusters,
                &pack.vertices,
                &pack.indices,
                true,
            );
            let atlas_pending = pack.color_atlas_rgba.is_some();
            self.explicit_cache = (!pack.is_empty()).then_some(CachedExplicit {
                cluster_slice: alloc.slice,
                vertex_span: alloc.vertex_span,
                index_span: alloc.index_span,
                instances: pack.instances,
                materials: pack.materials,
                bone_matrices: pack.bone_matrices,
                candidates: pack.candidates,
                voxel_bricks: pack.voxel_bricks,
                color_atlas_rgba: pack.color_atlas_rgba,
                atlas_pending,
                lod_error_px: pack.lod_error_px.max(0.01),
                sw_raster_tri_px: pack.sw_raster_tri_px.max(0.0),
            });
            self.explicit_revision = Some(world.nanite_revision);
        }

        let plant_inst_cap: usize = self
            .frame_plants
            .iter()
            .map(|p| p.tri_placements.len() + p.voxel_placements.len())
            .sum();
        let cap = self.frame_shapes.len() + self.fixed_copies.len()
            + self.frame_skinned.len()
            + self.frame_cooked.len()
            + plant_inst_cap
            + self.explicit_cache.as_ref().map_or(0, |e| e.instances.len());
        let shape_cands: usize = self
            .frame_shapes
            .iter()
            .map(|s| usize::try_from(s.slice.cluster_count).unwrap_or(0) * (1 + s.copies.end - s.copies.start))
            .sum();
        let skin_cands: usize = self
            .frame_skinned
            .iter()
            .map(|s| usize::try_from(s.slice.cluster_count).unwrap_or(0))
            .sum();
        let cooked_cands: usize = self
            .frame_cooked
            .iter()
            .map(|s| usize::try_from(s.slice.cluster_count).unwrap_or(0))
            .sum();
        let plant_cands: usize = self
            .frame_plants
            .iter()
            .map(|p| {
                self.foliage_meta_cache.get(&p.cache_key).map_or(0, |m| {
                    p.tri_placements
                        .len()
                        .saturating_mul(usize::try_from(m.tri_slice.cluster_count).unwrap_or(0))
                })
            })
            .sum();
        let exp_cands = self.explicit_cache.as_ref().map_or(0, |e| e.candidates.len());
        let total_cands = shape_cands
            .saturating_add(skin_cands)
            .saturating_add(cooked_cands)
            .saturating_add(plant_cands)
            .saturating_add(exp_cands);

        out.instances.reserve(cap);
        out.materials.reserve(self.frame_materials.len().max(32));
        out.materials.extend_from_slice(&self.frame_materials);
        out.candidates.reserve(total_cands);
        if has_plants {
            out.bone_matrices
                .extend_from_slice(&build_wind_bone_palettes(world.plant_wind));
        }

        let instances = &mut out.instances;
        let materials = &mut out.materials;
        let candidates = &mut out.candidates;
        let voxel_bricks = &mut out.voxel_bricks;
        let dyn_spheres = &mut out.dyn_spheres;
        let bone_matrices = &mut out.bone_matrices;
        let mut tracked_candidates = 0_usize;

        for sub in &self.frame_shapes {
            let inst_idx = u32::try_from(instances.len()).unwrap_or(0);
            let mut xform = make_instance_transform(
                sub.model,
                sub.object_id,
                sub.two_sided,
                eye,
                relative_z,
            )
            .with_material(sub.mat_idx, 0);
            if let Some(bounds) = sub.leader.and_then(|i| world.fixed_scenery[i]) {
                let mut local = bounds;
                if relative_z != 0.0 {
                    for (axis, origin) in eye.iter().enumerate() {
                        local.center[axis] -= origin;
                    }
                }
                xform = xform.with_terrain_bounds(local);
            }
            if sub.grass_cover != 0 {
                xform = xform.with_skin(sub.grass_cover, 0);
            }
            if sub.tracked {
                tracked_candidates = tracked_candidates.saturating_add(1);
                self.frame_tracked_keys.insert(sub.cache_key);
                let prev = xform.col1[3].to_bits();
                xform.col1[3] = f32::from_bits(prev | (NANITE_INST_FLAG_STAT_TRACKED << 16));
            }
            if sub.viewmodel {
                let prev = xform.col1[3].to_bits();
                xform.col1[3] = f32::from_bits(prev | (NANITE_INST_FLAG_VIEWMODEL << 16));
            }
            instances.push(xform);
            push_slice_candidates(candidates, inst_idx, sub.slice);
            if sub.copies.start != sub.copies.end {
                let tracked = sub.append_copies(world, &self.fixed_copies, eye, relative_z, instances, candidates);
                if tracked != 0 {
                    tracked_candidates = tracked_candidates.saturating_add(tracked);
                    self.frame_tracked_keys.insert(sub.cache_key);
                }
            }
        }

        let mut dyn_sphere_dedup: FastMap<u64, u32> = FastMap::default();
        for sub in &self.frame_skinned {
            let inst_idx = u32::try_from(instances.len()).unwrap_or(0);
            tracked_candidates = tracked_candidates.saturating_add(1);
            self.frame_tracked_keys.insert(sub.cache_key);
            let mut flags = NANITE_INST_FLAG_SKIN_DQS | NANITE_INST_FLAG_STAT_TRACKED;
            if sub.two_sided {
                flags |= NANITE_INST_FLAG_TWO_SIDED;
            }
            if (sub.skin_count & 0x4000_0000) != 0 {
                flags |= NANITE_INST_FLAG_SKIN_CORRECTIVE;
            }
            if sub.viewmodel {
                flags |= NANITE_INST_FLAG_VIEWMODEL;
            }
            let count_lo = u16::try_from(sub.skin_count & 0xFFFF).unwrap_or(0);
            let mut xform = make_instance_transform(
                sub.model,
                sub.object_id,
                sub.two_sided,
                eye,
                relative_z,
            )
            .with_skin(sub.skin_base, count_lo)
            .with_material(sub.mat_idx, 0);
            xform.col1[3] = f32::from_bits((flags << 16) | u32::from(count_lo));
            if !sub.expanded_spheres.is_empty() {
                let sh = hash_spheres(&sub.expanded_spheres);
                let sphere_base = if let Some(&base) = dyn_sphere_dedup.get(&sh) {
                    base
                } else {
                    let base = u32::try_from(dyn_spheres.len()).unwrap_or(0);
                    dyn_spheres.extend_from_slice(&sub.expanded_spheres);
                    dyn_sphere_dedup.insert(sh, base);
                    base
                };
                xform = xform.with_dyn_spheres(sphere_base, sub.slice.cluster_base);
            }
            instances.push(xform);
            push_slice_candidates(candidates, inst_idx, sub.slice);
        }

        for sub in &self.frame_cooked {
            let inst_idx = u32::try_from(instances.len()).unwrap_or(0);
            let mat_base = u32::try_from(materials.len()).unwrap_or(0);
            let mat_count = u32::try_from(sub.materials.len()).unwrap_or(1).max(1);
            let mut xform = make_instance_transform(
                sub.model,
                sub.object_id,
                sub.two_sided,
                eye,
                relative_z,
            )
            .with_material(mat_base, mat_count.saturating_sub(1));
            if sub.viewmodel {
                let prev = xform.col1[3].to_bits();
                xform.col1[3] = f32::from_bits(prev | (NANITE_INST_FLAG_VIEWMODEL << 16));
            }
            instances.push(xform);
            if sub.materials.is_empty() {
                materials.push(NaniteMaterialDesc::default());
            } else {
                materials.extend_from_slice(&sub.materials);
            }
            push_slice_candidates(candidates, inst_idx, sub.slice);
        }

        let plant_flags_hi = (NANITE_INST_FLAG_TWO_SIDED | NANITE_INST_FLAG_WIND_MAT4) << 16;
        let wind_chain_len = u16::try_from(WIND_BONES_PER_CHAIN).unwrap_or(4);
        for sub in &self.frame_plants {
            let Some(meta) = self.foliage_meta_cache.get(&sub.cache_key) else {
                continue;
            };
            let mat_idx = intern_material(materials, &mut self.frame_material_map, sub.material);

            if !sub.tri_placements.is_empty() && meta.tri_slice.cluster_count > 0 {
                for p in &sub.tri_placements {
                    let inst_idx = u32::try_from(instances.len()).unwrap_or(0);
                    let model = plant_model_matrix(p.root, p.height, p.cos_yaw, p.sin_yaw);
                    let mut xform =
                        make_instance_transform(model, sub.object_id, true, eye, relative_z)
                            .with_skin(p.wind_base, if p.settled { 1 } else { wind_chain_len })
                            .with_material(mat_idx, 0);
                    xform.col1[3] =
                        f32::from_bits(plant_flags_hi | (xform.col1[3].to_bits() & 0xFFFF));
                    instances.push(xform);
                    push_slice_candidates(candidates, inst_idx, meta.tri_slice);
                }
            }

            if !sub.voxel_placements.is_empty() {
                if let Some(voxel_cluster_idx) = meta.voxel_cluster_idx {
                    let mut voxel_mat = sub.material;
                    voxel_mat.base_color_factor = [
                        sub.material.base_color_factor[0] * meta.avg_color[0],
                        sub.material.base_color_factor[1] * meta.avg_color[1],
                        sub.material.base_color_factor[2] * meta.avg_color[2],
                        0.0,
                    ];
                    let voxel_mat_idx =
                        intern_material(materials, &mut self.frame_material_map, voxel_mat);
                    voxel_bricks.reserve(sub.voxel_placements.len());
                    for p in &sub.voxel_placements {
                        let inst_idx = u32::try_from(instances.len()).unwrap_or(0);
                        let mut model = plant_model_matrix(p.root, p.height, p.cos_yaw, p.sin_yaw);
                        if relative_z != 0.0 {
                            model[12] -= eye[0];
                            model[13] -= eye[1];
                            model[14] -= eye[2];
                        }
                        let xform = GpuInstanceTransform::from_matrix(model, sub.object_id, true)
                            .with_material(voxel_mat_idx, 0);
                        instances.push(xform);

                        let crown_idx = usize::try_from(p.wind_base.saturating_add(3)).unwrap_or(0);
                        let sway_mat = bone_matrices
                            .get(crown_idx)
                            .copied()
                            .unwrap_or_else(crate::world::identity_pose);
                        let brick_world = mul_mat4(model, sway_mat);
                        let bone_idx = u32::try_from(bone_matrices.len()).unwrap_or(0);
                        bone_matrices.push(brick_world);

                        let mut brick = GpuVoxelBrick::from_voxel_brick(&meta.voxel_brick);
                        brick.mask_and_ids[2] = inst_idx;
                        brick.mask_and_ids[3] = voxel_cluster_idx;
                        brick.meta[1] = voxel_mat_idx;
                        brick.meta[2] = bone_idx;
                        voxel_bricks.push(brick);
                    }
                }
            }
        }

        let settings = self.geometry_settings;
        let mut lod_error_px = if settings.cluster_lod {
            (settings.lod_error_px * 2.0_f32.powf(settings.lod_bias)).clamp(0.01, 1024.0)
        } else {
            1.0e-6
        };
        let mut sw_raster_tri_px = match settings.raster_path {
            RasterPath::Auto => settings.sw_raster_tri_px.max(0.0),
            RasterPath::Indirect | RasterPath::Mesh => 0.0,
            RasterPath::Software => 1.0e9,
        };
        if settings == GeometrySettings::default() {
            sw_raster_tri_px = WORLD_SW_RASTER_TRI_PX;
        }
        let mut color_atlas_override = None;
        let mut has_color_override = false;
        let mut has_explicit_work = false;
        if has_explicit {
            if let Some(exp) = self.explicit_cache.as_mut() {
                has_explicit_work = true;
                let inst_base = u32::try_from(instances.len()).unwrap_or(0);
                let mat_base = u32::try_from(materials.len()).unwrap_or(0);
                let bone_base = u32::try_from(bone_matrices.len()).unwrap_or(0);
                for &orig in &exp.instances {
                    let mut xform = orig;
                    if relative_z != 0.0 {
                        xform.col3[0] -= eye[0];
                        xform.col3[1] -= eye[1];
                        xform.col3[2] -= eye[2];
                    }
                    if bone_base > 0 {
                        let skin_count = xform.col1[3].to_bits() & 0xFFFF;
                        if skin_count > 0 {
                            let skin_base = xform.col0[3].to_bits().saturating_add(bone_base);
                            xform.col0[3] = f32::from_bits(skin_base);
                        }
                    }
                    xform.meta[0] = xform.meta[0].saturating_add(mat_base);
                    instances.push(xform);
                }
                if exp.materials.is_empty() {
                    materials.push(NaniteMaterialDesc::default());
                } else {
                    materials.extend_from_slice(&exp.materials);
                }
                for &orig in &exp.bone_matrices {
                    let mut m = orig;
                    if relative_z != 0.0 && !exp.voxel_bricks.is_empty() {
                        m[12] -= eye[0];
                        m[13] -= eye[1];
                        m[14] -= eye[2];
                    }
                    bone_matrices.push(m);
                }
                for &[li, lc] in &exp.candidates {
                    candidates.push([
                        inst_base.saturating_add(li),
                        exp.cluster_slice.cluster_base.saturating_add(lc),
                    ]);
                }
                for &orig in &exp.voxel_bricks {
                    let mut brick = orig;
                    brick.mask_and_ids[2] = brick.mask_and_ids[2].saturating_add(inst_base);
                    brick.mask_and_ids[3] =
                        brick.mask_and_ids[3].saturating_add(exp.cluster_slice.cluster_base);
                    brick.meta[1] = brick.meta[1].saturating_add(mat_base);
                    brick.meta[2] = brick.meta[2].saturating_add(bone_base);
                    voxel_bricks.push(brick);
                }
                has_color_override = exp.color_atlas_rgba.is_some();
                if exp.atlas_pending {
                    color_atlas_override.clone_from(&exp.color_atlas_rgba);
                    exp.atlas_pending = false;
                }
                if has_rigid {
                    lod_error_px = lod_error_px.min(exp.lod_error_px);
                    sw_raster_tri_px = sw_raster_tri_px.min(exp.sw_raster_tri_px);
                } else {
                    lod_error_px = exp.lod_error_px;
                    sw_raster_tri_px = exp.sw_raster_tri_px;
                }
            }
        }

        let spare_delta = out.pool_delta_spare.take();
        let pool_delta = self.pending_writes.take_delta_recycling(
            self.cluster_alloc.high_water(),
            self.vertex_alloc.high_water(),
            self.index_alloc.high_water(),
            spare_delta,
        );
        let oversized_delta = pool_delta
            .as_ref()
            .is_some_and(|d| d.vertices.len().saturating_mul(48) > (128 << 20));
        if oversized_delta {
            self.idle_upload_frames = 0;
        } else {
            self.idle_upload_frames = self.idle_upload_frames.saturating_add(1);
            if self.idle_upload_frames >= 4 {
                self.pending_writes.shrink_if_oversized();
            }
        }
        let residency_words = self
            .stream
            .take_residency_update(self.pool_pages_len, self.pool_groups_len);
        let stream_stats = self.stream.stats();

        let has_work = has_rigid || has_explicit_work;
        out.instances_hash = compute_instances_hash(&out.instances, &out.materials);
        out.pool_epoch = self.pool_epoch;
        out.pool_delta = pool_delta;
        out.residency_words = residency_words;
        out.stream_active = self.stream.has_stream_pages();
        out.hiz_enabled = self.geometry_settings.hiz;
        out.total_pages = self.pool_pages_len;
        out.total_groups = self.pool_groups_len;
        out.color_atlas_override = color_atlas_override;
        out.has_color_override = has_color_override;
        out.lod_error_px = lod_error_px;
        out.sw_raster_tri_px = sw_raster_tri_px;
        out.grass_cover.extend_from_slice(&self.frame_grass_cover);
        out.has_work = has_work;
        out.tracked_candidates = tracked_candidates;
        out.tracked_batches = self.frame_tracked_keys.len();
        out.pool_free_bytes = self.pool_free_bytes();
        out.pool_evictions = self.pool_evictions;
        out.bg_ready = self.warmup.ready_total;
        out.page_reqs = self.stream.last_frame_requests();
        out.stream_bytes = stream_stats.resident_bytes;
        out
    }
}

#[inline]
fn push_slice_candidates(out: &mut Vec<[u32; 2]>, inst_idx: u32, slice: PoolSlice) {
    let base = slice.cluster_base;
    let end = base.saturating_add(slice.cluster_count);
    for cid in base..end {
        out.push([inst_idx, cid]);
    }
}

fn make_instance_transform(
    mut model: [f32; 16],
    object_id: u32,
    two_sided: bool,
    eye: [f32; 3],
    relative_z: f32,
) -> GpuInstanceTransform {
    if relative_z != 0.0 {
        model[12] -= eye[0];
        model[13] -= eye[1];
        model[14] -= eye[2];
    }
    GpuInstanceTransform::from_matrix(model, object_id, two_sided)
}

#[inline]
pub(crate) fn cluster_payload_bytes(clusters: usize, vertices: usize, indices: usize) -> u64 {
    let c = u64::try_from(clusters).unwrap_or(0).saturating_mul(112);
    let v = u64::try_from(vertices).unwrap_or(0).saturating_mul(48);
    let i = u64::try_from(indices).unwrap_or(0).saturating_mul(4);
    c.saturating_add(v).saturating_add(i)
}

#[expect(clippy::too_many_lines, reason = "direct-slice shape builder handles terrain, rigid mesh, and fallback sources")]
fn build_cached_shape(
    world: &World,
    source: &ShapeSource,
    terrain_kind: TerrainKind,
    has_occlusion: bool,
) -> CachedClusters {
    // Fast indexed path for `DrawKind::Terrain` and zero-copy direct-slice path for `DrawKind::Mesh`.
    if let ShapeSource::MeshRef {
        object_index,
        shade,
    } = source
    {
        if let Some(object) = world.objects.get(*object_index) {
            if terrain_kind != TerrainKind::None {
                if let DrawKind::Terrain { patch, .. } = &object.kind {
                    if let Some(direct) =
                        build_direct_terrain_clusters(patch, terrain_kind == TerrainKind::Morphed)
                    {
                        return direct;
                    }
                }
            } else if matches!(object.kind, DrawKind::Mesh { .. }) {
                return build_direct_mesh_clusters(
                    &object.kind,
                    *shade,
                    world.mesh_occlusion(&object.kind),
                    has_occlusion,
                );
            }
        }
    }

    let verts = build_shape(world, source);
    if verts.is_empty() {
        return CachedClusters {
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            skin_bounds: Vec::new(),
        };
    }

    let tri_count = verts.len() / 3;
    let mut positions = Vec::with_capacity(tri_count * 3);
    let mut normals = Vec::with_capacity(tri_count * 3);
    let mut uvs = Vec::with_capacity(tri_count * 3);
    let mut colors = Vec::with_capacity(tri_count * 3);
    let mut joints = if terrain_kind == TerrainKind::Morphed {
        Vec::with_capacity(tri_count * 3)
    } else {
        Vec::new()
    };
    let mut weights = if terrain_kind == TerrainKind::Morphed {
        Vec::with_capacity(tri_count * 3)
    } else {
        Vec::new()
    };
    let mut occ_uv_bits: Vec<[u32; 2]> = if has_occlusion {
        Vec::with_capacity(tri_count * 3)
    } else {
        Vec::new()
    };

    for tri in verts.as_chunks::<3>().0 {
        // Match `gbuffer.frag`: `if (v_shade < 0.5 || v_shade > 1.5) discard;`
        if tri.iter().any(|v| v.shade < 0.5 || v.shade > 1.5) {
            continue;
        }
        for v in tri {
            positions.push(v.pos);
            normals.push(v.normal);
            uvs.push(v.uv);
            colors.push(v.albedo);
            if terrain_kind == TerrainKind::Morphed {
                joints.push(v.joints);
                weights.push(v.weights);
            } else if has_occlusion {
                occ_uv_bits.push([
                    u32::from(v.weights[0]) | (u32::from(v.weights[1]) << 16),
                    u32::from(v.weights[2]) | (u32::from(v.weights[3]) << 16),
                ]);
            }
        }
    }

    if positions.is_empty() {
        return CachedClusters {
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            skin_bounds: Vec::new(),
        };
    }

    let (mut clusters, vertices, indices) = if terrain_kind == TerrainKind::Morphed {
        build_runtime_clusters_terrain(
            &positions, &normals, &uvs, &colors, &joints, &weights, &[], 0, 0,
        )
    } else if has_occlusion {
        build_runtime_clusters_with_occ(&positions, &normals, &uvs, &colors, &occ_uv_bits, &[], 0, 0)
    } else {
        build_runtime_clusters(&positions, &normals, &uvs, &colors, &[], 0, 0)
    };
    // Genos Engine's legacy G-buffer uses `VK_CULL_MODE_NONE` (some fixed shapes
    // such as floors are CW-wound, and one-sided backfaces must still write depth
    // and shade black via `inside_out` in `vis_shade.comp`). Heightfield terrain
    // (`terrain_kind != TerrainKind::None`) is strictly front-facing (`terrain_back_face`),
    // so keep its backface cone culling active.
    if terrain_kind == TerrainKind::None {
        for rec in &mut clusters {
            rec.cone_axis_cutoff[3] = 1.0;
        }
    }
    CachedClusters {
        clusters,
        vertices,
        indices,
        skin_bounds: Vec::new(),
    }
}

pub(crate) fn fold_hidden_key(key: u64, hidden: &[[u32; 2]]) -> u64 {
    if hidden.is_empty() {
        return key;
    }
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    hidden.hash(&mut hasher);
    hasher.finish()
}

fn build_cached_skinned_shape(
    world: &World,
    source: &ShapeSource,
    hidden: &[[u32; 2]],
) -> CachedClusters {
    if let ShapeSource::MeshRef {
        object_index,
        shade,
    } = source
    {
        if let Some(object) = world.objects.get(*object_index) {
            if matches!(object.kind, DrawKind::SkinnedMesh { .. }) {
                return build_direct_skinned_clusters(&object.kind, *shade, hidden);
            }
        }
    }
    let verts = build_shape(world, source);
    if verts.is_empty() {
        return CachedClusters {
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            skin_bounds: Vec::new(),
        };
    }

    let tri_count = verts.len() / 3;
    let mut positions = Vec::with_capacity(tri_count * 3);
    let mut normals = Vec::with_capacity(tri_count * 3);
    let mut uvs = Vec::with_capacity(tri_count * 3);
    let mut colors = Vec::with_capacity(tri_count * 3);
    let mut joints = Vec::with_capacity(tri_count * 3);
    let mut weights_u16 = Vec::with_capacity(tri_count * 3);

    for (ti, tri) in verts.as_chunks::<3>().0.iter().enumerate() {
        let tri_idx = u32::try_from(ti).unwrap_or(u32::MAX);
        if hidden
            .iter()
            .any(|&[start, end]| start <= tri_idx && tri_idx < end)
        {
            continue;
        }
        if tri.iter().any(|v| v.shade < 0.5 || v.shade > 1.5) {
            continue;
        }
        for v in tri {
            positions.push(v.pos);
            normals.push(v.normal);
            uvs.push(v.uv);
            colors.push(v.albedo);
            joints.push(v.joints);
            weights_u16.push(v.weights);
        }
    }

    if positions.is_empty() {
        return CachedClusters {
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            skin_bounds: Vec::new(),
        };
    }

    let (mut clusters, vertices, indices, skin_bounds) = build_runtime_clusters_skinned(
        &positions,
        &normals,
        &uvs,
        &colors,
        &joints,
        &weights_u16,
        &[],
        0,
        0,
    );
    for rec in &mut clusters {
        rec.cone_axis_cutoff[3] = 1.0;
    }
    CachedClusters {
        clusters,
        vertices,
        indices,
        skin_bounds,
    }
}

fn dual_quat_to_mat4(dq: BoneDualQuat) -> [f32; 16] {
    let [qx, qy, qz, qw] = dq.real;
    let len2 = qx * qx + qy * qy + qz * qz + qw * qw;
    let inv = if len2 > 1.0e-12 {
        len2.sqrt().recip()
    } else {
        return crate::world::identity_pose();
    };
    let (rx, ry, rz, rw) = (qx * inv, qy * inv, qz * inv, qw * inv);
    let (dx, dy, dz, dw) = (
        dq.dual[0] * inv,
        dq.dual[1] * inv,
        dq.dual[2] * inv,
        dq.dual[3] * inv,
    );
    let cx = ry * dz - rz * dy;
    let cy = rz * dx - rx * dz;
    let cz = rx * dy - ry * dx;
    let tx = 2.0 * (rw * dx - dw * rx + cx);
    let ty = 2.0 * (rw * dy - dw * ry + cy);
    let tz = 2.0 * (rw * dz - dw * rz + cz);

    let xx = rx * rx;
    let yy = ry * ry;
    let zz = rz * rz;
    let xy = rx * ry;
    let xz = rx * rz;
    let yz = ry * rz;
    let wx = rw * rx;
    let wy = rw * ry;
    let wz = rw * rz;

    [
        1.0 - 2.0 * (yy + zz),
        2.0 * (xy + wz),
        2.0 * (xz - wy),
        0.0,
        2.0 * (xy - wz),
        1.0 - 2.0 * (xx + zz),
        2.0 * (yz + wx),
        0.0,
        2.0 * (xz + wy),
        2.0 * (yz - wx),
        1.0 - 2.0 * (xx + yy),
        0.0,
        tx,
        ty,
        tz,
        1.0,
    ]
}

fn is_identity_dq(dq: BoneDualQuat) -> bool {
    (dq.real[0].abs() <= 1.0e-6)
        && (dq.real[1].abs() <= 1.0e-6)
        && (dq.real[2].abs() <= 1.0e-6)
        && ((dq.real[3].abs() - 1.0).abs() <= 1.0e-6)
        && dq.dual.iter().all(|v| v.abs() <= 1.0e-6)
}

fn pose_spheres(
    meta: &mut CachedSkinnedMeta,
    palette: Option<&[BoneDualQuat]>,
    corrective: Option<&std::sync::Arc<crate::CorrectiveTable>>,
) -> std::sync::Arc<[[f32; 4]]> {
    use std::sync::{Arc, Weak};
    let palette = palette.unwrap_or_default();
    if let Some(previous) = &meta.pose {
        if previous.corrective.as_ref().map(Weak::as_ptr) == corrective.map(Arc::as_ptr)
            && previous.palette == palette
        {
            return Arc::clone(&previous.spheres);
        }
    }
    let spheres: Arc<[_]> = compute_skinned_spheres(meta, palette, corrective.map(AsRef::as_ref)).into();
    meta.pose = Some(PoseBounds {
        palette: palette.to_vec(),
        corrective: corrective.map(Arc::downgrade),
        spheres: Arc::clone(&spheres),
    });
    spheres
}

fn compute_skinned_spheres(
    meta: &CachedSkinnedMeta,
    palette: &[BoneDualQuat],
    corrective: Option<&crate::CorrectiveTable>,
) -> Vec<[f32; 4]> {
    if palette.is_empty() {
        return Vec::new();
    }
    let real_count = corrective.map_or(palette.len(), |t| {
        usize::try_from(t.bone_count()).unwrap_or(palette.len()).min(palette.len())
    });
    let real_bones = &palette[..real_count];
    let corr_margin = corrective.map_or(0.0, |t| t.max_active_delta(palette));
    let all_identity = corr_margin <= 1.0e-6 && real_bones.iter().all(|&b| is_identity_dq(b));
    if all_identity {
        return Vec::new();
    }
    let mats: Vec<[f32; 16]> = real_bones.iter().copied().map(dual_quat_to_mat4).collect();
    let mut out = Vec::with_capacity(meta.bind_spheres.len());
    for (ci, &bind) in meta.bind_spheres.iter().enumerate() {
        if let Some(sb) = meta.skin_bounds.get(ci) {
            let s = sb.expanded_sphere_rigid(&mats, corr_margin);
            out.push([s.center[0], s.center[1], s.center[2], s.radius.max(1.0e-4)]);
        } else {
            out.push(bind);
        }
    }
    out
}

fn hash_spheres(spheres: &[[f32; 4]]) -> u64 {
    let mut hasher = DefaultHasher::new();
    spheres.len().hash(&mut hasher);
    for s in spheres {
        for v in s {
            v.to_bits().hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn compute_instances_hash(
    instances: &[GpuInstanceTransform],
    materials: &[NaniteMaterialDesc],
) -> u64 {
    #[inline]
    fn mix(h: u64, v: u64) -> u64 {
        (h.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95)
    }
    #[inline]
    fn mix_f4(mut h: u64, a: [f32; 4]) -> u64 {
        let w0 = u64::from(a[0].to_bits()) | (u64::from(a[1].to_bits()) << 32);
        let w1 = u64::from(a[2].to_bits()) | (u64::from(a[3].to_bits()) << 32);
        h = mix(h, w0);
        mix(h, w1)
    }
    let mut h = mix(0, u64::try_from(instances.len()).unwrap_or(u64::MAX));
    // Independent column accumulators avoid a long dependency chain on
    // large instance buffers. The key is local to the previous Hi-Z view.
    let mut columns = [0_u64; 5];
    for inst in instances {
        columns[0] = mix_f4(columns[0], inst.col0);
        columns[1] = mix_f4(columns[1], inst.col1);
        columns[2] = mix_f4(columns[2], inst.col2);
        columns[3] = mix_f4(columns[3], inst.col3);
        let m0 = u64::from(inst.meta[0]) | (u64::from(inst.meta[1]) << 32);
        let m1 = u64::from(inst.meta[2]) | (u64::from(inst.meta[3]) << 32);
        columns[4] = mix(mix(columns[4], m0), m1);
    }
    for column in columns { h = mix(h, column); }
    h = mix(h, u64::try_from(materials.len()).unwrap_or(u64::MAX));
    for mat in materials {
        h = mix_f4(h, mat.base_color_factor);
        h = mix_f4(h, mat.emissive_rm);
        h = mix_f4(h, mat.color_atlas_rect);
        h = mix_f4(h, mat.normal_atlas_rect);
        h = mix_f4(h, mat.occlusion_atlas_rect);
        let f0 = u64::from(mat.extra_flags[0]) | (u64::from(mat.extra_flags[1]) << 32);
        let f1 = u64::from(mat.extra_flags[2]) | (u64::from(mat.extra_flags[3]) << 32);
        h = mix(h, f0);
        h = mix(h, f1);
    }
    if h == 0 { 1 } else { h }
}

#[inline]
fn material_key(mat: NaniteMaterialDesc) -> [u32; 24] {
    [
        mat.base_color_factor[0].to_bits(),
        mat.base_color_factor[1].to_bits(),
        mat.base_color_factor[2].to_bits(),
        mat.base_color_factor[3].to_bits(),
        mat.emissive_rm[0].to_bits(),
        mat.emissive_rm[1].to_bits(),
        mat.emissive_rm[2].to_bits(),
        mat.emissive_rm[3].to_bits(),
        mat.color_atlas_rect[0].to_bits(),
        mat.color_atlas_rect[1].to_bits(),
        mat.color_atlas_rect[2].to_bits(),
        mat.color_atlas_rect[3].to_bits(),
        mat.normal_atlas_rect[0].to_bits(),
        mat.normal_atlas_rect[1].to_bits(),
        mat.normal_atlas_rect[2].to_bits(),
        mat.normal_atlas_rect[3].to_bits(),
        mat.occlusion_atlas_rect[0].to_bits(),
        mat.occlusion_atlas_rect[1].to_bits(),
        mat.occlusion_atlas_rect[2].to_bits(),
        mat.occlusion_atlas_rect[3].to_bits(),
        mat.extra_flags[0],
        mat.extra_flags[1],
        mat.extra_flags[2],
        mat.extra_flags[3],
    ]
}

fn intern_material(
    materials: &mut Vec<NaniteMaterialDesc>,
    map: &mut FastMap<[u32; 24], u32>,
    mat: NaniteMaterialDesc,
) -> u32 {
    let key = material_key(mat);
    if let Some(&idx) = map.get(&key) {
        return idx;
    }
    let idx = u32::try_from(materials.len()).unwrap_or(0);
    materials.push(mat);
    map.insert(key, idx);
    idx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{TerrainPatch, TerrainSample, TerrainVertex};
    use crate::world::{identity_pose, Surface};
    use genos_scene::{Floor, Scene, Vec3};
    #[test]
    fn instances_sharing_a_mesh_keep_independent_pose_bounds() {
        let bounds = SkinnedClusterBounds::from_cluster_vertices(
            &[[-1., 0., 0.], [1., 0., 0.]],
            &[[0; 4]; 2],
            &[[1., 0., 0., 0.]; 2],
        );
        let mut meta = CachedSkinnedMeta {
            pose: None,
            slice: PoolSlice::default(),
            bind_spheres: vec![[0., 0., 0., 1.]],
            skin_bounds: vec![bounds],
        };
        let mut bone = BoneDualQuat::IDENTITY;
        bone.dual[0] = 2.;
        let first = pose_spheres(&mut meta, Some(&[bone]), None);
        assert_eq!(first, pose_spheres(&mut meta, Some(&[bone]), None));
        bone.dual[0] = -2.;
        let second = pose_spheres(&mut meta, Some(&[bone]), None);
        assert!(first[0][0] > 0. && second[0][0] < 0.);
        assert!(pose_spheres(&mut meta, Some(&[BoneDualQuat::IDENTITY]), None).is_empty());
        assert!(first[0][0] > 0.);
    }


    #[test]
    fn warmup_follows_turns_and_travel_but_scans_behind_spawn() {
        let eye = [0.0; 3];
        let look = [0.0, 0.0, 1.0];
        let rear = [0.0, 0.0, -8.0];
        let front = [0.0, 0.0, 10.0];
        let spawn = Prediction::new(eye, look, None, 0.05, 100.0);
        assert!(spawn.score(rear, 1) < spawn.score(front, 1));
        let right = [10.0, 0.0, 0.0];
        let turn = Prediction::new(eye, look, Some((eye, [-0.6, 0.0, 0.8])), 0.05, 100.0);
        assert!(turn.score(right, 1) < turn.score(front, 1));
        assert!(turn.score(rear, 4) < turn.score(front, 4));
        let drive = Prediction::new(eye, look, Some(([-1.0, 0.0, 0.0], look)), 0.05, 100.0);
        assert!(drive.score(right, 1) < drive.score(front, 1));
        let teleport = Prediction::new(eye, look, Some(([-500.0, 0.0, 0.0], look)), 0.05, 100.0);
        assert!(teleport.score(rear, 1) < teleport.score(front, 1));
    }

    #[test]
    fn geometry_admission_accounts_for_lighting_and_pending_mip_uploads() {
        let mut vram = genos_load::VramBudget {
            heap_budget: 6144 << 20,
            headroom: 512 << 20,
            heap_usage: 5120 << 20,
            non_texture: 4096 << 20,
            extension: true,
        };
        assert_eq!(geometry_growth(vram, 512 << 20), 0);
        assert!(geometry_growth(vram, 64 << 20) > 0);
        vram.non_texture = 5632 << 20;
        assert_eq!(geometry_growth(vram, 0), 0);
    }

    fn terrain_world() -> (World, usize, u64) {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 4.0,
            half_z: 4.0,
            color: [0.5; 3],
        }));
        let fine = TerrainSample {
            height: -2.5,
            normal: [0.0, 1.0, 0.0],
            color: [0.0, 1.0, 0.0],
        };
        let coarse = TerrainSample {
            height: -0.8,
            normal: [0.8, 0.6, 0.0],
            color: [1.0, 1.0, 1.0],
        };
        let corners = [[-2.0, -7.0], [-2.0, -3.0], [2.0, -7.0], [2.0, -3.0]];
        let verts = [0, 1, 2, 2, 1, 3].map(|i| TerrainVertex::new(corners[i], fine, coarse));
        let patch = TerrainPatch::new(verts.to_vec());
        let key = patch.key;
        let surface = world.surfaces.len();
        world.surfaces.push(Surface {
            material_flags: MAT_TERRAIN,
            ..Surface::default()
        });
        let obj_idx = world.objects.len();
        world.objects.push(Object {
            hidden: false,
            affects_light: false,
            bounds: Bounds {
                center: [0.0, -1.65, -5.0],
                half: [2.0, 1.0, 2.0],
            },
            kind: DrawKind::Terrain {
                patch,
                surface,
                blend: 0.0,
            },
        });
        (world, obj_idx, key)
    }

    #[test]
    fn terrain_morph_reuses_single_pool_entry_across_blends() {
        let (mut world, obj_idx, key) = terrain_world();
        let mut compiler = NaniteWorldCompiler::default();
        let source = ShapeSource::MeshRef {
            object_index: obj_idx,
            shade: 1.0,
        };
        let mut initial_verts = 0_u32;
        let mut recycle = None;
        for step in 0..100_u32 {
            let blend = f32::from(u16::try_from(step).unwrap_or(0)) / 99.0;
            if let DrawKind::Terrain { blend: b, .. } = &mut world.objects[obj_idx].kind {
                *b = blend;
            }
            compiler.begin_frame();
            compiler.push_rigid_shape(
                &world,
                &NaniteRigidInput {
                    key,
                    model: identity_pose(),
                    object_id: 1,
                    color: [1.0; 3],
                    emission: [0.0; 3],
                    color_rect: [0.0; 4],
                    normal_rect: [0.0, 0.0, 0.0, -blend],
                    cutoff: 0.0,
                    roughness: 1.0,
                    metallic: 0.0,
                    material_flags: MAT_TERRAIN,
                    two_sided: false,
                    tracked: false,
                    grass_cover: 0,
                    obj_index: Some(obj_idx),
                    source: &source,
                },
            );
            let frame = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], recycle);
            if step == 0 {
                let delta = frame.pool_delta.as_ref().expect("first frame appends terrain");
                initial_verts = compiler.vertex_alloc.high_water();
                assert!(initial_verts > 0);
                // Bounds must cover both fine (-2.5) and coarse (-0.8) heights.
                let sphere = delta.clusters[0].bounds_center_radius;
                assert!(sphere[1] - sphere[3] <= -2.5 + 1.0e-3);
                assert!(sphere[1] + sphere[3] >= -0.8 - 1.0e-3);
            } else {
                assert!(
                    frame.pool_delta.is_none(),
                    "blend step {step} must not duplicate terrain geometry"
                );
            }
            assert!((frame.materials[0].normal_atlas_rect[3] + blend).abs() < 1.0e-6);
            recycle = Some(frame);
        }
        assert_eq!(compiler.pool_map.len(), 1);
        assert_eq!(compiler.vertex_alloc.high_water(), initial_verts);
    }

    #[test]
    fn free_list_lru_eviction_reuses_slots_without_bumping_epoch() {
        let (world, _, _) = terrain_world();
        let mut compiler = NaniteWorldCompiler::default();
        let box_a = ShapeSource::Box {
            half: [1.0, 1.0, 1.0],
            top: true,
            bottom: true,
        };
        let box_b = ShapeSource::Box {
            half: [2.0, 1.5, 2.0],
            top: true,
            bottom: true,
        };
        let push = |c: &mut NaniteWorldCompiler, key: u64, src: &ShapeSource| {
            c.push_rigid_shape(
                &world,
                &NaniteRigidInput {
                    key,
                    model: identity_pose(),
                    object_id: 1,
                    color: [1.0; 3],
                    emission: [0.0; 3],
                    color_rect: [0.0; 4],
                    normal_rect: [0.0; 4],
                    cutoff: 0.0,
                    roughness: 1.0,
                    metallic: 0.0,
                    material_flags: 0,
                    two_sided: false,
                    tracked: false,
                    grass_cover: 0,
                    obj_index: None,
                    source: src,
                },
            );
        };

        compiler.begin_frame();
        push(&mut compiler, 101, &box_a);
        push(&mut compiler, 202, &box_b);
        let _ = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], None);
        let epoch_before = compiler.pool_epoch;
        let single_box_bytes = compiler.pool_live_bytes() / 2;
        assert_eq!(compiler.pool_map.len(), 2);

        // Advance one frame touching only box 202, then enforce a strict budget that evicts box 101.
        compiler.begin_frame();
        push(&mut compiler, 202, &box_b);
        let _ = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], None);

        let freed = compiler.evict_lru_to_target(single_box_bytes);
        assert!(freed >= single_box_bytes);
        assert_eq!(compiler.pool_epoch, epoch_before, "LRU eviction must not bump pool_epoch");
        assert_eq!(compiler.pool_map.len(), 1);
        assert!(compiler.pool_map.contains_key(&PoolKey::Shape(202)));

        // Advance past POOL_COOLDOWN_FRAMES so slot 0 cools and becomes reusable!
        for _ in 0..crate::nanite_pool::POOL_COOLDOWN_FRAMES {
            compiler.begin_frame();
            push(&mut compiler, 202, &box_b);
            let _ = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], None);
        }
        assert!(compiler.cluster_alloc.free_elems() > 0);
        let hw_before = compiler.vertex_alloc.high_water();

        compiler.begin_frame();
        push(&mut compiler, 202, &box_b);
        push(&mut compiler, 303, &box_a);
        let frame = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], None);
        let delta = frame.pool_delta.as_ref().expect("reused slot delta");
        assert_eq!(delta.cluster_writes[0].dst_offset, 0, "must reuse cooled slot 0");
        assert_eq!(delta.vertex_writes[0].dst_offset, 0, "must reuse cooled vertex slot 0");
        assert_eq!(compiler.vertex_alloc.high_water(), hw_before, "reusing free hole must not grow high_water");
        assert_eq!(compiler.pool_epoch, epoch_before);
    }

    #[test]
    fn reclaim_unconsumed_frame_preserves_pending_pool_delta() {
        let (world, _, _) = terrain_world();
        let mut compiler = NaniteWorldCompiler::default();
        let box_a = ShapeSource::Box {
            half: [1.0, 1.0, 1.0],
            top: true,
            bottom: true,
        };
        let box_b = ShapeSource::Box {
            half: [2.0, 1.5, 2.0],
            top: true,
            bottom: true,
        };
        let push = |c: &mut NaniteWorldCompiler, key: u64, src: &ShapeSource| {
            c.push_rigid_shape(
                &world,
                &NaniteRigidInput {
                    key,
                    model: identity_pose(),
                    object_id: 1,
                    color: [1.0; 3],
                    emission: [0.0; 3],
                    color_rect: [0.0; 4],
                    normal_rect: [0.0; 4],
                    cutoff: 0.0,
                    roughness: 1.0,
                    metallic: 0.0,
                    material_flags: 0,
                    two_sided: false,
                    tracked: false,
                    grass_cover: 0,
                    obj_index: None,
                    source: src,
                },
            );
        };

        compiler.begin_frame();
        push(&mut compiler, 101, &box_a);
        let skipped = compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], None);
        let verts_a = skipped.pool_delta.as_ref().expect("delta A").vertices.len();

        let recycled = compiler.reclaim_unconsumed_frame(skipped);
        compiler.begin_frame();
        push(&mut compiler, 101, &box_a);
        push(&mut compiler, 202, &box_b);
        let frame2 =
            compiler.finish_frame(&world, [0.0; 3], 0.0, 0.0, [0.0, 0.0, -1.0], Some(recycled));
        let delta2 = frame2.pool_delta.as_ref().expect("merged delta A+B");
        assert_eq!(delta2.cluster_writes[0].dst_offset, 0);
        assert_eq!(delta2.vertex_writes[0].dst_offset, 0);
        assert_eq!(delta2.index_writes[0].dst_offset, 0);
        assert!(delta2.vertices.len() > verts_a);
        assert_eq!(
            u32::try_from(delta2.vertices.len()).unwrap_or(0),
            compiler.vertex_alloc.high_water()
        );
    }
}
