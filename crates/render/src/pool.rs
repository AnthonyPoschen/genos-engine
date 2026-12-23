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

#[derive(PartialEq)]
enum SceneUse {
    Drawn,
    Nearby,
    None,
}

struct Live {
    key: u64,
    page: usize,
    offset: u32,
    count: u32,
    used: bool,
    prefetched: bool,
    scene: SceneUse,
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

pub(crate) struct Page {
    pub(crate) start: u32,
    pub(crate) count: u32,
    pub(crate) active: bool,
    live_blocks: u32,
    terrain: bool,
}

struct Free {
    page: usize,
    offset: u32,
    count: u32,
    /// Frames to wait before a new shape may overwrite this span.
    cool: u32,
}

/// Resident bytes live on the device. Pending records follow dirty spans in insertion order.
#[derive(Default)]
pub struct MeshPool {
    span: u32,
    pages: Vec<Page>,
    pending: Vec<GpuVertex>,
    live: Vec<Live>,
    by_key: HashMap<u64, usize>,
    candidates: Vec<(usize, f32)>,
    free: Vec<Free>,
    dirty: Vec<(u32, u32)>,
    shared_vertices: u64,
    retained: u64,
    pub(crate) preview: bool,
    covered_pages: Vec<bool>,
}

impl MeshPool {
    pub fn begin_frame(&mut self) {
        for block in &mut self.live {
            block.used = false;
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
        let page = &mut self.pages[block.page];
        page.live_blocks -= 1;
        page.active = page.live_blocks != 0;
        self.free.push(Free {
            page: block.page,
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
            block.prefetched = false;
            return Some(block.draw());
        }
        self.insert(key, verts, None, false)
    }

    fn insert(&mut self, key: u64, verts: &[GpuVertex], indexed_corners: Option<u32>, terrain: bool) -> Option<Block> {
        if verts.is_empty() {
            return None;
        }
        let count = u32::try_from(verts.len()).ok()?;
        let (page, offset) = self.alloc(count, terrain)?;
        self.pending.extend_from_slice(verts);
        self.by_key.insert(key, self.live.len());
        self.live.push(Live {
            key,
            page,
            offset,
            count,
            used: true,
            prefetched: false,
            scene: SceneUse::None,
            last_draw_eye: [0.0; 3],
            indexed_corners,
        });
        self.dirty.push((offset, count));
        self.live.last().map(Live::draw)
    }

    // Prefetch runs after visible admission and retention. Anchor the new
    // page to the loading camera just as if it had been drawn there.
    pub(crate) fn prefetched(&mut self, key: u64, eye: [f32; 3]) {
        if let Some(&index) = self.by_key.get(&key) {
            self.live[index].last_draw_eye = eye;
            self.live[index].prefetched = true;
        }
    }

    /// Reserve the last visible scene while a preview uses the same pool.
    /// Charge every page once, including its free spans. A page already
    /// needed by the preview costs no extra device memory.
    pub(crate) fn keep_scene(&mut self, mut remaining: u64) {
        self.covered_pages.clear();
        self.covered_pages.resize(self.pages.len(), false);
        for block in &self.live {
            if block.used {
                self.covered_pages[block.page] = true;
            }
        }
        // If the heap shrank, preserve the view at the counter first.
        for priority in [SceneUse::Drawn, SceneUse::Nearby] {
            for block in &mut self.live {
                if block.scene != priority || block.used {
                    continue;
                }
                if !self.covered_pages[block.page] {
                    let cost = u64::from(self.pages[block.page].count);
                    if cost > remaining {
                        continue;
                    }
                    remaining -= cost;
                    self.covered_pages[block.page] = true;
                }
                block.used = true;
                self.retained += u64::from(block.count);
            }
        }
    }

    #[cfg(test)]
    pub fn keep_nearby(
        &mut self, candidates: impl IntoIterator<Item = (u64, f32)>,
        eye: [f32; 3], radius: f32, remaining: u64,
    ) {
        self.keep_nearby_pages(candidates, eye, radius, remaining, u64::MAX);
    }

    // Charge holes in partially occupied pages too. A page already drawn
    // this frame has no additional device cost when retaining its neighbours.
    pub(crate) fn keep_nearby_pages(
        &mut self,
        candidates: impl IntoIterator<Item = (u64, f32)>,
        eye: [f32; 3],
        radius: f32,
        mut remaining: u64,
        page_limit: u64,
    ) -> u64 {
        let mut pages = page_limit;
        self.covered_pages.clear();
        self.covered_pages.resize(self.pages.len(), false);
        let active: u64 = self.pages.iter().filter(|page| page.active)
            .map(|page| u64::from(page.count)).sum();
        for block in &mut self.live {
            if !self.preview {
                block.scene = if block.used { SceneUse::Drawn } else { SceneUse::None };
            }
            if block.used {
                if !self.covered_pages[block.page] {
                    pages = pages.saturating_sub(u64::from(self.pages[block.page].count));
                    self.covered_pages[block.page] = true;
                }
                block.last_draw_eye = eye;
            }
        }
        if radius <= 0.0 || remaining == 0 {
            return pages;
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
        if total > remaining || active > page_limit {
            self.candidates.sort_unstable_by(|a, b| {
                self.live[a.0].prefetched.cmp(&self.live[b.0].prefetched)
                    .then_with(|| a.1.total_cmp(&b.1))
            });
        }
        for &(index, _) in &self.candidates {
            let block = &mut self.live[index];
            let count = u64::from(block.count);
            if !block.used && count <= remaining {
                if !self.covered_pages[block.page] {
                    let cost = u64::from(self.pages[block.page].count);
                    if cost > pages {
                        continue;
                    }
                    pages -= cost;
                    self.covered_pages[block.page] = true;
                }
                block.used = true;
                remaining -= count;
                if !self.preview {
                    block.scene = SceneUse::Nearby;
                }
                self.retained += count;
            }
        }
        pages
    }

    pub(crate) fn speculative_vertices(&self) -> u64 {
        self.live.iter().filter(|block| block.prefetched).map(|block| u64::from(block.count)).sum()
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
            if left.page == right.page
                && left.cool == 0
                && right.cool == 0
                && left.offset + left.count == right.offset
            {
                left.count += right.count;
                true
            } else {
                false
            }
        });
        for tail in self.free.iter().rev() {
            if tail.cool != 0 || tail.offset + tail.count < self.span {
                break;
            }
            self.span = self.span.min(tail.offset);
        }
    }

    pub fn shared_vertices(&self) -> u64 {
        self.shared_vertices
    }

    pub fn used_vertices(&self) -> u64 {
        self.live.iter().filter(|b| b.used).map(|b| u64::from(b.count)).sum()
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

    pub(crate) fn pages(&self) -> &[Page] {
        &self.pages
    }

    pub(crate) fn location(&self, offset: u32) -> (usize, u32) {
        let index = self.pages.partition_point(|page| page.start <= offset) - 1;
        let local = offset - self.pages[index].start;
        debug_assert!(local < self.pages[index].count);
        (index, local)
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

    fn alloc(&mut self, count: u32, terrain: bool) -> Option<(usize, u32)> {
        let available = self
            .free
            .iter()
            .position(|span| {
                span.cool == 0 && self.pages[span.page].terrain == terrain
                    && if terrain { span.count == count } else { span.count >= count }
            });
        let mut span = match available {
            Some(index) => self.free.swap_remove(index),
            None => self.add_page(count, terrain)?,
        };
        let page = &mut self.pages[span.page];
        page.live_blocks += 1;
        page.active = true;
        let location = (span.page, span.offset);
        span.offset += count;
        span.count -= count;
        self.span = self.span.max(span.offset);
        if span.count != 0 {
            self.free.push(span);
        }
        Some(location)
    }

    fn add_page(&mut self, required: u32, terrain: bool) -> Option<Free> {
        let stride = u32::try_from(std::mem::size_of::<GpuVertex>()).ok()?;
        let first = 64 * 1024 / stride;
        let limit = 32 * 1024 * 1024 / stride;
        let start = self.pages.last().map_or(0, |page| page.start + page.count);
        let target = if terrain {
            required
        } else {
            self.pages.iter().rev().find(|page| !page.terrain)
                .map_or(first, |page| page.count.saturating_mul(2).min(limit))
        };
        start.checked_add(required)?;
        let count = target.max(required).min(u32::MAX - start);
        let page = self.pages.len();
        self.pages.push(Page {
            start,
            count,
            active: false,
            live_blocks: 0,
            terrain,
        });
        Some(Free {
            page,
            offset: start,
            count,
            cool: 0,
        })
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
    fn a_preview_preserves_scene_pages_until_the_device_needs_them() {
        let mut pool = MeshPool::default();
        pool.begin_frame();
        let scene = pool.use_mesh(1, &verts(6)).expect("scene");
        pool.keep_nearby([], [0.; 3], 0., 0);
        pool.finish_frame();
        let page = u64::from(pool.pages()[0].count);
        pool.preview = true;
        for _ in 0..3 {
            pool.begin_frame();
            pool.use_mesh(2, &verts(2048)).expect("preview");
            pool.keep_nearby([], [0.; 3], 0., 0);
            pool.keep_scene(page);
            pool.finish_frame();
        }
        pool.preview = false;
        pool.begin_frame();
        assert_eq!(pool.use_mesh(1, &[]), Some(scene));
        assert!(pool.dirty().is_empty());
        pool.keep_nearby([], [0.; 3], 0., 0);
        pool.finish_frame();
        pool.preview = true;
        pool.begin_frame();
        pool.use_mesh(2, &verts(2048)).expect("preview");
        pool.keep_nearby([], [0.; 3], 0., 0);
        pool.keep_scene(page - 1);
        pool.finish_frame();
        assert!(!pool.contains(1));
        assert!(pool.contains(2));
    }

    #[test]
    fn preview_keeps_neighbours_when_possible_and_prioritises_the_counter_view() {
        let mut pool = MeshPool::default();
        pool.begin_frame();
        pool.use_mesh(1, &verts(6)).expect("neighbour");
        pool.use_mesh(2, &verts(1024)).expect("counter");
        pool.finish_frame();
        let counter_page = u64::from(pool.pages[1].count);
        pool.begin_frame();
        pool.use_mesh(2, &[]).expect("counter");
        pool.keep_nearby([(1, 1.)], [0.; 3], 10., 6);
        pool.finish_frame();
        pool.preview = true;
        for budget in [u64::MAX, counter_page] {
            pool.begin_frame();
            pool.use_mesh(3, &verts(4096)).expect("preview");
            pool.keep_scene(budget);
            pool.finish_frame();
            assert_eq!(pool.contains(1), budget == u64::MAX);
            assert!(pool.contains(2));
        }
        pool.preview = false;
        pool.begin_frame();
        pool.use_mesh(2, &[]).expect("counter");
        assert!(pool.dirty().is_empty());
    }

    #[test]
    fn sparse_pages_cost_their_full_allocation_and_share_it_with_visible_geometry() {
        let mut pool = MeshPool::default();
        pool.begin_frame();
        pool.use_mesh(1, &verts(6));
        pool.use_mesh(2, &verts(6));
        pool.use_mesh(3, &verts(1024));
        pool.finish_frame();
        let first = u64::from(pool.pages[0].count);
        let second = u64::from(pool.pages[1].count);
        pool.begin_frame();
        pool.use_mesh(1, &[]);
        // Enough for the individual blocks but one vertex short of the second page.
        pool.keep_nearby_pages([(2, 5.), (3, 1.)], [0.; 3], 10., 1500, first + second - 1);
        pool.finish_frame();
        assert!(pool.contains(1));
        assert!(pool.contains(2));
        assert!(!pool.contains(3));
        assert!(!pool.pages[1].active);
    }


    #[test]
    fn turning_back_reuses_a_drawn_mesh_before_a_closer_speculative_one() {
        let mut pool = MeshPool::default();
        pool.begin_frame();
        pool.use_mesh(1, &verts(6));
        pool.use_mesh(2, &verts(6));
        pool.prefetched(2, [0.; 3]);
        pool.finish_frame();
        pool.begin_frame();
        pool.keep_nearby([(1, 100.), (2, 5.)], [0.; 3], 200., 6);
        pool.finish_frame();
        assert!(!pool.contains(2));
        pool.begin_frame();
        assert!(pool.use_mesh(1, &[]).is_some());
        assert!(pool.dirty().is_empty());
    }

    #[test]
    fn a_prefetched_distant_chunk_survives_yaw_until_the_camera_leaves() {
        let eye = [21500., 172., -15000.];
        let mut pool = MeshPool::default();
        pool.begin_frame();
        pool.use_mesh(1, &verts(6));
        pool.prefetched(1, eye);
        pool.begin_frame();
        pool.keep_nearby([(1, 8000.)], eye, 10000., 6);
        pool.finish_frame();
        assert!(pool.contains(1));
        assert_eq!(pool.dirty(), []);
        pool.begin_frame();
        pool.keep_nearby([(1, 8000.)], [0.; 3], 10000., 6);
        pool.finish_frame();
        assert!(!pool.contains(1));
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
    fn growth_preserves_partial_draws_and_shared_shapes() {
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
        assert_eq!(pool.shared_vertices(), 9);
        assert!(pool.pages()[0].active);
        pool.begin_frame();
        let new = pool.use_mesh(3, &verts(1024)).expect("new page");
        assert_eq!(pool.location(new.offset), (1, 0));
        assert_eq!(pool.location(second.offset + 3), (0, 9));
        assert_eq!(pool.pending()[3].pos[0], 3.0);
        assert_eq!(pool.dirty(), &[(new.offset, 1024)]);
        assert_eq!(pool.use_mesh(2, &[]), Some(second));
    }

    #[test]
    fn retired_pages_reopen_without_merging_across_buffer_boundaries() {
        let mut pool = MeshPool::default();
        pool.begin_frame();
        pool.use_mesh(1, &verts(1024));
        pool.use_mesh(2, &verts(2048));
        pool.finish_frame();
        for _ in 0..3 {
            pool.begin_frame();
            pool.finish_frame();
        }
        assert_eq!(pool.span(), 0);
        assert!(pool.pages().iter().all(|page| !page.active));

        pool.begin_frame();
        let large = pool.use_mesh(3, &verts(1500)).expect("second page");
        assert_eq!(pool.location(large.offset), (1, 0));
        assert!(pool.pages()[1].active);
        let small = pool.use_mesh(4, &verts(1024)).expect("first page");
        assert_eq!(pool.location(small.offset), (0, 0));
        assert!(pool.pages()[0].active);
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
