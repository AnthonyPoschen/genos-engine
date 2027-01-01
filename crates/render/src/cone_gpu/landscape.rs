fn landscape_address(bytes: u64) -> u32 {
    let Ok(word) = u32::try_from(bytes / 4) else {
        unreachable!("landscape exceeds the device address range")
    };
    word
}

#[derive(Clone, Copy)]
struct LandscapeRegion {
    anchor: [f32; 3],
    offset: u64,
    size: u64,
    samples: u32,
    reused: bool,
}

#[derive(Default, Clone)]
struct DistantLandscape {
    regions: Vec<LandscapeRegion>,
    candidates: Vec<[f32; 3]>,
    budget: u64,
    directory: u64,
    selected_at: [f32; 3],
    roofs: std::sync::Arc<[(crate::Bounds, f32)]>,
    key: u64,
}

/// Distant grids span 256 metres. Aim at the predicted arrival point,
/// within one reuse radius so a sudden stop keeps the same neighbourhood.
fn landscape_ahead(eye: [f32; 3], velocity: [f32; 3], seconds: f32) -> [f32; 3] {
    std::array::from_fn(|a| eye[a] + (velocity[a] * seconds).clamp(-32., 32.))
}

impl DistantLandscape {
    fn capture(
        world: &World,
        eye: [f32; 3],
        budget: u64,
        resident: Option<&Self>,
    ) -> Self {
        use crate::cone_field::{geometry_key, GroundRaster};
        let mut field = Self {
            budget,
            selected_at: eye,
            ..Self::default()
        };
        if budget == 0
            || world.landscape.is_empty()
            || !crate::gate::guard(crate::gate::LANDSCAPE_DISTANT)
        {
            return field;
        }
        let previous = resident.filter(|old| {
            old.budget == budget && old.key == geometry_key(world, None, &old.candidates)
        });
        if let Some(old) = previous {
            if (0..3).all(|i| (eye[i] - old.selected_at[i]).abs() <= 16.) {
                field = old.clone();
                for region in &mut field.regions {
                    region.reused = true;
                }
                return field;
            }
        }
        let limit = usize::try_from(budget / (7 * 256 * 256 * 4)).unwrap_or(0);
        // Only scores and anchor positions depend on the camera. Retain
        // the expensive triangle areas while the caster geometry matches.
        field.roofs = previous.map_or_else(
            || GroundRaster::roofs(world).into(),
            |old| std::sync::Arc::clone(&old.roofs),
        );
        let anchors = GroundRaster::roof_anchors(&field.roofs, eye, limit);
        for anchor in anchors {
            if let Some(region) = previous.and_then(|old| {
                old.regions
                    .iter()
                    .find(|r| (0..3).all(|i| (anchor[i] - r.anchor[i]).abs() <= 32.))
            }) {
                field.regions.push(LandscapeRegion {
                    reused: true,
                    ..*region
                });
            } else {
                field.regions.push(LandscapeRegion {
                    anchor,
                    offset: 0,
                    samples: 0,
                    size: 0,
                    reused: false,
                });
            }
        }
        field.candidates = field.regions.iter().map(|r| r.anchor).collect();
        field.key = geometry_key(world, None, &field.candidates);
        field
    }

    fn table(&self) -> Vec<u8> {
        let mut words = vec![u32::try_from(self.regions.len()).unwrap_or(0)];
        words.extend(
            self.regions
                .iter()
                .map(|region| landscape_address(region.offset)),
        );
        cone_bytes(&words)
    }

    fn nearest(&self, eye: [f32; 3]) -> Option<LandscapeRegion> {
        let distance = |region: &LandscapeRegion| {
            (0..3).map(|a| (region.anchor[a] - eye[a]).abs()).fold(0., f32::max)
        };
        self.regions.iter().filter(|r| distance(r) < 128.)
            .min_by(|a, b| distance(a).total_cmp(&distance(b))).copied()
    }

    fn retain_readable(&mut self, next: &Self) {
        self.regions.retain(|old| {
            !next.regions.is_empty() && self.budget == next.budget && next.regions.iter().all(|new| {
                new.reused || old.offset + old.size <= new.offset || new.offset + new.size <= old.offset
            })
        });
    }

    fn gap(&self, size: u64, hold: Option<LandscapeRegion>) -> Option<u64> {
        let mut blocks: Vec<_> = self
            .regions
            .iter()
            .chain(hold.iter())
            .filter(|r| r.size != 0)
            .map(|r| (r.offset, r.size))
            .collect();
        blocks.sort_unstable();
        let mut start = 4;
        for (at, len) in blocks {
            if start + size <= at {
                return Some(start);
            }
            start = start.max(at + len);
        }
        (start + size <= self.budget).then_some(start)
    }
}

impl ConeBuilt {
    fn with_distant(
        mut self,
        mut field: DistantLandscape,
        input: &crate::cone_field::GroundSnapshot,
        mut hold: Option<LandscapeRegion>,
    ) -> Self {
        use std::fmt::Write as _;
        for i in 0..field.regions.len() {
            if field.regions[i].reused {
                continue;
            }
            let grid = input.resolve(field.regions[i].anchor, true);
            let mut data = Vec::new();
            let samples = grid.append_visibility(&mut data);
            if samples == 0 {
                continue;
            }
            let Ok(size) = u64::try_from(data.len()) else { continue };
            // The list is in approach priority order. Only displace a lower
            // priority region, and only when this surface set fits at all.
            if size + 4 > field.budget {
                continue;
            }
            let mut gap = field.gap(size, hold);
            let mut displaced = Vec::new();
            for j in (i + 1..field.regions.len()).rev() {
                if gap.is_some() {
                    break;
                }
                if field.regions[j].reused {
                    displaced.push((j, field.regions[j].size));
                    field.regions[j].size = 0;
                    gap = field.gap(size, hold);
                }
            }
            // A small cache may only fit the leading region once.
            if gap.is_none() && !field.regions[..i].iter().any(|r| r.size != 0) {
                hold = None;
                gap = field.gap(size, hold);
            }
            if let Some(offset) = gap {
                let region = &mut field.regions[i];
                region.offset = offset;
                region.size = size;
                region.samples = samples;
                // The compute passes initialize all links and radiance.
                data.truncate(data.len() - samples as usize * crate::cone_field::Ground::VISIBILITY_BYTES);
                self.uploads.push((offset, data));
            } else {
                for (j, original) in displaced {
                    field.regions[j].size = original;
                }
            }
        }
        field.regions.retain(|r| r.size != 0);
        let bytes = &mut self.bytes[3];
        field.directory = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        bytes[self.directory + 4..self.directory + 8]
            .copy_from_slice(&landscape_address(field.directory).to_le_bytes());
        bytes.extend(field.table());
        let used: u64 = field.regions.iter().map(|r| r.size).sum();
        let reused = field.regions.iter().filter(|r| r.reused).count();
        let _ = write!(
            self.report,
            ", {} cached regions, {reused} reused regions, {used} of {} landscape cache bytes",
            field.regions.len(),
            field.budget
        );
        self.dispatch.distant = field;
        self
    }
}

impl Gpu {
    fn cone_grid(&self) -> (ConeScreen, u32) {
        let settings = &self.lighting.settings;
        let mut screen = ConeScreen::new(self.lighting.dims, settings.cone.shade_scale);
        let mut spacing = settings.cone.probe_px;
        // Bound the High preset's landscape gather above a 1080p grid.
        // Explicit custom settings and full-resolution shading keep their scale.
        if self.landscape_layout.0 != 0 && settings.preset == genos_scene::LightingPreset::High
            && screen.scale == 2 && screen.cells() > CONE_VISIBILITY_CAP
        {
            screen.scale = 4;
            spacing = spacing.max(16);
        }
        (screen, spacing)
    }

    // sync_cone runs after this slot's fence, even when cone lighting
    // was just disabled. Rebind before releasing the old field.
    fn retire_cone_slot(&mut self, slot: usize) {
        if !self.cone.retired[slot].is_empty() {
            if self.lighting.ready {
                self.write_field_sets(slot..slot + 1, false);
            }
            self.free_retired_field(slot);
        }
    }

    fn free_retired_field(&mut self, slot: usize) {
        for mut buffer in std::mem::take(&mut self.cone.retired[slot]) {
            self.destroy_buffer(&mut buffer);
        }
    }

    fn prepare_landscape(&mut self, next: &DistantLandscape) -> Result<(), String> {
        let wanted = if next.regions.is_empty() {
            0
        } else {
            next.budget
        };
        if self.cone.landscape_capacity != wanted {
            self.idle_device();
            let mut old = std::mem::replace(&mut self.cone.landscape, Buffer::empty());
            self.destroy_buffer(&mut old);
            if wanted != 0 {
                self.cone.landscape = self.make_buffer_queues(
                    wanted,
                    0x20 | 0x2,
                    Memory::Device,
                    &self.light_families(),
                )?;
            }
            self.cone.landscape_capacity = wanted;
            if self.lighting.ready {
                self.write_lighting_sets()?;
            }
        }
        let old = &mut self.cone.dispatch.distant;
        let count = old.regions.len();
        old.retain_readable(next);
        self.cone.retire_regions = count != old.regions.len();
        Ok(())
    }

    fn retire_landscape(&mut self) -> Result<(), String> {
        if self.cone.retire_regions {
            let old = &self.cone.dispatch.distant;
            self.memory_barrier(0x800, 0x1000, 0x20 | 0x40, 0x1000);
            self.write_device(
                self.cmd,
                self.cone.coarse.buffer,
                old.directory,
                &old.table(),
            )?;
            self.memory_barrier(0x1000, 0x800, 0x1000, 0x20 | 0x40);
            self.cone.retire_regions = false;
        }
        Ok(())
    }
}

// Reuse the point lamp sum for an otherwise unchanged resident field.
// Matches LANDSCAPE_SUN_ONLY in cone_landscape.comp.
const LANDSCAPE_SUN_ONLY: u32 = 12;

// Direct light, seven exchanges, then the two filter directions.
const LANDSCAPE_STAGES: [u32; 10] = [1, 2, 3, 4, 5, 6, 7, 8, 10, 11];

// A cloud step arrives every 156 ms at 2x weather speed. Finish in
// four frames at 30 Hz. Direct rays dominate the cost, so trace a
// quarter of the receivers per frame before exchanging any light.
const CLOUD_BATCHES: u32 = 4;

#[derive(Default)]
struct ResidentRelight {
    next: usize,
    cloud_batch: Option<u32>,
}

impl ResidentRelight {
    fn passes(
        &mut self,
        requested: bool,
        change: Option<light_key::Increment>,
        resident: bool,
        reuse_points: bool,
    ) -> &'static [u32] {
        use light_key::Increment;
        let pending = self.next != 0;
        let cloud = if pending {
            self.cloud_batch.is_some()
        } else {
            change == Some(Increment::CloudDrift)
        };
        self.cloud_batch = None;
        if !pending && !requested {
            return &[];
        }
        // Never publish a mixture of two lighting updates. A moving
        // blocker only invalidates the lamp sum. Each cloud batch can
        // retrace its own lamp rays when that sum is unavailable.
        if !resident || (!cloud && !reuse_points) || (requested && (pending || change.is_none())) {
            self.next = 0;
            return &LANDSCAPE_STAGES;
        }
        let at = self.next;
        if cloud {
            self.cloud_batch = u32::try_from(at).ok();
            self.next = (at + 1) % CLOUD_BATCHES as usize;
            return if self.next == 0 { &LANDSCAPE_STAGES } else { &LANDSCAPE_STAGES[..1] };
        }
        self.next = (at + 1) % LANDSCAPE_STAGES.len();
        &LANDSCAPE_STAGES[at..=at]
    }

    fn receivers(&self, samples: u32) -> std::ops::Range<u32> {
        let Some(batch) = self.cloud_batch else { return 0..samples };
        // Align the boundaries for both the one and eight lane variants.
        let groups = samples.div_ceil(64);
        let edge = |i: u32| (groups * i / CLOUD_BATCHES * 64).min(samples);
        edge(batch)..edge(batch + 1)
    }
}

#[test]
fn drifting_cloud_traces_each_receiver_once_before_exchanging_light() {
    let mut work = ResidentRelight::default();
    let drift = Some(light_key::Increment::CloudDrift);
    for samples in [1, 63, 64, 65, 513, 65532] {
        let mut seen = Vec::new();
        for frame in 0..4 {
            let start = frame == 0;
            let stages = work.passes(start, if start { drift } else { None }, true, frame == 0);
            assert_eq!(stages, if frame == 3 { &LANDSCAPE_STAGES[..] } else { &[1] });
            seen.extend(work.receivers(samples));
        }
        assert!(seen.into_iter().eq(0..samples));
        assert!(work.passes(false, None, true, false).is_empty());
    }
    for (requested, resident) in [(true, true), (false, false)] {
        work.passes(true, drift, true, false);
        assert_eq!(work.passes(requested, drift, resident, false), LANDSCAPE_STAGES);
        assert_eq!(work.receivers(513), 0..513);
        assert!(work.passes(false, None, true, false).is_empty());
    }
}

#[test]
fn resident_sun_turn_publishes_once_and_restarts_on_interruption() {
    let mut work = ResidentRelight::default();
    let idle = |work: &mut ResidentRelight| work.passes(false, None, true, true);
    assert!(idle(&mut work).is_empty());
    let turn = light_key::Increment::SolarTurn;
    for &pass in &LANDSCAPE_STAGES {
        assert_eq!(work.passes(pass == 1, (pass == 1).then_some(turn), true, true), &[pass]);
    }
    assert!(idle(&mut work).is_empty());
    for (new_light, small, resident) in [(true, false, true), (true, true, true), (false, false, false)] {
        assert_eq!(work.passes(true, Some(turn), true, true), &[1]);
        assert_eq!(idle(&mut work), &[2]);
        assert_eq!(work.passes(new_light, small.then_some(turn), resident, true), LANDSCAPE_STAGES);
        assert!(idle(&mut work).is_empty());
    }
}

#[derive(Default)]
struct LandscapePreparation {
    cursor: LandscapeCursor,
    stage: usize,
    region: usize,
    inputs: Option<(u64, u32)>,
    // A sun change invalidates the combined result but leaves the point
    // sum usable if the lamp and blocker keys are still current.
    points: Option<(u64, u32)>,
}

// One full 256-square grid per frame. Never split a region within a pass.
const LANDSCAPE_BATCH: u32 = 256 * 256;

impl LandscapePreparation {
    fn advance(
        &mut self,
        next: &ConeFieldDispatch,
        inputs: (u64, u32),
        changed: bool,
        mut solve: impl FnMut(u32, u32, u32),
    ) -> bool {
        if self.stage == 0 && self.region == 0 {
            self.inputs = Some(inputs);
        }
        // Animated lights must not starve a field swap. Fall back to a
        // fresh solve at handoff if the partial result has gone stale.
        if changed || self.inputs != Some(inputs) {
            self.inputs = None;
            return true;
        }
        let mut remaining = LANDSCAPE_BATCH;
        while self.stage < LANDSCAPE_STAGES.len() {
            for (level, samples) in next.missing_samples().skip(self.region) {
                if samples > remaining && remaining < LANDSCAPE_BATCH {
                    return false;
                }
                solve(level, samples, LANDSCAPE_STAGES[self.stage]);
                self.region += 1;
                remaining = remaining.saturating_sub(samples);
            }
            self.region = 0;
            self.stage += 1;
        }
        true
    }
}

impl ConeFieldDispatch {
    fn same_empty_field(&self, other: &Self) -> bool {
        self.light_voxels == 0 && other.light_voxels == 0
            && self.coarse_bricks == 0 && other.coarse_bricks == 0
            && self.surfaces == 0 && other.surfaces == 0
            && self.distant.budget == other.distant.budget
            && self.distant.regions.len() == other.distant.regions.len()
            && self.distant.regions.iter().zip(&other.distant.regions)
                .all(|(old, new)| new.reused && old.offset == new.offset)
    }

    fn missing_samples(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        (0..).zip(std::iter::once(self.surfaces).chain(
            self.distant.regions.iter().map(|r| if r.reused { 0 } else { r.samples })
        )).filter(|&(_, n)| n != 0)
    }
}

include!("budget.rs");

impl Gpu {
    fn trace_edges(&self, mut pass: [u32; 12], samples: u32) {
        pass[4] = 9;
        self.cone_dispatch(21, pass, cone_line(u64::from(samples)));
    }

    fn trace_landscape(&self, pass: [u32; 12], surfaces: u32, start: u32, batch: u32) -> u32 {
        let mut pass = pass;
        pass[7] = 0;
        if start == 0 {
            self.trace_edges(pass, surfaces);
            self.memory_barrier(0x800, 0x800, 0x40, 0x20 | 0x40);
        }
        self.trace_links(pass, surfaces, start, batch)
    }

    fn trace_links(&self, mut pass: [u32; 12], surfaces: u32, start: u32, batch: u32) -> u32 {
        // Distant surfaces store half as many pairs. Both ends are even,
        // so dispatch each stored pair once instead of masking alternate
        // lanes after loading the surface. The cursor stays in local units.
        let end = (start + batch).min(LANDSCAPE_PAIRS);
        let stride = if pass[5] == 0 { 1 } else { 2 };
        debug_assert!(start.is_multiple_of(stride) && end.is_multiple_of(stride));
        pass[3] = start / stride;
        pass[11] = end / stride;
        let pairs = u64::from(surfaces) * u64::from(pass[11] - pass[3]);
        self.cone_dispatch(21, pass, cone_line(pairs));
        end
    }

    fn direct_landscape(&self, mut pass: [u32; 12], samples: u32) {
        let lanes = if self.cone.scene_lights >= 32 { 8 } else { 1 };
        pass[4] = 1;
        pass[11] = lanes;
        self.cone_dispatch(21, pass, cone_line(u64::from(samples) * u64::from(lanes)));
    }

    fn solve_resident_landscape(&self, pass: [u32; 12], samples: u32, stages: &[u32], reuse: bool) {
        for &stage in stages {
            if stage != 1 {
                self.solve_landscape(pass, samples, stage);
                continue;
            }
            let range = self.cone.resident_relight.receivers(samples);
            if !range.is_empty() {
                let mut direct = pass;
                direct[3] = range.start;
                let kind = if reuse { LANDSCAPE_SUN_ONLY } else { stage };
                self.solve_landscape(direct, range.end - range.start, kind);
            }
        }
    }

    fn solve_landscape(&self, mut pass: [u32; 12], samples: u32, stage: u32) {
        if stage == 1 {
            self.direct_landscape(pass, samples);
        } else {
            pass[4] = stage;
            if stage == LANDSCAPE_SUN_ONLY {
                pass[11] = 1; // One lane per surface for the short sun list.
            }
            self.cone_dispatch(21, pass, cone_line(u64::from(samples)));
        }
        self.memory_barrier(0x800, 0x800, 0x40, 0x20 | 0x40);
    }

    // Only write the replacement's private ranges. Reused regions are still
    // being sampled by the visible field. Restore its set before composition.
    fn prepare_next_light(&mut self, mut pass: [u32; 12], ground: u32, inputs: (u64, u32), changed: bool) -> bool {
        let slot = self.flight;
        self.write_field_sets(slot..slot + 1, true);
        self.bind_cone_field(self.lighting.next_field_sets[slot]);
        let next = &self.cone.next_dispatch;
        let mut done = false;
        let cursor = &mut self.cone.preparation.cursor;
        if let Some(kind) = cursor.kind() {
            let groups = next.missing_samples().map(|(_, n)| n.div_ceil(64)).sum();
            let limit = self.cone.budget.allowance(kind);
            let batch = cursor.take(groups, limit);
            self.cone.next_pairs = cursor.pairs;
            let finished = cursor.kind().is_none();
            if kind == Sweep::Direct {
                let points = (self.cone.point_key, inputs.1);
                let prep = &mut self.cone.preparation;
                if batch.groups.start == 0 {
                    prep.inputs = Some(inputs);
                    prep.points = Some(points);
                } else {
                    if changed || prep.inputs != Some(inputs) {
                        prep.inputs = None;
                    }
                    if changed || prep.points != Some(points) {
                        prep.points = None;
                    }
                }
            }
            let valid = kind != Sweep::Direct || self.cone.preparation.inputs.is_some();
            if (valid || self.cone.preparation.points.is_some()) && !batch.groups.is_empty() {
                self.cone.budget.work[slot] = Some((kind, batch.groups.end - batch.groups.start));
                let mut base = 0;
                for (level, n) in next.missing_samples() {
                    let stop = base + n.div_ceil(64);
                    let first = batch.groups.start.max(base);
                    let last = batch.groups.end.min(stop);
                    if first < last {
                        pass[5] = level;
                        let count = (last - first) * 64;
                        let offset = (first - base) * 64;
                        pass[7] = offset;
                        match kind {
                            Sweep::Edges => self.trace_edges(pass, count),
                            Sweep::Links => {
                                self.trace_links(pass, count, batch.pairs, 2);
                            }
                            Sweep::Direct => {
                                pass[3] = offset;
                                self.direct_landscape(pass, count);
                            }
                        }
                    }
                    base = stop;
                }
                self.memory_barrier(0x800, 0x800, 0x40, 0x20 | 0x40);
            }
            if finished {
                if valid {
                    self.cone.preparation.stage = 1;
                } else {
                    done = true;
                }
            }
        } else {
            let mut work = std::mem::take(&mut self.cone.preparation);
            pass[10] = ground;
            pass[11] = LANDSCAPE_PAIRS;
            if changed {
                work.points = None;
            }
            done = work.advance(next, inputs, changed, |level, samples, stage| {
                pass[5] = level;
                self.solve_landscape(pass, samples, stage);
            });
            self.cone.preparation = work;
        }
        if done && self.gpu_times.as_ref().is_some_and(|t| t.print && t.every == 1) {
            if let Some(start) = self.cone.build_started {
                eprintln!("LANDSCAPE_READY build_ms={:.2} valid={}", start.elapsed().as_secs_f64() * 1000., self.cone.preparation.inputs.is_some());
            }
        }
        self.bind_cone_field(self.lighting.sets[slot]);
        done
    }
}

#[cfg(test)]
mod landscape_preparation_tests {
    use super::{ConeFieldDispatch, LandscapePreparation, LandscapeRegion, LANDSCAPE_STAGES, landscape_ahead};

    #[test]
    fn nearby_light_stays_readable_until_its_replacement_is_ready() {
        let near = LandscapeRegion {
            anchor: [16.; 3], offset: 4, size: 200, samples: 10, reused: false,
        };
        let far = LandscapeRegion { anchor: [240.; 3], offset: 204, ..near };
        let mut live = super::DistantLandscape {
            budget: 404,
            regions: vec![far, near],
            ..Default::default()
        };
        let mut next = super::DistantLandscape { budget: live.budget, ..Default::default() };
        let held = live.nearest([0.; 3]);
        let offset = next.gap(near.size, held).expect("room for the replacement");
        assert_eq!(offset, far.offset);
        next.regions.push(LandscapeRegion { offset, ..near });
        assert!(next.gap(4, held).is_none());
        live.retain_readable(&next);
        assert_eq!(live.regions.len(), 1);
        assert_eq!(live.regions[0].offset, near.offset);
        next.regions[0].offset -= 4;
        live.retain_readable(&next);
        assert!(live.regions.is_empty(), "even partial overwrites invalidate the old region");
    }

    #[test]
    fn open_air_reuses_only_the_same_resident_directory() {
        let mut live = ConeFieldDispatch::default();
        live.distant.regions.push(LandscapeRegion {
            anchor: [0.; 3], offset: 4, size: 200, samples: 10, reused: false,
        });
        let mut next = ConeFieldDispatch { distant: live.distant.clone(), ..Default::default() };
        assert!(!live.same_empty_field(&next));
        next.distant.regions[0].reused = true;
        assert!(live.same_empty_field(&next));
        next.surfaces = 1;
        assert!(!live.same_empty_field(&next));
        next.surfaces = 0;
        next.distant.regions[0].offset += 200;
        assert!(!live.same_empty_field(&next));
    }

    #[test]
    fn flight_prediction_tracks_direction_without_leaving_the_reuse_radius() {
        let eye = [50., 100., 30.];
        assert_eq!(landscape_ahead(eye, [64., -4., 8.], 1.5), [82., 94., 42.]);
        assert_eq!(landscape_ahead(eye, [-64., 0., 0.], 1.5), [18., 100., 30.]);
        assert_eq!(landscape_ahead(eye, [0.; 3], 1.5), eye);
    }

    #[test]
    fn handoff_waits_for_all_new_regions_and_leaves_resident_light_untouched() {
        let mut next = ConeFieldDispatch { surfaces: 40000, ..Default::default() };
        for reused in [true, false, true, false] {
            next.distant.regions.push(LandscapeRegion {
                anchor: [0.; 3], offset: 4, size: 1, samples: 40000, reused,
            });
        }
        let mut work = LandscapePreparation::default();
        let mut completed = Vec::new();
        for _ in 0..40 {
            let mut samples = 0;
            let ready = work.advance(&next, (1, 2), false, |level, n, stage| {
                completed.push((stage, level));
                samples += n;
            });
            assert!(samples <= 65536);
            if ready { break; }
        }
        let expected: Vec<_> = LANDSCAPE_STAGES.into_iter()
            .flat_map(|stage| [0, 2, 4].map(|level| (stage, level))).collect();
        assert_eq!(completed, expected);
        assert_eq!(work.inputs, Some((1, 2)));
    }

    #[test]
    fn changing_sun_during_preparation_requires_a_fresh_solve() {
        let next = ConeFieldDispatch { surfaces: 40000, ..Default::default() };
        let mut work = LandscapePreparation::default();
        assert!(!work.advance(&next, (1, 2), false, |_, _, _| {}));
        assert!(work.advance(&next, (3, 2), false, |_, _, _| {}));
        assert_eq!(work.inputs, None);
    }
}
