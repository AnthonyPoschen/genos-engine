//! One frame fence retires the uploads, field update, geometry and lighting.

use super::{check, Gpu, Handle};
use std::ffi::c_void;
use std::ptr::{from_ref, null, null_mut};

const ALL_COMMANDS: u32 = 0x10000;

#[derive(Copy, Clone, Default)]
pub(super) struct ConeFlight {
    setup: Handle,
    geometry: Handle,
    field: Handle,
    uploaded: Handle,
    lit: Handle,
    active: bool,
    pub(super) recorded: bool,
}

impl ConeFlight {
    pub(super) fn stages(self, cmd: Handle) -> bool {
        cmd == self.setup || cmd == self.geometry
    }
}

#[repr(C)]
struct Submit {
    s_type: i32,
    next: *const c_void,
    wait_count: u32,
    waits: *const Handle,
    stages: *const u32,
    cmd_count: u32,
    cmds: *const Handle,
    signal_count: u32,
    signals: *const Handle,
}

impl Gpu {
    fn cone_command(&self, pool: Handle) -> Result<Handle, String> {
        #[repr(C)]
        struct Allocate {
            s_type: i32,
            next: *const c_void,
            pool: Handle,
            level: u32,
            count: u32,
        }
        let alloc = Allocate {
            s_type: 40,
            next: null(),
            pool,
            level: 0,
            count: 1,
        };
        let mut cmd = null_mut();
        // SAFETY: The live pool belongs to this device. Allocate writes one handle.
        unsafe {
            check(
                (self.fns.alloc_cmd)(self.device, from_ref(&alloc).cast(), &mut cmd),
                "cone command buffer",
            )?;
        }
        Ok(cmd)
    }

    pub(super) fn destroy_cone_flights(&mut self) {
        for flight in std::mem::take(&mut self.cone_flights) {
            for sem in [flight.uploaded, flight.lit] {
                if !sem.is_null() {
                    // SAFETY: Device teardown drains both queues before releasing the slots.
                    unsafe { (self.fns.destroy_sem)(self.device, sem, null()) };
                }
            }
        }
    }

    pub(super) fn begin_cone_flight(&mut self, slot: usize) -> Result<(), String> {
        self.cone_flights[slot].active = false;
        self.cone_flights[slot].recorded = false;
        if !self.cone_parallel
            || !self.lighting.async_on
            || !self.lighting_active()
            || !self.lighting.settings.cone.enabled
            || !self.cone.ready
            || self.cone.time_pool.is_null()
            || !crate::gate::guard(crate::gate::CONE_ASYNC)
        {
            return Ok(());
        }
        if self.cone_flights[slot].setup.is_null() {
            self.cone_flights[slot].setup = self.cone_command(self.pool)?;
        }
        if self.cone_flights[slot].geometry.is_null() {
            self.cone_flights[slot].geometry = self.cone_command(self.pool)?;
        }
        if self.cone_flights[slot].uploaded.is_null() {
            self.cone_flights[slot].uploaded = self.make_sem()?;
        }
        if self.cone_flights[slot].lit.is_null() {
            self.cone_flights[slot].lit = self.make_sem()?;
        }
        if self.cone_flights[slot].field.is_null() {
            self.cone_flights[slot].field = self.cone_command(self.compute_pool)?;
        }
        let flight = self.cone_flights[slot];
        // Both graphics commands append to the staging slot that
        // begin_reused reset once for this flight.
        for cmd in [flight.setup, flight.geometry, flight.field] {
            // SAFETY: The flight fence retired all three buffers. Both pools allow reset.
            unsafe {
                check((self.fns.reset_cmd)(cmd, 0), "reset cone command")?;
            }
            self.begin_recording(cmd)?;
        }
        self.cone_flights[slot].active = true;
        self.cmd = flight.setup;
        Ok(())
    }

    pub(super) fn begin_geometry(&mut self, slot: usize) {
        if self.cone_flights[slot].active {
            self.cmd = self.cone_flights[slot].geometry;
        }
    }

    pub(super) fn begin_field(&mut self) {
        let flight = &mut self.cone_flights[self.flight];
        if flight.active {
            flight.recorded = true;
            self.cmd = flight.field;
            self.bind_cone_field(self.lighting.sets[self.flight]);
        }
    }

    fn submit_batch(&self, queue: Handle, batch: &[Submit], fence: Handle) -> Result<(), String> {
        let count = u32::try_from(batch.len()).map_err(|_| "frame submit count")?;
        // SAFETY: The submit records and all pointed-to handles live through this call.
        unsafe {
            self.check_gpu(
                (self.fns.queue_submit)(queue, count, batch.as_ptr().cast(), fence),
                "submit",
            )
        }
    }

    pub(super) fn submit_frame(&mut self, present: bool) -> Result<(), String> {
        let flight = self.cone_flights[self.flight];
        if flight.active {
            for cmd in [flight.setup, flight.geometry, flight.field] {
                // SAFETY: begin_cone_flight began each command and no pass is open.
                unsafe {
                    check((self.fns.end_cmd)(cmd), "end cone command")?;
                }
            }
        }
        let wait_stage = [0x400u32, super::pass_sync::ATLAS_READERS];
        let wait_sem = [self.image_ready, self.transfer_done];
        let first_wait = usize::from(!present);
        let present_count = u32::from(present);
        let wait_count = present_count + u32::from(std::mem::take(&mut self.transfer_wait));
        let frame = Submit {
            s_type: 4,
            next: null(),
            wait_count,
            waits: wait_sem[first_wait..].as_ptr(),
            stages: wait_stage[first_wait..].as_ptr(),
            cmd_count: 1,
            cmds: &self.cmd,
            signal_count: present_count,
            signals: &self.render_done,
        };
        if !flight.active {
            return self.submit_batch(self.queue, &[frame], self.fence);
        }
        // This signal covers the previous frame's probe reads and the
        // current uploads. Neither branch can observe an old light list.
        let setup = Submit {
            cmds: &flight.setup,
            signal_count: 1,
            signals: &flight.uploaded,
            ..frame
        };
        let geometry = Submit {
            cmds: &flight.geometry,
            wait_count: 0,
            signal_count: 0,
            ..frame
        };
        let field = Submit {
            cmds: &flight.field,
            wait_count: 1,
            waits: &flight.uploaded,
            stages: &ALL_COMMANDS,
            signal_count: 1,
            signals: &flight.lit,
            ..frame
        };
        let lighting = Submit {
            wait_count: 1,
            waits: &flight.lit,
            stages: &ALL_COMMANDS,
            ..frame
        };
        self.submit_batch(self.queue, &[setup], null_mut())?;
        let joined = self
            .submit_batch(self.compute_queue, &[field], null_mut())
            .and_then(|()| self.submit_batch(self.queue, &[geometry, lighting], self.fence));
        if joined.is_err() {
            // The earlier submissions have no fence of their own.
            self.idle_device();
            self.cone_parallel = false;
        }
        joined
    }
}
