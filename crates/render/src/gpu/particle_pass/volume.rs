use super::{
    alloc_set, create_desc_layout, create_pipe_layouts, destroy_pipe, storage_bindings,
    write_storage_bindings, Gpu, Handle,
};
use std::ptr::{null, null_mut};

#[derive(Default)]
pub(super) struct Volume {
    desc: Handle,
    layout: Handle,
    pipes: [Handle; 2],
    pools: [Handle; 2],
    sets: [Handle; 2],
}

impl Gpu {
    pub(super) fn destroy_volume(&self, vol: &mut Volume) {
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

    fn prepare_volume(&self, v: &mut Volume, cone: bool) -> Result<(), String> {
        if v.desc.is_null() {
            v.desc = create_desc_layout(self, &storage_bindings(3, 0x20))?;
            v.layout = create_pipe_layouts(self, &[self.lighting.desc_layout, v.desc], 64, 0x20)?;
            for i in 0..2 {
                (v.pools[i], v.sets[i]) = alloc_set(self, v.desc, 3)?;
            }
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
        let buffers = [flight.effects.buffer, flight.volume.buffer, fog];
        let mut vol = std::mem::take(&mut pass.volume);
        let cone = self.cone.volume_push.is_some();
        let result = self.prepare_volume(&mut vol, cone);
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
        Ok(())
    }
}
