//! Cluster page streaming and bounded VRAM pool for virtualized geometry.
//!
//! Shares the VRAM budget and relevancy rules of [`crate::stream`]. Hierarchy
//! metadata and root pages stay pinned for admitted assets while finer stream
//! pages upload within a per-frame byte cap, flip atomically by replacement
//! group, and retire with a deferred `in_flight_frames` delay.

use std::collections::{BTreeMap, BTreeSet};

const MIB: u64 = 1024 * 1024;

/// VRAM, upload, retirement, relevancy, and dwell parameters for [`ClusterStreamPool`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClusterStreamBudget {
    pub max_resident_bytes: u64,
    pub per_frame_upload_bytes: u64,
    pub in_flight_frames: u64,
    pub relevancy_hold_frames: u64,
    pub dwell_frames: u64,
}

impl ClusterStreamBudget {
    /// Low quality preset (128 MiB resident cap).
    #[must_use]
    pub const fn low() -> Self {
        Self {
            max_resident_bytes: 128 * MIB,
            per_frame_upload_bytes: 16 * MIB,
            in_flight_frames: 3,
            relevancy_hold_frames: 60,
            dwell_frames: 16,
        }
    }

    /// Medium quality preset (256 MiB resident cap).
    #[must_use]
    pub const fn medium() -> Self {
        Self {
            max_resident_bytes: 256 * MIB,
            per_frame_upload_bytes: 16 * MIB,
            in_flight_frames: 3,
            relevancy_hold_frames: 60,
            dwell_frames: 16,
        }
    }

    /// High quality preset (512 MiB resident cap).
    #[must_use]
    pub const fn high() -> Self {
        Self {
            max_resident_bytes: 512 * MIB,
            per_frame_upload_bytes: 16 * MIB,
            in_flight_frames: 3,
            relevancy_hold_frames: 60,
            dwell_frames: 16,
        }
    }
}

impl Default for ClusterStreamBudget {
    fn default() -> Self {
        Self::high()
    }
}

/// Unique key identifying one cluster page inside an asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PageKey {
    pub asset_id: [u8; 32],
    pub page_id: u32,
}

/// Post-fence GPU feedback request for one cluster page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageRequest {
    pub key: PageKey,
    pub group_id: u32,
    pub priority: f32,
    pub byte_size: u64,
}

/// Scheduled asynchronous page upload work item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadTask {
    pub key: PageKey,
    pub group_id: u32,
    pub generation: u64,
    pub byte_size: u64,
}

/// Dependency closure for one atomic replacement group in an asset's cluster DAG.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupDeps {
    pub group_id: u32,
    /// Ancestor group kept pinned until every page in `required_pages` is resident.
    pub parent_group_id: Option<u32>,
    /// All pages that must be resident before `group_id` flips active.
    pub required_pages: Vec<u32>,
}

/// Result of completing an asynchronous page upload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadOutcome {
    /// Page installed and all dependency pages of its replacement group are now resident.
    GroupActivated { group_id: u32 },
    /// Page installed, but sibling pages are still missing so the ancestor stays pinned.
    PageInstalledWaitingSiblings { group_id: u32, missing_pages: usize },
    /// Arrival rejected because the asset generation changed or the upload was no longer pending.
    RejectedStale,
    /// Arrival rejected because the SHA-256 checksum did not match.
    RejectedCorrupt,
}

/// Telemetry counters for `geom_stream_stats` and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClusterStreamStats {
    pub resident_bytes: u64,
    pub budget_bytes: u64,
    pub root_bytes: u64,
    pub stream_bytes: u64,
    pub queue_depth: u64,
    pub page_misses: u64,
    pub pinned_ancestors: u64,
    pub uploads_this_frame: u64,
    pub bytes_uploaded_this_frame: u64,
    pub evictions_total: u64,
    pub corrupt_rejections: u64,
    pub stale_rejections: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct AssetRecord {
    asset_id: [u8; 32],
    root_page_id: u32,
    root_bytes: u64,
    generation: u64,
    group_deps: BTreeMap<u32, GroupDeps>,
    relevant: bool,
    left_relevancy_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ResidentPage {
    key: PageKey,
    group_id: u32,
    byte_size: u64,
    uploaded_frame: u64,
    last_used_frame: u64,
    last_priority: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct InFlightUpload {
    task: UploadTask,
    priority: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RetiredSlot {
    key: PageKey,
    byte_size: u64,
    retired_at: u64,
}

/// Serializable/clonable snapshot of [`ClusterStreamPool`] state for `geom_snapshot` / `geom_restore`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClusterStreamSnapshot {
    pub frame: u64,
    pub generation: u64,
    pub budget: ClusterStreamBudget,
    pub resident_keys: Vec<PageKey>,
    pub relevant_assets: Vec<[u8; 32]>,
    assets: Vec<AssetRecord>,
    stream_pages: Vec<ResidentPage>,
    pending: Vec<PageRequest>,
    in_flight: Vec<InFlightUpload>,
    retired: Vec<RetiredSlot>,
    page_misses: u64,
    uploads_this_frame: u64,
    bytes_uploaded_this_frame: u64,
    evictions_total: u64,
    corrupt_rejections: u64,
    stale_rejections: u64,
}

/// Bounded VRAM cluster page streamer with atomic replacement group activation.
#[derive(Clone, Debug)]
pub struct ClusterStreamPool {
    budget: ClusterStreamBudget,
    frame: u64,
    generation: u64,
    assets: BTreeMap<[u8; 32], AssetRecord>,
    stream_pages: BTreeMap<PageKey, ResidentPage>,
    pending: BTreeMap<PageKey, PageRequest>,
    in_flight: BTreeMap<PageKey, InFlightUpload>,
    retired: Vec<RetiredSlot>,
    page_misses: u64,
    uploads_this_frame: u64,
    bytes_uploaded_this_frame: u64,
    evictions_total: u64,
    corrupt_rejections: u64,
    stale_rejections: u64,
}

impl ClusterStreamPool {
    /// Create a new streaming pool governed by `budget`.
    #[must_use]
    pub fn new(budget: ClusterStreamBudget) -> Self {
        Self {
            budget,
            frame: 0,
            generation: 0,
            assets: BTreeMap::new(),
            stream_pages: BTreeMap::new(),
            pending: BTreeMap::new(),
            in_flight: BTreeMap::new(),
            retired: Vec::new(),
            page_misses: 0,
            uploads_this_frame: 0,
            bytes_uploaded_this_frame: 0,
            evictions_total: 0,
            corrupt_rejections: 0,
            stale_rejections: 0,
        }
    }

    /// Reconstruct a pool directly from a [`ClusterStreamSnapshot`].
    #[must_use]
    pub fn from_snapshot(snapshot: &ClusterStreamSnapshot) -> Self {
        let mut pool = Self::new(snapshot.budget);
        pool.restore(snapshot);
        pool
    }

    /// Current budget configuration.
    #[must_use]
    pub const fn budget(&self) -> ClusterStreamBudget {
        self.budget
    }

    /// Update the pool budget at runtime.
    pub fn set_budget(&mut self, budget: ClusterStreamBudget) {
        self.budget = budget;
    }

    /// Current generation for an admitted asset, or `None` if unknown.
    #[must_use]
    pub fn asset_generation(&self, asset_id: [u8; 32]) -> Option<u64> {
        self.assets.get(&asset_id).map(|asset| asset.generation)
    }

    /// Admit an asset and pin its root page as always-resident.
    ///
    /// Re-admitting an existing `asset_id` models a hot-reload: the asset's
    /// generation increments, in-flight uploads for the old generation are
    /// invalidated, and old stream pages are retired with `in_flight_frames`
    /// delay. Returns the asset's new generation.
    pub fn admit_asset(
        &mut self,
        asset_id: [u8; 32],
        root_page_id: u32,
        root_bytes: u64,
        group_deps: Vec<GroupDeps>,
    ) -> u64 {
        let mut dep_map = BTreeMap::new();
        for dep in group_deps {
            dep_map.insert(dep.group_id, dep);
        }

        let (new_gen, relevant, left_relevancy_at) =
            if let Some(existing) = self.assets.get(&asset_id) {
                let next_gen = existing.generation.saturating_add(1);
                let rel = existing.relevant;
                let left = existing.left_relevancy_at;
                self.retire_asset_stream_pages(asset_id);
                (next_gen, rel, left)
            } else {
                (1, true, None)
            };

        self.generation = self.generation.saturating_add(1).max(new_gen);
        self.assets.insert(
            asset_id,
            AssetRecord {
                asset_id,
                root_page_id,
                root_bytes,
                generation: new_gen,
                group_deps: dep_map,
                relevant,
                left_relevancy_at,
            },
        );
        new_gen
    }

    /// Update the set of relevant assets for `frame`.
    ///
    /// Assets leaving relevancy remain resident for `relevancy_hold_frames`
    /// before becoming eviction candidates.
    pub fn set_relevancy(&mut self, frame: u64, relevant_assets: &[[u8; 32]]) {
        self.frame = self.frame.max(frame);
        let relevant_set: BTreeSet<[u8; 32]> = relevant_assets.iter().copied().collect();

        for asset in self.assets.values_mut() {
            if relevant_set.contains(&asset.asset_id) {
                asset.relevant = true;
                asset.left_relevancy_at = None;
            } else if asset.relevant {
                asset.relevant = false;
                asset.left_relevancy_at = Some(frame);
            }
        }

        self.pending
            .retain(|key, _| relevant_set.contains(&key.asset_id));
    }

    /// Ingest post-fence GPU feedback requests.
    ///
    /// Deduplicates across instances (keeping max priority), ignores assets
    /// outside relevancy, and refreshes `last_used_frame` on resident pages.
    pub fn submit_feedback(&mut self, frame: u64, requests: &[PageRequest]) {
        self.frame = self.frame.max(frame);

        for &req in requests {
            let Some(asset) = self.assets.get(&req.key.asset_id) else {
                continue;
            };
            if !asset.relevant || req.key.page_id == asset.root_page_id {
                continue;
            }
            if let Some(resident) = self.stream_pages.get_mut(&req.key) {
                resident.last_used_frame = resident.last_used_frame.max(frame);
                resident.last_priority = resident.last_priority.max(req.priority);
                continue;
            }

            self.page_misses = self.page_misses.saturating_add(1);

            if let Some(flight) = self.in_flight.get_mut(&req.key) {
                flight.priority = flight.priority.max(req.priority);
                continue;
            }

            match self.pending.get_mut(&req.key) {
                Some(existing) => {
                    if req.priority > existing.priority {
                        existing.priority = req.priority;
                        existing.group_id = req.group_id;
                        existing.byte_size = req.byte_size;
                    }
                }
                None => {
                    self.pending.insert(req.key, req);
                }
            }
        }
    }

    /// Order pending requests by priority per byte, evict non-root pages when
    /// needed to respect `max_resident_bytes`, and schedule uploads within
    /// `per_frame_upload_bytes`.
    pub fn schedule_uploads(&mut self, frame: u64) -> Vec<UploadTask> {
        self.frame = self.frame.max(frame);
        self.uploads_this_frame = 0;
        self.bytes_uploaded_this_frame = 0;

        let _reclaimed = self.evict_retired(frame);
        self.evict_expired_relevancy(frame);

        self.pending.retain(|key, _| {
            let Some(asset) = self.assets.get(&key.asset_id) else {
                return false;
            };
            asset.relevant
                && key.page_id != asset.root_page_id
                && !self.stream_pages.contains_key(key)
                && !self.in_flight.contains_key(key)
        });

        let mut ordered: Vec<PageRequest> = self.pending.values().copied().collect();
        ordered.sort_by(|a, b| {
            let score_a = priority_per_byte(a.priority, a.byte_size);
            let score_b = priority_per_byte(b.priority, b.byte_size);
            score_b.total_cmp(&score_a).then_with(|| a.key.cmp(&b.key))
        });

        let mut scheduled = Vec::new();
        let mut planned_pending_bytes: u64 = 0;

        for req in ordered {
            if self.bytes_uploaded_this_frame >= self.budget.per_frame_upload_bytes {
                break;
            }
            if self
                .bytes_uploaded_this_frame
                .saturating_add(req.byte_size)
                > self.budget.per_frame_upload_bytes
            {
                continue;
            }
            if self.root_bytes().saturating_add(req.byte_size) > self.budget.max_resident_bytes {
                continue;
            }

            let target_active = self
                .active_vram_bytes()
                .saturating_add(planned_pending_bytes)
                .saturating_add(req.byte_size);
            if target_active > self.budget.max_resident_bytes {
                let deficit = target_active.saturating_sub(self.budget.max_resident_bytes);
                self.evict_for_bytes(frame, deficit);
                if self.budget.in_flight_frames == 0 {
                    let _ = self.evict_retired(frame);
                }
            }

            if self.total_vram_bytes().saturating_add(req.byte_size)
                <= self.budget.max_resident_bytes
            {
                let Some(asset) = self.assets.get(&req.key.asset_id) else {
                    continue;
                };
                let task = UploadTask {
                    key: req.key,
                    group_id: req.group_id,
                    generation: asset.generation,
                    byte_size: req.byte_size,
                };
                self.pending.remove(&req.key);
                self.in_flight.insert(
                    req.key,
                    InFlightUpload {
                        task,
                        priority: req.priority,
                    },
                );
                self.uploads_this_frame = self.uploads_this_frame.saturating_add(1);
                self.bytes_uploaded_this_frame = self
                    .bytes_uploaded_this_frame
                    .saturating_add(req.byte_size);
                scheduled.push(task);
            } else if planned_pending_bytes < self.budget.per_frame_upload_bytes {
                planned_pending_bytes = planned_pending_bytes.saturating_add(req.byte_size);
            }
        }

        scheduled
    }

    /// Complete an in-flight upload, validating generation and SHA-256 checksum
    /// and performing atomic replacement group activation.
    pub fn complete_upload(
        &mut self,
        frame: u64,
        key: PageKey,
        generation: u64,
        actual_sha256: [u8; 32],
        expected_sha256: [u8; 32],
    ) -> UploadOutcome {
        self.frame = self.frame.max(frame);

        let valid_generation = self
            .assets
            .get(&key.asset_id)
            .is_some_and(|asset| asset.generation == generation);
        let matches_flight = self
            .in_flight
            .get(&key)
            .is_some_and(|flight| flight.task.generation == generation);

        if !valid_generation || !matches_flight {
            self.stale_rejections = self.stale_rejections.saturating_add(1);
            return UploadOutcome::RejectedStale;
        }

        let Some(flight) = self.in_flight.remove(&key) else {
            self.stale_rejections = self.stale_rejections.saturating_add(1);
            return UploadOutcome::RejectedStale;
        };

        if actual_sha256 != expected_sha256 {
            self.corrupt_rejections = self.corrupt_rejections.saturating_add(1);
            return UploadOutcome::RejectedCorrupt;
        }

        self.stream_pages.insert(
            key,
            ResidentPage {
                key,
                group_id: flight.task.group_id,
                byte_size: flight.task.byte_size,
                uploaded_frame: frame,
                last_used_frame: frame,
                last_priority: flight.priority,
            },
        );

        let missing_pages = self.missing_group_pages(key.asset_id, flight.task.group_id);
        if missing_pages == 0 {
            UploadOutcome::GroupActivated {
                group_id: flight.task.group_id,
            }
        } else {
            UploadOutcome::PageInstalledWaitingSiblings {
                group_id: flight.task.group_id,
                missing_pages,
            }
        }
    }

    /// Reclaim retired VRAM slots whose retirement frame is at least
    /// `in_flight_frames` behind `frame`. Returns reclaimed bytes.
    pub fn evict_retired(&mut self, frame: u64) -> u64 {
        self.frame = self.frame.max(frame);
        let delay = self.budget.in_flight_frames;
        let mut reclaimed: u64 = 0;

        self.retired.retain(|slot| {
            let ready = frame >= slot.retired_at.saturating_add(delay);
            if ready {
                reclaimed = reclaimed.saturating_add(slot.byte_size);
                false
            } else {
                true
            }
        });

        reclaimed
    }

    /// Returns `true` iff every dependency page of `group_id` is currently resident.
    #[must_use]
    pub fn is_group_ready(&self, asset_id: [u8; 32], group_id: u32) -> bool {
        let Some(asset) = self.assets.get(&asset_id) else {
            return false;
        };
        let Some(dep) = asset.group_deps.get(&group_id) else {
            return false;
        };
        dep.required_pages.iter().all(|&page_id| {
            self.is_page_resident(PageKey { asset_id, page_id })
        })
    }

    /// Returns `true` iff `key` is an admitted root page or an active resident stream page.
    #[must_use]
    pub fn is_page_resident(&self, key: PageKey) -> bool {
        if self
            .assets
            .get(&key.asset_id)
            .is_some_and(|asset| asset.root_page_id == key.page_id)
        {
            return true;
        }
        self.stream_pages.contains_key(&key)
    }

    /// Current pool telemetry snapshot.
    #[must_use]
    pub fn stats(&self) -> ClusterStreamStats {
        let root_bytes = self.root_bytes();
        let stream_bytes = self.stream_bytes();
        let resident_bytes = self.total_vram_bytes();
        let pinned_ancestors = u64::try_from(self.pinned_ancestor_groups().len()).unwrap_or(u64::MAX);
        let queue_depth = u64::try_from(self.pending.len()).unwrap_or(u64::MAX);

        ClusterStreamStats {
            resident_bytes,
            budget_bytes: self.budget.max_resident_bytes,
            root_bytes,
            stream_bytes,
            queue_depth,
            page_misses: self.page_misses,
            pinned_ancestors,
            uploads_this_frame: self.uploads_this_frame,
            bytes_uploaded_this_frame: self.bytes_uploaded_this_frame,
            evictions_total: self.evictions_total,
            corrupt_rejections: self.corrupt_rejections,
            stale_rejections: self.stale_rejections,
        }
    }

    /// Capture an exact, clonable snapshot of the pool state.
    #[must_use]
    pub fn snapshot(&self) -> ClusterStreamSnapshot {
        let mut resident_keys: Vec<PageKey> = self
            .assets
            .values()
            .map(|asset| PageKey {
                asset_id: asset.asset_id,
                page_id: asset.root_page_id,
            })
            .collect();
        resident_keys.extend(self.stream_pages.keys().copied());
        resident_keys.sort();
        resident_keys.dedup();

        let relevant_assets: Vec<[u8; 32]> = self
            .assets
            .values()
            .filter(|asset| asset.relevant)
            .map(|asset| asset.asset_id)
            .collect();

        ClusterStreamSnapshot {
            frame: self.frame,
            generation: self.generation,
            budget: self.budget,
            resident_keys,
            relevant_assets,
            assets: self.assets.values().cloned().collect(),
            stream_pages: self.stream_pages.values().copied().collect(),
            pending: self.pending.values().copied().collect(),
            in_flight: self.in_flight.values().copied().collect(),
            retired: self.retired.clone(),
            page_misses: self.page_misses,
            uploads_this_frame: self.uploads_this_frame,
            bytes_uploaded_this_frame: self.bytes_uploaded_this_frame,
            evictions_total: self.evictions_total,
            corrupt_rejections: self.corrupt_rejections,
            stale_rejections: self.stale_rejections,
        }
    }

    /// Restore the pool to the exact state recorded in `snapshot`.
    pub fn restore(&mut self, snapshot: &ClusterStreamSnapshot) {
        self.budget = snapshot.budget;
        self.frame = snapshot.frame;
        self.generation = snapshot.generation;
        self.assets = snapshot
            .assets
            .iter()
            .cloned()
            .map(|asset| (asset.asset_id, asset))
            .collect();
        self.stream_pages = snapshot
            .stream_pages
            .iter()
            .copied()
            .map(|page| (page.key, page))
            .collect();
        self.pending = snapshot
            .pending
            .iter()
            .copied()
            .map(|req| (req.key, req))
            .collect();
        self.in_flight = snapshot
            .in_flight
            .iter()
            .copied()
            .map(|flight| (flight.task.key, flight))
            .collect();
        self.retired.clone_from(&snapshot.retired);
        self.page_misses = snapshot.page_misses;
        self.uploads_this_frame = snapshot.uploads_this_frame;
        self.bytes_uploaded_this_frame = snapshot.bytes_uploaded_this_frame;
        self.evictions_total = snapshot.evictions_total;
        self.corrupt_rejections = snapshot.corrupt_rejections;
        self.stale_rejections = snapshot.stale_rejections;
    }

    fn root_bytes(&self) -> u64 {
        self.assets
            .values()
            .fold(0u64, |acc, asset| acc.saturating_add(asset.root_bytes))
    }

    fn stream_bytes(&self) -> u64 {
        self.stream_pages
            .values()
            .fold(0u64, |acc, page| acc.saturating_add(page.byte_size))
    }

    fn in_flight_bytes(&self) -> u64 {
        self.in_flight
            .values()
            .fold(0u64, |acc, flight| acc.saturating_add(flight.task.byte_size))
    }

    fn retired_bytes(&self) -> u64 {
        self.retired
            .iter()
            .fold(0u64, |acc, slot| acc.saturating_add(slot.byte_size))
    }

    fn active_vram_bytes(&self) -> u64 {
        self.root_bytes()
            .saturating_add(self.stream_bytes())
            .saturating_add(self.in_flight_bytes())
    }

    fn total_vram_bytes(&self) -> u64 {
        self.active_vram_bytes().saturating_add(self.retired_bytes())
    }

    fn retire_asset_stream_pages(&mut self, asset_id: [u8; 32]) {
        self.pending.retain(|key, _| key.asset_id != asset_id);
        self.in_flight.retain(|key, _| key.asset_id != asset_id);

        let to_retire: Vec<PageKey> = self
            .stream_pages
            .keys()
            .copied()
            .filter(|key| key.asset_id == asset_id)
            .collect();

        for key in to_retire {
            if let Some(page) = self.stream_pages.remove(&key) {
                self.retired.push(RetiredSlot {
                    key: page.key,
                    byte_size: page.byte_size,
                    retired_at: self.frame,
                });
                self.evictions_total = self.evictions_total.saturating_add(1);
            }
        }
    }

    fn missing_group_pages(&self, asset_id: [u8; 32], group_id: u32) -> usize {
        let Some(asset) = self.assets.get(&asset_id) else {
            return 0;
        };
        let Some(dep) = asset.group_deps.get(&group_id) else {
            return 0;
        };
        dep.required_pages
            .iter()
            .filter(|&&page_id| !self.is_page_resident(PageKey { asset_id, page_id }))
            .count()
    }

    fn group_has_activity(&self, asset: &AssetRecord, dep: &GroupDeps) -> bool {
        dep.required_pages.iter().any(|&page_id| {
            if page_id == asset.root_page_id {
                return false;
            }
            let key = PageKey {
                asset_id: asset.asset_id,
                page_id,
            };
            self.stream_pages.contains_key(&key)
                || self.in_flight.contains_key(&key)
                || self.pending.contains_key(&key)
        })
    }

    fn pinned_ancestor_groups(&self) -> BTreeSet<([u8; 32], u32)> {
        let mut pinned = BTreeSet::new();
        for asset in self.assets.values() {
            for dep in asset.group_deps.values() {
                let Some(parent_id) = dep.parent_group_id else {
                    continue;
                };
                if !self.is_group_ready(asset.asset_id, dep.group_id)
                    && self.group_has_activity(asset, dep)
                    && self.is_group_ready(asset.asset_id, parent_id)
                {
                    pinned.insert((asset.asset_id, parent_id));
                }
            }
        }
        pinned
    }

    fn pinned_pages(&self) -> BTreeSet<PageKey> {
        let mut pages = BTreeSet::new();
        for (asset_id, group_id) in self.pinned_ancestor_groups() {
            if let Some(asset) = self.assets.get(&asset_id) {
                if let Some(dep) = asset.group_deps.get(&group_id) {
                    for &page_id in &dep.required_pages {
                        pages.insert(PageKey { asset_id, page_id });
                    }
                }
            }
        }
        pages
    }

    fn is_relevancy_expired(&self, asset_id: [u8; 32], frame: u64) -> bool {
        let Some(asset) = self.assets.get(&asset_id) else {
            return true;
        };
        if asset.relevant {
            return false;
        }
        asset
            .left_relevancy_at
            .is_some_and(|left| frame >= left.saturating_add(self.budget.relevancy_hold_frames))
    }

    fn evict_expired_relevancy(&mut self, frame: u64) {
        let pinned = self.pinned_pages();
        let expired: Vec<PageKey> = self
            .stream_pages
            .keys()
            .copied()
            .filter(|key| {
                !pinned.contains(key) && self.is_relevancy_expired(key.asset_id, frame)
            })
            .collect();

        for key in expired {
            if let Some(page) = self.stream_pages.remove(&key) {
                self.retired.push(RetiredSlot {
                    key: page.key,
                    byte_size: page.byte_size,
                    retired_at: frame,
                });
                self.evictions_total = self.evictions_total.saturating_add(1);
            }
        }
    }

    fn evict_for_bytes(&mut self, frame: u64, needed_bytes: u64) {
        if needed_bytes == 0 {
            return;
        }
        let pinned = self.pinned_pages();
        let over_budget = self.total_vram_bytes() > self.budget.max_resident_bytes;

        let mut candidates: Vec<(u8, ResidentPage)> = self
            .stream_pages
            .values()
            .copied()
            .filter(|page| {
                if pinned.contains(&page.key) {
                    return false;
                }
                let dwell_ok =
                    frame >= page.uploaded_frame.saturating_add(self.budget.dwell_frames);
                over_budget || dwell_ok
            })
            .map(|page| {
                let tier = if self.is_relevancy_expired(page.key.asset_id, frame) {
                    0
                } else if self
                    .assets
                    .get(&page.key.asset_id)
                    .is_some_and(|asset| !asset.relevant)
                {
                    1
                } else {
                    2
                };
                (tier, page)
            })
            .collect();

        candidates.sort_by(|(tier_a, a), (tier_b, b)| {
            tier_a
                .cmp(tier_b)
                .then_with(|| a.last_priority.total_cmp(&b.last_priority))
                .then_with(|| a.last_used_frame.cmp(&b.last_used_frame))
                .then_with(|| a.key.cmp(&b.key))
        });

        let mut freed: u64 = 0;
        for (_, candidate) in candidates {
            if freed >= needed_bytes {
                break;
            }
            if let Some(page) = self.stream_pages.remove(&candidate.key) {
                self.retired.push(RetiredSlot {
                    key: page.key,
                    byte_size: page.byte_size,
                    retired_at: frame,
                });
                self.evictions_total = self.evictions_total.saturating_add(1);
                freed = freed.saturating_add(page.byte_size);
            }
        }
    }
}

fn u64_to_f64(value: u64) -> f64 {
    let hi = u32::try_from(value >> 32).unwrap_or(u32::MAX);
    let lo = u32::try_from(value & u64::from(u32::MAX)).unwrap_or(u32::MAX);
    f64::from(hi) * 4_294_967_296.0 + f64::from(lo)
}

fn priority_per_byte(priority: f32, byte_size: u64) -> f64 {
    let p = if priority.is_finite() && priority > 0.0 {
        f64::from(priority)
    } else {
        0.0
    };
    p / u64_to_f64(byte_size.max(1))
}
