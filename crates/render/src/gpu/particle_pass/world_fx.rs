use super::{
    alloc_set, copy_regions, create_compute_pipe, create_desc_layout, create_pipe_layout,
    destroy_pipe, flight_buffer_bytes, memory_barrier, read_range, read_u32_at, storage_bindings,
    write_storage_bindings, write_storage_bindings_from, Buffer, Gpu, Handle, Memory,
};
use crate::effects::{EffectStats, Frame, Particle, Stream};
use std::ptr::null_mut;

pub(super) struct Simulation {
    stream: Stream,
    desc: Handle,
    layout: Handle,
    pipe: Handle,
    slots: Buffer,
    pub(super) counters: Buffer,
    pub(super) live: Buffer,
    frames: [Inputs; 2],
}
impl Simulation {
    pub(super) fn bytes(&self) -> u64 {
        self.slots.size
            + self.counters.size
            + self.live.size
            + self
                .frames
                .iter()
                .map(|f| f.params.size + f.snapshot.size)
                .sum::<u64>()
    }
}

struct Inputs {
    pool: Handle,
    set: Handle,
    params: Buffer,
    capacity: usize,
    snapshot: Buffer,
    copied: bool,
}

impl Gpu {
    fn new_sim(&self, stream: &Stream) -> Result<Simulation, String> {
        let desc = create_desc_layout(self, &storage_bindings(6, 0x20))?;
        let layout = create_pipe_layout(self, desc, 16, 0x20)?;
        let module = self.shader(super::super::EFFECTS_SPV)?;
        let pipe = create_compute_pipe(self, module, layout)?;
        unsafe {
            (self.fns.destroy_shader)(self.device, module, std::ptr::null());
        }
        let count = u64::from(stream.capacity);
        let input = || -> Result<Inputs, String> {
            let (pool, set) = alloc_set(self, desc, 6)?;
            Ok(Inputs {
                pool,
                set,
                params: Buffer::empty(),
                capacity: 0,
                snapshot: Buffer::empty(),
                copied: false,
            })
        };
        Ok(Simulation {
            stream: stream.clone(),
            desc,
            layout,
            pipe,
            slots: self.make_buffer(count * 112, 0x20, Memory::Device)?,
            counters: self.make_buffer(32, 0x21, Memory::Device)?,
            live: self.make_buffer(count * 48, 0x21, Memory::Device)?,
            frames: [input()?, input()?],
        })
    }
    pub(super) fn destroy_effect_sim(&self, mut sim: Simulation) {
        for f in &mut sim.frames {
            destroy_pipe(self, null_mut(), null_mut(), null_mut(), f.pool, null_mut());
            self.destroy_buffer(&mut f.params);
            self.destroy_buffer(&mut f.snapshot);
        }
        destroy_pipe(self, null_mut(), sim.pipe, sim.layout, null_mut(), sim.desc);
        self.destroy_buffer(&mut sim.slots);
        self.destroy_buffer(&mut sim.live);
        self.destroy_buffer(&mut sim.counters);
    }

    pub(super) fn prepare_world_effects(&mut self, slot: usize) -> Result<(), String> {
        let gpu = self.effect_frame.is_some();
        let streaks = self.particle_job.map_or(0, |job| job.streaks);
        let count = self.effect_frame.as_ref().map_or_else(
            || u32::try_from(self.effect_bytes.len() / 48).unwrap_or_default() - streaks,
            |f| f.stream.capacity.next_power_of_two(),
        );
        let total = count + streaks;
        let pass = self.particle_pass.as_ref().ok_or("missing effects pass")?;
        let flight = &pass.flights[slot];
        let replace =
            total > 0 && (total > flight.effect_capacity || gpu != flight.simulated);
        if replace {
            let capacity = total.next_power_of_two();
            let size = u64::from(capacity);
            let effects = self.make_buffer(
                size * 48,
                0x22,
                if gpu { Memory::Device } else { Memory::Upload },
            )?;
            let volume = self.make_buffer(size * 128, 0x20, Memory::Device)?;
            let pass = self.particle_pass.as_mut().ok_or("missing effects pass")?;
            let f = &mut pass.flights[slot];
            f.effect_capacity = capacity;
            let mut old = std::mem::replace(&mut f.effects, effects);
            let mut old_volume = std::mem::replace(&mut f.volume, volume);
            self.destroy_buffer(&mut old);
            self.destroy_buffer(&mut old_volume);
        }
        let pass = self.particle_pass.as_mut().ok_or("missing effects pass")?;
        let f = &mut pass.flights[slot];
        f.effect_count = count;
        if total > 0 {
            f.simulated = gpu;
        }
        let effects = if total > 0 {
            f.effects.buffer
        } else {
            f.params.buffer
        };
        let volume = if count > 0 {
            f.volume.buffer
        } else {
            f.params.buffer
        };
        let params = f.params.buffer;
        let set = f.draw_set;
        pass.bytes = flight_buffer_bytes(pass);
        write_storage_bindings_from(self, set, 1, &[effects, params, volume])?;
        let Some(frame) = self.effect_frame.take() else {
            if total > 0 {
                let pass = self.particle_pass.as_ref().ok_or("missing effects pass")?;
                self.write_buffer(&pass.flights[slot].effects, &self.effect_bytes)?;
            }
            return Ok(());
        };
        let result = self.record_effects(slot, &frame);
        self.effect_frame = Some(frame);
        if streaks > 0 {
            // The GPU owns the prefix. Append beyond its full capacity,
            // never inside the indirect draw's variable live range.
            let start = self.effect_bytes.len() - streaks as usize * 48;
            let mut offset = u64::from(count) * 48;
            for chunk in self.effect_bytes[start..].chunks(65_536) {
                let size = u64::try_from(chunk.len()).map_err(|_| "effect chunk size overflow")?;
                unsafe {
                    (self.fns.cmd_update_buffer)(self.cmd, effects, offset, size, chunk.as_ptr().cast());
                }
                offset += size;
            }
            memory_barrier(self, 0x1000, 0x8, 0x1000, 0x20);
        }
        result
    }
    fn record_effects(&mut self, slot: usize, frame: &Frame) -> Result<(), String> {
        let pass = self.particle_pass.as_ref().ok_or("missing effects pass")?;
        let new = pass
            .simulation
            .as_ref()
            .is_none_or(|s| !s.stream.same(&frame.stream));
        if new {
            self.wait_live_flights()?;
        }
        let mut pass = self.particle_pass.take().ok_or("missing effects pass")?;
        let result = (|| {
            if new {
                if let Some(old) = pass.simulation.take() {
                    self.destroy_effect_sim(old);
                }
                pass.simulation = Some(self.new_sim(&frame.stream)?);
            }
            let sim = pass
                .simulation
                .as_mut()
                .ok_or("missing effects simulation")?;
            let flight = &mut pass.flights[slot];
            if flight.effect_draw.buffer.is_null() {
                flight.effect_draw = self.make_buffer(32, 0x102, Memory::Readback)?;
            }
            let f = &mut sim.frames[slot];
            if frame.bytes.len() > f.capacity {
                let capacity = frame.bytes.len().next_power_of_two();
                let buf = self.make_buffer(capacity as u64, 0x20, Memory::Upload)?;
                self.destroy_buffer(&mut f.params);
                f.params = buf;
                f.capacity = capacity;
            }
            self.write_buffer(&f.params, &frame.bytes)?;
            write_storage_bindings(
                self,
                f.set,
                &[
                    f.params.buffer,
                    sim.slots.buffer,
                    sim.counters.buffer,
                    flight.effects.buffer,
                    sim.live.buffer,
                    flight.volume.buffer,
                ],
            )?;
            memory_barrier(self, 0x1800, 0x800, 0x840, 0x60);
            unsafe {
                (self.fns.cmd_bind_pipe)(self.cmd, 1, sim.pipe);
                (self.fns.cmd_bind_set)(self.cmd, 1, sim.layout, 0, 1, &f.set, 0, std::ptr::null());
            }
            // Match TILE in effects.comp. Each group sorts eight keys per lane.
            const TILE: u32 = 512;
            let count = flight.effect_count;
            let run = |mode: u32, offset: u32, k: u32, j: u32| {
                let push = [mode, offset, k, j];
                let groups = match mode {
                    1 | 7 => 1,
                    6 => count.div_ceil(128),
                    8 => count.div_ceil(TILE),
                    _ => count.div_ceil(64),
                };
                unsafe {
                    (self.fns.cmd_push)(self.cmd, sim.layout, 0x20, 0, 16, push.as_ptr().cast());
                    (self.fns.cmd_dispatch)(self.cmd, groups, 1, 1);
                }
                memory_barrier(self, 0x800, 0x800, 0x40, 0x60);
            };
            let stamp = |index| {
                if !flight.queries.is_null() {
                    unsafe {
                        (self.fns.cmd_write_timestamp)(self.cmd, super::COMPUTE_STAGE, flight.queries, index);
                    }
                }
            };
            stamp(10);
            if new || frame.reset {
                run(0, 0, 0, 0);
            }
            for &(offset, emit, integrate) in &frame.offsets {
                if emit {
                    run(1, offset, 0, 0);
                    run(3, offset, 0, 0);
                    run(7, offset, 0, 0);
                }
                if integrate {
                    run(2, offset, 0, 0);
                }
            }
            stamp(11);
            run(4, 0, 0, 0);
            run(5, 0, 0, 0);
            stamp(12);
            if crate::gate::guard(crate::gate::PARTICLE_SORT) {
                run(8, 0, 0, 0);
                let mut k = TILE * 2;
                while k <= count {
                    let mut j = k / 2;
                    while j >= TILE {
                        run(6, 0, k, j);
                        j /= 2;
                    }
                    run(8, 0, k, 0);
                    k *= 2;
                }
            }
            run(9, 0, 0, 0);
            stamp(13);
            memory_barrier(self, 0x800, 0x1808, 0x40, 0x820);
            copy_regions(
                self,
                sim.counters.buffer,
                flight.effect_draw.buffer,
                0,
                0,
                32,
            );
            f.copied = self.copy_picture;
            if f.copied {
                let size = u64::from(frame.stream.capacity) * 48;
                if f.snapshot.buffer.is_null() {
                    f.snapshot = self.make_buffer(size, 2, Memory::Readback)?;
                }
                copy_regions(self, sim.live.buffer, f.snapshot.buffer, 0, 0, size);
            }
            memory_barrier(self, 0x1000, 0x4002, 0x1000, 0x2001);
            Ok(())
        })();
        pass.bytes = flight_buffer_bytes(&pass);
        self.particle_pass = Some(pass);
        result
    }
}

impl crate::Renderer {
    #[must_use]
    pub fn effect_stats(&self) -> EffectStats {
        let gpu = &self.gpu;
        let Some(pass) = &gpu.particle_pass else {
            return EffectStats::default();
        };
        let slot = gpu.particle_submitted.min(1);
        let draw = &pass.flights[slot].effect_draw;
        if gpu.effect_frame.is_none() || !gpu.copy_picture || draw.buffer.is_null() {
            return EffectStats::default();
        }
        EffectStats {
            alive: read_u32_at(gpu, draw, 16).unwrap_or_default(),
            visible: read_u32_at(gpu, draw, 4).unwrap_or_default(),
            dropped: read_u32_at(gpu, draw, 20).unwrap_or_default(),
        }
    }
    pub fn effect_particles(&self) -> Result<Vec<Particle>, String> {
        let gpu = &self.gpu;
        if gpu.effect_frame.is_none() {
            return Ok(vec![]);
        }
        let sim = gpu
            .particle_pass
            .as_ref()
            .and_then(|p| p.simulation.as_ref())
            .ok_or("missing effects simulation")?;
        let f = &sim.frames[gpu.particle_submitted.min(1)];
        if !f.copied {
            return Err("draw with readback enabled before requesting effect particles".into());
        }
        let count = self.effect_stats().alive as usize;
        if count == 0 {
            return Ok(vec![]);
        }
        let bytes = read_range(gpu, &f.snapshot, 0, count * 48)?;
        Ok(bytes
            .chunks_exact(48)
            .map(|row| {
                let mut words = [0f32; 12];
                for (word, raw) in words.iter_mut().zip(row.chunks_exact(4)) {
                    *word = f32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]);
                }
                let [x, y, z, radius, rotation, seed, density, emission, r, g, b, opacity] = words;
                Particle {
                    center: [x, y, z],
                    radius,
                    rotation,
                    seed: seed.to_bits(),
                    density,
                    emission,
                    color: [r, g, b],
                    opacity,
                }
            })
            .collect())
    }
}
