//! Device-local history. No readback, GPU waits or per-draw formatting on the hot path.
use super::{Buffer, CONE_STAGE_NAMES, Camera, FrameStamp, Gpu, Handle, Pfn};
use std::{collections::VecDeque, ffi::c_void, time::Instant};

const HISTORY: usize = 32;
const EVENTS: usize = 64;
const NV: &[u8] = b"VK_NV_device_diagnostic_checkpoints";

pub(super) fn enable(
    extensions: &mut Vec<*const std::ffi::c_char>,
    listed: &[u8],
    count: u32,
) -> bool {
    if !super::extension_listed(listed, count, NV) {
        return false;
    }
    extensions.push(c"VK_NV_device_diagnostic_checkpoints".as_ptr());
    true
}

type Set = unsafe extern "system" fn(Handle, *const c_void);
type Get = unsafe extern "system" fn(Handle, *mut u32, *mut Data);

#[repr(C)]
#[derive(Clone, Copy)]
struct Data {
    kind: i32,
    next: *mut c_void,
    stage: u32,
    token: *mut c_void,
}
struct Nv {
    set: Set,
    get: Get,
}

// Markers denote command stream positions, not proof that a pass completed.
// Keep the sequence in the opaque value. The driver never owns a Rust pointer.
const FRAME: usize = 1;
const CONE: usize = 32;
const EXTRA: usize = 64;
const EXTRA_NAMES: &[&str] = &[
    "shape_copy_begin",
    "shape_copy_end",
    "textures_begin",
    "textures_end",
    "world_begin",
    "world_end",
    "field_upload",
    "particles",
    "skin",
    "plants",
    "raster",
    "froxel",
    "lighting",
    "audio_begin",
    "audio_end",
    "startup_direct",
    "lamp_maps",
    "cache_copy",
    "scene_upload",
];

fn label(code: usize) -> &'static str {
    match code {
        FRAME..=10 => [
            "begin",
            "after_setup",
            "after_gbuffer",
            "after_lighting",
            "after_reflections",
            "after_glass",
            "after_early_overlay",
            "after_aa",
            "after_overlay",
            "after_copy",
        ][code - FRAME],
        CONE => "cone_begin",
        33..=63 => CONE_STAGE_NAMES
            .get(code - CONE - 1)
            .copied()
            .unwrap_or("unknown_cone"),
        EXTRA.. => EXTRA_NAMES.get(code - EXTRA).copied().unwrap_or("unknown"),
        _ => "none",
    }
}

#[derive(Clone, Default)]
struct Frame {
    seq: usize,
    presented: u64,
    ms: u128,
    eye: [f32; 3],
    yaw: f32,
    pitch: f32,
    slot: usize,
    live: [bool; 2],
    submitted: bool,
    draws: usize,
    lamps: usize,
    shape_bytes: u64,
    upload_start: u64,
    retired_pages: [usize; 2],
    texture_bytes: u64,
    texture_busy: bool,
    cone_key: u64,
    ground_key: u64,
    clip: [f32; 3],
    field_ready: bool,
    building: bool,
    pending: usize,
    next_buffers: usize,
    scale: u32,
    probe_px: u32,
    work_bytes: u64,
    field_buffer: usize,
    mesh_upload: usize,
    mesh_field: usize,
    sweep: Option<(super::Sweep, u32)>,
    cone_retired: [usize; 2],
    fence: usize,
    shadow_tiles: u32,
}

impl std::fmt::Display for Frame {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            out,
            "seq={} presented={} elapsed_ms={} eye={:?} yaw={} pitch={} slot={} fence={:#x} live_before={:?} submitted={} draws={} lamps={}",
            self.seq,
            self.presented,
            self.ms,
            self.eye,
            self.yaw,
            self.pitch,
            self.slot,
            self.fence,
            self.live,
            self.submitted,
            self.draws,
            self.lamps
        )?;
        write!(
            out,
            " shape_upload_bytes={} retired_pages={:?} texture_bytes={} texture_busy={} mesh_field={:#x} mesh_upload_bytes={}",
            self.shape_bytes,
            self.retired_pages,
            self.texture_bytes,
            self.texture_busy,
            self.mesh_field,
            self.mesh_upload
        )?;
        write!(
            out,
            " cone_key={:#x} ground_key={:#x} clip={:?} ready={} building={} pending={} next_buffers={} scale={} probe_px={} shadow_tiles={} work_bytes={} field_buffer={:#x} sweep={:?} cone_retired={:?}",
            self.cone_key,
            self.ground_key,
            self.clip,
            self.field_ready,
            self.building,
            self.pending,
            self.next_buffers,
            self.scale,
            self.probe_px,
            self.shadow_tiles,
            self.work_bytes,
            self.field_buffer,
            self.sweep,
            self.cone_retired
        )
    }
}

pub(super) struct Diagnostics {
    start: Instant,
    nv: Option<Nv>,
    lost: std::cell::Cell<bool>,
    frames: VecDeque<Frame>,
    pages: VecDeque<(usize, &'static str, usize, usize, u64)>,
    seq: usize,
}

impl Diagnostics {
    pub(super) fn new(enabled: bool, load: impl Fn(&[u8]) -> Pfn, props: &[u8]) -> Self {
        let nv = if enabled {
            let set = load(b"vkCmdSetCheckpointNV\0");
            let get = load(b"vkGetQueueCheckpointDataNV\0");
            if set.is_null() || get.is_null() {
                None
            } else {
                // SAFETY: both device entry points are loaded with their Vulkan ABI.
                Some(unsafe {
                    Nv {
                        set: super::transmute::<Set>(set),
                        get: super::transmute::<Get>(get),
                    }
                })
            }
        } else {
            None
        };
        let word = |i| u32::from_ne_bytes(props[i..i + 4].try_into().unwrap());
        let name = props[20..276].split(|b| *b == 0).next().unwrap_or_default();
        eprintln!(
            "gpu_diagnostics device={:?} driver={:#x} vendor={:#x} nv_checkpoints={} history={HISTORY}",
            String::from_utf8_lossy(name),
            word(4),
            word(8),
            nv.is_some()
        );
        Self {
            start: Instant::now(),
            nv,
            lost: std::cell::Cell::new(false),
            frames: VecDeque::with_capacity(HISTORY),
            pages: VecDeque::with_capacity(EVENTS),
            seq: 0,
        }
    }

    pub(super) fn page(&mut self, action: &'static str, page: usize, buffer: &Buffer) {
        if self.pages.len() == EVENTS {
            self.pages.pop_front();
        }
        self.pages
            .push_back((self.seq, action, page, buffer.buffer as usize, buffer.size));
    }

    pub(super) fn mesh_upload(&mut self, bytes: usize) {
        if let Some(f) = self.frames.back_mut() {
            f.mesh_upload = bytes;
        }
    }

    fn mark(&self, cmd: Handle, code: usize) {
        if let Some(nv) = &self.nv {
            let token = (self.seq << 8) | code;
            unsafe { (nv.set)(cmd, std::ptr::without_provenance(token)) };
        }
    }

    pub(super) fn pass(&self, cmd: Handle, name: &'static str) {
        if self.nv.is_some() {
            if let Some(index) = EXTRA_NAMES.iter().position(|n| *n == name) {
                self.mark(cmd, EXTRA + index);
            }
        }
    }

    pub(super) fn frame(&self, cmd: Handle, stamp: FrameStamp) {
        self.mark(cmd, FRAME + stamp as usize);
    }
    pub(super) fn cone(&self, cmd: Handle, index: u32) {
        self.mark(cmd, CONE + index as usize);
    }

    // Only legal after VK_ERROR_DEVICE_LOST. A device can report several
    // stages per queue, including different top and bottom markers.
    fn lost_queue(&self, queue: Handle, name: &str) {
        self.read_lost_queue(queue, name, |line| eprintln!("{line}"));
    }

    fn read_lost_queue(
        &self,
        queue: Handle,
        name: &str,
        mut write: impl FnMut(std::fmt::Arguments<'_>),
    ) {
        let Some(nv) = &self.nv else {
            return;
        };
        let mut count = 0;
        unsafe { (nv.get)(queue, &mut count, std::ptr::null_mut()) };
        write(format_args!("gpu_checkpoints queue={name} count={count}"));
        if count == 0 {
            return;
        }
        let mut data = vec![
            Data {
                kind: 1_000_206_000,
                next: std::ptr::null_mut(),
                stage: 0,
                token: std::ptr::null_mut()
            };
            count as usize
        ];
        unsafe { (nv.get)(queue, &mut count, data.as_mut_ptr()) };
        for item in data.iter().take(count as usize) {
            let token = item.token as usize;
            write(format_args!(
                "gpu_checkpoint queue={name} stage={:#x} seq={} marker={} code={}",
                item.stage,
                token >> 8,
                label(token & 255),
                token & 255
            ));
        }
    }
}

impl Gpu {
    pub(super) fn begin_history(&mut self, camera: &Camera, lamps: usize) {
        let d = &mut self.diagnostics;
        d.seq = d.seq.wrapping_add(1);
        if d.frames.len() == HISTORY {
            d.frames.pop_front();
        }
        d.frames.push_back(Frame {
            seq: d.seq,
            presented: self.presented,
            ms: d.start.elapsed().as_millis(),
            eye: [camera.position.x, camera.position.y, camera.position.z],
            yaw: camera.yaw,
            pitch: camera.pitch,
            slot: self.flight,
            fence: self.fences[self.flight] as usize,
            live: self.flight_live,
            lamps,
            upload_start: self.shape_upload_bytes,
            ..Frame::default()
        });
    }

    pub(super) fn history_submitted(&mut self) {
        let Some(mut f) = self.diagnostics.frames.pop_back() else {
            return;
        };
        f.submitted = true;
        self.capture_state(&mut f);
        if f.seq.is_multiple_of(120) {
            eprintln!("gpu_progress {f}");
        }
        self.diagnostics.frames.push_back(f);
    }

    fn capture_state(&self, f: &mut Frame) {
        f.mesh_field = self.mesh_field.buffer as usize;
        f.sweep = self.cone.budget.work[f.slot];
        f.cone_retired = self.cone.retired.each_ref().map(Vec::len);
        f.shadow_tiles = self.lighting.settings.cone.lamp_map_tiles;
        f.draws = self.draws.len();
        f.shape_bytes = self.shape_upload_bytes.saturating_sub(f.upload_start);
        f.retired_pages = self.retired_shapes.each_ref().map(Vec::len);
        f.texture_bytes = self.transfer_bytes;
        f.texture_busy = self.transfer_busy;
        f.cone_key = self.cone.key;
        f.ground_key = self.cone.ground_key;
        f.clip = self.cone.clip_eye;
        f.field_ready = self.cone.ready;
        f.building = self.cone.building.is_some();
        f.pending = self.cone.pending.len();
        f.next_buffers = self.cone.next.len();
        f.scale = self.cone.work_shape.2.scale;
        f.probe_px = self.cone_trace_spacing(self.cone.work_shape.2, self.cone.work_shape.3);
        f.work_bytes = self.cone.work.size;
        f.field_buffer = self.cone.table.buffer as usize;
    }

    // Use only raw driver results. A disconnected presentation worker
    // also produces -4, but that does not authorize a Vulkan checkpoint read.
    pub(super) fn note_device_loss(&self, result: super::VkResult, what: &str) {
        const DEVICE_LOST: super::VkResult = -4;
        let d = &self.diagnostics;
        if result != DEVICE_LOST || d.lost.replace(true) {
            return;
        }
        eprintln!(
            "gpu_device_lost seq={} operation={what:?} elapsed_ms={} live={:?} fences={:?} transfer_fence={:p} nv_checkpoints={}",
            d.seq,
            d.start.elapsed().as_millis(),
            self.flight_live,
            self.fences,
            self.transfer_fence,
            d.nv.is_some()
        );
        self.dump_history(what);
        d.lost_queue(self.queue, "graphics");
        if self.compute_queue != self.queue {
            d.lost_queue(self.compute_queue, "compute");
        }
    }

    pub(super) fn check_gpu(&self, result: super::VkResult, what: &str) -> Result<(), String> {
        self.note_device_loss(result, what);
        super::check(result, what)
    }

    pub(super) fn end_history(&mut self, error: Option<&str>) {
        if self.diagnostics.lost.get() {
            return;
        }
        if error.is_none()
            && !(self.diagnostics.seq == HISTORY
                && self.gpu_times.as_ref().is_some_and(|times| times.print))
        {
            return;
        }
        self.dump_history(error.unwrap_or("requested"));
    }

    pub(super) fn log_bindings(&self) {
        eprintln!(
            "gpu_bindings seq={} raster_sets={:?} scene={:p} mesh_field={:p} instances={:?} bones={:?} cone_work={:p}",
            self.diagnostics.seq,
            self.raster_sets,
            self.frame_scene[0].buffer,
            self.mesh_field.buffer,
            self.instance_bufs.each_ref().map(|b| b.buffer),
            self.bone_bufs.each_ref().map(|b| b.buffer),
            self.cone.work.buffer
        );
    }

    fn dump_history(&self, reason: &str) {
        self.log_bindings();
        let d = &self.diagnostics;
        eprintln!(
            "gpu_report seq={} elapsed_ms={} reason={:?} extent={}x{} live={:?} flight={} shape_copy={} transfer_wait={} nv_checkpoints={}",
            d.seq,
            d.start.elapsed().as_millis(),
            reason,
            self.extent_w,
            self.extent_h,
            self.flight_live,
            self.flight,
            self.shape_copy.is_some() || self.shape_updates_pending(),
            self.transfer_wait,
            d.nv.is_some()
        );
        for frame in &d.frames {
            if !frame.submitted && frame.seq == d.seq {
                let mut current = frame.clone();
                self.capture_state(&mut current);
                eprintln!("gpu_history {current}");
            } else {
                eprintln!("gpu_history {frame}");
            }
        }
        for (seq, action, page, handle, bytes) in &d.pages {
            let page = if *page == usize::MAX {
                String::from("retired")
            } else {
                page.to_string()
            };
            eprintln!(
                "gpu_page seq={seq} action={action} page={page} buffer={handle:#x} bytes={bytes}"
            );
        }
        if !d.lost.get() {
            self.log_memory("report");
        }
        if self.presentation.is_some() {
            super::traffic::log_largest_allocations(self.presented);
        }
    }
}

impl Gpu {
    pub(super) fn note_slow_wait(&self, fence: Handle, what: &str) {
        let d = &self.diagnostics;
        let slot = self.fences.iter().position(|f| *f == fence);
        eprintln!(
            "gpu_wait seq={} elapsed_ms={} operation={what:?} fence={fence:p} slot={slot:?} live={:?} threshold_ns={}",
            d.seq,
            d.start.elapsed().as_millis(),
            self.flight_live,
            super::FENCE_BUDGET_NS
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Stand in for the extension. Vulkan forbids querying a healthy queue.
    unsafe extern "system" fn mark(cmd: Handle, token: *const c_void) {
        unsafe { *cmd.cast::<usize>() = token as usize };
    }

    unsafe extern "system" fn read(queue: Handle, count: *mut u32, data: *mut Data) {
        unsafe {
            if data.is_null() {
                *count = 2;
            } else {
                for index in 0..2 {
                    let entry = &mut *data.add(index);
                    if entry.kind == 1_000_206_000 && entry.next.is_null() {
                        entry.stage = [1, 0x2000][index];
                        entry.token =
                            std::ptr::without_provenance_mut(*queue.cast::<usize>().add(index));
                    }
                }
            }
        }
    }

    #[test]
    fn a_lost_queue_reports_different_frames_at_the_top_and_bottom() {
        let mut d = Diagnostics::new(false, |_| std::ptr::null(), &[0; 276]);
        d.nv = Some(Nv {
            set: mark,
            get: read,
        });
        let mut markers = [0usize; 2];
        d.seq = 41621;
        d.cone(std::ptr::from_mut(&mut markers[1]).cast(), 15);
        d.seq += 1;
        d.pass(
            std::ptr::from_mut(&mut markers[0]).cast(),
            "shape_copy_begin",
        );
        let mut log = String::new();
        d.read_lost_queue(markers.as_mut_ptr().cast(), "graphics", |line| {
            use std::fmt::Write;
            writeln!(log, "{line}").unwrap();
        });
        assert!(
            log.contains("queue=graphics stage=0x1 seq=41622 marker=shape_copy_begin"),
            "{log}"
        );
        assert!(
            log.contains("queue=graphics stage=0x2000 seq=41621 marker=shade"),
            "{log}"
        );
    }
}
