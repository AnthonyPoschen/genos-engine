use super::{Emitter, ForceField, Source, SourceId, Wind};
use crate::World;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, Default)]
pub struct EffectStats {
    pub alive: u32,
    pub visible: u32,
    pub dropped: u32,
}

#[derive(Clone, Debug, Default)]
struct Ground {
    origin: [f32; 2],
    spacing: f32,
    side: u32,
    heights: Vec<f32>,
}
#[derive(Clone, Debug)]
struct Burst {
    emitter: Emitter,
    count: u32,
    seed: u32,
}
#[derive(Clone, Debug)]
struct Step {
    dt: f32,
    time: f32,
    wind: Wind,
    fields: Vec<ForceField>,
    ground: Arc<Ground>,
    bursts: Vec<Burst>,
}

#[derive(Clone, Debug, Default)]
struct Queue {
    steps: Vec<Step>,
    epoch: u64,
    size: usize,
    remaining: f32,
    sharp_remaining: f32,
    dense_remaining: f32,
    reset: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Stream {
    queue: Arc<Mutex<Queue>>,
    pub capacity: u32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Frame {
    pub stream: Stream,
    pub offsets: Vec<(u32, bool, bool)>,
    pub bytes: Vec<u8>,
    pub reset: bool,
    pub dense_smoke: bool,
    queued: usize,
    epoch: u64,
    size: usize,
}

impl Stream {
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.queue, &other.queue)
    }
    pub fn frame(&self, camera: &genos_scene::Camera, aspect: f32) -> Option<Frame> {
        let queue = self
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if queue.remaining <= 0. || self.capacity == 0 {
            return None;
        }
        let mut frame = Frame {
            stream: self.clone(),
            reset: queue.reset,
            dense_smoke: queue.sharp_remaining <= 0. && queue.dense_remaining > 0.,
            queued: queue.steps.len(),
            epoch: queue.epoch,
            size: queue.size,
            ..Frame::default()
        };
        let (right, up, forward) = camera.basis();
        let xyz = |v: genos_scene::Vec3| [v.x, v.y, v.z];
        for step in queue
            .steps
            .iter()
            .map(Some)
            .chain(queue.steps.is_empty().then_some(None))
        {
            let offset = u32::try_from(frame.bytes.len() / 16).ok()?;
            let mut push = |a: [f32; 3], w: f32| {
                for v in [a[0], a[1], a[2], w] {
                    frame.bytes.extend(v.to_ne_bytes());
                }
            };
            let dt = step.map_or(0., |s| s.dt);
            let wind = step.map_or_else(Wind::default, |s| s.wind);
            let bursts = step.map_or(&[][..], |s| &s.bursts);
            let fields = step.map_or(&[][..], |s| &s.fields);
            let total = bursts
                .iter()
                .fold(0u32, |sum, b| sum.saturating_add(b.count));
            frame.offsets.push((offset, total > 0, dt > 0.));
            push(
                [
                    number(self.capacity),
                    number(self.capacity.next_power_of_two()),
                    dt,
                ],
                step.map_or(0., |s| s.time),
            );
            push(wind.velocity, wind.gust);
            push(
                [
                    wind.turbulence,
                    f32::from_bits(wind.seed),
                    number(u32::try_from(fields.len()).ok()?),
                ],
                number(u32::try_from(bursts.len()).ok()?),
            );
            if let Some(s) = step {
                let g = &s.ground;
                push([g.origin[0], g.origin[1], g.spacing], number(g.side));
            } else {
                push([0.; 3], 0.);
            }
            push(xyz(camera.position), camera.view_tan * aspect);
            push(xyz(right), camera.view_tan);
            push(xyz(up), camera.far);
            push(xyz(forward), number(total));
            for b in bursts {
                let e = b.emitter;
                push(e.origin, e.spawn_radius);
                push(e.velocity, e.gravity);
                push(e.spread, e.drag);
                push(e.radius, e.life);
                push(e.opacity, e.spin);
                push(e.color, e.density);
                push(e.end_color.unwrap_or(e.color), e.emission);
                let shape = match e.shape {
                    super::Shape::Billow if crate::gate::billows() => 1.,
                    super::Shape::Shard => 2.,
                    super::Shape::Smooth | super::Shape::Billow => 0.,
                };
                push([e.bounce, number(b.count), f32::from_bits(b.seed)], shape);
            }
            for f in fields {
                push(f.center, f.radius);
                push(f.directional, f.radial);
            }
            if let Some(s) = step {
                for v in &s.ground.heights {
                    frame.bytes.extend(v.to_ne_bytes());
                }
                while !frame.bytes.len().is_multiple_of(16) {
                    frame.bytes.push(0);
                }
            }
        }
        Some(frame)
    }
}
impl Frame {
    pub fn consume(&self) {
        let mut q = self
            .stream
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if q.epoch != self.epoch {
            return;
        }
        q.steps.drain(..self.queued);
        q.size -= self.size;
        q.epoch = q.epoch.wrapping_add(1);
        q.reset = false;
    }
}

#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "GPU effect slots and grid indices fit in a float mantissa"
)]
fn number(value: u32) -> f32 {
    value as f32
}

/// Authoring commands only. The device owns particle state and performs all motion.
#[derive(Debug, Clone)]
pub struct GpuEffects {
    pub wind: Wind,
    pub fields: Vec<ForceField>,
    stream: Stream,
    ground: Arc<Ground>,
    bursts: Vec<Burst>,
    sources: Vec<Source>,
    next_id: u64,
    time: f32,
}

impl Default for GpuEffects {
    fn default() -> Self {
        Self::new(4096)
    }
}
impl GpuEffects {
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            wind: Wind::default(),
            fields: vec![],
            stream: Stream {
                capacity: u32::try_from(capacity.min(1_048_576)).unwrap_or_default(),
                ..Stream::default()
            },
            ground: Arc::default(),
            bursts: vec![],
            sources: vec![],
            next_id: 0,
            time: 0.,
        }
    }
    pub fn set_time(&mut self, t: f32) {
        self.time = t;
    }
    pub fn clear(&mut self) {
        self.sources.clear();
        self.bursts.clear();
        let mut q = self
            .stream
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *q = Queue {
            epoch: q.epoch.wrapping_add(1),
            reset: true,
            ..Queue::default()
        };
    }
    pub fn set_ground(
        &mut self,
        center: [f32; 3],
        spacing: f32,
        side: u32,
        height: impl Fn([f32; 3]) -> Option<f32>,
    ) {
        if side < 2 || !spacing.is_finite() || spacing <= 0. {
            self.ground = Arc::default();
            return;
        }
        let side = side.min(1024);
        let half = number(side - 1) * spacing * 0.5;
        let origin = [center[0] - half, center[2] - half];
        let mut heights = Vec::new();
        for z in 0..side {
            for x in 0..side {
                heights.push(
                    height([
                        origin[0] + number(x) * spacing,
                        center[1],
                        origin[1] + number(z) * spacing,
                    ])
                    .unwrap_or(-1e30),
                );
            }
        }
        self.ground = Arc::new(Ground {
            origin,
            spacing,
            side,
            heights,
        });
    }
    pub fn burst(&mut self, emitter: Emitter, count: usize, seed: u32) {
        if count > 0 && emitter.life > 0. {
            self.bursts.push(Burst {
                emitter,
                count: u32::try_from(count.min(16_777_215)).unwrap_or_default(),
                seed,
            });
        }
    }
    pub fn start(&mut self, emitter: Emitter, rate: f32, seed: u32) -> SourceId {
        let id = SourceId(self.next_id);
        self.next_id += 1;
        self.sources.push(Source {
            id,
            emitter,
            rate,
            seed,
            carry: 0.,
        });
        id
    }
    pub fn emitter_mut(&mut self, id: SourceId) -> Option<&mut Emitter> {
        self.sources
            .iter_mut()
            .find(|s| s.id == id)
            .map(|s| &mut s.emitter)
    }
    pub fn stop(&mut self, id: SourceId) {
        self.sources.retain(|s| s.id != id);
    }
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt < 0. {
            return;
        }
        let mut remaining = dt.min(10.);
        loop {
            let h = if self.sources.is_empty() {
                remaining
            } else {
                remaining.min(1. / 60.)
            };
            self.enqueue(h);
            self.time += h;
            remaining -= h;
            for s in &mut self.sources {
                if !s.rate.is_finite() || s.rate <= 0. {
                    continue;
                }
                s.carry += f64::from(h) * f64::from(s.rate);
                if s.carry >= 1. {
                    let count = u32::try_from(super::whole_count(s.carry))
                        .unwrap_or(u32::MAX)
                        .min(16_777_215);
                    self.bursts.push(Burst {
                        emitter: s.emitter,
                        count,
                        seed: s.seed,
                    });
                    s.seed = skip(s.seed, 6 * count);
                    s.carry = s.carry.fract();
                }
            }
            if remaining <= 0. {
                if !self.bursts.is_empty() {
                    self.enqueue(0.);
                }
                break;
            }
        }
    }
    fn enqueue(&mut self, dt: f32) {
        let mut q = self
            .stream
            .queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Keep sharp particles and mixed sets in the sorted full-resolution
        // draw. Only a substantial burst of soft cards pays for reconstruction.
        let mut soft = 0u32;
        let mut longest = 0_f32;
        for b in &self.bursts {
            let e = b.emitter;
            q.remaining = q.remaining.max(e.life);
            if e.shape == super::Shape::Billow && e.density > 0. && e.emission == 0. {
                soft = soft.saturating_add(b.count);
                longest = longest.max(e.life);
            } else {
                q.sharp_remaining = q.sharp_remaining.max(e.life);
            }
        }
        if soft >= 128 {
            q.dense_remaining = q.dense_remaining.max(longest);
        }
        q.sharp_remaining = (q.sharp_remaining - dt).max(0.);
        q.dense_remaining = (q.dense_remaining - dt).max(0.);
        q.remaining -= dt;
        let size = 128
            + 128 * self.bursts.len()
            + 32 * self.fields.len()
            + 16 * self.ground.heights.len().div_ceil(4);
        if q.remaining <= 0. || q.steps.len() >= 1024 || q.size + size > 128 * 1024 * 1024 {
            q.epoch = q.epoch.wrapping_add(1);
            q.size = 0;
            q.steps.clear();
            q.reset = true;
            if q.remaining <= 0. {
                self.bursts.clear();
                return;
            }
        }
        q.size += size;
        q.steps.push(Step {
            dt,
            time: self.time,
            wind: self.wind,
            fields: self.fields.clone(),
            ground: self.ground.clone(),
            bursts: std::mem::take(&mut self.bursts),
        });
    }
    pub fn present(&self, world: &mut World) {
        world.effects.clear();
        world.effect_stream = Some(self.stream.clone());
    }
}

fn skip(mut seed: u32, mut count: u32) -> u32 {
    let (mut a, mut b) = (1_664_525u32, 1_013_904_223u32);
    while count > 0 {
        if count & 1 != 0 {
            seed = a.wrapping_mul(seed).wrapping_add(b);
        }
        b = b.wrapping_mul(a.wrapping_add(1));
        a = a.wrapping_mul(a);
        count >>= 1;
    }
    seed
}
