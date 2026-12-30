use super::{Gpu, Memory};
use std::ffi::c_void;
use std::time::{SystemTime, UNIX_EPOCH};

impl Gpu {
    pub(super) fn heap_usage(&self) -> Option<(u64, u64)> {
        let query = self.memory_budget_query?;
        #[repr(C)]
        struct BudgetProps {
            s_type: i32,
            pad: u32,
            next: *const c_void,
            heap_budget: [u64; 16],
            heap_usage: [u64; 16],
        }
        let mut budget = BudgetProps {
            s_type: 1000237000,
            pad: 0,
            next: std::ptr::null(),
            heap_budget: [0; 16],
            heap_usage: [0; 16],
        };
        let mut raw = vec![0u8; 16 + 520];
        raw[..4].copy_from_slice(&1_000_059_006i32.to_ne_bytes());
        let next = &mut budget as *mut BudgetProps as usize;
        raw[8..16].copy_from_slice(&next.to_ne_bytes());
        unsafe { query(self.physical, raw.as_mut_ptr()) };
        let heap_count =
            u32::from_ne_bytes(raw[16 + 260..16 + 264].try_into().unwrap_or([0; 4])).min(16);
        let mut heap_budget = 0u64;
        let mut heap_usage = 0u64;
        for index in 0..heap_count {
            let base = 16 + 264 + index as usize * 16;
            if raw.len() < base + 12 {
                break;
            }
            let flags = u32::from_ne_bytes(raw[base + 8..base + 12].try_into().unwrap_or([0; 4]));
            if flags & 1 == 0 {
                continue;
            }
            let slot = index as usize;
            heap_budget = heap_budget.saturating_add(budget.heap_budget[slot]);
            heap_usage = heap_usage.saturating_add(budget.heap_usage[slot]);
        }
        Some((heap_budget, heap_usage))
    }

    pub(super) fn log_memory(&self, event: &str) {
        let unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let heaps = match self.heap_usage() {
            Some((budget, usage)) => format!(
                "budget_bytes={budget} usage_bytes={usage} headroom_bytes={}",
                budget.saturating_sub(usage)
            ),
            None => "budget_bytes=unknown usage_bytes=unknown headroom_bytes=unknown".into(),
        };
        let live = if self.presentation.is_some() {
            super::traffic::live_memory(&self.memory_props.types)
        } else {
            format!("offscreen_device_bytes={}", self.device_bytes.get())
        };
        // The window thread reports teardown on stdout while the GPU
        // thread logs to stderr. Emit one complete line when both share a file.
        let record = format!(
            "gpu_memory event={event} frame={} unix_ms={unix_ms} capacity_bytes={} {heaps} {live}\n",
            self.presented, self.memory_props.device_local_bytes
        );
        eprint!("{record}");
    }

    #[track_caller]
    pub(super) fn log_failure(
        &self,
        bytes: u64,
        kind: Memory,
        resource: &str,
        index: Option<u32>,
        result: &str,
    ) {
        let location = std::panic::Location::caller();
        let memory_type = index.map_or_else(|| "none".into(), |i| i.to_string());
        let flags = index.map_or(0, |i| self.memory_props.types[i as usize]);
        let line = format!("gpu_allocation_failed frame={} result={result} requested_bytes={bytes} resource={resource} memory={kind:?} type={memory_type} flags={flags:#x} site={location}", self.presented);
        eprintln!("{line}");
        self.allocation_failure.set(Some(line));
        self.log_memory("failure");
        if self.presentation.is_some() {
            super::traffic::log_largest_allocations(self.presented);
        }
    }
}
