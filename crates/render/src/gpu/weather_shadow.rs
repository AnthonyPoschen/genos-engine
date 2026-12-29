//! Project direct sunlight onto a world-aligned patch shared by all surface passes.
use super::{Gpu, Pack, WEATHER_SHADOW_SPV, WEATHER_SHELTER_SPV};
use crate::pack::{SCENE_CAPACITY, SCENE_TAIL};
use std::sync::Arc;

const SIDE: u32 = 256;
const SPACING: f32 = 32.;
// Use only slack in the resident allocation. Never evict scene data for this map.
const START: usize = SCENE_CAPACITY - 256 * 256 * 16;

const SHELTER_START: usize = START - 256 * 256 * 16;

#[derive(Clone, Copy, PartialEq)]
struct Shelter {
    field: u64,
    base: [f32; 3],
}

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
    header_at: usize,
    pending_shelter: Option<[f32; 3]>,
    shelter: Option<Shelter>,
    pending: Option<Projection>,
    resident: Option<Projection>,
    age: u64,
}

impl Cache {
    pub(super) fn prepare(&mut self, pack: &Pack, bytes: usize) {
        self.pending = None;
        self.pending_shelter = None;
        let Some(field) = pack.weather.as_ref().filter(|f| !f.is_empty()) else {
            return;
        };
        self.header_at = bytes - field.len() - 48;
        if bytes <= SHELTER_START {
            let [x, y, z] = pack.eye.map(|v| (v / 8.).round() * 8.);
            self.pending_shelter = Some([x - 32., y + 48., z - 32.]);
        }
        // Small, isolated laboratory fields are cheaper to trace directly.
        if bytes > START || field.len() < 4096 {
            return;
        }
        let Some(lamp) = pack.lamps.iter().find(|l| l.directional) else {
            return;
        };
        let mut sun = lamp.pos.map(|v| -v);
        // Direct sun and lunar sky fill never need the projection together.
        if sun[1] < -0.06 {
            if let Some(sky) = pack.night_sky.filter(|sky| sky.illuminated > 0.) {
                sun = [sky.moon.x, sky.moon.y, sky.moon.z];
            }
        }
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
        let active = self.lighting_active();
        let sun = self.weather_shadow.pending.clone().filter(|_| active);
        let shelter = self
            .weather_shadow
            .pending_shelter
            .filter(|_| {
                active
                    && self
                        .mesh_field_shadow
                        .get(16..20)
                        .is_some_and(|b| b != [0; 4])
            })
            .map(|base| Shelter {
                field: self.mesh_field_key,
                base,
            });
        if sun.is_none() && shelter.is_none() {
            self.weather_shadow.resident = None;
            self.weather_shadow.shelter = None;
            return self.update_resident_scene();
        }
        if shelter.is_some() && self.lighting.weather_shelter_pipe.is_null() {
            self.lighting.weather_shelter_pipe = self.make_compute_pipe(
                WEATHER_SHELTER_SPV,
                self.lighting.layout,
                "weather shelter",
            )?;
        }
        if sun.is_some() && self.lighting.weather_shadow_pipe.is_null() {
            self.lighting.weather_shadow_pipe = self.make_compute_pipe(
                WEATHER_SHADOW_SPV,
                self.lighting.layout,
                "projected weather shadows",
            )?;
        }
        let start = self.weather_shadow.header_at;
        let mut header = [0u32; 12];
        if let Some(map) = shelter {
            header[0] = u32::try_from((SHELTER_START - SCENE_TAIL) / 16).unwrap_or(0);
            header[1..4].copy_from_slice(&map.base.map(f32::to_bits));
        }
        if let Some(next) = &sun {
            header[4..].copy_from_slice(&next.header());
        }
        for (word, value) in self.frame_bytes[start..start + 48]
            .chunks_exact_mut(4)
            .zip(header)
        {
            word.copy_from_slice(&value.to_ne_bytes());
        }
        let upload = self.update_resident_scene();
        self.frame_bytes[start..start + 48].fill(0);
        upload?;
        if shelter.is_some() && self.weather_shadow.shelter != shelter {
            self.project_weather(slot, self.lighting.weather_shelter_pipe, SHELTER_START);
            if crate::scene_delta_trace() {
                eprintln!("weather_shelter rebuilt side={SIDE}");
            }
        }
        self.weather_shadow.shelter = shelter;
        let Some(next) = sun else {
            self.weather_shadow.resident = None;
            return Ok(());
        };
        let cache = &self.weather_shadow;
        if cache
            .resident
            .as_ref()
            .is_some_and(|prev| prev.matches(&next))
        {
            self.weather_shadow.age = cache.age.saturating_add(1);
        } else {
            self.project_weather(slot, self.lighting.weather_shadow_pipe, START);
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

    fn project_weather(&mut self, slot: usize, pipe: super::Handle, start: usize) {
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
            (self.fns.cmd_bind_pipe)(self.cmd, 1, pipe);
            (self.fns.cmd_dispatch)(self.cmd, SIDE / 8, SIDE / 8, 1);
        }
        self.memory_barrier(0x800, 0x10000, 0x40, 0x20);
        self.scene_shadow.truncate(start);
    }
}
