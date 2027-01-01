//! Live GPU-driven page streaming for cooked `.gcook` v3 [`ClusterDag`]s.
//!
//! Admits each `.gcook` v3 DAG root-page-first, maps post-fence GPU
//! [`GpuPageRequest`] feedback (both page misses `flags == 0` and child-group
//! fallbacks `flags == 1`) into [`ClusterStreamPool`], streams requested pages
//! into free-list pool slots within `GeometrySettings::stream_upload_budget_mb`,
//! patches cluster offsets atomically, and frees evicted stream pages after a
//! 3-frame GPU cooldown while falling back cleanly to resident parents.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use genos_load::{
    BoundingSphere, ClusterDag, ClusterPage, ClusterStreamBudget, ClusterStreamPool,
    ClusterStreamStats, GroupDeps, PageKey, PageRequest, Sha256, UploadOutcome,
};
use genos_scene::GeometrySettings;

use crate::nanite_pool::{FreeListSpanAllocator, PendingPoolWrites, PoolSpan};
use crate::nanite_vis::{GpuClusterRecord, GpuPageRequest, INVALID_GPU_ID};
use crate::nanite_world::{cluster_payload_bytes, PoolSlice};
use crate::NaniteClusterVertex;

// Pages and offscreen warmup share a target. First-visible geometry
// and single large uploads still obey their existing hard limits.
pub(crate) const UPLOAD_TARGET: u64 = 8 * MIB;
const ROOT_CACHE_BYTES: usize = 48 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;
const STREAM_RELEVANCY_GRACE_FRAMES: u64 = 60;

struct StreamedPageSlot {
    vertex_span: PoolSpan,
    index_span: PoolSpan,
}

struct StreamedDag {
    dag: Arc<ClusterDag>,
    asset_hash: [u8; 32],
    cluster_slice: PoolSlice,
    base_records: Vec<GpuClusterRecord>,
    page_base: u32,
    page_count: u32,
    group_base: u32,
    group_count: u32,
    resident_pages: HashMap<u32, StreamedPageSlot>,
    page_cluster_indices: HashMap<u32, Vec<usize>>,
    group_required_pages: HashMap<u32, Vec<u32>>,
    page_primary_group: HashMap<u32, u32>,
    page_owning_groups: HashMap<u32, Vec<u32>>,
    page_gpu_bytes: HashMap<u32, u64>,
    last_used_frame: u64,
}

/// Manages live `.gcook` v3 [`ClusterDag`] residency, page streaming, and GPU feedback.
pub(crate) struct NaniteStreamManager {
    roots: HashMap<usize, PreparedRoot>,
    root_scans: u8,
    warming: Option<std::thread::JoinHandle<Option<PreparedRoot>>>,
    pool: ClusterStreamPool,
    next_gpu_asset_id: u16,
    dags: HashMap<usize, StreamedDag>,
    stream_dag_addrs: Vec<usize>,
    asset_to_dag: HashMap<u16, usize>,
    hash_to_dag: HashMap<[u8; 32], usize>,
    changed_dags: HashSet<usize>,
    page_words: Vec<u32>,
    group_words: Vec<u32>,
    last_layout: (u32, u32),
    last_frame_requests: u32,
    any_stream_pages: bool,
    last_synced_settings: Option<(u32, u32)>,
}

impl Default for NaniteStreamManager {
    fn default() -> Self {
        Self {
            roots: HashMap::new(),
            root_scans: 0,
            warming: None,
            pool: ClusterStreamPool::new(ClusterStreamBudget::high()),
            next_gpu_asset_id: 1,
            dags: HashMap::new(),
            stream_dag_addrs: Vec::new(),
            asset_to_dag: HashMap::new(),
            hash_to_dag: HashMap::new(),
            changed_dags: HashSet::new(),
            page_words: Vec::new(),
            group_words: Vec::new(),
            last_layout: (0, 0),
            last_frame_requests: 0,
            any_stream_pages: false,
            last_synced_settings: None,
        }
    }
}

impl NaniteStreamManager {
    pub(crate) fn clear(&mut self) {
        let budget = self.pool.budget();
        self.pool = ClusterStreamPool::new(budget);
        self.next_gpu_asset_id = 1;
        self.roots.clear();
        self.warming = None;
        self.root_scans = 0;
        self.dags.clear();
        self.stream_dag_addrs.clear();
        self.asset_to_dag.clear();
        self.hash_to_dag.clear();
        self.changed_dags.clear();
        self.page_words.clear();
        self.group_words.clear();
        self.last_layout = (0, 0);
        self.last_frame_requests = 0;
        self.any_stream_pages = false;
    }

    pub(crate) fn sync_settings(&mut self, settings: GeometrySettings) {
        let pair = (
            settings.max_resident_cluster_mb.max(1),
            settings.stream_upload_budget_mb.max(1),
        );
        if self.last_synced_settings == Some(pair) {
            return;
        }
        self.last_synced_settings = Some(pair);
        let mut budget = self.pool.budget();
        budget.max_resident_bytes = u64::from(pair.0).saturating_mul(MIB);
        budget.per_frame_upload_bytes = u64::from(pair.1).saturating_mul(MIB);
        self.pool.set_budget(budget);
    }

    /// Override the active [`ClusterStreamBudget`] (for diagnostics, MCP, or budget tests).
    pub(crate) fn set_budget(&mut self, budget: ClusterStreamBudget) {
        self.pool.set_budget(budget);
    }

    pub(crate) fn contains(&self, dag: &Arc<ClusterDag>) -> bool {
        self.dags.contains_key(&std::ptr::from_ref(dag.as_ref()).addr())
    }

    /// Temporary limit on growth from this frame's heap sample. A live
    /// parent stays available when a child must wait for more memory.
    pub(crate) fn limit_uploads(&mut self, bytes: u64) -> ClusterStreamBudget {
        let saved = self.pool.budget();
        let mut limited = saved;
        limited.per_frame_upload_bytes = saved.per_frame_upload_bytes.min(bytes);
        self.pool.set_budget(limited);
        saved
    }

    pub(crate) fn has_stream_pages(&self) -> bool {
        self.any_stream_pages
    }

    pub(crate) fn stats(&self) -> ClusterStreamStats {
        self.pool.stats()
    }

    pub(crate) const fn last_frame_requests(&self) -> u32 {
        self.last_frame_requests
    }

    /// Look up or admit a cooked `.gcook` v3 [`ClusterDag`].
    /// On admission, uploads ONLY cluster headers and `dag.root_page` so finer
    /// stream pages demand-load via GPU [`GpuPageRequest`] feedback.
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "DAG admission updates free-list allocators, pending writes, and global page/group tables"
    )]
    pub(crate) fn get_or_admit_dag(
        &mut self,
        dag: &Arc<ClusterDag>,
        frame_seq: u64,
        cluster_alloc: &mut FreeListSpanAllocator,
        vertex_alloc: &mut FreeListSpanAllocator,
        index_alloc: &mut FreeListSpanAllocator,
        pending_writes: &mut PendingPoolWrites,
        pool_pages_len: &mut u32,
        pool_groups_len: &mut u32,
    ) -> PoolSlice {
        let dag_addr = std::ptr::from_ref(dag.as_ref()).addr();
        if let Some(existing) = self.dags.get_mut(&dag_addr) {
            existing.last_used_frame = frame_seq;
            return existing.cluster_slice;
        }
        if dag.clusters.is_empty() {
            return PoolSlice::default();
        }

        let Some(root) = self.roots.remove(&dag_addr).or_else(|| PreparedRoot::decode(dag)) else {
            return PoolSlice::default();
        };
        let has_stream_pages = !dag.stream_pages.is_empty();
        let gpu_asset_id = if has_stream_pages {
            let id = self.next_gpu_asset_id;
            self.next_gpu_asset_id = self.next_gpu_asset_id.wrapping_add(1).max(1);
            id
        } else {
            0
        };

        let asset_hash = compute_dag_asset_hash(dag, dag_addr);
        let child_groups = reconstruct_child_groups(dag);

        let mut page_cluster_indices: HashMap<u32, Vec<usize>> = HashMap::new();
        let mut max_page = dag.root_page.page_id;
        for (ci, header) in dag.clusters.iter().enumerate() {
            max_page = max_page.max(header.page_id);
            page_cluster_indices
                .entry(header.page_id)
                .or_default()
                .push(ci);
        }
        for page in &dag.stream_pages {
            max_page = max_page.max(page.page_id);
        }

        let mut max_group = 0_u32;
        let mut any_group = false;
        for g in &dag.groups {
            max_group = max_group.max(g.id);
            any_group = true;
        }
        for &cg in &child_groups {
            if cg != INVALID_GPU_ID {
                max_group = max_group.max(cg);
                any_group = true;
            }
        }

        // Build per-group dependency closure and page -> owning-groups index (multi-page DAGs only).
        let mut group_required_pages: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut page_primary_group: HashMap<u32, u32> = HashMap::new();
        let mut page_owning_groups: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut page_gpu_bytes: HashMap<u32, u64> = HashMap::new();
        let root_id = dag.root_page.page_id;
        if has_stream_pages {
            let mut parent_of_group: HashMap<u32, u32> = HashMap::new();
            for g in &dag.groups {
                for &cg in &g.child_group_ids {
                    parent_of_group.insert(cg, g.id);
                }
            }
            let mut group_deps = Vec::with_capacity(dag.groups.len());
            for g in &dag.groups {
                let mut req_pages: Vec<u32> = g
                    .cluster_indices
                    .iter()
                    .filter_map(|&cid| {
                        dag.clusters
                            .get(usize::try_from(cid).ok()?)
                            .map(|c| c.page_id)
                    })
                    .collect();
                if req_pages.is_empty() {
                    for off in 0..u32::from(g.page_count.max(1)) {
                        req_pages.push(g.page_id.saturating_add(off));
                    }
                }
                req_pages.sort_unstable();
                req_pages.dedup();
                for &pid in &req_pages {
                    page_primary_group.entry(pid).or_insert(g.id);
                    let owners = page_owning_groups.entry(pid).or_default();
                    if !owners.contains(&g.id) {
                        owners.push(g.id);
                    }
                }
                group_required_pages.insert(g.id, req_pages.clone());
                group_deps.push(GroupDeps {
                    group_id: g.id,
                    parent_group_id: parent_of_group.get(&g.id).copied(),
                    required_pages: req_pages,
                });
            }

            // Estimate decoded GPU payload bytes per page for ClusterStreamPool accounting.
            page_gpu_bytes.insert(root_id, root.gpu_bytes);
            for page in &dag.stream_pages {
                let mut bytes = 0u64;
                for &index in page_cluster_indices.get(&page.page_id).into_iter().flatten() {
                    let header = &dag.clusters[index];
                    bytes += cluster_payload_bytes(
                        0, usize::from(header.vertex_count), 3 * usize::from(header.triangle_count),
                    );
                }
                page_gpu_bytes.insert(page.page_id, bytes.max(256));
            }
            let root_bytes = page_gpu_bytes.get(&root_id).copied().unwrap_or(1024);
            let _gen = self
                .pool
                .admit_asset(asset_hash, root_id, root_bytes, group_deps);
        }

        let page_base = *pool_pages_len;
        let page_count = max_page.saturating_add(1);
        *pool_pages_len = pool_pages_len.saturating_add(page_count);

        let group_base = *pool_groups_len;
        let group_count = if any_group {
            max_group.saturating_add(1)
        } else {
            0
        };
        *pool_groups_len = pool_groups_len.saturating_add(group_count);

        let (root_verts, root_indices, root_offsets) = root.payload;
        let root_vert_span =
            vertex_alloc.allocate(u32::try_from(root_verts.len()).unwrap_or(0));
        let root_idx_span =
            index_alloc.allocate(u32::try_from(root_indices.len()).unwrap_or(0));
        pending_writes.push_vertices(root_vert_span.offset, &root_verts);
        pending_writes.push_indices(root_idx_span.offset, &root_indices);

        let mut root_offset_map: HashMap<usize, (u32, u32)> =
            HashMap::with_capacity(root_offsets.len());
        for (local_ci, v_off, i_off) in root_offsets {
            root_offset_map.insert(
                local_ci,
                (
                    root_vert_span.offset.saturating_add(v_off),
                    root_idx_span.offset.saturating_add(i_off),
                ),
            );
        }

        let mut base_records = Vec::with_capacity(dag.clusters.len());
        for (ci, header) in dag.clusters.iter().enumerate() {
            let local_cg = child_groups.get(ci).copied().unwrap_or(INVALID_GPU_ID);
            let global_cg = if local_cg == INVALID_GPU_ID {
                INVALID_GPU_ID
            } else {
                group_base.saturating_add(local_cg)
            };
            let mut rec = GpuClusterRecord::from_header(header, gpu_asset_id, global_cg);
            // Match legacy `VK_CULL_MODE_NONE` parity on rigid glTF meshes (CW-wound faces).
            rec.cone_axis_cutoff[3] = 1.0;
            rec.page_id = page_base.saturating_add(header.page_id);
            if let Some(&(v_off, i_off)) = root_offset_map.get(&ci) {
                rec.vertex_offset = v_off;
                rec.index_offset = i_off;
            } else {
                rec.vertex_offset = 0;
                rec.index_offset = 0;
            }
            base_records.push(rec);
        }

        let cluster_count = u32::try_from(base_records.len()).unwrap_or(0);
        let cluster_span = cluster_alloc.allocate(cluster_count);
        pending_writes.push_clusters(cluster_span.offset, &base_records);

        let cluster_slice = PoolSlice {
            cluster_base: cluster_span.offset,
            cluster_count: cluster_span.len,
        };
        let mut resident_pages = HashMap::new();
        resident_pages.insert(
            root_id,
            StreamedPageSlot {
                vertex_span: root_vert_span,
                index_span: root_idx_span,
            },
        );
        if has_stream_pages {
            self.any_stream_pages = true;
            self.stream_dag_addrs.push(dag_addr);
            self.changed_dags.insert(dag_addr);
            self.asset_to_dag.insert(gpu_asset_id, dag_addr);
            self.hash_to_dag.insert(asset_hash, dag_addr);
        }
        self.dags.insert(
            dag_addr,
            StreamedDag {
                dag: Arc::clone(dag),
                asset_hash,
                cluster_slice,
                base_records,
                page_base,
                page_count,
                group_base,
                group_count,
                resident_pages,
                page_cluster_indices,
                group_required_pages,
                page_primary_group,
                page_owning_groups,
                page_gpu_bytes,
                last_used_frame: frame_seq,
            },
        );
        cluster_slice
    }

    /// Ingest post-fence GPU [`GpuPageRequest`] feedback, schedule & upload pages
    /// within the per-frame upload budget, patch cluster headers, and defer-free
    /// any evicted stream pages back into the free-list allocators.
    #[expect(clippy::too_many_lines, reason = "feedback ingest, eviction reconcile, and page upload run as one atomic step")]
    pub(crate) fn process_feedback(
        &mut self,
        feedback: &[GpuPageRequest],
        threads: usize,
        frame_seq: u64,
        vertex_alloc: &mut FreeListSpanAllocator,
        index_alloc: &mut FreeListSpanAllocator,
        pending_writes: &mut PendingPoolWrites,
    ) {
        if self.stream_dag_addrs.is_empty() {
            self.last_frame_requests = 0;
            return;
        }
        self.last_frame_requests = u32::try_from(feedback.len()).unwrap_or(u32::MAX);

        // Update asset relevancy based on recent usage (multi-page streamed DAGs only).
        let relevant: Vec<[u8; 32]> = self
            .stream_dag_addrs
            .iter()
            .filter_map(|addr| self.dags.get(addr))
            .filter(|d| {
                frame_seq.saturating_sub(d.last_used_frame) <= STREAM_RELEVANCY_GRACE_FRAMES
            })
            .map(|d| d.asset_hash)
            .collect();
        self.pool.set_relevancy(frame_seq, &relevant);

        // Convert GPU requests (both direct page misses `flags == 0` and child-group fallbacks `flags == 1`).
        let mut converted = Vec::with_capacity(feedback.len());
        let mut seen_pages: HashSet<PageKey> = HashSet::new();
        for req in feedback {
            let gpu_asset_id = u16::try_from(req.asset_id & 0xFFFF).unwrap_or(0);
            let Some(&dag_addr) = self.asset_to_dag.get(&gpu_asset_id) else {
                continue;
            };
            let Some(dag_entry) = self.dags.get(&dag_addr) else {
                continue;
            };
            let root_id = dag_entry.dag.root_page.page_id;
            if req.flags == 1 {
                let Some(local_group) = req.page_id.checked_sub(dag_entry.group_base) else {
                    continue;
                };
                if let Some(req_pages) = dag_entry.group_required_pages.get(&local_group) {
                    for &local_page in req_pages {
                        if local_page == root_id {
                            continue;
                        }
                        let key = PageKey {
                            asset_id: dag_entry.asset_hash,
                            page_id: local_page,
                        };
                        if !seen_pages.insert(key) {
                            continue;
                        }
                        let byte_size = dag_entry
                            .page_gpu_bytes
                            .get(&local_page)
                            .copied()
                            .unwrap_or(64 * 1024);
                        converted.push(PageRequest {
                            key,
                            group_id: local_group,
                            priority: req.priority.max(0.01),
                            byte_size,
                        });
                    }
                }
            } else {
                let Some(local_page) = req.page_id.checked_sub(dag_entry.page_base) else {
                    continue;
                };
                if local_page == root_id {
                    continue;
                }
                let key = PageKey {
                    asset_id: dag_entry.asset_hash,
                    page_id: local_page,
                };
                if !seen_pages.insert(key) {
                    continue;
                }
                let group_id = dag_entry
                    .page_primary_group
                    .get(&local_page)
                    .copied()
                    .unwrap_or(0);
                let byte_size = dag_entry
                    .page_gpu_bytes
                    .get(&local_page)
                    .copied()
                    .unwrap_or(64 * 1024);
                converted.push(PageRequest {
                    key,
                    group_id,
                    priority: req.priority.max(0.01),
                    byte_size,
                });
            }
        }
        if !converted.is_empty() {
            self.pool.submit_feedback(frame_seq, &converted);
        }

        let evictions_before = self.pool.stats().evictions_total;
        let target = UPLOAD_TARGET.saturating_sub(pending_writes.upload_bytes());
        let tasks = self.pool.schedule_uploads_paced(frame_seq, target);

        // Reconcile stream pages only when `schedule_uploads` actually evicted pages.
        if self.pool.stats().evictions_total > evictions_before {
            for &dag_addr in &self.stream_dag_addrs {
                let Some(dag_entry) = self.dags.get_mut(&dag_addr) else {
                    continue;
                };
                let root_id = dag_entry.dag.root_page.page_id;
                let evicted: Vec<u32> = dag_entry
                    .resident_pages
                    .keys()
                    .copied()
                    .filter(|&pid| {
                        pid != root_id
                            && !self.pool.is_page_resident(PageKey {
                                asset_id: dag_entry.asset_hash,
                                page_id: pid,
                            })
                    })
                    .collect();
                for pid in evicted {
                    if let Some(slot) = dag_entry.resident_pages.remove(&pid) {
                        vertex_alloc.free_deferred(slot.vertex_span, frame_seq);
                        index_alloc.free_deferred(slot.index_span, frame_seq);
                        self.changed_dags.insert(dag_addr);
                    }
                }
            }
        }

        // Bound temporary decoded payloads even with a large upload budget.
        // Only expand immutable data in parallel. Commit in scheduler order
        // so generation checks, sibling activation and free-list offsets agree.
        for batch in tasks.chunks(256) {
            let decoded = self.decode_batch(batch, threads);
            for (task, result) in batch.iter().zip(decoded) {
                let Some(result) = result else { continue };
                let outcome = self.pool.complete_upload(
                    frame_seq,
                    task.key,
                    task.generation,
                    result.actual,
                    result.expected,
                );
                if !matches!(
                    outcome,
                    UploadOutcome::GroupActivated { .. } | UploadOutcome::PageInstalledWaitingSiblings { .. }
                ) {
                    continue;
                }

                let Some((verts, idxs, offsets)) = result.payload else {
                    continue;
                };
                let Some(dag_entry) = self.dags.get_mut(&result.addr) else {
                    continue;
                };
                let v_span = vertex_alloc.allocate(u32::try_from(verts.len()).unwrap_or(0));
                let i_span = index_alloc.allocate(u32::try_from(idxs.len()).unwrap_or(0));
                pending_writes.push_vertices(v_span.offset, &verts);
                pending_writes.push_indices(i_span.offset, &idxs);

                for (local_ci, v_off, i_off) in offsets {
                    if let Some(rec) = dag_entry.base_records.get_mut(local_ci) {
                        rec.vertex_offset = v_span.offset.saturating_add(v_off);
                        rec.index_offset = i_span.offset.saturating_add(i_off);
                        let global_slot = dag_entry
                            .cluster_slice
                            .cluster_base
                            .saturating_add(u32::try_from(local_ci).unwrap_or(0));
                        pending_writes.patch_cluster(global_slot, *rec);
                    }
                }
                if let Some(old_slot) = dag_entry.resident_pages.insert(
                    task.key.page_id,
                    StreamedPageSlot {
                        vertex_span: v_span,
                        index_span: i_span,
                    },
                ) {
                    vertex_alloc.free_deferred(old_slot.vertex_span, frame_seq);
                    index_alloc.free_deferred(old_slot.index_span, frame_seq);
                }
                self.changed_dags.insert(result.addr);
            }
        }
    }

    // Mark at the start of each rotating scenery scan. A prepared root
    // survives while the scan still finds it inside the warmup radius.
    pub(crate) fn begin_root_scan(&mut self) {
        self.root_scans = self.root_scans.saturating_add(1);
        self.roots.retain(|_, root| {
            let keep = root.usage == RootUse::Nearby;
            root.usage = RootUse::Unseen;
            keep
        });
    }

    // Never expand a large compact root in the synchronous warmup loop.
    // One background job may run at a time. If a camera cut gets there
    // first, normal admission can still decode the same immutable page.
    pub(crate) fn prefetch_root(&mut self, dag: &Arc<ClusterDag>) -> RootPrefetch {
        if self.contains(dag) {
            return RootPrefetch::Skip;
        }
        if let Some(root) = self.roots.get_mut(&Arc::as_ptr(dag).addr()) {
            root.usage = RootUse::Nearby;
            return RootPrefetch::Ready;
        }
        let bytes = dag.root_page.encoded.len();
        if bytes < 256 * 1024 || !dag.root_page.positions_q.is_empty() {
            return if dag.clusters.len() <= 1024 {
                RootPrefetch::Small
            } else {
                RootPrefetch::Skip
            };
        }
        // An encoded index can expand from one to four bytes. Check the
        // actual retained capacities again when the result arrives.
        // Give the largest uploads the first two sweeps before smaller
        // roots consume the lifetime allowance for speculative GPU pages.
        if self.root_scans <= 2 && bytes < 2 * 1024 * 1024 {
            return RootPrefetch::Skip;
        }
        if self.warming.is_none() && self.has_root_room(bytes.saturating_mul(4)) {
            let asset = Arc::clone(dag);
            self.warming = std::thread::Builder::new()
                .name("nanite-root".into())
                .spawn(move || PreparedRoot::decode(&asset))
                .ok();
        }
        RootPrefetch::Skip
    }

    fn has_root_room(&self, bytes: usize) -> bool {
        let used = self.roots.values().map(PreparedRoot::bytes).sum::<usize>();
        bytes <= ROOT_CACHE_BYTES.saturating_sub(used)
    }

    fn collect_root(&mut self) {
        self.roots
            .retain(|_, root| root.usage != RootUse::Visible && root.owner.strong_count() != 0);
        if !self
            .warming
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
        {
            return;
        }
        let Some(mut root) = self.warming.take().and_then(|job| job.join().ok()).flatten() else {
            return;
        };
        let addr = root.owner.as_ptr().addr();
        if !self.dags.contains_key(&addr) && self.has_root_room(root.bytes()) {
            root.usage = RootUse::Nearby;
            self.roots.insert(addr, root);
        }
    }

    // A turn can expose several large compact roots at once. Expand at
    // most 16 MiB of encoded data and keep all pool changes on the draw thread.
    pub(crate) fn prepare_roots<'a>(
        &mut self,
        visible: impl Iterator<Item = &'a Arc<ClusterDag>>,
        threads: usize,
    ) {
        self.collect_root();
        if threads < 2 {
            return;
        }
        let mut jobs = Vec::new();
        let mut seen = HashSet::new();
        for dag in visible {
            let root = &dag.root_page;
            if root.encoded.is_empty() || !root.positions_q.is_empty() || self.contains(dag) {
                continue;
            }
            let addr = Arc::as_ptr(dag).addr();
            if !self.roots.contains_key(&addr) && seen.insert(addr) {
                jobs.push((addr, dag));
            }
        }
        jobs.sort_unstable_by_key(|(_, dag)| std::cmp::Reverse(dag.root_page.encoded.len()));
        let mut remaining = 16 * 1024 * 1024;
        jobs.retain(|(_, dag)| {
            let bytes = dag.root_page.encoded.len();
            if bytes > remaining {
                return false;
            }
            remaining -= bytes;
            true
        });
        jobs.truncate(512);
        if jobs.len() < 2 || jobs.iter().map(|(_, dag)| dag.root_page.encoded.len()).sum::<usize>() < 128 * 1024 {
            return;
        }
        // parallel_map assigns contiguous slices. Stripe the largest
        // roots across those slices so one worker does not get them all.
        let width = jobs.len().div_ceil(threads);
        let lanes = jobs.len().div_ceil(width);
        let balanced: Vec<_> = (0..lanes).flat_map(|lane| jobs.iter().skip(lane).step_by(lanes).copied()).collect();
        for (key, value) in parallel_map(&balanced, threads, |&(addr, dag)| {
            Some((addr, PreparedRoot::decode(dag)?))
        })
        .into_iter()
        .flatten()
        {
            self.roots.insert(key, value);
        }
    }

    fn decode_batch(&self, tasks: &[genos_load::UploadTask], threads: usize) -> Vec<Option<DecodedUpload>> {
        parallel_map(tasks, threads.min(tasks.len() / 8), |task| {
            self.decode_upload(task.key)
        })
    }

    fn decode_upload(&self, key: PageKey) -> Option<DecodedUpload> {
        let &addr = self.hash_to_dag.get(&key.asset_id)?;
        let entry = self.dags.get(&addr)?;
        let page = entry.dag.page(key.page_id)?;
        // Compact pages verify during expansion. Report failed checks to
        // complete_upload as well, to retire their in-flight reservations.
        let decoded = page.decoded();
        let actual = match &decoded {
            Ok(std::borrow::Cow::Owned(_)) => page.sha256,
            _ => page.content_hash(),
        };
        let payload = decoded.ok().filter(|_| actual == page.sha256).map(|data| {
            let indices = entry
                .page_cluster_indices
                .get(&key.page_id)
                .map_or(&[][..], Vec::as_slice);
            decode_page_clusters(&entry.dag, &data, indices)
        });
        Some(DecodedUpload {
            addr,
            actual,
            expected: page.sha256,
            payload,
        })
    }

    /// Build the GPU residency word buffer whenever streamed DAG residency or
    /// global page/group layout changes. Returns `None` when no streamed DAGs exist
    /// or nothing changed since last frame.
    pub(crate) fn take_residency_update(
        &mut self,
        pool_pages_len: u32,
        pool_groups_len: u32,
    ) -> Option<Vec<u32>> {
        if !self.any_stream_pages {
            return None;
        }
        let layout = (pool_pages_len, pool_groups_len);
        if self.changed_dags.is_empty() && self.last_layout == layout {
            return None;
        }
        // All group dependencies are local to an asset. New allocations
        // append to each address space, but move the group section on the GPU.
        // Keep the two sections separate until we publish the complete snapshot.
        if pool_pages_len < self.last_layout.0 || pool_groups_len < self.last_layout.1 {
            self.changed_dags.extend(self.stream_dag_addrs.iter().copied());
        }
        self.page_words.resize(usize::try_from(pool_pages_len.max(1)).ok()?, 1);
        self.group_words.resize(usize::try_from(pool_groups_len).ok()?, 1);
        for dag_addr in self.changed_dags.drain() {
            let Some(dag_entry) = self.dags.get(&dag_addr) else {
                continue;
            };
            let root_id = dag_entry.dag.root_page.page_id;
            for local_p in 0..dag_entry.page_count {
                let gp = usize::try_from(dag_entry.page_base.saturating_add(local_p))
                    .unwrap_or(usize::MAX);
                let Some(slot) = self.page_words.get_mut(gp) else {
                    continue;
                };
                if local_p == root_id {
                    *slot = 1;
                } else {
                    let page_ok = self.pool.is_page_resident(PageKey {
                        asset_id: dag_entry.asset_hash,
                        page_id: local_p,
                    });
                    let groups_ok = dag_entry
                        .page_owning_groups
                        .get(&local_p)
                        .is_none_or(|gs| {
                            gs.iter()
                                .all(|&gid| self.pool.is_group_ready(dag_entry.asset_hash, gid))
                        });
                    *slot = u32::from(page_ok && groups_ok);
                }
            }
            for local_g in 0..dag_entry.group_count {
                let gg = usize::try_from(dag_entry.group_base.saturating_add(local_g)).unwrap_or(usize::MAX);
                if let Some(slot) = self.group_words.get_mut(gg) {
                    *slot = u32::from(self.pool.is_group_ready(dag_entry.asset_hash, local_g));
                }
            }
        }

        self.last_layout = layout;
        Some([self.page_words.as_slice(), self.group_words.as_slice()].concat())
    }

    /// Return the total count of currently resident stream pages (excluding root pages) across all DAGs.
    #[cfg(test)]
    pub(crate) fn resident_stream_page_count(&self) -> usize {
        self.dags
            .values()
            .map(|d| d.resident_pages.len().saturating_sub(1))
            .sum()
    }
}

fn compute_dag_asset_hash(dag: &ClusterDag, dag_addr: usize) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(&dag.root_page.sha256);
    h.update(&(u64::try_from(dag_addr).unwrap_or(0)).to_le_bytes());
    h.update(&(u64::try_from(dag.clusters.len()).unwrap_or(0)).to_le_bytes());
    h.finish()
}

pub(crate) enum RootPrefetch {
    Ready,
    Small,
    Skip,
}

#[derive(PartialEq, Eq)]
enum RootUse {
    Visible,
    Nearby,
    Unseen,
}

// A weak reference keeps the address unique without retaining the whole asset.
struct PreparedRoot {
    owner: std::sync::Weak<ClusterDag>,
    usage: RootUse,
    gpu_bytes: u64,
    payload: DecodedPageClusters,
}

impl PreparedRoot {
    fn decode(dag: &Arc<ClusterDag>) -> Option<Self> {
        let page = dag.root_page.decoded().ok()?;
        let clusters: Vec<_> = dag
            .clusters
            .iter()
            .enumerate()
            .filter_map(|(id, header)| (header.page_id == page.page_id).then_some(id))
            .collect();
        Some(Self {
            owner: Arc::downgrade(dag),
            usage: RootUse::Visible,
            gpu_bytes: cluster_payload_bytes(0, page.positions_q.len(), page.indices.len()).max(256),
            payload: decode_page_clusters(dag, &page, &clusters),
        })
    }

    fn bytes(&self) -> usize {
        let (vertices, indices, offsets) = &self.payload;
        vertices.capacity() * size_of::<NaniteClusterVertex>()
            + indices.capacity() * size_of::<u32>()
            + offsets.capacity() * size_of::<(usize, u32, u32)>()
    }
}

fn parallel_map<T: Sync, U: Send>(
    tasks: &[T],
    threads: usize,
    map: impl Fn(&T) -> Option<U> + Sync,
) -> Vec<Option<U>> {
    let mut output: Vec<_> = std::iter::repeat_with(|| None).take(tasks.len()).collect();
    let decode = |(input, slots): (&[T], &mut [Option<U>])| {
        for (task, slot) in input.iter().zip(slots) {
            *slot = map(task);
        }
    };
    let workers = threads.min(tasks.len()).max(1);
    if workers == 1 {
        decode((tasks, &mut output));
    } else {
        std::thread::scope(|scope| {
            let size = tasks.len().div_ceil(workers);
            let mut chunks = tasks.chunks(size).zip(output.chunks_mut(size));
            let first = chunks.next();
            for chunk in chunks {
                scope.spawn(move || decode(chunk));
            }
            if let Some(chunk) = first {
                decode(chunk);
            }
        });
    }
    output
}

struct DecodedUpload {
    addr: usize,
    actual: [u8; 32],
    expected: [u8; 32],
    payload: Option<DecodedPageClusters>,
}

type DecodedPageClusters = (Vec<NaniteClusterVertex>, Vec<u32>, Vec<(usize, u32, u32)>);

pub(crate) fn append_cluster(
    page: &ClusterPage,
    header: &genos_load::ClusterHeader,
    vertices: &mut Vec<NaniteClusterVertex>,
    indices: &mut Vec<u32>,
) {
    let v_start = usize::try_from(header.vertex_offset).unwrap_or(0);
    let v_count = usize::from(header.vertex_count);
    let i_start = usize::try_from(header.triangle_offset.saturating_mul(3)).unwrap_or(0);
    let i_count = usize::from(header.triangle_count).saturating_mul(3);

    // A negative U disables atlas sampling. Move the whole cluster by an
    // integer tile count so shared edges and UV gradients stay continuous.
    // The cooker fills a missing UV channel with (-1, -1).
    let coords = page.uvs.get(v_start..v_start.saturating_add(v_count)).unwrap_or_default();
    let shift = if coords.iter().all(|uv| uv.map(f32::to_bits) == [(-1_f32).to_bits(); 2]) {
        0.0
    } else {
        coords.iter().fold(0_f32, |m, uv| m.min(uv[0])).floor()
    };
    for local in 0..v_count {
        let idx = v_start.saturating_add(local);
        let pos = page
            .positions_q
            .get(idx)
            .map_or([0.0; 3], |&q| page.dequantize(q));
        let nrm = page.normals.get(idx).copied().unwrap_or([0.0, 1.0, 0.0]);
        let [u, v] = page.uvs.get(idx).copied().unwrap_or([0.0, 0.0]);
        vertices.push(NaniteClusterVertex::new(pos, nrm, [u - shift, v]));
    }
    if let Some(slice) = page.indices.get(i_start..i_start.saturating_add(i_count)) {
        indices.extend_from_slice(slice);
    }
}

fn decode_page_clusters(
    dag: &ClusterDag,
    page: &ClusterPage,
    cluster_indices: &[usize],
) -> DecodedPageClusters {
    let mut vertices = Vec::with_capacity(page.positions_q.len());
    let mut indices = Vec::with_capacity(page.indices.len());
    let mut offsets = Vec::with_capacity(cluster_indices.len());

    for &ci in cluster_indices {
        let Some(header) = dag.clusters.get(ci) else {
            continue;
        };
        let v_off = u32::try_from(vertices.len()).unwrap_or(0);
        let i_off = u32::try_from(indices.len()).unwrap_or(0);

        append_cluster(page, header, &mut vertices, &mut indices);
        offsets.push((ci, v_off, i_off));
    }

    (vertices, indices, offsets)
}

#[inline]
fn spheres_equal(a: BoundingSphere, b: BoundingSphere) -> bool {
    a.center[0].to_bits() == b.center[0].to_bits()
        && a.center[1].to_bits() == b.center[1].to_bits()
        && a.center[2].to_bits() == b.center[2].to_bits()
        && a.radius.to_bits() == b.radius.to_bits()
}

/// Reconstruct each non-leaf cluster's exact `child_group_id` from `dag.groups`.
///
/// In `genos-cook`, `simplify_group` assigns each parent cluster `self_error = g.parent_error`,
/// `self_group_bounds = g.bounds`, and `mip_level = g.mip_level + 1`, while `header.group_id`
/// stores the cluster's OWN parent group (`u32::MAX` at the root). Matching the exact group
/// tuple recovers `child_group_id` cleanly without changing the `.gcook` v3 binary format.
pub(crate) fn reconstruct_child_groups(dag: &ClusterDag) -> Vec<u32> {
    let mut group_by_id: HashMap<u32, usize> = HashMap::with_capacity(dag.groups.len());
    let mut groups_by_key: HashMap<(u16, u32), Vec<usize>> = HashMap::new();
    for (gi, g) in dag.groups.iter().enumerate() {
        group_by_id.insert(g.id, gi);
        groups_by_key
            .entry((g.mip_level.saturating_add(1), g.parent_error.to_bits()))
            .or_default()
            .push(gi);
    }

    let mut out = Vec::with_capacity(dag.clusters.len());
    for c in &dag.clusters {
        if c.is_leaf {
            out.push(INVALID_GPU_ID);
            continue;
        }
        let own_children: Option<&[u32]> = if c.group_id == INVALID_GPU_ID {
            None
        } else {
            group_by_id
                .get(&c.group_id)
                .and_then(|&gi| dag.groups.get(gi))
                .map(|g| g.child_group_ids.as_slice())
        };

        let mut matched = INVALID_GPU_ID;
        if let Some(candidates) = groups_by_key.get(&(c.mip_level, c.self_error.to_bits())) {
            for &gi in candidates {
                let g = &dag.groups[gi];
                if !spheres_equal(g.bounds, c.self_group_bounds) {
                    continue;
                }
                if let Some(allowed) = own_children {
                    if !allowed.is_empty() && !allowed.contains(&g.id) {
                        continue;
                    }
                }
                let mat_ok = g.cluster_indices.first().is_none_or(|&cid| {
                    dag.clusters
                        .get(usize::try_from(cid).unwrap_or(usize::MAX))
                        .is_none_or(|child| child.material_index == c.material_index)
                });
                if !mat_ok {
                    continue;
                }
                matched = g.id;
                break;
            }
        }
        if matched == INVALID_GPU_ID && c.group_id != INVALID_GPU_ID && group_by_id.contains_key(&c.group_id) {
            matched = c.group_id;
        }
        out.push(matched);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_load::{BackfaceCone, ClusterGroup, ClusterHeader, ClusterLimits};

    fn make_two_level_dag() -> Arc<ClusterDag> {
        let mut root_page = ClusterPage {
            page_id: 0,
            is_root: true,
            sha256: [0; 32],
            quant_origin: [0.0; 3],
            quant_step: 1.0 / 1024.0,
            positions_q: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            indices: Vec::new(),
            encoded: Vec::new(),
        };
        let mut stream_page = ClusterPage {
            page_id: 1,
            is_root: false,
            sha256: [0; 32],
            quant_origin: [0.0; 3],
            quant_step: 1.0 / 1024.0,
            positions_q: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            indices: Vec::new(),
            encoded: Vec::new(),
        };
        let tri_pos = [[0, 0, 0], [1024, 0, 0], [0, 1024, 0]];
        let tri_nrm = [[0.0, 0.0, 1.0]; 3];
        let tri_uv = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        let tri_idx = [0, 1, 2];

        let qbase_r = root_page.append_compact_cluster(&tri_pos, &tri_nrm, &tri_uv, &tri_idx);
        let qbase_l = stream_page.append_compact_cluster(&tri_pos, &tri_nrm, &tri_uv, &tri_idx);
        root_page.sha256 = root_page.content_hash();
        stream_page.sha256 = stream_page.content_hash();

        let group_bounds = BoundingSphere {
            center: [0.5, 0.5, 0.0],
            radius: 1.0,
        };
        let leaf = ClusterHeader {
            id: 0,
            group_id: 0,
            mip_level: 0,
            page_id: 1,
            material_index: 0,
            vertex_offset: 0,
            vertex_count: 3,
            triangle_offset: 0,
            triangle_count: 1,
            bounds: group_bounds,
            self_group_bounds: group_bounds,
            cone: BackfaceCone {
                apex: [0.5, 0.5, 0.0],
                axis: [0.0, 0.0, 1.0],
                cutoff: 1.0,
            },
            self_error: 0.0,
            parent_error: 0.25,
            parent_bounds: group_bounds,
            quant_base: qbase_l,
            is_leaf: true,
        };
        let root = ClusterHeader {
            id: 1,
            group_id: INVALID_GPU_ID, // Matches `genos-cook` root clusters!
            mip_level: 1,
            page_id: 0,
            material_index: 0,
            vertex_offset: 0,
            vertex_count: 3,
            triangle_offset: 0,
            triangle_count: 1,
            bounds: group_bounds,
            self_group_bounds: group_bounds,
            cone: BackfaceCone {
                apex: [0.5, 0.5, 0.0],
                axis: [0.0, 0.0, 1.0],
                cutoff: 1.0,
            },
            self_error: 0.25,
            parent_error: f32::INFINITY,
            parent_bounds: group_bounds,
            quant_base: qbase_r,
            is_leaf: false,
        };
        let group = ClusterGroup {
            id: 0,
            mip_level: 0,
            parent_error: 0.25,
            bounds: group_bounds,
            cluster_indices: vec![0],
            child_group_ids: Vec::new(),
            page_id: 1,
            page_count: 1,
        };
        Arc::new(ClusterDag {
            limits: ClusterLimits::LIMITS_128_128,
            quant_step: 1.0 / 1024.0,
            clusters: vec![leaf, root],
            groups: vec![group],
            bvh_nodes: Vec::new(),
            root_page,
            stream_pages: vec![stream_page],
            assemblies: Vec::new(),
            wind_bones: Vec::new(),
        })
    }

    #[test]
    fn tiled_cluster_keeps_the_texture_across_zero_and_preserves_missing_uvs() {
        let dag = make_two_level_dag();
        let mut page = dag.root_page.clone();
        page.uvs = vec![[-1.25, 0.], [0.25, 0.], [-0.25, 1.]];
        let (vertices, _, _) = decode_page_clusters(&dag, &page, &[1]);
        let u: Vec<_> = vertices.iter().map(|v| v.pos_u[3]).collect();
        assert!(u.iter().all(|&x| x >= 0.));
        assert!((u[0].fract() - 0.75).abs() < f32::EPSILON);
        assert!((u[1] - u[0] - 1.5).abs() < f32::EPSILON);
        page.uvs.fill([-1., -1.]);
        let (vertices, _, _) = decode_page_clusters(&dag, &page, &[1]);
        assert!(vertices.iter().all(|v| v.pos_u[3] < 0.));
    }

    fn compact_root(count: u32) -> Arc<ClusterDag> {
        let mut dag = make_two_level_dag();
        let data = Arc::make_mut(&mut dag);
        let root = data.clusters[1];
        data.root_page.encoded = data.root_page.encoded.repeat(usize::try_from(count).unwrap_or_default());
        data.root_page.sha256 = data.root_page.content_hash();
        data.root_page.positions_q.clear();
        data.root_page.normals.clear();
        data.root_page.uvs.clear();
        data.root_page.indices.clear();
        for i in 1..count {
            data.clusters.push(ClusterHeader {
                id: i + 1,
                vertex_offset: i * 3,
                triangle_offset: i,
                ..root
            });
        }
        dag
    }

    #[test]
    fn compact_roots_batched_on_a_turn_match_immediate_admission() -> Result<(), String> {
        let dags: Vec<_> = (0..11).map(|_| compact_root(600)).collect();
        assert!(dags[0].root_page.encoded.len() < 128 * 1024);
        let mut batch = NaniteStreamManager::default();
        let mut immediate = NaniteStreamManager::default();
        batch.prepare_roots(dags.iter().chain(dags.iter()), 4);
        assert_eq!(batch.roots.len(), dags.len());
        for dag in dags.iter().rev() {
            let expected = admit_root(&mut immediate, dag)?;
            let actual = admit_root(&mut batch, dag)?;
            assert_eq!(actual.vertices, expected.vertices);
            assert_eq!(actual.indices, expected.indices);
            assert_eq!(actual.clusters, expected.clusters);
        }
        Ok(())
    }

    fn admit_root(
        mgr: &mut NaniteStreamManager,
        dag: &Arc<ClusterDag>,
    ) -> Result<crate::nanite_pool::NanitePoolDelta, String> {
        let mut clusters = FreeListSpanAllocator::default();
        let mut vertices = FreeListSpanAllocator::default();
        let mut indices = FreeListSpanAllocator::default();
        let mut writes = PendingPoolWrites::default();
        mgr.get_or_admit_dag(
            dag,
            1,
            &mut clusters,
            &mut vertices,
            &mut indices,
            &mut writes,
            &mut 0,
            &mut 0,
        );
        writes
            .take_delta(clusters.high_water(), vertices.high_water(), indices.high_water())
            .ok_or_else(|| "missing root geometry".into())
    }

    #[test]
    fn a_camera_cut_before_or_after_prefetch_uploads_the_same_root() -> Result<(), String> {
        let dag = compact_root(5000);
        let mut cold = NaniteStreamManager::default();
        let mut warm = NaniteStreamManager::default();
        for mgr in [&mut cold, &mut warm] {
            for _ in 0..3 {
                mgr.begin_root_scan();
            }
            assert!(matches!(mgr.prefetch_root(&dag), RootPrefetch::Skip));
        }
        let first = admit_root(&mut cold, &dag)?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            warm.prepare_roots(std::iter::empty(), 1);
            if matches!(warm.prefetch_root(&dag), RootPrefetch::Ready) {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "root never became ready");
            std::thread::yield_now();
        }
        assert!(!warm.contains(&dag), "preparation must not pin GPU pages");
        let second = admit_root(&mut warm, &dag)?;
        assert_eq!(first.vertices.len(), 15000);
        assert_eq!(first.vertices, second.vertices);
        assert_eq!(first.indices, second.indices);
        assert_eq!(first.clusters, second.clusters);
        Ok(())
    }

    #[test]
    fn streamed_pages_stay_with_their_parents_when_one_upload_fails() -> Result<(), String> {
        let mut mgr = NaniteStreamManager::default();
        let mut clusters = FreeListSpanAllocator::default();
        let mut vertices = FreeListSpanAllocator::default();
        let mut indices = FreeListSpanAllocator::default();
        let mut pending = PendingPoolWrites::default();
        let (mut pages, mut groups) = (0, 0);
        let mut requests = Vec::new();
        for i in 0_u16..19 {
            let mut dag = make_two_level_dag();
            let leaf = &mut Arc::make_mut(&mut dag).stream_pages[0];
            leaf.quant_origin[0] = f32::from(i);
            leaf.sha256 = leaf.content_hash();
            leaf.positions_q.clear();
            if i == 8 {
                leaf.sha256[0] ^= 1;
            }
            mgr.get_or_admit_dag(
                &dag, 1, &mut clusters, &mut vertices, &mut indices, &mut pending,
                &mut pages, &mut groups,
            );
            let root = pending.take_delta(clusters.high_water(), vertices.high_water(), indices.high_water())
                .ok_or("missing root upload")?;
            requests.push(GpuPageRequest {
                asset_id: root.clusters[1].asset_and_mip >> 16,
                page_id: u32::from(i),
                priority: f32::from(i + 1),
                flags: 1,
            });
        }
        mgr.process_feedback(&requests, 3, 2, &mut vertices, &mut indices, &mut pending);
        let updates = pending.take_delta(clusters.high_water(), vertices.high_water(), indices.high_water())
            .ok_or("missing streamed triangles")?;
        assert_eq!(updates.vertices.len(), 18 * 3);
        assert_eq!(updates.cluster_writes.len(), 18);
        for (write, triangle) in updates.cluster_writes.iter().zip(updates.vertices.as_chunks::<3>().0) {
            let parent = u16::try_from(write.dst_offset / 2).map_err(|_| "bad asset index")?;
            assert_eq!(triangle[0].pos_u[0], f32::from(parent));
        }
        let state = mgr.take_residency_update(pages, groups).ok_or("missing residency")?;
        assert_eq!(state.len(), 57);
        assert!(mgr.take_residency_update(pages, groups).is_none());
        // Unstreamed meshes append always-resident pages and move the group section.
        let grown = mgr.take_residency_update(pages + 3, groups + 1).ok_or("missing layout change")?;
        assert_eq!(&grown[..38], &state[..38]);
        assert_eq!(&grown[38..41], &[1; 3]);
        assert_eq!(&grown[41..60], &state[38..]);
        assert_eq!(grown[60], 1);
        for (i, group) in state[38..].iter().enumerate() {
            assert_eq!(*group, u32::from(i != 8), "only the corrupt child falls back");
        }
        Ok(())
    }

    #[test]
    fn root_only_admission_streams_on_group_feedback_and_evicts_on_budget_shrink() {
        let mut dag = make_two_level_dag();
        let source = Arc::make_mut(&mut dag);
        for page in [&mut source.root_page, &mut source.stream_pages[0]] {
            page.positions_q = Vec::new();
            page.normals = Vec::new();
            page.uvs = Vec::new();
            page.indices = Vec::new();
        }
        let mut mgr = NaniteStreamManager::default();
        let mut c_alloc = FreeListSpanAllocator::default();
        let mut v_alloc = FreeListSpanAllocator::default();
        let mut i_alloc = FreeListSpanAllocator::default();
        let mut pending = PendingPoolWrites::default();
        let (mut pages_len, mut groups_len) = (0_u32, 0_u32);

        let slice = mgr.get_or_admit_dag(
            &dag,
            1,
            &mut c_alloc,
            &mut v_alloc,
            &mut i_alloc,
            &mut pending,
            &mut pages_len,
            &mut groups_len,
        );
        assert_eq!(slice.cluster_count, 2);
        assert_eq!(mgr.resident_stream_page_count(), 0, "only root page uploads initially");
        assert_eq!(v_alloc.live_elems(), 3, "only root page vertices allocated");

        let delta0 = pending
            .take_delta(c_alloc.high_water(), v_alloc.high_water(), i_alloc.high_water())
            .expect("initial root delta");
        // Verify root cluster's reconstructed child_group_id points to group 0 (not INVALID_GPU_ID).
        assert_eq!(delta0.clusters[0].child_group_id, INVALID_GPU_ID);
        assert_eq!(delta0.clusters[1].child_group_id, 0);

        // Initial residency: page 0 = 1, page 1 = 0, group 0 = 0.
        let res0 = mgr.take_residency_update(pages_len, groups_len).expect("initial residency");
        assert_eq!(res0, vec![1, 0, 0]);

        // GPU emits a child-group fallback request (`flags == 1`, `page_id == global_group_id == 0`).
        let asset_id = delta0.clusters[1].asset_and_mip >> 16;
        let saved = mgr.limit_uploads(0);
        mgr.process_feedback(
            &[GpuPageRequest {
                asset_id,
                page_id: 0,
                priority: 12.0,
                flags: 1,
            }],
            6,
            2,
            &mut v_alloc,
            &mut i_alloc,
            &mut pending,
        );
        assert_eq!(mgr.resident_stream_page_count(), 0, "no headroom for the child page");
        assert_eq!(v_alloc.live_elems(), 3, "root remains available under pressure");
        mgr.set_budget(saved);
        mgr.process_feedback(&[], 1, 3, &mut v_alloc, &mut i_alloc, &mut pending);
        assert_eq!(mgr.resident_stream_page_count(), 1, "deferred request survives the pressure");
        assert_eq!(v_alloc.live_elems(), 6, "both root and leaf vertices now resident");
        let delta1 = pending
            .take_delta(c_alloc.high_water(), v_alloc.high_water(), i_alloc.high_water())
            .expect("stream page upload + cluster patch delta");
        assert_eq!(delta0.vertices[1].pos_u, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(delta1.vertices, delta0.vertices);
        assert_eq!(delta1.indices, [0, 1, 2]);
        assert_eq!(delta1.cluster_writes.len(), 1);
        assert_eq!(delta1.cluster_writes[0].dst_offset, 0, "patched leaf cluster slot 0");
        assert_eq!(delta1.clusters[0].vertex_offset, 3);

        // Residency flips atomically: page 0 = 1, page 1 = 1, group 0 = 1.
        let res1 = mgr.take_residency_update(pages_len, groups_len).expect("post-stream residency");
        assert_eq!(res1, vec![1, 1, 1]);

        // Shrink budget below root+stream bytes to force eviction and verify instant parent fallback.
        let root_bytes = mgr.stats().root_bytes;
        mgr.set_budget(ClusterStreamBudget {
            max_resident_bytes: root_bytes,
            per_frame_upload_bytes: 16 * MIB,
            in_flight_frames: 0,
            relevancy_hold_frames: 60,
            dwell_frames: 0,
        });
        mgr.process_feedback(&[], 1, 4, &mut v_alloc, &mut i_alloc, &mut pending);
        assert_eq!(mgr.resident_stream_page_count(), 0, "stream page evicted under tight budget");
        assert_eq!(v_alloc.live_elems(), 3, "evicted stream page vertices deferred-freed");
        let res2 = mgr.take_residency_update(pages_len, groups_len).expect("post-eviction residency");
        assert_eq!(res2, vec![1, 0, 0], "group residency immediately falls back to root parent");
    }
}
