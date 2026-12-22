use super::{
    alloc_set, create_desc_layout, create_pipe_layouts, destroy_pipe, storage_bindings,
    write_storage_bindings, Buffer, Gpu, Handle, Memory,
};
use std::ptr::{null, null_mut};

// Two 64³ grids of AirCell and fourteen header words, shared across flights.
const FIELD_BYTES: u64 = 14 * 4 + 2 * 64 * 64 * 64 * 32;

#[derive(Default)]
pub(super) struct Volume {
    desc: Handle,
    layout: Handle,
    pipes: [Handle; 2],
    transport: Handle,
    field: Option<Buffer>,
    pools: [Handle; 2],
    sets: [Handle; 2],
}

impl Gpu {
    pub(super) fn destroy_volume(&self, vol: &mut Volume) {
        if let Some(mut field) = vol.field.take() {
            self.destroy_buffer(&mut field);
        }
        destroy_pipe(
            self,
            null_mut(),
            vol.transport,
            null_mut(),
            null_mut(),
            null_mut(),
        );
        for i in 0..2 {
            destroy_pipe(
                self,
                null_mut(),
                vol.pipes[i],
                null_mut(),
                vol.pools[i],
                null_mut(),
            );
        }
        destroy_pipe(
            self,
            null_mut(),
            null_mut(),
            vol.layout,
            null_mut(),
            vol.desc,
        );
        *vol = Volume::default();
    }

    fn prepare_volume(&self, v: &mut Volume, cone: bool, transport: bool) -> Result<(), String> {
        if v.desc.is_null() {
            v.desc = create_desc_layout(self, &storage_bindings(6, 0x20))?;
            v.layout = create_pipe_layouts(self, &[self.lighting.desc_layout, v.desc], 64, 0x20)?;
            for i in 0..2 {
                (v.pools[i], v.sets[i]) = alloc_set(self, v.desc, 6)?;
            }
        }
        if transport && v.field.is_none() {
            v.transport = self.make_compute_pipe(
                super::super::PARTICLE_TRANSPORT_SPV,
                v.layout,
                "particle transport",
            )?;
            v.field = Some(self.make_buffer(FIELD_BYTES, 0x22, Memory::Device)?);
        }
        let pipe = &mut v.pipes[usize::from(cone)];
        if pipe.is_null() {
            let shader = if cone {
                super::super::PARTICLES_VOLUME_SPV
            } else {
                super::super::PARTICLES_CACHE_SPV
            };
            *pipe = self.make_compute_pipe(shader, v.layout, "particle volume GI")?;
        }
        Ok(())
    }

    pub(in crate::gpu) fn light_particle_volumes(
        &mut self,
        slot: usize,
        pc: [u32; 12],
    ) -> Result<(), String> {
        if !self.particle_stamped || self.particle_job.is_none() {
            return Ok(());
        }
        let Some(pass) = self.particle_pass.as_mut() else {
            return Ok(());
        };
        let flight = &pass.flights[slot];
        let count = flight.effect_count;
        if count == 0 {
            return Ok(());
        }
        let fog = self
            .froxel
            .as_ref()
            .filter(|_| self.froxel_wrote)
            .map_or(flight.params.buffer, |f| f.params.buffer);
        let source = flight.effects.buffer;
        let light = flight.volume.buffer;
        let dummy = flight.params.buffer;
        let simulation = pass.simulation.as_ref().filter(|_| flight.simulated);
        let live = simulation.map_or(source, |s| s.live.buffer);
        let counters = simulation.map_or(dummy, |s| s.counters.buffer);
        let simulated = flight.simulated;
        let quality = if crate::gate::guard(crate::gate::PARTICLE_TRANSPORT) {
            self.lighting.settings.particle_quality as u32
        } else {
            0
        };
        let mut vol = std::mem::take(&mut pass.volume);
        let cone = self.cone.volume_push.is_some();
        let result = self.prepare_volume(&mut vol, cone, quality != 0);
        let field = vol.field.as_ref().map_or(dummy, |b| b.buffer);
        let buffers = [source, light, fog, field, live, counters];
        let transport = vol.transport;
        let layout = vol.layout;
        let sets = [self.lighting.sets[slot], vol.sets[slot]];
        let pipe = vol.pipes[usize::from(cone)];
        if result.is_err() {
            self.destroy_volume(&mut vol);
        }
        self.particle_pass
            .as_mut()
            .ok_or("missing particle pass")?
            .volume = vol;
        result?;
        write_storage_bindings(self, sets[1], &buffers)?;
        let mut push = [0u32; 16];
        push[..12].copy_from_slice(&self.cone.volume_push.unwrap_or(pc));
        let settings = &self.lighting.settings;
        push[12] = count;
        push[13] = u32::from(self.lighting.cache_full);
        push[14] = u32::from(
            crate::gate::guard(crate::gate::PARTICLE_BOUNCE)
                && if cone {
                    settings.cone.bounce
                } else {
                    settings.gi.enabled
                },
        );
        push[15] = if settings.cone.enabled {
            u32::from(settings.cone.sun) | (u32::from(settings.cone.direct_lamps) << 1)
        } else {
            u32::from(settings.direct.enabled) * 3
        };
        push[15] |= (quality << 4) | (u32::from(simulated) << 2) | (u32::from(cone) << 3);
        super::write_particle_stamp(self, 8, super::COMPUTE_STAGE);
        if quality != 0 {
            let mut args = push;

            self.memory_barrier(0x800, 0x1000, 0x60, 0x1000);
            unsafe {
                (self.fns.cmd_fill_buffer)(self.cmd, field, 0, FIELD_BYTES, 0);
                (self.fns.cmd_bind_pipe)(self.cmd, 1, transport);
                (self.fns.cmd_bind_set)(self.cmd, 1, layout, 0, 2, sets.as_ptr(), 0, null());
            }
            self.memory_barrier(0x1800, 0x800, 0x1040, 0x60);
            let mut dispatch = |stage, x, y, z| {
                args[13] = stage;
                unsafe {
                    (self.fns.cmd_push)(self.cmd, layout, 0x20, 0, 64, args.as_ptr().cast());
                    (self.fns.cmd_dispatch)(self.cmd, x, y, z);
                }
                self.memory_barrier(0x800, 0x800, 0x40, 0x60);
            };
            dispatch(0, count.div_ceil(64), 1, 1);
            dispatch(1, 8, 8, 2);
            if quality >= 2 {
                dispatch(2, 8, 8, 128);
                if quality == 3 {
                    dispatch(3, 8, 8, 128);
                    dispatch(4, 8, 8, 128);
                }
                dispatch(5, pc[0].div_ceil(8), pc[1].div_ceil(8), 1);
            }
        }
        let groups = count.div_ceil(4);
        let rows = groups.min(65535);
        self.memory_barrier(0x800, 0x800, 0x40, 0x60);
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 1, pipe);
            (self.fns.cmd_bind_set)(self.cmd, 1, layout, 0, 2, sets.as_ptr(), 0, null());
            (self.fns.cmd_push)(self.cmd, layout, 0x20, 0, 64, push.as_ptr().cast());
            (self.fns.cmd_dispatch)(self.cmd, 1, rows, groups.div_ceil(rows));
        }
        self.memory_barrier(0x800, 0x80 | 0x800, 0x40, 0x20 | 0x40);
        super::write_particle_stamp(self, 9, super::COMPUTE_STAGE);
        Ok(())
    }
}

impl Volume {
    pub(super) fn bytes(&self) -> u64 {
        self.field.as_ref().map_or(0, |b| b.size)
    }
}
