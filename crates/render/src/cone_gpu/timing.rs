impl Gpu {
    /// Write cone timestamp `index` of this frame (0 resets the frame's set).
    fn cone_stamp(&self, index: u32) {
        if index < RELIGHT_START { self.diagnostics.cone(self.cmd, index); }
        if self.cone.time_pool.is_null() {
            return;
        }
        let first = u32::try_from(self.flight).unwrap_or(0) * CONE_STAMPS;
        unsafe {
            if index == 0 {
                (self.fns.cmd_reset_query)(self.cmd, self.cone.time_pool, first, CONE_STAMPS);
            }
            // After every earlier command has finished (the bottom of the pipe).
            (self.fns.cmd_write_timestamp)(self.cmd, 0x2000, self.cone.time_pool, first + index);
        }
    }

    /// Milliseconds each stage of the last recorded frame's cone passes took
    /// on the GPU, by [`CONE_STAGE_NAMES`]. Waits for that frame. Empty when
    /// cone mode has not run or the device has no timestamps.
    pub(crate) fn cone_pass_ms(&mut self) -> Vec<(&'static str, f64)> {
        let Some(flight) = self.cone.time_flight else {
            return Vec::new();
        };
        if self.cone.time_pool.is_null() {
            return Vec::new();
        }
        self.idle_device();
        self.read_cone_times(flight, self.cone.ready)
    }

    // Called only after this slot's normal fence. No WAIT_BIT or device drain.
    fn collect_cone_profile(&mut self, slot: usize) {
        use std::fmt::Write;
        let Some(ready) = self.cone.profile_ready[slot].take() else { return };
        let times = self.read_cone_times(slot, ready);
        if times.is_empty() {
            return;
        }
        if let Some(log) = &mut self.profile {
            let _ = write!(log, "CONE_MS collected_at={} slot={slot}", self.presented);
            for (name, ms) in times {
                let _ = write!(log, " {name}={ms:.4}");
            }
            log.push('\n');
        }
    }

    fn read_cone_times(&self, flight: usize, ready: bool) -> Vec<(&'static str, f64)> {
        let mut raw = [0u64; CONE_STAGES + 1];
        let (names, stamps): (&[&str], u32) = if ready {
            (&CONE_STAGE_NAMES, RELIGHT_START)
        } else {
            (&["startup_direct"], 2)
        };
        let got = unsafe {
            (self.fns.get_query_results)(
                self.device,
                self.cone.time_pool,
                u32::try_from(flight).unwrap_or(0) * CONE_STAMPS,
                stamps,
                std::mem::size_of_val(&raw),
                raw.as_mut_ptr().cast::<c_void>(),
                8,
                0x1,
            )
        };
        if got != 0 {
            return Vec::new();
        }
        let resume = if ready && self.cone_flights[flight].recorded {
            let Some([at]) = self.landscape_times(flight, CONE_RESUME) else { return Vec::new() };
            at
        } else {
            raw[2]
        };
        names
            .iter()
            .enumerate()
            .map(|(k, name)| {
                // A stage is well under the 4 s of ticks a u32 holds.
                let start = if k == 2 { resume } else { raw[k] };
                let ticks = u32::try_from(tick_delta(start, raw[k + 1], self.timestamp_bits)).unwrap_or(u32::MAX);
                (*name, f64::from(ticks) * f64::from(self.timestamp_period) * 1.0e-6)
            })
            .collect()
    }

    fn mark_cone_profile(&mut self, ready: bool) {
        if self.profile.is_some() && !self.cone.time_pool.is_null() {
            self.cone.profile_ready[self.flight] = Some(ready);
        }
    }
}
