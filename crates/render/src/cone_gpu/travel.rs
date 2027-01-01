struct FieldJob {
    key: u64,
    eye: [f32; 3],
    local: bool,
    movers: std::collections::BTreeSet<usize>,
    handle: std::thread::JoinHandle<Option<ConeBuilt>>,
}

// A landscape replacement can spend hundreds of frames tracing distant
// visibility. Keep its private ranges and cursor while uploading a newer
// terrain clip. Only one upload runs at a time.
struct DistantWork {
    buffers: Vec<Buffer>,
    dispatch: ConeFieldDispatch,
    preparation: LandscapePreparation,
    pairs: u32,
    started: Option<std::time::Instant>,
}

impl ConeGpu {
    fn can_refresh_clip(&self, key: u64, budget: u64) -> bool {
        self.ready
            && self.key == key
            && !self.next_full
            && self.paused.is_none()
            && self.pending.is_empty()
            && self.dispatch.distant.budget == budget
            && (if self.distant_job.is_some() {
                self.next.is_empty() && !self.dispatch.distant.regions.is_empty()
            } else {
                !self.next.is_empty()
                    && self.next_dispatch.distant.budget == budget
                    && !self.next_dispatch.distant.regions.is_empty()
            })
            && (self.visibility_pairs == LANDSCAPE_PAIRS
                || (self.dispatch.surfaces == 0 && self.dispatch.distant.regions.is_empty()))
    }

    fn pause_distant(&mut self, built: &mut ConeBuilt) {
        // The new clip starts with the readable directory. When the distant
        // links finish, its replacement table must fit at the same address.
        let old = built.dispatch.distant.regions.len();
        let new = self.next_dispatch.distant.regions.len();
        let table = &mut built.bytes[3];
        table.resize(table.len() + new.saturating_sub(old) * 4, 0);
        self.paused = Some(DistantWork {
            buffers: std::mem::take(&mut self.next),
            dispatch: std::mem::take(&mut self.next_dispatch),
            preparation: std::mem::take(&mut self.preparation),
            pairs: self.next_pairs,
            started: self.build_started.take(),
        });
    }

    fn resume_distant(&mut self) {
        if let Some(work) = self.paused.take() {
            self.next = work.buffers;
            self.next_dispatch = work.dispatch;
            self.preparation = work.preparation;
            self.next_pairs = work.pairs;
            self.build_started = work.started;
            self.newer_clip = true;
        }
    }

    // The incoming local voxels predate our current clip. Publish only
    // the new region directory and retire the rest after the flight fence.
    fn publish_distant(&mut self, flight: usize) {
        let mut next = std::mem::take(&mut self.next_dispatch).distant;
        next.directory = self.dispatch.distant.directory;
        self.dispatch.distant = next;
        self.retire_regions = true;
        self.retired[1 - flight].append(&mut self.next);
        self.next_full = false;
        self.newer_clip = false;
        self.visibility_pairs = self.next_pairs;
        self.prepared = self.preparation.inputs;
        self.prepared_points = self.preparation.points;
        self.fresh = true;
        self.ground_key = 0;
    }
}

struct ClipRequest {
    key: u64,
    eye: [f32; 3],
    budget: u64,
    approach: [f32; 3],
    preparing: bool,
    movers: std::collections::BTreeSet<usize>,
    stale: bool,
    now: std::time::Instant,
    mover_held: bool,
}

impl Gpu {
    fn sync_clip(&mut self, world: &World, request: ClipRequest) -> Result<(), String> {
        let ClipRequest {
            key,
            eye,
            budget,
            approach,
            preparing,
            movers,
            stale,
            now,
            mover_held,
        } = request;
        let new_world = self.cone.key != key;
        let cone = self.lighting.settings.cone;
        if self.cone.building.is_none()
            && self.cone.next.is_empty()
            && self.cone.pending.is_empty()
            && self
                .cone
                .distant_job
                .as_ref()
                .is_some_and(|job| job.handle.is_finished())
        {
            self.cone.building = self.cone.distant_job.take();
        }
        let field = &self.cone.dispatch.distant;
        // Let the first visibility pass finish so the fine build can reuse its regions.
        let tracing = self.cone.ready
            && cone.bounce
            && !new_world
            && !field.regions.is_empty()
            && self.cone.visibility_pairs < LANDSCAPE_PAIRS;
        let during_build = self.cone.distant_job.is_some();
        let local = self.cone.can_refresh_clip(key, budget)
            && self.cone.local_attempt.is_none_or(|last| cone_clip_stale(last, eye))
            && (stale || cone_clip_stale(self.cone.resident_eye, eye));
        if !tracing
            && self.cone.building.is_none()
            && self.cone.pending.is_empty()
            && (local
                || (!during_build
                    && self.cone.next.is_empty()
                    && (stale
                        || budget != field.budget
                        || self.cone.ground_key
                            != crate::cone_field::ground_key(world, self.cone.clip_eye, &field.candidates))))
        {
            if local {
                self.cone.local_attempt = Some(eye);
            } else {
                self.cone.local_attempt = None;
                self.cone.build_started = Some(now);
            }
            let scene = cone_without_solids(&world.scene, &movers);
            let gltf = world.gltf_surface.clone();
            let fine = preparing || !new_world;
            let resident =
                (self.cone.ready && !new_world && !mover_held && self.cone.visibility_pairs == LANDSCAPE_PAIRS)
                    .then_some(field);
            let hold = field.nearest(approach).filter(|_| !new_world && field.budget == budget);
            let distant = if local {
                let mut current = field.clone();
                for region in &mut current.regions {
                    region.reused = true;
                }
                current
            } else {
                DistantLandscape::capture(world, approach, budget, resident)
            };
            let anchors: Vec<_> = distant.regions.iter().filter(|r| !r.reused).map(|r| r.anchor).collect();
            let parallel = !anchors.is_empty() && resident.is_some() && !preparing && field.budget == budget;
            let input =
                crate::cone_field::GroundSnapshot::capture_cached(world, eye, &anchors, &mut self.cone.ground_meshes);
            if !local {
                self.cone.ground_key = crate::cone_field::ground_key(world, eye, &distant.candidates);
            }
            // A parallel job can finish after a different field takes the
            // resident bindings. Only borrow records for an exclusive build.
            let previous = (self.cone.ready && !new_world && !local && !parallel)
                .then(|| std::sync::Arc::clone(&self.cone.dispatch.bricks.records));
            let handle = std::thread::Builder::new()
                .name("cone-field".into())
                .spawn(move || {
                    let ground = input.resolve(eye, false);
                    if local && (ground.count() == 0 || ground.needs_visibility()) {
                        return None;
                    }
                    Some(cone_build(&scene, gltf.as_deref(), eye, fine, &ground, previous.as_deref()).with_distant(distant, &input, hold))
                })
                .map_err(|e| format!("cone field thread: {e}"))?;
            let job = FieldJob {
                key,
                eye,
                local,
                movers,
                handle,
            };
            if parallel {
                self.cone.distant_job = Some(job);
            } else {
                self.cone.building = Some(job);
            }
        }
        if self.cone.building.as_ref().is_some_and(|job| job.handle.is_finished()) {
            if let Some(FieldJob {
                key: k,
                eye: at,
                local,
                movers,
                handle,
            }) = self.cone.building.take()
            {
                let built = handle.join().map_err(|_| "cone field thread panicked".to_string())?;
                // A new surface grid needs its own visibility solve. Only
                // swap independent voxel clips during a distant solve.
                if let Some(mut built) =
                    built.filter(|_| k == key && (!local || self.cone.can_refresh_clip(k, budget)))
                {
                    self.cone.local_attempt = None;
                    if local && !during_build {
                        self.cone.pause_distant(&mut built);
                    }
                    let fine = built.fine;
                    self.cone_take_field(k, built)?;
                    self.cone.clip_eye = at;
                    if self.cone.next.is_empty() {
                        self.cone.resident_eye = at;
                    }
                    self.cone.has_fine = fine;
                    self.cone.field_movers = movers;
                }
            }
        }
        Ok(())
    }

    // Predict the next clip center from the entire wait, including visibility.
    fn finish_cone_build(&mut self) {
        if self.cone.distant_job.is_some() {
            return;
        }
        if let Some(started) = self.cone.build_started.take() {
            self.cone.build_seconds = started.elapsed().as_secs_f32().clamp(0.1, 5.0);
        }
    }

    /// Put a filled next field in the resident one's place, before a frame
    /// is recorded (the lighting sets are written again).
    fn cone_swap_next(&mut self) {
        if !self.cone.next_full {
            return;
        }
        // The other flight still owns its descriptor set and can finish
        // reading the old field while we record against the new one.
        self.wait_lighting_world();
        if self.cone.newer_clip && self.cone.paused.is_none() {
            self.cone.publish_distant(self.flight);
            return;
        }
        let mut next = std::mem::take(&mut self.cone.next);
        for (k, made) in next.drain(..).enumerate() {
            let target = match k {
                0 => &mut self.cone.table,
                1 => &mut self.cone.fine,
                2 => &mut self.cone.records,
                _ => &mut self.cone.coarse,
            };
            self.cone.retired[1 - self.flight].push(std::mem::replace(target, made));
        }
        self.cone.next_full = false;
        self.cone.report = std::mem::take(&mut self.cone.next_report);
        self.cone.visibility_pairs = self.cone.next_pairs;
        self.cone.prepared = self.cone.preparation.inputs;
        self.cone.prepared_points = self.cone.preparation.points;
        self.cone.retained_regions = self.cone.dispatch.same_regions(&self.cone.next_dispatch);
        self.cone.resident_eye = self.cone.clip_eye;
        self.cone.dispatch = std::mem::take(&mut self.cone.next_dispatch);
        self.cone.field_clip = self.cone.next_clip;
        self.cone.resume_distant();
        self.cone.fresh = true;
        self.cone.lamps_frozen = false;
        if self.lighting.ready {
            self.write_field_sets(self.flight..self.flight + 1, false);
            self.write_field_sets(2..3, false);
        }
    }
}

#[cfg(test)]
mod travel_tests {
    use super::{Buffer, ConeBuilt, ConeFieldDispatch, ConeGpu, LANDSCAPE_PAIRS, LandscapeRegion};

    fn region(offset: u64) -> LandscapeRegion {
        LandscapeRegion {
            anchor: [0.; 3],
            offset,
            size: 16,
            samples: 1,
            reused: true,
        }
    }

    #[test]
    fn a_late_directory_preserves_the_newer_voxels_and_retires_only_its_own_buffers() {
        let mut cone = ConeGpu::new();
        cone.ready = true;
        cone.key = 9;
        cone.dispatch.distant.budget = 128;
        cone.next_dispatch.distant.budget = 128;
        cone.next_dispatch.distant.regions = vec![region(4), region(20)];
        cone.next = (0..4).map(|_| Buffer::empty()).collect();
        cone.next_pairs = 12;
        cone.preparation.cursor.group = 7;
        // An empty resident directory has no visibility work to finish.
        assert!(cone.can_refresh_clip(9, 128));
        assert!(!cone.can_refresh_clip(10, 128));
        assert!(!cone.can_refresh_clip(9, 64));
        let mut clip = ConeBuilt {
            directory: 0,
            uploads: Vec::new(),
            bytes: Default::default(),
            report: String::new(),
            fine: true,
            dispatch: ConeFieldDispatch {
                light_voxels: 51,
                ..Default::default()
            },
            clip: [12; 12],
        };
        clip.dispatch.distant.directory = 12;
        clip.bytes[3].resize(16, 0);
        cone.pause_distant(&mut clip);
        assert!(!cone.can_refresh_clip(9, 128));
        assert!(cone.next.is_empty());
        cone.dispatch = clip.dispatch;
        cone.field_clip = clip.clip;
        cone.resume_distant();
        assert_eq!(cone.preparation.cursor.group, 7);
        assert_eq!(cone.next_pairs, 12);
        cone.next_pairs = LANDSCAPE_PAIRS;
        cone.next_full = true;
        cone.publish_distant(0);
        assert_eq!(cone.dispatch.light_voxels, 51);
        assert_eq!(cone.field_clip, [12; 12]);
        assert_eq!(cone.dispatch.distant.directory, 12);
        assert_eq!(cone.dispatch.distant.table().len() + 12, clip.bytes[3].len());
        assert_eq!(cone.retired[1].len(), 4);
        assert!(cone.next.is_empty() && cone.retire_regions && !cone.next_full);
    }

    #[test]
    fn continuing_a_sun_sweep_requires_identical_surface_addresses() {
        let mut old = ConeFieldDispatch::default();
        let mut new = ConeFieldDispatch::default();
        old.distant.regions = vec![region(4), region(20)];
        new.distant = old.distant.clone();
        new.light_voxels = 10;
        assert!(old.same_regions(&new));
        new.distant.regions.swap(0, 1);
        assert!(!old.same_regions(&new));
        new.distant.regions.swap(0, 1);
        new.distant.regions[1].reused = false;
        assert!(!old.same_regions(&new));
        new.distant = old.distant.clone();
        old.surfaces = 1;
        assert!(!old.same_regions(&new));
    }
}
