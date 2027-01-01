//! Project direct sunlight onto a world-aligned patch shared by all surface passes.
use super::{Gpu, Pack, WEATHER_SHADOW_SPV, WEATHER_SHELTER_SPV, WEATHER_SKY_SPV};
use crate::pack::{SCENE_CAPACITY, SCENE_TAIL};
use std::sync::Arc;
use std::time::Instant;

// Match SHADOW_SIDE in weather_grid.glsl. Four samples across the
// 256 m solar filter keep the projection on the same 8 km footprint.
const SIDE: u32 = 128;
const SPACING: f32 = 64.;
const SHELTER_SIDE: u32 = 256;
// Use only slack in the resident allocation. Never evict scene data for this map.
const START: usize = SCENE_CAPACITY - (SIDE * SIDE) as usize * 16;

const SHELTER_START: usize = START - (SHELTER_SIDE * SHELTER_SIDE) as usize * 16;

// Match the projection dimensions in weather_grid.glsl.
const SKY: [u32; 2] = [176, 104];
// Low traces fewer view rays. Keep the full allocation so water and air
// retain the same addresses when switching presets.
const LOW_SKY: [u32; 2] = [96, 56];
const SEA: [u32; 2] = [96, 56];
const GLASS: [u32; 2] = [96, 80];
const GLASS_BYTES: usize = (GLASS[0] * GLASS[1]) as usize * 16;
const AIR: [u32; 2] = [328, 184];
const AIR_START: usize = SKY_START - (AIR[0] * AIR[1]) as usize * 16;
const SKY_START: usize = SHELTER_START - (SKY[0] * SKY[1] + 2 * SEA[0] * SEA[1]) as usize * 16;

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

// Only inputs to weather_sky.comp belong here. Colours and exposure
// are applied by the consumers. The stable camera axes exclude TAA jitter.
#[derive(Clone, PartialEq)]
struct Sky {
    eye: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    scale: [f32; 2],
    sun: [f32; 3],
    moon: Option<[f32; 3]>,
    clouds: [f32; 4],
    curved: bool,
    scoped: bool,
    dims: [u32; 2],
    sea: bool,
    glass: bool,
    field: Arc<[u8]>,
}

impl Sky {
    fn start(&self) -> usize {
        SKY_START - usize::from(self.glass) * GLASS_BYTES
    }
}

fn nearby_glass(pack: &Pack) -> bool {
    const RADIUS_M: f32 = 128.;
    pack.glass.as_chunks::<3>().0.iter().any(|triangle| {
        let mut distance_sq = 0.;
        for (axis, eye) in pack.eye.into_iter().enumerate() {
            let [a, b, c] = triangle.each_ref().map(|vertex| vertex.pos[axis]);
            let nearest = eye.max(a.min(b).min(c)).min(a.max(b).max(c));
            distance_sq += (nearest - eye).powi(2);
        }
        distance_sq < RADIUS_M * RADIUS_M
    })
}

#[derive(Default)]
pub(super) struct Cache {
    sky: Option<Sky>,
    air: bool,
    resident_sky: Option<Sky>,
    sky_age: u64,
    header_at: usize,
    pending_shelter: Option<[f32; 3]>,
    shelter: Option<Shelter>,
    pending: Option<Projection>,
    resident: Option<Projection>,
    age: u64,
}

impl Cache {
    pub(super) fn prepare(&mut self, pack: &Pack, bytes: usize, full_sky: bool) {
        self.pending = None;
        self.sky = None;
        self.air = false;
        self.pending_shelter = None;
        let Some(field) = pack.weather.as_ref().filter(|f| !f.is_empty()) else {
            return;
        };
        self.header_at = bytes - field.len() - 64;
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
        if bytes <= SKY_START && pack.view_parallel == 0.0 && field.len() >= 65536 && !full_sky {
            // Looking across a ridge, most sight lines end nearby or in the sky.
            // Reserve the extra grid for elevated views looking down at terrain.
            self.air = bytes <= AIR_START
                && pack.eye[1] >= 1024.
                && pack.view_forward[1] < -0.25
                && !pack.scope_mask.is_some_and(|s| s.zoom > 1.);
            let flow = pack.cloud_flow.filter(|_| pack.clouds[3] == 0.);
            self.sky = Some(Sky {
                eye: pack.eye,
                right: pack.view_right,
                up: pack.view_up,
                scale: [pack.view_tan, pack.view_aspect],
                sun,
                moon: pack
                    .night_sky
                    .filter(|_| sun[1] < -0.06)
                    .map(|s| [s.moon.x, s.moon.y, s.moon.z]),
                clouds: flow.map_or(pack.clouds, |[x, z, t]| [x, z, t, -1.]),
                curved: pack.terrain_horizon_m > 0.,
                scoped: pack.scope_mask.is_some_and(|s| s.zoom > 1.),
                dims: SKY,
                sea: false,
                glass: bytes + GLASS_BYTES <= if self.air { AIR_START } else { SKY_START }
                    && pack.clouds[3] <= 0.
                    && nearby_glass(pack),
                field: field.clone(),
            });
        }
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
    /// Frames since the regional sky and sea grids were traced, when active.
    #[must_use]
    pub fn weather_sky_age(&self) -> Option<u64> {
        let cache = &self.gpu.weather_shadow;
        cache.resident_sky.as_ref().map(|_| cache.sky_age)
    }

    /// Active regional sky samples, excluding the separate sea grids.
    #[must_use]
    pub fn weather_sky_samples(&self) -> Option<[u32; 2]> {
        self.gpu
            .weather_shadow
            .resident_sky
            .as_ref()
            .map(|sky| sky.dims)
    }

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
        let mut sky = self.weather_shadow.sky.clone().filter(|_| active);
        if let Some(next) = &mut sky {
            next.sea = self.reflection.water_on;
            next.glass &= self.glass_span.1 != 0;
            if self.lighting.settings.preset == genos_scene::LightingPreset::Low {
                next.dims = LOW_SKY;
            }
        } else {
            self.weather_shadow.resident_sky = None;
        }
        self.weather_shadow.air &= sky.is_some();
        if self.weather_shadow.air && self.lighting.weather_air_pipe.is_null() {
            self.lighting.weather_air_pipe = self.make_compute_pipe(
                super::WEATHER_AIR_SPV,
                self.lighting.layout,
                "surface air",
            )?;
        }
        if sky.is_some() && self.lighting.weather_sky_pipe.is_null() {
            let started = Instant::now();
            self.lighting.weather_sky_pipe =
                self.make_compute_pipe(WEATHER_SKY_SPV, self.lighting.layout, "regional sky")?;
            self.note_pipeline_time("regional sky", started);
        }
        if sun.is_none() && shelter.is_none() && sky.is_none() {
            self.weather_shadow.resident = None;
            self.weather_shadow.shelter = None;
            self.update_resident_scene()?;
            // Every submitted frame must fill all timestamp slots.
            self.frame_stamp(slot, super::FrameStamp::WeatherStart);
            self.frame_stamp(slot, super::FrameStamp::WeatherSky);
            self.frame_stamp(slot, super::FrameStamp::WeatherShelter);
            return Ok(());
        }
        if shelter.is_some() && self.lighting.weather_shelter_pipe.is_null() {
            let started = Instant::now();
            self.lighting.weather_shelter_pipe = self.make_compute_pipe(
                WEATHER_SHELTER_SPV,
                self.lighting.layout,
                "weather shelter",
            )?;
            self.note_pipeline_time("weather shelter", started);
        }
        if sun.is_some() && self.lighting.weather_shadow_pipe.is_null() {
            let started = Instant::now();
            self.lighting.weather_shadow_pipe = self.make_compute_pipe(
                WEATHER_SHADOW_SPV,
                self.lighting.layout,
                "projected weather shadows",
            )?;
            self.note_pipeline_time("projected weather shadows", started);
        }
        let start = self.weather_shadow.header_at;
        let mut words = [0u32; 16];
        if let Some(light) = &sky {
            words[0] = u32::try_from((light.start() - SCENE_TAIL) / 16).unwrap_or(0);
            words[0] |= u32::from(self.weather_shadow.air) << 31;
            words[0] |= u32::from(light.dims == LOW_SKY) << 30;
            words[0] |= u32::from(light.glass) << 29;
            words[1..4].copy_from_slice(&light.sun.map(f32::to_bits));
        }
        let header = &mut words[4..];
        if let Some(map) = shelter {
            header[0] = u32::try_from((SHELTER_START - SCENE_TAIL) / 16).unwrap_or(0);
            header[1..4].copy_from_slice(&map.base.map(f32::to_bits));
        }
        if let Some(next) = &sun {
            header[4..].copy_from_slice(&next.header());
        }
        for (word, value) in self.frame_bytes[start..start + 64]
            .chunks_exact_mut(4)
            .zip(words)
        {
            word.copy_from_slice(&value.to_ne_bytes());
        }
        let upload = self.update_resident_scene();
        self.frame_bytes[start..start + 64].fill(0);
        upload?;
        self.frame_stamp(slot, super::FrameStamp::WeatherStart);
        if let Some(next) = sky {
            let [w, h] = next.dims;
            if self.weather_shadow.resident_sky.as_ref() == Some(&next) {
                self.weather_shadow.sky_age = self.weather_shadow.sky_age.saturating_add(1);
            } else {
                let rows = u32::from(next.sea) * 2 * SEA[1] + u32::from(next.glass) * GLASS[1];
                self.project_weather(
                    slot,
                    self.lighting.weather_sky_pipe,
                    next.start(),
                    [w, h + rows],
                );
                self.weather_shadow.resident_sky = Some(next);
                self.weather_shadow.sky_age = 0;
            }
            if crate::scene_delta_trace() {
                if self.weather_shadow.sky_age == 0 {
                    eprintln!("weather_sky_grid samples={w}x{h}");
                    if self
                        .weather_shadow
                        .resident_sky
                        .as_ref()
                        .is_some_and(|s| s.glass)
                    {
                        eprintln!("weather_glass_grid samples={}x{}", GLASS[0], GLASS[1]);
                    }
                }
                eprintln!("weather_sky age_frames={}", self.weather_shadow.sky_age);
            }
        }
        self.frame_stamp(slot, super::FrameStamp::WeatherSky);
        if shelter.is_some() && self.weather_shadow.shelter != shelter {
            self.project_weather(
                slot,
                self.lighting.weather_shelter_pipe,
                SHELTER_START,
                [SHELTER_SIDE; 2],
            );
            if crate::scene_delta_trace() {
                eprintln!("weather_shelter rebuilt side={SHELTER_SIDE}");
            }
        }
        self.frame_stamp(slot, super::FrameStamp::WeatherShelter);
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
            self.project_weather(slot, self.lighting.weather_shadow_pipe, START, [SIDE; 2]);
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

    pub(super) fn project_surface_air(&mut self, slot: usize) {
        if !self.weather_shadow.air {
            return;
        }
        // SAFETY: the first four push words are the lighting extent and probe counts.
        unsafe {
            (self.fns.cmd_push)(
                self.cmd,
                self.lighting.layout,
                0x20,
                0,
                16,
                self.lighting.dims.as_ptr().cast(),
            );
        }
        let start = self
            .weather_shadow
            .resident_sky
            .as_ref()
            .map_or(SKY_START, Sky::start);
        self.project_weather(
            slot,
            self.lighting.weather_air_pipe,
            start - (SKY_START - AIR_START),
            AIR,
        );
    }

    fn project_weather(&mut self, slot: usize, pipe: super::Handle, start: usize, dims: [u32; 2]) {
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
            (self.fns.cmd_dispatch)(self.cmd, dims[0] / 8, dims[1] / 8, 1);
        }
        self.memory_barrier(0x800, 0x10000, 0x40, 0x20);
        self.scene_shadow.truncate(start);
    }
}
