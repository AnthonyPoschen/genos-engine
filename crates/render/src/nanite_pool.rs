//! Free-list span allocator and multi-range scatter delta packing for Nanite's
//! persistent `Memory::Device` geometry pools (`clusters`, `vertices`, `indices`).
//!
//! Freed spans cool for [`POOL_COOLDOWN_FRAMES`] frames before re-entering the
//! coalesced free-list so live in-flight GPU work can never observe an overwritten
//! slot without requiring a `wait_flight` stall or whole-pool compaction reset.

use std::collections::VecDeque;

use crate::nanite_vis::GpuClusterRecord;
use crate::NaniteClusterVertex;

/// Number of frames a freed span must wait before returning to the free-list.
/// With 2 flights in flight (`slot 0` and `slot 1`), `N + 3` guarantees every
/// command buffer referencing frame `N` has completed its fence wait.
pub(crate) const POOL_COOLDOWN_FRAMES: u64 = 3;

/// Element span `[offset .. offset + len)` inside a persistent GPU pool buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PoolSpan {
    pub offset: u32,
    pub len: u32,
}

impl PoolSpan {
    #[inline]
    pub(crate) const fn end(self) -> u32 {
        self.offset.saturating_add(self.len)
    }

    #[inline]
    pub(crate) const fn is_empty(self) -> bool {
        self.len == 0
    }
}

/// Coalesced best-fit span allocator with deferred GPU-safety retirement.
#[derive(Clone, Debug, Default)]
pub(crate) struct FreeListSpanAllocator {
    high_water: u32,
    live_elems: u32,
    cooling_elems: u32,
    free_elems: u32,
    free: Vec<PoolSpan>,
    cooling: VecDeque<(u64, PoolSpan)>,
}

impl FreeListSpanAllocator {
    #[inline]
    pub(crate) const fn high_water(&self) -> u32 {
        self.high_water
    }

    #[inline]
    pub(crate) const fn live_elems(&self) -> u32 {
        self.live_elems
    }

    #[inline]
    pub(crate) const fn free_elems(&self) -> u32 {
        self.free_elems
    }

    #[inline]
    pub(crate) const fn cooling_elems(&self) -> u32 {
        self.cooling_elems
    }

    #[cfg(test)]
    #[inline]
    pub(crate) fn hole_count(&self) -> usize {
        self.free.len()
    }

    pub(crate) fn clear(&mut self) {
        self.high_water = 0;
        self.live_elems = 0;
        self.cooling_elems = 0;
        self.free_elems = 0;
        self.free.clear();
        self.cooling.clear();
    }

    /// Allocate `len` contiguous elements using best-fit reuse from the cooled
    /// free-list, falling back to a tail bump at `high_water`.
    pub(crate) fn allocate(&mut self, len: u32) -> PoolSpan {
        if len == 0 {
            return PoolSpan::default();
        }
        let mut best_idx: Option<usize> = None;
        let mut best_len = u32::MAX;
        for (i, span) in self.free.iter().enumerate() {
            if span.len >= len && span.len < best_len {
                best_len = span.len;
                best_idx = Some(i);
                if span.len == len {
                    break;
                }
            }
        }
        let allocated = if let Some(idx) = best_idx {
            let span = self.free[idx];
            if span.len == len {
                self.free.remove(idx);
            } else {
                self.free[idx] = PoolSpan {
                    offset: span.offset.saturating_add(len),
                    len: span.len - len,
                };
            }
            self.free_elems = self.free_elems.saturating_sub(len);
            PoolSpan {
                offset: span.offset,
                len,
            }
        } else {
            let offset = self.high_water;
            self.high_water = self.high_water.saturating_add(len);
            PoolSpan { offset, len }
        };
        self.live_elems = self.live_elems.saturating_add(len);
        allocated
    }

    /// Defer releasing `span` until `frame + POOL_COOLDOWN_FRAMES`.
    pub(crate) fn free_deferred(&mut self, span: PoolSpan, frame: u64) {
        if span.is_empty() {
            return;
        }
        self.live_elems = self.live_elems.saturating_sub(span.len);
        self.cooling_elems = self.cooling_elems.saturating_add(span.len);
        self.cooling.push_back((frame, span));
    }

    /// Reclaim every retired span whose cooldown elapsed by `frame`, coalesce
    /// adjacent holes, and trim any trailing free hole from `high_water`.
    pub(crate) fn tick(&mut self, frame: u64) {
        let mut changed = false;
        while let Some(&(retired_frame, span)) = self.cooling.front() {
            if frame < retired_frame.saturating_add(POOL_COOLDOWN_FRAMES) {
                break;
            }
            let _ = self.cooling.pop_front();
            self.cooling_elems = self.cooling_elems.saturating_sub(span.len);
            self.insert_free_coalesced(span);
            changed = true;
        }
        if changed {
            while let Some(&last) = self.free.last() {
                if last.end() == self.high_water {
                    let _ = self.free.pop();
                    self.free_elems = self.free_elems.saturating_sub(last.len);
                    self.high_water = last.offset;
                } else {
                    break;
                }
            }
        }
    }

    fn insert_free_coalesced(&mut self, span: PoolSpan) {
        if span.is_empty() {
            return;
        }
        self.free_elems = self.free_elems.saturating_add(span.len);
        let pos = self.free.partition_point(|s| s.offset < span.offset);
        let merge_left = pos > 0 && self.free[pos - 1].end() == span.offset;
        let merge_right = pos < self.free.len() && span.end() == self.free[pos].offset;
        match (merge_left, merge_right) {
            (true, true) => {
                let right = self.free.remove(pos);
                self.free[pos - 1].len = self.free[pos - 1]
                    .len
                    .saturating_add(span.len)
                    .saturating_add(right.len);
            }
            (true, false) => {
                self.free[pos - 1].len = self.free[pos - 1].len.saturating_add(span.len);
            }
            (false, true) => {
                self.free[pos].offset = span.offset;
                self.free[pos].len = self.free[pos].len.saturating_add(span.len);
            }
            (false, false) => {
                self.free.insert(pos, span);
            }
        }
    }
}

/// One element range copy from a packed per-frame staging slice into a persistent GPU pool buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PoolWrite {
    pub dst_offset: u32,
    pub src_offset: u32,
    pub len: u32,
}

/// Append a write range, coalescing directly with the previous range when both
/// source and destination are contiguous.
pub(crate) fn push_pool_write(
    writes: &mut Vec<PoolWrite>,
    dst_offset: u32,
    src_offset: u32,
    len: u32,
) {
    if len == 0 {
        return;
    }
    if let Some(last) = writes.last_mut() {
        if last.dst_offset.saturating_add(last.len) == dst_offset
            && last.src_offset.saturating_add(last.len) == src_offset
        {
            last.len = last.len.saturating_add(len);
            return;
        }
    }
    writes.push(PoolWrite {
        dst_offset,
        src_offset,
        len,
    });
}

/// Multi-range incremental delta for the persistent GPU `Memory::Device` geometry pools.
/// Contiguous tail appends coalesce into a single `PoolWrite`, while free-list slot
/// reuse and streamed-page cluster patches emit targeted scatter regions from the same
/// packed host-RAM staging buffer.
pub(crate) struct NanitePoolDelta {
    pub cluster_high_water: u32,
    pub vertex_high_water: u32,
    pub index_high_water: u32,
    pub cluster_writes: Vec<PoolWrite>,
    pub vertex_writes: Vec<PoolWrite>,
    pub index_writes: Vec<PoolWrite>,
    pub clusters: Vec<GpuClusterRecord>,
    pub vertices: Vec<NaniteClusterVertex>,
    pub indices: Vec<u32>,
}

impl NanitePoolDelta {
    pub(crate) fn clear_preserving_capacity(&mut self) {
        self.cluster_writes.clear();
        self.vertex_writes.clear();
        self.index_writes.clear();
        self.clusters.clear();
        self.vertices.clear();
        self.indices.clear();
    }
}

/// Accumulates pending scatter/append pool writes across one frame (or across a
/// skipped `OUT_OF_DATE` resize frame via [`PendingPoolWrites::prepend_delta`]).
#[derive(Default)]
pub(crate) struct PendingPoolWrites {
    cluster_writes: Vec<PoolWrite>,
    vertex_writes: Vec<PoolWrite>,
    index_writes: Vec<PoolWrite>,
    clusters: Vec<GpuClusterRecord>,
    vertices: Vec<NaniteClusterVertex>,
    indices: Vec<u32>,
}

impl PendingPoolWrites {
    pub(crate) fn upload_bytes(&self) -> u64 {
        let bytes = size_of_val(self.vertices.as_slice())
            + size_of_val(self.indices.as_slice())
            + size_of_val(self.clusters.as_slice());
        u64::try_from(bytes).unwrap_or(u64::MAX)
    }

    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.clusters.is_empty() && self.vertices.is_empty() && self.indices.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.cluster_writes.clear();
        self.vertex_writes.clear();
        self.index_writes.clear();
        self.clusters.clear();
        self.vertices.clear();
        self.indices.clear();
    }

    pub(crate) fn push_clusters(&mut self, dst_offset: u32, records: &[GpuClusterRecord]) {
        if records.is_empty() {
            return;
        }
        let src_offset = u32::try_from(self.clusters.len()).unwrap_or(0);
        let len = u32::try_from(records.len()).unwrap_or(0);
        self.clusters.extend_from_slice(records);
        push_pool_write(&mut self.cluster_writes, dst_offset, src_offset, len);
    }

    /// Append rebased cluster records directly into the staging vector without a temporary `Vec`.
    pub(crate) fn push_clusters_iter(
        &mut self,
        dst_offset: u32,
        count: usize,
        iter: impl Iterator<Item = GpuClusterRecord>,
    ) {
        if count == 0 {
            return;
        }
        let src_offset = u32::try_from(self.clusters.len()).unwrap_or(0);
        self.clusters.reserve(count);
        self.clusters.extend(iter);
        let len = u32::try_from(count).unwrap_or(0);
        push_pool_write(&mut self.cluster_writes, dst_offset, src_offset, len);
    }

    /// Overwrite one cluster header at `dst_slot`. If `dst_slot` already has a
    /// pending write in this frame's batch, patches it in-place so copy regions
    /// remain strictly non-overlapping for single-call `vkCmdCopyBuffer`.
    pub(crate) fn patch_cluster(&mut self, dst_slot: u32, record: GpuClusterRecord) {
        for w in &self.cluster_writes {
            if dst_slot >= w.dst_offset && dst_slot < w.dst_offset.saturating_add(w.len) {
                let src_idx = usize::try_from(w.src_offset.saturating_add(dst_slot - w.dst_offset))
                    .unwrap_or(usize::MAX);
                if let Some(slot) = self.clusters.get_mut(src_idx) {
                    *slot = record;
                    return;
                }
            }
        }
        let src_offset = u32::try_from(self.clusters.len()).unwrap_or(0);
        self.clusters.push(record);
        push_pool_write(&mut self.cluster_writes, dst_slot, src_offset, 1);
    }

    pub(crate) fn push_vertices(&mut self, dst_offset: u32, vertices: &[NaniteClusterVertex]) {
        if vertices.is_empty() {
            return;
        }
        let src_offset = u32::try_from(self.vertices.len()).unwrap_or(0);
        let len = u32::try_from(vertices.len()).unwrap_or(0);
        self.vertices.extend_from_slice(vertices);
        push_pool_write(&mut self.vertex_writes, dst_offset, src_offset, len);
    }

    pub(crate) fn push_indices(&mut self, dst_offset: u32, indices: &[u32]) {
        if indices.is_empty() {
            return;
        }
        let src_offset = u32::try_from(self.indices.len()).unwrap_or(0);
        let len = u32::try_from(indices.len()).unwrap_or(0);
        self.indices.extend_from_slice(indices);
        push_pool_write(&mut self.index_writes, dst_offset, src_offset, len);
    }

    /// Drain all queued writes into a frame [`NanitePoolDelta`] while optionally reusing
    /// heap capacity from a prior consumed delta to eliminate per-frame OS page faults.
    pub(crate) fn take_delta_recycling(
        &mut self,
        cluster_high_water: u32,
        vertex_high_water: u32,
        index_high_water: u32,
        mut spare: Option<NanitePoolDelta>,
    ) -> Option<NanitePoolDelta> {
        if self.is_empty() {
            if let Some(mut s) = spare.take() {
                s.clear_preserving_capacity();
                self.absorb_capacity(s);
            }
            return None;
        }
        let (c_w, v_w, i_w, c, v, i) = if let Some(mut s) = spare.take() {
            s.clear_preserving_capacity();
            (
                std::mem::replace(&mut self.cluster_writes, s.cluster_writes),
                std::mem::replace(&mut self.vertex_writes, s.vertex_writes),
                std::mem::replace(&mut self.index_writes, s.index_writes),
                std::mem::replace(&mut self.clusters, s.clusters),
                std::mem::replace(&mut self.vertices, s.vertices),
                std::mem::replace(&mut self.indices, s.indices),
            )
        } else {
            (
                std::mem::take(&mut self.cluster_writes),
                std::mem::take(&mut self.vertex_writes),
                std::mem::take(&mut self.index_writes),
                std::mem::take(&mut self.clusters),
                std::mem::take(&mut self.vertices),
                std::mem::take(&mut self.indices),
            )
        };
        Some(NanitePoolDelta {
            cluster_high_water,
            vertex_high_water,
            index_high_water,
            cluster_writes: c_w,
            vertex_writes: v_w,
            index_writes: i_w,
            clusters: c,
            vertices: v,
            indices: i,
        })
    }

    #[cfg(test)]
    pub(crate) fn take_delta(
        &mut self,
        cluster_high_water: u32,
        vertex_high_water: u32,
        index_high_water: u32,
    ) -> Option<NanitePoolDelta> {
        self.take_delta_recycling(cluster_high_water, vertex_high_water, index_high_water, None)
    }

    fn absorb_capacity(&mut self, spare: NanitePoolDelta) {
        if self.clusters.capacity() < spare.clusters.capacity() {
            self.clusters = spare.clusters;
        }
        if self.vertices.capacity() < spare.vertices.capacity() {
            self.vertices = spare.vertices;
        }
        if self.indices.capacity() < spare.indices.capacity() {
            self.indices = spare.indices;
        }
        if self.cluster_writes.capacity() < spare.cluster_writes.capacity() {
            self.cluster_writes = spare.cluster_writes;
        }
        if self.vertex_writes.capacity() < spare.vertex_writes.capacity() {
            self.vertex_writes = spare.vertex_writes;
        }
        if self.index_writes.capacity() < spare.index_writes.capacity() {
            self.index_writes = spare.index_writes;
        }
    }

    /// Release truly oversized temporary CPU staging vectors (> 128 MiB) off-thread once bursts settle.
    pub(crate) fn shrink_if_oversized(&mut self) {
        const MAX_IDLE_VERTS: usize = (128 << 20) / 48;
        if self.is_empty() && self.vertices.capacity() > MAX_IDLE_VERTS {
            let old = (
                std::mem::take(&mut self.clusters),
                std::mem::take(&mut self.vertices),
                std::mem::take(&mut self.indices),
                std::mem::take(&mut self.cluster_writes),
                std::mem::take(&mut self.vertex_writes),
                std::mem::take(&mut self.index_writes),
            );
            let _ = std::thread::Builder::new()
                .name("nanite-free".to_string())
                .spawn(move || drop(old));
        }
    }

    /// Prepend an unconsumed delta (e.g., from a skipped `OUT_OF_DATE` resize frame)
    /// ahead of any newly queued writes. Later writes to the same cluster slot win.
    pub(crate) fn prepend_delta(&mut self, earlier: NanitePoolDelta) {
        if self.is_empty() {
            self.cluster_writes = earlier.cluster_writes;
            self.vertex_writes = earlier.vertex_writes;
            self.index_writes = earlier.index_writes;
            self.clusters = earlier.clusters;
            self.vertices = earlier.vertices;
            self.indices = earlier.indices;
            return;
        }
        let later_c_writes = std::mem::take(&mut self.cluster_writes);
        let later_c = std::mem::take(&mut self.clusters);
        self.cluster_writes = earlier.cluster_writes;
        self.clusters = earlier.clusters;
        for w in later_c_writes {
            let start = usize::try_from(w.src_offset).unwrap_or(0);
            let count = usize::try_from(w.len).unwrap_or(0);
            if let Some(slice) = later_c.get(start..start.saturating_add(count)) {
                let mut overlap = false;
                let dst_end = w.dst_offset.saturating_add(w.len);
                for prev in &self.cluster_writes {
                    let prev_end = prev.dst_offset.saturating_add(prev.len);
                    if w.dst_offset < prev_end && prev.dst_offset < dst_end {
                        overlap = true;
                        break;
                    }
                }
                if overlap {
                    for (i, &rec) in slice.iter().enumerate() {
                        let slot = w.dst_offset.saturating_add(u32::try_from(i).unwrap_or(0));
                        self.patch_cluster(slot, rec);
                    }
                } else {
                    self.push_clusters(w.dst_offset, slice);
                }
            }
        }

        prepend_stream(&mut self.vertex_writes, &mut self.vertices, earlier.vertex_writes, earlier.vertices);
        prepend_stream(&mut self.index_writes, &mut self.indices, earlier.index_writes, earlier.indices);
    }
}

fn prepend_stream<T: Copy>(
    later_writes: &mut Vec<PoolWrite>,
    later_data: &mut Vec<T>,
    earlier_writes: Vec<PoolWrite>,
    mut earlier_data: Vec<T>,
) {
    let shift = u32::try_from(earlier_data.len()).unwrap_or(0);
    earlier_data.extend_from_slice(later_data);
    let mut merged = earlier_writes;
    for w in later_writes.drain(..) {
        push_pool_write(&mut merged, w.dst_offset, w.src_offset.saturating_add(shift), w.len);
    }
    *later_writes = merged;
    *later_data = earlier_data;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocator_enforces_cooldown_coalesces_and_reuses_best_fit() {
        let mut alloc = FreeListSpanAllocator::default();
        let a = alloc.allocate(10);
        let b = alloc.allocate(20);
        let c = alloc.allocate(15);
        let d = alloc.allocate(5);
        assert_eq!((a.offset, b.offset, c.offset, d.offset), (0, 10, 30, 45));
        assert_eq!(alloc.high_water(), 50);
        assert_eq!(alloc.live_elems(), 50);

        // Free `b` and `c` on frame 10; they must remain cooling until frame 13.
        alloc.free_deferred(b, 10);
        alloc.free_deferred(c, 10);
        assert_eq!(alloc.live_elems(), 15);
        assert_eq!(alloc.cooling_elems(), 35);

        alloc.tick(12);
        assert_eq!(alloc.free_elems(), 0);
        let e = alloc.allocate(12);
        assert_eq!(e.offset, 50, "must not reuse cooling span before frame + 3");

        // At frame 13, `b` [10..30) and `c` [30..45) cool and coalesce into [10..45).
        alloc.tick(13);
        assert_eq!(alloc.cooling_elems(), 0);
        assert_eq!(alloc.hole_count(), 1);
        assert_eq!(alloc.free_elems(), 35);

        // Also free `a` [0..10) at frame 13 -> cools at frame 16 -> merges into [0..45).
        alloc.free_deferred(a, 13);
        alloc.tick(16);
        assert_eq!(alloc.hole_count(), 1);
        assert_eq!(alloc.free_elems(), 45);

        // Best-fit reuse inside [0..45) leaves [25..45).
        let f = alloc.allocate(25);
        assert_eq!(f, PoolSpan { offset: 0, len: 25 });
        assert_eq!(alloc.free_elems(), 20);
        assert_eq!(alloc.high_water(), 62);

        // Free tail `e` [50..62) and `d` [45..50); once cooled, tail trims back to 25!
        alloc.free_deferred(e, 16);
        alloc.free_deferred(d, 16);
        alloc.tick(19);
        assert_eq!(alloc.hole_count(), 0);
        assert_eq!(alloc.free_elems(), 0);
        assert_eq!(alloc.high_water(), 25);
        assert_eq!(alloc.live_elems(), 25);
    }

    fn dummy_cluster(vertex_offset: u32) -> GpuClusterRecord {
        GpuClusterRecord {
            bounds_center_radius: [0.0; 4],
            self_group_bounds_center_radius: [0.0; 4],
            parent_bounds_center_radius: [0.0; 4],
            cone_apex_self_error: [0.0; 4],
            cone_axis_cutoff: [0.0, 0.0, 0.0, 1.0],
            parent_error: 1.0e32,
            page_id: 0,
            child_group_id: crate::nanite_vis::INVALID_GPU_ID,
            material_id: 0,
            vertex_offset,
            index_offset: 0,
            tri_and_vert_count: 0,
            asset_and_mip: 0,
        }
    }

    #[test]
    fn pending_writes_coalesce_contiguous_and_dedup_cluster_patches() {
        let mut pending = PendingPoolWrites::default();
        let c0 = dummy_cluster(10);
        let c1 = dummy_cluster(20);
        let c2 = dummy_cluster(99);

        pending.push_clusters(0, &[c0]);
        pending.push_clusters(1, &[c1]);
        assert_eq!(pending.cluster_writes.len(), 1);
        assert_eq!(
            pending.cluster_writes[0],
            PoolWrite {
                dst_offset: 0,
                src_offset: 0,
                len: 2,
            }
        );

        // Patching slot 1 in-place updates existing staged entry without adding overlapping write.
        pending.patch_cluster(1, c2);
        assert_eq!(pending.cluster_writes.len(), 1);
        assert_eq!(pending.clusters[1].vertex_offset, 99);

        // Non-contiguous scatter write emits a second region.
        pending.patch_cluster(5, c0);
        assert_eq!(pending.cluster_writes.len(), 2);
        assert_eq!(
            pending.cluster_writes[1],
            PoolWrite {
                dst_offset: 5,
                src_offset: 2,
                len: 1,
            }
        );

        let delta1 = pending.take_delta(6, 0, 0).expect("delta1");
        let c3 = dummy_cluster(777);
        pending.patch_cluster(1, c3);
        pending.prepend_delta(delta1);
        let merged = pending.take_delta(6, 0, 0).expect("merged");
        assert_eq!(merged.cluster_writes.len(), 2);
        assert_eq!(merged.clusters[1].vertex_offset, 777);
    }
}
