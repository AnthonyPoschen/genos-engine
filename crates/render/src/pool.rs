#![expect(clippy::as_conversions, reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md")]
#![cfg_attr(test, expect(clippy::cast_precision_loss, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"))]
#![cfg_attr(test, expect(clippy::expect_used, reason = "a test aborts when a fixture fails"))]

//! Resident shape blocks. Identical shapes share one span and the same offset.
//!
//! A level uploads a block once. A later frame reuses that offset. A shape with
//! no users returns to the free list. The free span stays untouched until the
//! in-flight frames can no longer read it.

mod indexed;
pub(crate) use indexed::{PackedVertices, WORDS};

use crate::pack::GpuVertex;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub offset: u32,
    /// Original corner count, independent of physical storage.
    pub count: u32,
    /// Unique vertices before the index suffix, or None for a direct draw.
    pub vertices: Option<u32>,
}

pub(crate) const LOCALITY_M: f32 = 1024.0;

struct Live {
    key: u64,
    pending: Option<usize>,
    offset: u32,
    count: u32,
    used: bool,
    last_draw_eye: [f32; 3],
    indexed_corners: Option<u32>,
}

impl Live {
    fn draw(&self) -> Block {
        Block {
            offset: self.offset,
            count: self.indexed_corners.unwrap_or(self.count),
            vertices: self.indexed_corners.map(|n| self.count - n.div_ceil(WORDS)),
        }
    }
}

struct Free {
    offset: u32,
    count: u32,
    /// Frames to wait before a new shape may overwrite this span.
    cool: u32,
}

/// Resident bytes live on the device. Pending records follow dirty spans in insertion order.
#[derive(Default)]
pub struct MeshPool {
    span: u32,
    pending: Vec<GpuVertex>,
    live: Vec<Live>,
    by_key: HashMap<u64, usize>,
    candidates: Vec<(usize, f32)>,
    free: Vec<Free>,
    dirty: Vec<(u32, u32)>,
    shared_vertices: u64,
    retained: u64,
}

impl MeshPool {
    pub fn begin_frame(&mut self) {
        for block in &mut self.live {
            block.used = false;
            block.pending = None;
        }
        self.uploaded();
        self.shared_vertices = 0;
        self.retained = 0;
    }

    pub fn contains(&self, key: u64) -> bool {
        self.by_key.contains_key(&key)
    }

    /// Drop one live block. The span can be reused on a later frame.
    pub fn release(&mut self, key: u64) {
        let Some(&index) = self.by_key.get(&key) else {
            return;
        };
        self.retire(index);
    }

    fn retire(&mut self, index: usize) {
        let block = self.live.swap_remove(index);
        self.by_key.remove(&block.key);
        if let Some(moved) = self.live.get(index) {
            self.by_key.insert(moved.key, index);
        }
        self.free.push(Free {
            offset: block.offset,
            count: block.count,
            cool: 2,
        });
    }

    /// Return the resident block for `key`. Copy `verts` only when the key is new.
    pub fn use_mesh(&mut self, key: u64, verts: &[GpuVertex]) -> Option<Block> {
        if let Some(&index) = self.by_key.get(&key) {
            let block = &mut self.live[index];
            if block.used {
                self.shared_vertices += u64::from(block.count);
            }
            block.used = true;
            return Some(block.draw());
        }
        self.insert(key, verts, None)
    }

    fn insert(&mut self, key: u64, verts: &[GpuVertex], indexed_corners: Option<u32>) -> Option<Block> {
        if verts.is_empty() {
            return None;
        }
        let count = u32::try_from(verts.len()).ok()?;
        let offset = self.alloc(count)?;
        self.pending.extend_from_slice(verts);
        self.by_key.insert(key, self.live.len());
        self.live.push(Live {
            key,
            pending: Some(self.dirty.len()),
            offset,
            count,
            used: true,
            last_draw_eye: [0.0; 3],
            indexed_corners,
        });
        self.dirty.push((offset, count));
        self.live.last().map(Live::draw)
    }

    pub fn keep_nearby(
        &mut self,
        candidates: impl IntoIterator<Item = (u64, f32)>,
        eye: [f32; 3],
        radius: f32,
        mut remaining: u64,
    ) {
        for block in &mut self.live {
            if block.used {
                block.last_draw_eye = eye;
            }
        }
        if radius <= 0.0 || remaining == 0 {
            return;
        }
        self.candidates.clear();
        let mut total = 0;
        for (key, distance) in candidates {
            let Some(&index) = self.by_key.get(&key) else {
                continue;
            };
            let block = &self.live[index];
            if block.used || distance > radius {
                continue;
            }
            if distance > LOCALITY_M {
                let travel_squared: f32 = eye
                    .iter()
                    .zip(block.last_draw_eye)
                    .map(|(now, then)| (now - then).powi(2))
                    .sum();
                if travel_squared > LOCALITY_M * LOCALITY_M {
                    continue;
                }
            }
            total += u64::from(block.count);
            self.candidates.push((index, distance));
        }
        if total > remaining {
            self.candidates.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
        }
        for &(index, _) in &self.candidates {
            let block = &mut self.live[index];
            let count = u64::from(block.count);
            if !block.used && count <= remaining {
                block.used = true;
                remaining -= count;
                self.retained += count;
            }
        }
    }

    pub fn retained_vertices(&self) -> u64 {
        self.retained
    }

    pub fn finish_frame(&mut self) {
        for span in &mut self.free {
            if span.cool > 0 {
                span.cool -= 1;
            }
        }
        let mut index = 0;
        while index < self.live.len() {
            if self.live[index].used {
                index += 1;
                continue;
            }
            self.retire(index);
        }
        self.free.sort_unstable_by_key(|span| span.offset);
        self.free.dedup_by(|right, left| {
            if left.cool == 0 && right.cool == 0 && left.offset + left.count == right.offset {
                left.count += right.count;
                true
            } else {
                false
            }
        });
        while let Some(last) = self.free.last() {
            if last.cool != 0 || last.offset + last.count != self.span {
                break;
            }
            self.span = last.offset;
            self.free.pop();
        }
    }

    pub fn shared_vertices(&self) -> u64 {
        self.shared_vertices
    }

    pub fn live_vertices(&self) -> u64 {
        self.live.iter().map(|b| u64::from(b.count)).sum()
    }

    /// Original corners and unique vertices of resident indexed meshes.
    pub fn indexed_counts(&self) -> (u64, u64) {
        let mut counts = (0, 0);
        for block in &self.live {
            if let Some(corners) = block.indexed_corners {
                counts.0 += u64::from(corners);
                counts.1 += u64::from(block.count - corners.div_ceil(WORDS));
            }
        }
        counts
    }

    pub fn fragmented(&self) -> bool {
        !self.free.is_empty()
    }

    /// Repack before a buffer growth. The caller waits for old draws before upload.
    pub fn compact(&mut self, mut copy: impl FnMut(u32, u32, u32)) -> impl Fn(u32) -> u32 {
        self.live.sort_unstable_by_key(|block| block.offset);
        let mut moves = Vec::with_capacity(self.live.len());
        let mut next = 0u32;
        for (index, block) in self.live.iter_mut().enumerate() {
            self.by_key.insert(block.key, index);
            moves.push((block.offset, next));
            if let Some(index) = block.pending {
                self.dirty[index].0 = next;
            } else {
                copy(block.offset, next, block.count);
            }
            block.offset = next;
            next += block.count;
        }
        self.free.clear();
        self.span = next;
        move |first| {
            let end = moves.partition_point(|(old, _)| *old <= first);
            let (old, new) = moves[end - 1];
            new + (first - old)
        }
    }

    pub fn dirty(&self) -> &[(u32, u32)] {
        &self.dirty
    }

    pub fn span(&self) -> u32 {
        self.span
    }

    pub fn pending(&self) -> &[GpuVertex] {
        &self.pending
    }

    pub fn uploaded(&mut self) {
        self.pending = Vec::new();
        self.dirty.clear();
    }

    fn alloc(&mut self, count: u32) -> Option<u32> {
        if let Some(index) = self
            .free
            .iter()
            .position(|span| span.cool == 0 && span.count >= count)
        {
            let span = self.free.swap_remove(index);
            if span.count > count {
                self.free.push(Free {
                    offset: span.offset + count,
                    count: span.count - count,
                    cool: 0,
                });
            }
            return Some(span.offset);
        }
        let offset = self.span;
        self.span = self.span.checked_add(count)?;
        Some(offset)
    }
}

#[cfg(test)]
fn blank_vertex() -> GpuVertex {
    GpuVertex {
        pos: [0.0; 3],
        albedo: [1.0; 3],
        normal: [0.0, 1.0, 0.0],
        shade: 1.0,
        uv: [-1.0, -1.0],
        joints: [0; 4],
        weights: [0; 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verts(count: usize) -> Vec<GpuVertex> {
        (0..count)
            .map(|index| {
                let mut vert = blank_vertex();
                vert.pos[0] = index as f32;
                vert
            })
            .collect()
    }

    #[test]
    fn nearby_mesh_survives_a_turn_without_an_upload_and_yields_to_visible_meshes() {
        let mut pool = MeshPool::default();
        pool.begin_frame();
        for key in 1..=3 {
            pool.use_mesh(key, &verts(6));
        }
        pool.finish_frame();
        pool.begin_frame();
        pool.use_mesh(3, &[]);
        pool.keep_nearby([(1, 80.0), (2, 8.0)], [0.0; 3], 100.0, 6);
        pool.finish_frame();
        assert!(!pool.contains(1));
        assert!(pool.contains(3));
        pool.begin_frame();
        assert!(pool.use_mesh(2, &[]).is_some());
        assert_eq!(pool.dirty(), []);
        pool.finish_frame();
        pool.begin_frame();
        pool.keep_nearby([(2, 8.0)], [0.0; 3], 4.0, 6);
        pool.finish_frame();
        assert!(!pool.contains(2));
    }

    #[test]
    fn compaction_preserves_partial_draws_and_shared_shapes() {
        let mut pool = MeshPool::default();
        pool.begin_frame();
        pool.use_mesh(1, &verts(6));
        let second = pool.use_mesh(2, &verts(9)).expect("second");
        pool.finish_frame();
        pool.begin_frame();
        pool.use_mesh(2, &[]);
        pool.use_mesh(2, &[]);
        pool.finish_frame();
        assert!(pool.pending().is_empty());
        pool.use_mesh(3, &verts(6));
        let mut copies = Vec::new();
        let first = pool.compact(|src, dst, count| copies.push((src, dst, count)))(second.offset + 3);
        assert_eq!(copies, [(6, 0, 9)]);
        assert_eq!(first, 3);
        assert_eq!(pool.span(), 15);
        assert_eq!(pool.pending()[3].pos[0], 3.0);
        assert_eq!(pool.shared_vertices(), 9);
        assert_eq!(pool.dirty(), &[(9, 6)]);
        assert_eq!(pool.use_mesh(2, &[]).expect("retained").offset, 0);
    }

    #[test]
    fn adjacent_retired_shapes_fit_one_larger_mesh_without_growing_the_pool() {
        let mut pool = MeshPool::default();
        pool.begin_frame();
        for key in 1..=3 {
            pool.use_mesh(key, &verts(6));
        }
        pool.finish_frame();
        for _ in 0..3 {
            pool.begin_frame();
            pool.use_mesh(3, &[]);
            pool.finish_frame();
        }
        pool.begin_frame();
        let combined = pool.use_mesh(4, &verts(12)).expect("combined");
        assert_eq!(combined.offset, 0);
        assert_eq!(pool.span(), 18);
    }

    #[test]
    fn identical_shapes_share_a_block_and_a_free_span_is_reused() {
        let mut pool = MeshPool::default();
        pool.begin_frame();
        let first = pool.use_mesh(1, &verts(3)).expect("first shape");
        let again = pool.use_mesh(1, &[]).expect("same shape");
        pool.finish_frame();
        assert_eq!(first, again);
        assert_eq!(first.offset, 0);
        assert_eq!(pool.dirty(), &[(0, 3)]);

        pool.begin_frame();
        let kept_first = pool.use_mesh(1, &[]).expect("same shape again");
        let second = pool.use_mesh(2, &verts(2)).expect("second shape");
        pool.finish_frame();
        assert_eq!(kept_first.offset, 0);
        assert_eq!(second.offset, 3);
        assert!(pool.contains(1));
        assert_eq!(pool.dirty(), &[(3, 2)]);

        pool.begin_frame();
        let kept = pool.use_mesh(2, &[]).expect("kept shape");
        pool.finish_frame();
        assert_eq!(kept.offset, 3);
        assert!(!pool.contains(1));

        pool.begin_frame();
        pool.use_mesh(2, &[]).expect("stay live");
        pool.finish_frame();
        pool.begin_frame();
        pool.use_mesh(2, &[]).expect("stay live");
        pool.finish_frame();

        pool.begin_frame();
        let reused = pool.use_mesh(3, &verts(3)).expect("reused span");
        assert_eq!(reused.offset, 0);
        assert_eq!(pool.use_mesh(2, &[]).expect("live block").offset, 3);
    }
}
