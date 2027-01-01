//! Optional inline queries use the same resident landscape as software rays.
//! A pose change makes the old scene ineligible before drawing the next frame.
use super::Gpu;
use crate::landscape::RayScene;
use std::thread::JoinHandle;

#[path = "ray_build.rs"]
mod ray_build;

type Revision = (u64, u64);

pub(super) struct RayState {
    pub(super) enabled: bool,
    revision: Option<Revision>,
    building: Option<(Revision, JoinHandle<Option<RayScene>>)>,
    pending: Option<RayScene>,
    live: Option<ray_build::Built>,
    resident: Option<ray_build::Meshes>,
    anchor: [f32; 3],
    input_slot: Option<usize>,
    recording: bool,
    retired: [Vec<ray_build::Built>; 2],
    stable: u32,
}

// Keep translation error well below the 3 mm receiver offset. Larger
// moves use the software trees while a camera-relative replacement builds.
fn near_anchor(anchor: [f32; 3], eye: [f32; 3]) -> bool {
    (0..3).all(|i| (anchor[i] - eye[i]).abs() <= 2048.)
}

impl RayState {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            revision: None,
            building: None,
            pending: None,
            live: None,
            resident: None,
            input_slot: None,
            recording: false,
            retired: Default::default(),
            stable: 0,
            anchor: [0.; 3],
        }
    }

    pub(super) fn active(&self) -> bool {
        self.live.is_some()
    }

    /// An unsupported device or a failed build uses the software trees.
    /// A worker for an obsolete revision may still be winding down.
    pub(super) fn preparing(&self) -> bool {
        self.revision.is_some()
            && !self.active()
            && (self.stable < 3 || self.building.is_some() || self.pending.is_some())
    }

    pub(super) fn submitted(&mut self) {
        self.recording = false;
    }

    pub(super) fn pipe(&self, pipe: usize) -> usize {
        if self.live.is_some() {
            match pipe {
                6 => 22,
                11 => 23,
                12 => 24,
                13 => 25,
                9 => 26,
                19 => 27,
                21 => 28,
                18 => 29,
                _ => pipe,
            }
        } else {
            pipe
        }
    }
}

impl Gpu {
    // Called after the current flight's fence. The previous flight can still
    // reference the old scene. Retire it against that flight's fence even
    // if acquire fails and the same slot gets retried.
    pub(super) fn sync_ray_scene(&mut self, eye: [f32; 3]) {
        let slot = self.flight;
        if self.ray.recording {
            // Recording or submission failed. The TLAS was never built.
            self.destroy_ray_recording();
        }
        let revision = (self.ray.enabled
            && self.lighting.settings.cone.enabled
            && self.landscape_layout.0 != 0)
            .then(|| self.instance_trees.ray_revision());
        let geometry = revision.map(|key| key.0);
        if let Some(meshes) = self.ray.resident.take_if(|m| Some(m.geometry) != geometry) {
            meshes.destroy(self);
        }
        for old in std::mem::take(&mut self.ray.retired[slot]) {
            let meshes = old.retire(self);
            if Some(meshes.geometry) == geometry
                && self.ray.resident.is_none()
                && !self.ray.active()
                && self.ray.building.is_none()
                && self.ray.pending.is_none()
            {
                self.ray.resident = Some(meshes);
            } else {
                meshes.destroy(self);
            }
        }
        if self.ray.input_slot == Some(slot) {
            if let Some(mut live) = self.ray.live.take() {
                live.release_inputs(self);
                self.ray.live = Some(live);
            }
            self.ray.input_slot = None;
        }
        if revision != self.ray.revision
            || (self.ray.active() && !near_anchor(self.ray.anchor, eye))
            || self
                .ray
                .pending
                .as_ref()
                .is_some_and(|s| !near_anchor(s.anchor, eye))
        {
            self.ray.revision = revision;
            self.ray.pending = None;
            self.ray.stable = 0;
            if let Some(old) = self.ray.live.take() {
                self.ray.retired[1 - slot].push(old);
                self.ray.input_slot = None;
                if let Some(log) = &mut self.profile {
                    log.push_str("SHADOW_RAYS path=software reason=scene_change\n");
                }
            }
        }
        if self
            .ray
            .building
            .as_ref()
            .is_some_and(|(_, job)| job.is_finished())
        {
            if let Some((key, job)) = self.ray.building.take() {
                if Some(key) == revision {
                    match job.join().ok().flatten() {
                        Some(scene)
                            if !near_anchor(scene.anchor, eye)
                                || (scene.meshes.is_empty() && self.ray.resident.is_none()) =>
                        {
                            self.ray.stable = 0;
                        }
                        result => {
                            self.ray.pending = result;
                            self.ray.stable = 3;
                        }
                    }
                }
            }
        }
        let Some(key) = revision else { return };
        if self.ray.building.is_some()
            || self.ray.stable >= 3
            || self.ray.active()
            || self.ray.pending.is_some()
        {
            return;
        }
        self.ray.stable += 1;
        // Avoid rebuilding a TLAS every frame during a drag or destruction.
        if self.ray.stable == 3 {
            let resident = self
                .ray
                .resident
                .as_ref()
                .map(|m| (m.geometry, m.indices.clone()));
            let input = self.instance_trees.ray_input(eye, resident);
            match std::thread::Builder::new()
                .name("shadow-geometry".into())
                .spawn(input)
            {
                Ok(job) => self.ray.building = Some((key, job)),
                Err(err) => eprintln!("SHADOW_RAYS path=software worker={err}"),
            }
        }
    }

    pub(super) fn record_ray_scene(&mut self) {
        let Some(scene) = self.ray.pending.take() else {
            return;
        };
        let resident = self.ray.resident.take();
        match ray_build::build(self, &scene, resident) {
            Ok(built) => {
                let (storage, peak) = built.bytes();
                let meshes = built.meshes.indices.len();
                let triangles = built.meshes.triangles;
                let reused = meshes - scene.meshes.len();
                let vertex_bytes = std::mem::size_of_val(&scene.vertices[..]);
                self.ray.recording = true;
                self.ray.live = Some(built);
                self.ray.input_slot = Some(self.flight);
                self.ray.anchor = scene.anchor;
                if let Some(log) = &mut self.profile {
                    use std::fmt::Write;
                    let _ = writeln!(
                        log,
                        "SHADOW_RAYS path=hardware meshes={meshes} triangles={triangles} instances={} storage_bytes={storage} peak_bytes={peak} reused_meshes={reused} vertex_bytes={vertex_bytes}",
                        scene.placements.len()
                    );
                }
            }
            Err(err) => eprintln!("SHADOW_RAYS path=software build={err}"),
        }
    }

    // Direct lighting can already use the landscape while the first voxel
    // field is being built. The normal path batches this with other headers.
    pub(super) fn upload_startup_ray_header(&self) {
        if self.ray.active() {
            self.memory_barrier(0x800, 0x1000, 0x20 | 0x40, 0x1000);
            self.upload_ray_header();
            self.memory_barrier(0x1000, 0x800, 0x1000, 0x20);
        }
    }

    pub(super) fn upload_ray_header(&self) {
        let Some(built) = &self.ray.live else { return };
        let [x, y, z] = self.ray.anchor.map(f32::to_bits);
        let header = [built.address as u32, (built.address >> 32) as u32, x, y, z];
        // SAFETY: final five words reserved by CONE_RAY_AT.
        unsafe {
            (self.fns.cmd_update_buffer)(
                self.cmd,
                self.cone.work.buffer,
                super::CONE_RAY_AT * 4,
                20,
                header.as_ptr().cast(),
            );
        }
    }

    fn destroy_ray_recording(&mut self) {
        self.ray.recording = false;
        self.ray.input_slot = None;
        self.ray.stable = 0;
        if let Some(unsubmitted) = self.ray.live.take() {
            unsubmitted.destroy(self);
        }
    }

    pub(super) fn destroy_ray_state(&mut self) {
        if let Some(meshes) = self.ray.resident.take() {
            meshes.destroy(self);
        }
        if let Some(live) = self.ray.live.take() {
            live.destroy(self);
        }
        for slot in std::mem::take(&mut self.ray.retired) {
            for built in slot {
                built.destroy(self);
            }
        }
    }
}
