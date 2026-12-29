//! Project direct sunlight onto a world-aligned patch shared by all surface passes.
use super::{Gpu, Pack, WEATHER_SHADOW_SPV};
use crate::pack::{SCENE_CAPACITY, SCENE_TAIL};
use std::sync::Arc;

const SIDE: u32 = 256;
const SPACING: f32 = 32.;
// Use only slack in the resident allocation. Never evict scene data for this map.
const START: usize = SCENE_CAPACITY - 256 * 256 * 16;

#[derive(Clone)]
struct Projection {
    weather: Arc<[u8]>,
    base: [f32; 3],
    sun: [f32; 3],
}

impl Projection {
    fn matches(&self, next: &Self) -> bool {
        self.base == next.base
            && self.sun == next.sun
            && (Arc::ptr_eq(&self.weather, &next.weather) || self.weather == next.weather)
    }

    fn header(&self) -> [u32; 8] {
        let [x, y, z] = self.base.map(f32::to_bits);
        let [a, b, c] = self.sun.map(f32::to_bits);
        [
            u32::try_from((START - SCENE_TAIL) / 16).unwrap_or(0),
            x,
            y,
            z,
            a,
            b,
            c,
            SPACING.to_bits(),
        ]
    }
}

#[derive(Default)]
pub(super) struct Cache {
    pending: Option<Projection>,
    resident: Option<Projection>,
    age: u64,
}

impl Cache {
    pub(super) fn prepare(&mut self, pack: &Pack, bytes: usize) {
        self.pending = None;
        let Some(field) = &pack.weather else { return };
        // Small, isolated laboratory fields are cheaper to trace directly.
        if bytes > START || field.len() < 4096 {
            return;
        }
        let Some(lamp) = pack.lamps.iter().find(|l| l.directional) else {
            return;
        };
        let sun = lamp.pos.map(|v| -v);
        if sun[1] < 0.2 {
            return;
        }
        let align = |v: f32| (v / 256.).floor() * 256. - 4096.;
        let [x, y, z] = pack.eye;
        // Keep coastal receivers covered from the air. In the mountains
        // choose the altitude band containing the camera.
        let level = if (-16.0..1024.).contains(&y) {
            -16.
        } else {
            (y / 128.).floor() * 128.
        };
        self.pending = Some(Projection {
            weather: field.clone(),
            base: [align(x), level, align(z)],
            sun,
        });
    }
}

impl super::Renderer {
    /// Frames since the last projected sunlight update. None means the
    /// renderer traces every weather shadow directly.
    #[must_use]
    pub fn weather_shadow_age(&self) -> Option<u64> {
        let cache = &self.gpu.weather_shadow;
        cache.resident.as_ref().map(|_| cache.age)
    }
}

impl Gpu {
    pub(super) fn upload_weather_scene(&mut self, slot: usize) -> Result<(), String> {
        let Some(next) = self
            .weather_shadow
            .pending
            .clone()
            .filter(|_| self.lighting_active())
        else {
            self.weather_shadow.resident = None;
            return self.update_resident_scene();
        };
        if self.lighting.weather_shadow_pipe.is_null() {
            self.lighting.weather_shadow_pipe = self.make_compute_pipe(
                WEATHER_SHADOW_SPV,
                self.lighting.layout,
                "projected weather shadows",
            )?;
        }
        let start = self.frame_bytes.len() - next.weather.len() - 32;
        for (word, value) in self.frame_bytes[start..start + 32]
            .chunks_exact_mut(4)
            .zip(next.header())
        {
            word.copy_from_slice(&value.to_ne_bytes());
        }
        let upload = self.update_resident_scene();
        self.frame_bytes[start..start + 32].fill(0);
        upload?;
        let cache = &self.weather_shadow;
        if cache
            .resident
            .as_ref()
            .is_some_and(|prev| prev.matches(&next))
        {
            self.weather_shadow.age = cache.age.saturating_add(1);
        } else {
            // The previous flight can still be sampling the same allocation.
            self.memory_barrier(0x10000, 0x800, 0x20 | 0x40 | 0x1000, 0x20 | 0x40);
            let set = self.lighting.sets[slot];
            // SAFETY: the current lighting layout binds the resident scene at
            // binding zero. Each invocation writes one disjoint tail word.
            unsafe {
                (self.fns.cmd_bind_set)(
                    self.cmd,
                    1,
                    self.lighting.layout,
                    0,
                    1,
                    &set,
                    0,
                    std::ptr::null(),
                );
                (self.fns.cmd_bind_pipe)(self.cmd, 1, self.lighting.weather_shadow_pipe);
                (self.fns.cmd_dispatch)(self.cmd, SIDE / 8, SIDE / 8, 1);
            }
            self.memory_barrier(0x800, 0x10000, 0x40, 0x20);
            self.scene_shadow.truncate(START);
            self.weather_shadow.resident = Some(next);
            self.weather_shadow.age = 0;
        }
        if crate::scene_delta_trace() {
            eprintln!(
                "weather_shadow age_frames={} side={SIDE} spacing_m={SPACING}",
                self.weather_shadow.age
            );
        }
        Ok(())
    }
}
