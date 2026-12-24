#![expect(
    clippy::as_conversions,
    reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
)]
#![expect(
    clippy::assigning_clones,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::bool_to_int_with_if,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::borrow_as_ptr,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_lossless,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_possible_wrap,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_precision_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_ptr_alignment,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_sign_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::chunks_exact_to_as_chunks,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::doc_markdown,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![cfg_attr(
    test,
    expect(clippy::expect_used, reason = "a test aborts when a fixture fails")
)]
#![cfg_attr(
    test,
    expect(
        clippy::field_reassign_with_default,
        reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
    )
)]
#![expect(
    clippy::float_cmp,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::fn_params_excessive_bools,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::if_not_else,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::items_after_statements,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::manual_assert,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::manual_c_str_literals,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::manual_midpoint,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::many_single_char_names,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::missing_errors_doc,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::must_use_candidate,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::needless_range_loop,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::panic,
    reason = "TODO(lint-2026-10-14): pre-existing. docs/LINT_RULES.md"
)]
#![expect(
    clippy::precedence,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::ptr_as_ptr,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::redundant_locals,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::similar_names,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::struct_excessive_bools,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::struct_field_names,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::too_many_arguments,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::too_many_lines,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::undocumented_unsafe_blocks,
    reason = "TODO(lint-2026-10-14): Vulkan or OS FFI; add a SAFETY comment. docs/LINT_RULES.md"
)]
#![expect(
    clippy::unnecessary_wraps,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::unreadable_literal,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::unwrap_used,
    reason = "TODO(lint-2026-10-14): pre-existing. docs/LINT_RULES.md"
)]
#![expect(
    clippy::useless_vec,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]

//! Vulkan loader and one forward pass. Entry points come from the platform loader.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::os::raw::c_char;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use genos_scene::{view_proj, Camera, LightingPreset};

use crate::aa::Antialias;
use crate::budget::FrameMemory;
use crate::pack::{self, GpuVertex, Pack};
use crate::world::World;

#[allow(
    dead_code,
    reason = "build.rs still emits legacy plant SPIR-V constants until final shader cleanup"
)]
mod compiled_shaders {
    include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
}
use compiled_shaders::*;

mod atlas;
mod preview_materials;
mod exposure;
mod compute_batch;
mod fog;
mod media_check;
mod nanite_caps;
mod nanite_pass;
pub use nanite_pass::{
    NaniteClusterVertex, NaniteFullFrameInput, NaniteFullFrameReport, NaniteGpuFrameInput,
    NaniteGpuFrameReport,
};
mod opening;
mod particle_pass;
mod profile;
mod pass_sync;
mod plant_hiz;
mod pipeline_cache;
mod present;
mod presenter;
mod shapes;
mod upscale;
mod skinning;
mod skin_cache;
mod skin_draws;
pub use skin_draws::SkinDrawStats;
mod stage;
mod field_upload;
mod stream_probe;
mod view_quality;
mod memory_log;
mod diagnostics;
mod traffic;

pub use stream_probe::{StreamPartProbe, StreamProbe, StreamTextureProbe};
pub use traffic::VkTraffic;

#[path = "debug_view.rs"]
mod debug_view;
pub use crate::unfilled::{UnfilledControl, UnfilledStats};
pub use debug_view::{DebugView, LampReport, ViewMode};

/// Vulkan 1.0 (`VK_API_VERSION_1_0`). Every shader module has to be SPIR-V 1.0.
/// The plain a-trous kernel is the one built by glslang; its target env stays
/// `vulkan1.0` so it does not come out as SPIR-V 1.6.
const API_VERSION: u32 = 1 << 22;
const VK_SUCCESS: i32 = 0;
const VK_NOT_READY: i32 = 1;
const VK_TIMEOUT: i32 = 2;
/// `VK_ERROR_OUT_OF_DEVICE_MEMORY`.
const VK_ERROR_OUT_OF_DEVICE_MEMORY: i32 = -2;
const FRAME_BUDGET_MS: f32 = 16.0;
/// The streamer's frame time before any draw has been timed.
const STREAM_FIRST_FRAME_MS: f32 = 8.0;
/// A fence wait on the frame thread before the seat pump takes over.
const FENCE_BUDGET_NS: u64 = 50_000_000;
/// A mapped copy above this runs while the seat pump answers pings.
const COPY_BUDGET: usize = 1_048_576;

thread_local! {
    static ENTER: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
    static LEAVE: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
}

struct SeatLeave;

impl Drop for SeatLeave {
    fn drop(&mut self) {
        if let Some(leave) = LEAVE.with(std::cell::Cell::get) {
            leave();
        }
    }
}

/// Run `body` while the installed seat pump answers compositor pings.
fn block<T>(body: impl FnOnce() -> T) -> T {
    let Some(enter) = ENTER.with(std::cell::Cell::get) else {
        return body();
    };
    enter();
    let _leave = SeatLeave;
    body()
}

/// Copy `len` bytes into a mapped GPU allocation. A large copy yields the seat.
fn copy_to_mapped(dst: *mut u8, src: *const u8, len: usize) {
    if dst.is_null() || len == 0 {
        return;
    }
    if len > COPY_BUDGET {
        block(|| unsafe { std::ptr::copy_nonoverlapping(src, dst, len) });
    } else {
        unsafe { std::ptr::copy_nonoverlapping(src, dst, len) };
    }
}
const SUBOPTIMAL: i32 = 1000001003;
const OUT_OF_DATE: i32 = -1000001004;
type VkResult = i32;
type Handle = *mut c_void;
type Pfn = *const c_void;

/// Live streamer counters. `budget` is the texture target for this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialStats {
    pub committed: u64,
    pub budget: u64,
    pub refused: u32,
    pub evictions: u32,
    pub thrash: u32,
    pub holes: u32,
    pub rate: u64,
    pub stream_ms: f32,
}

impl MaterialStats {
    /// One line for the stress log and the finish line.
    #[must_use]
    pub fn line(self) -> String {
        format!(
            "materials committed={} budget={} refused={} evictions={} thrash={} holes={} rate={} stream_ms={:.3}",
            self.committed,
            self.budget,
            self.refused,
            self.evictions,
            self.thrash,
            self.holes,
            self.rate,
            self.stream_ms,
        )
    }
}

struct SceneExposure {
    scale: f32,
    ev100: f64,
    look: Option<crate::hdr_output::HdrLook>,
}

pub struct Renderer {
    scene_exposure: Option<SceneExposure>,
    returning_from_preview: bool,
    gpu: Gpu,
    water_worker: crate::water_worker::WaterWorker,
    /// The world identity drawn last (0 before the first draw).
    world_identity: u64,
    width: u32,
    height: u32,
    wire_on: bool,
    memory: FrameMemory,
    shapes: crate::pool::MeshPool,
    plant_stats: crate::foliage::PlantCullStats,
    shape_keys: Vec<Option<u64>>,
    warmup: shapes::Warmup,
    /// Last overlay list. The same list reuses its vertices.
    overlay_rects: Vec<ScreenRect>,
    /// Lines drawn with the overlay rectangles, in the same draw.
    overlay_lines: Vec<ScreenLine>,
    /// Alpha-blended SDF rounded quads and textured RGBA sprites drawn over the overlay.
    overlay_quads: Vec<ScreenQuad>,
    overlay_verts: Vec<crate::pack::GpuVertex>,
    /// Every frame copies its picture into host memory, for `read_earlier_frame`.
    keep_pictures: bool,
    kept_picture: Option<usize>,
    earlier_picture: Option<usize>,
    /// Debug view and lighting overrides ([`debug_view`]).
    debug: debug_view::DebugState,
    /// One wait inside `poll_idle`, planted by the quit harness.
    ///
    /// Real fences signal immediately on lavapipe. This wait is the slow fence
    /// the harness uses so a blocked drain still fails the 100 ms budget.
    slow_fence: Option<Duration>,
    /// The optic the eye looks through this frame (`scope.rs`); none draws no lens.
    scope: Option<crate::scope::ScopeView>,
    monitor: Option<crate::monitor::MonitorView>,
    native_scope: bool,
    /// The lens history's jitter and camera (`scope::LensHistory`).
    lens_history: crate::scope::LensHistory,
    /// Each draw's own demand on its streamed atlas, last frame ([`Self::stream_probe`]).
    stream_parts: Vec<crate::material_stream::PartDemand>,
    /// Cached World -> Nanite compiler for rigid opaque scene geometry.
    nanite_world: crate::nanite_world::NaniteWorldCompiler,
}

mod startup;

impl Renderer {
    fn from_gpu(gpu: Gpu) -> Self {
        let width = gpu.extent_w;
        let height = gpu.extent_h;
        let unfilled = gpu.unfilled;
        Self {
            gpu,
            width,
            height,
            wire_on: false,
            world_identity: 0,
            scene_exposure: None,
            returning_from_preview: false,
            water_worker: crate::water_worker::WaterWorker::default(),
            memory: FrameMemory::default(),
            shapes: crate::pool::MeshPool::default(),
            plant_stats: crate::foliage::PlantCullStats::default(),
            shape_keys: Vec::new(),
            warmup: shapes::Warmup::default(),
            overlay_rects: Vec::new(),
            overlay_lines: Vec::new(),
            overlay_quads: Vec::new(),
            overlay_verts: Vec::new(),
            keep_pictures: false,
            kept_picture: None,
            earlier_picture: None,
            debug: debug_view::DebugState {
                unfilled,
                ..debug_view::DebugState::default()
            },
            slow_fence: None,
            scope: None,
            monitor: None,
            native_scope: false,
            lens_history: crate::scope::LensHistory::default(),
            stream_parts: Vec::new(),
            nanite_world: crate::nanite_world::NaniteWorldCompiler::default(),
        }
    }

    /// Answer compositor pings on a side thread during device waits and pipeline compiles.
    ///
    /// `enter` and `leave` are `genos_window::seat_enter` and `genos_window::seat_leave`.
    /// The window must already have installed its seat. Clear them before the window is dropped.
    pub fn set_blocker(enter: fn(), leave: fn()) {
        ENTER.with(|cell| cell.set(Some(enter)));
        LEAVE.with(|cell| cell.set(Some(leave)));
    }

    /// The next device wait runs on this thread only.
    pub fn clear_blocker() {
        ENTER.with(|cell| cell.set(None));
        LEAVE.with(|cell| cell.set(None));
    }

    /// Lines drawn over the picture with the next overlay rectangles, in the same
    /// draw. They stay until replaced.
    pub fn set_overlay_lines(&mut self, lines: &[ScreenLine]) {
        if self.overlay_lines.as_slice() != lines {
            self.overlay_lines.clear();
            self.overlay_lines.extend_from_slice(lines);
            // Rebuild the vertices on the next draw.
            self.overlay_rects.clear();
            self.overlay_rects.push(ScreenRect {
                x: f32::NAN,
                y: 0.0,
                w: 0.0,
                h: 0.0,
                color: [0.0; 3],
            });
        }
    }

    /// Alpha-blended SDF rounded rectangles, radial glows, and textured RGBA
    /// sprites drawn in the same overlay pass. They stay until replaced.
    pub fn set_overlay_quads(&mut self, quads: &[ScreenQuad]) {
        if self.overlay_quads.as_slice() != quads {
            self.overlay_quads.clear();
            self.overlay_quads.extend_from_slice(quads);
            self.overlay_rects.clear();
            self.overlay_rects.push(ScreenRect {
                x: f32::NAN,
                y: 0.0,
                w: 0.0,
                h: 0.0,
                color: [0.0; 3],
            });
        }
    }

    /// Upload an RGBA8888 sprite atlas for textured [`ScreenQuad`] overlays.
    /// Uploads only when `atlas.key` changes.
    pub fn set_overlay_atlas(&mut self, atlas: Option<&OverlayAtlas>) -> Result<(), String> {
        let Some(atlas) = atlas else {
            return Ok(());
        };
        if atlas.key == self.gpu.overlay_atlas_key
            || atlas.width == 0
            || atlas.height == 0
        {
            return Ok(());
        }
        let expected = atlas.width as usize * atlas.height as usize * 4;
        if atlas.rgba.len() != expected {
            return Err("overlay atlas RGBA size mismatch".into());
        }
        let total = 16 + expected;
        let mut bytes = Vec::with_capacity(total);
        bytes.extend_from_slice(&atlas.width.to_le_bytes());
        bytes.extend_from_slice(&atlas.height.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&atlas.rgba);
        self.gpu.upload_overlay_atlas(&bytes)?;
        self.gpu.overlay_atlas_key = atlas.key;
        Ok(())
    }

    /// True when the last submit left its fence unsignaled. The caller can continue.
    pub fn submit_was_pending(&self) -> bool {
        self.gpu.submit_pending
    }

    /// Pixels retained before the latest draw attempt, including a failed acquire.
    ///
    /// Needs `set_keep_pictures(true)` before both draws. A flight whose fence was
    /// reset and not submitted is not waited.
    pub fn read_earlier_frame(&mut self) -> Result<Vec<u8>, String> {
        let slot = self.earlier_picture.take().ok_or("no earlier picture retained")?;
        self.gpu.read_host(slot)
    }

    /// Swapchain size the device allocated. A requested size can differ when the compositor clamps it.
    pub fn picture_extent(&self) -> (u32, u32) {
        (self.gpu.extent_w, self.gpu.extent_h)
    }

    /// Rebuild the post chain for `hdr`. GI targets follow Fallback so the check does not also build the High cache.
    ///
    /// Fallback's lighting preset does not force SDR for this call. Encode follows `hdr.output`,
    /// except Fallback and Low settings, which stay SDR.
    pub fn layout_post(&mut self, hdr: genos_scene::HdrSettings) -> Result<(), String> {
        self.layout_post_for(
            hdr,
            genos_scene::LightingPreset::High,
            crate::hdr_output::DeckPanel::Desktop,
            false,
        )
    }

    /// Rebuild the post chain the way `post_locks_sdr` classifies `preset` on `panel`.
    ///
    /// GI targets still follow Fallback. `hdr10_listed` is the Deck OLED exception.
    pub fn layout_post_for(
        &mut self,
        hdr: genos_scene::HdrSettings,
        preset: genos_scene::LightingPreset,
        panel: crate::hdr_output::DeckPanel,
        hdr10_listed: bool,
    ) -> Result<(), String> {
        self.gpu.lighting.settings =
            genos_scene::LightingSettings::preset(genos_scene::LightingPreset::Fallback);
        self.gpu.lighting.hdr = hdr;
        self.gpu.lighting.budget_hdr = true;
        self.gpu.lighting.budget_preset = preset;
        self.gpu.lighting.budget_panel = panel;
        self.gpu.lighting.budget_hdr10_listed = hdr10_listed;
        let result = self.gpu.make_lighting_targets();
        self.gpu.lighting.budget_hdr = false;
        self.gpu.lighting.budget_preset = genos_scene::LightingPreset::High;
        self.gpu.lighting.budget_panel = crate::hdr_output::DeckPanel::Desktop;
        self.gpu.lighting.budget_hdr10_listed = false;
        result
    }

    /// Ask the next frames to write the display-pass bloom tent and lattice samples.
    pub fn set_bloom_probe(&mut self, on: bool) {
        self.gpu.lighting.bloom_probe = on;
    }

    /// Bloom tent from the last display pass, before the intensity scale.
    pub fn read_bloom_probe(&self) -> Result<Vec<f32>, String> {
        self.gpu.read_bloom_probe()
    }

    /// `agx_eval` at 64 lattice inputs, from the last display pass.
    pub fn read_agx_probe(&self) -> Result<Vec<f32>, String> {
        self.gpu.read_agx_probe()
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        if !extent_needed(self.gpu.native[0], self.gpu.native[1], width, height) {
            return Ok(());
        }
        self.gpu.recreate(width, height)?;
        self.width = self.gpu.extent_w;
        self.height = self.gpu.extent_h;
        Ok(())
    }

    /// Noise-gate shade for later draws. [`LampShadeGate::Product`] is the preset.
    ///
    /// Not a saved setting. The exact sum, the random path, and the uniform
    /// fault injection exist so s7 can grade the picker.
    pub fn set_lamp_shade_gate(&mut self, gate: LampShadeGate) {
        self.gpu.lighting.shade_gate = gate;
    }

    /// Replace the draw's lighting settings until [`Renderer::clear_lighting_override`].
    ///
    /// A game that already owns the [`genos_scene::Scene`] writes `scene.lighting`
    /// instead. The next draw applies either value, then the launch locks:
    /// `--preset`, `--bounces`, and `--ambient` win, and a `GENOS_LIGHTING_*`
    /// mirror applies only when its argument was omitted.
    pub fn set_lighting_settings(&mut self, settings: genos_scene::LightingSettings) {
        self.gpu.lighting.override_settings = Some(settings);
    }

    /// The scene's lighting settings win again.
    pub fn clear_lighting_override(&mut self) {
        self.gpu.lighting.override_settings = None;
    }

    /// Settings the last draw used, after the scene, the override, and the environment.
    pub fn lighting_settings(&self) -> genos_scene::LightingSettings {
        self.gpu.lighting.settings.clone()
    }

    /// EV100 the last exposure scale was built from. Zero while legacy bytes hold the scale at 1.
    pub fn hdr_ev100(&self) -> f64 {
        self.gpu.lighting.last_ev100
    }

    /// Last eight exposure scales, oldest first.
    pub fn hdr_scales(&self) -> Vec<f64> {
        self.gpu.lighting.exposure_log.clone()
    }

    /// Last histogram bin counts. Empty until an auto-exposure frame meters.
    pub fn hdr_histogram(&self) -> Vec<u32> {
        self.gpu.lighting.histogram_counts.clone()
    }

    /// Seconds the next draw steps auto exposure and the look transition by.
    pub fn frame_dt(&self) -> f32 {
        self.gpu.frame_dt
    }

    /// Wall seconds since the previous frame. The next draw steps auto exposure
    /// and the look transition by it, so their speed does not follow the frame
    /// rate. A value that is negative or not finite is ignored.
    pub fn set_frame_dt(&mut self, dt: f32) {
        if dt.is_finite() && dt >= 0.0 {
            self.gpu.frame_dt = dt;
        }
    }

    /// Share of subsampled scene luma that moved by more than 0.01 since the previous copy.
    pub fn hdr_still_pop(&self) -> f64 {
        self.gpu.lighting.still_pop
    }

    /// Swapchain format and color space in use.
    pub fn hdr_surface(&self) -> (i32, i32) {
        (self.gpu.format, self.gpu.color_space)
    }

    /// HDR10 PQ code of graphics white, from `swapchain_nits`.
    pub fn hdr_pq_white(&self) -> f64 {
        self.gpu.pq_white
    }

    /// scRGB code of graphics white, from `swapchain_nits`.
    pub fn hdr_scrgb_white(&self) -> f64 {
        self.gpu.scrgb_white
    }

    /// Mode the swapchain was created for. SDR when the asked pair is not listed.
    pub fn hdr_resolved(&self) -> &'static str {
        match self.gpu.hdr_output {
            crate::hdr_output::HdrSwapchain::Sdr => "sdr",
            crate::hdr_output::HdrSwapchain::Hdr10 => "hdr10",
            crate::hdr_output::HdrSwapchain::Scrgb => "scrgb",
        }
    }

    /// GPU milliseconds of bloom plus the display pass on the last collected frame.
    ///
    /// One frame behind the draw that just returned. Zero when the device has no
    /// timestamp queries. Lavapipe time is not a 4070 score.
    pub fn hdr_ms(&self) -> f64 {
        self.gpu.lighting.hdr_ms
    }

    /// `hdr_ms`. The 1.50 ms ceiling is the 4070 at 1440p and the Deck at 800p.
    /// A lavapipe timestamp is not that score.
    pub fn post_ms_device(&self) -> f64 {
        self.hdr_ms()
    }

    /// Bytes of the post buffers: scene image, host copy, bloom, encode, params, meter.
    pub fn hdr_vram_bytes(&self) -> f64 {
        let lighting = &self.gpu.lighting;
        let bytes = lighting
            .scene_lin
            .size
            .saturating_add(lighting.scene_host.size)
            .saturating_add(lighting.bloom.size)
            .saturating_add(lighting.hdr_encode.size)
            .saturating_add(lighting.hdr_params.size)
            .saturating_add(lighting.meter_dev[0].size)
            .saturating_add(lighting.meter_dev[1].size)
            .saturating_add(lighting.meter_host[0].size)
            .saturating_add(lighting.meter_host[1].size);
        bytes as f64
    }

    /// Sum of `VkMemoryRequirements.size` for the post buffers, when each size is
    /// the logical size or that size rounded up to the buffer's alignment.
    ///
    /// This is the number [`Self::hdr_vram_bytes`] reports. `None` means a buffer
    /// is a different size from the chain.
    pub fn post_device_bytes(&self, chain: &crate::hdr_output::PostChain) -> Option<u64> {
        let lighting = &self.gpu.lighting;
        let buffer = |source: &Buffer| crate::hdr_output::PostBuffer {
            size: source.size,
            align: source.align,
        };
        let matched = crate::hdr_output::post_device_bytes(
            chain,
            crate::hdr_output::PostDevice {
                scene: buffer(&lighting.scene_lin),
                scene_host: buffer(&lighting.scene_host),
                bloom: buffer(&lighting.bloom),
                encode: buffer(&lighting.hdr_encode),
                lut: crate::hdr_output::PostBuffer { size: 0, align: 0 },
                params: buffer(&lighting.hdr_params),
                meter: buffer(&lighting.meter_dev[0]),
                meter_host: buffer(&lighting.meter_host[0]),
            },
        )?;
        // The other flight has the same meter. One buffer was a WRITE_AFTER_WRITE
        // when both frames filled it. The chain sizes one; the total counts both.
        if lighting.meter_dev[1].size != lighting.meter_dev[0].size
            || lighting.meter_host[1].size != lighting.meter_host[0].size
        {
            return None;
        }
        Some(
            matched
                .saturating_add(lighting.meter_dev[1].size)
                .saturating_add(lighting.meter_host[1].size),
        )
    }

    /// Post-chain bytes as MiB. The ceiling is the preset row in the HDR pipeline record.
    pub fn post_vram_device(&self) -> f64 {
        self.hdr_vram_bytes() / (1024.0 * 1024.0)
    }

    /// The legacy shoulder is the display curve, so a missing scene image may undo it.
    /// `AgX` and ACES are not inverted.
    pub fn hdr_legacy_display(&self) -> bool {
        self.gpu.lighting.hdr.legacy_bytes
            || matches!(
                self.gpu.lighting.hdr.display,
                genos_scene::DisplayTransform::Legacy
            )
    }

    /// Drop the surface cache and its work list on the next draw.
    ///
    /// A scene switch calls this. Recreating the renderer would compile the
    /// pipelines again; filling the cache buffers is enough.
    pub fn reset_lighting_cache(&mut self) {
        self.gpu.lighting.cache_clear = true;
        self.gpu.lighting.work_clear = true;
    }

    /// Replace the override with a named preset (`fallback`, `low`, `medium`, `high`).
    pub fn apply_lighting_preset(&mut self, name: &str) -> Result<(), String> {
        let preset = genos_scene::LightingPreset::parse(name)
            .ok_or_else(|| format!("unknown lighting preset {name}"))?;
        self.gpu.lighting.override_settings = Some(genos_scene::LightingSettings::preset(preset));
        Ok(())
    }

    /// Dispatches recorded for each lighting bucket on the last collected frame.
    pub fn lighting_dispatches(&self) -> [u32; 12] {
        self.gpu.lighting.last_dispatches
    }

    /// GPU milliseconds of each lighting bucket on the last collected frame.
    ///
    /// One frame behind the draw that just returned. Zero when timestamps are off.
    pub fn lighting_pass_ms(&self) -> [f64; 12] {
        self.gpu.lighting.last_ms
    }

    /// Mean GPU milliseconds of the ReSTIR direct passes.
    ///
    /// Order: initial (candidates; temporal is fused here unless the passes are
    /// split), temporal, spatial, prepare, shade. Shade is the direct dispatch
    /// and includes that pixel's visibility ray. Zero until a timestamped frame
    /// has been collected.
    pub fn lighting_restir_ms(&self) -> [f64; 5] {
        self.gpu.lighting_restir_ms()
    }

    /// Last collected ReSTIR frame, in milliseconds.
    ///
    /// Same order as [`Self::lighting_restir_ms`]. One frame behind the draw
    /// that just returned. Shade includes that dispatch's visibility ray.
    pub fn lighting_restir_last_ms(&self) -> [f64; 5] {
        self.gpu.lighting_restir_last_ms()
    }

    /// How many lighting timestamp frames have been collected.
    ///
    /// A profile row is one of these. The draw that observes a new count is
    /// one frame behind the GPU work.
    pub fn lighting_pass_samples(&self) -> u32 {
        self.gpu.lighting.pass_samples
    }

    /// Last collected frame by dispatch pass id, in milliseconds.
    ///
    /// Index 6 is the cache relight (the `cache` column of `LIGHTING_MS`).
    /// Index 9 is the SH prep, which the cache bucket counts with the relight.
    /// One frame behind the draw that just returned.
    pub fn lighting_pass_id_ms(&self) -> [f64; 10] {
        self.gpu.lighting.pass_id_ms
    }

    /// Bottom-of-pipe lighting span of the last collected frame, milliseconds.
    ///
    /// The `lighting` column of `GPU_MS` for that frame. Pass 9 (SH prep) and
    /// the prepare stamp are inside this span and outside the nine-wide
    /// `LIGHTING_MS` total. One frame behind the draw that just returned.
    pub fn lighting_span_ms(&self) -> f64 {
        self.gpu.lighting_span_ms()
    }

    /// Stop accumulating profile rows if the output fills up.
    pub fn stop_performance_samples(&mut self) {
        self.gpu.profile = None;
    }

    /// Read profile data collected since the previous call.
    pub fn take_performance_samples(&mut self) -> Option<String> {
        self.gpu.profile.as_mut().map(std::mem::take)
    }

    /// Surface-cache counters from the latest world round, or the frame copy
    /// when that round has not written yet.
    ///
    /// # Errors
    ///
    /// Returns an error when neither stats buffer can be mapped.
    pub fn read_cache_round(&mut self) -> Result<CacheRound, String> {
        self.gpu.lighting_cache_round()
    }

    /// ReSTIR scratch and the visibility mean for a few screen pixels.
    ///
    /// # Errors
    ///
    /// Returns an error when the reservoirs are not allocated, a pixel is
    /// outside the frame, or the device rejects the copy.
    pub fn read_direct_samples(&mut self, pixels: &[u32]) -> Result<Vec<DirectSample>, String> {
        self.gpu.read_direct_samples(pixels)
    }

    /// `--gi-metrics` is on, so pass times and work counters are recorded.
    pub fn gi_metrics_enabled(&self) -> bool {
        self.gpu
            .gpu_times
            .as_ref()
            .is_some_and(|times| times.record)
    }

    /// Samples since the last clear, oldest first. One frame behind the draw.
    pub fn gi_metrics_samples(&mut self) -> &[GiSample] {
        let Some(times) = self.gpu.gpu_times.as_mut() else {
            return &[];
        };
        if !times.record {
            return &[];
        }
        times.samples.make_contiguous()
    }

    /// Drop the recorded window. The next sample starts at sequence 1.
    pub fn gi_metrics_clear(&mut self) {
        if let Some(times) = self.gpu.gpu_times.as_mut() {
            times.samples.clear();
            times.recorded = 0;
        }
    }

    /// The device enabled BC7 and BC5 (`textureCompressionBC`).
    #[must_use]
    pub fn bc_textures(&self) -> bool {
        self.gpu.bc_textures
    }

    /// Material knobs in force. `texture_quality` does not follow the VRAM size.
    pub fn material_settings(&self) -> genos_load::MaterialSettings {
        self.gpu.materials
    }

    /// Atlases the frame registered, and the finest resident mip of the first.
    ///
    /// The colour atlas is index 0 when it is loaded. `None` is the coarsest
    /// page only, or no texture at all when the count is 0.
    #[must_use]
    pub fn material_residency(&self) -> (usize, Option<u32>) {
        let count = self.gpu.streamer.texture_count();
        let finest = if count == 0 {
            None
        } else {
            self.gpu.streamer.finest_resident(0)
        };
        (count, finest)
    }

    /// Colour texel 0 of the device atlas, then the same texel of the page image.
    ///
    /// The atlas value is the blit of that page. The CPU chain and the staging
    /// buffer are not either byte. A staging copy into the atlas leaves the
    /// page at 0, or the atlas at 0 once the staging buffer has been cleared.
    #[must_use]
    pub fn material_texel(&self) -> [u8; 2] {
        [
            self.gpu.atlas_readback_texel(),
            self.gpu.page_readback_texel(),
        ]
    }

    /// Replace the material knobs. The next frame streams inside the new cap.
    pub fn set_material_settings(&mut self, settings: genos_load::MaterialSettings) {
        self.gpu.apply_material_settings(settings);
    }

    /// Device-local budget after headroom. Lighting can read this later.
    pub fn vram_budget(&self) -> genos_load::VramBudget {
        self.gpu.vram
    }

    /// Bytes other systems have allocated, on top of the render targets and the frame budget.
    pub fn set_non_texture_bytes(&mut self, bytes: u64) {
        self.gpu.non_texture_extra = bytes;
    }

    /// A finished disk read. The admit follows the slowest measured path.
    pub fn observe_material_disk(&mut self, bytes: u64, ms: u32) {
        self.gpu.streamer.observe_disk(bytes, ms);
    }

    /// A finished decode or transcode.
    pub fn observe_material_decode(&mut self, bytes: u64, ms: u32) {
        self.gpu.streamer.observe_decode(bytes, ms);
    }

    /// Texture bytes the streamer is holding, including a mip still in flight.
    #[must_use]
    pub fn material_committed(&self) -> u64 {
        self.gpu.streamer.committed()
    }

    /// Textures the frame has registered.
    #[must_use]
    pub fn material_texture_count(&self) -> usize {
        self.gpu.streamer.texture_count()
    }

    /// Finest resident mip of one registered texture.
    #[must_use]
    pub fn material_finest(&self, index: usize) -> Option<u32> {
        self.gpu.streamer.finest_resident(index)
    }

    /// Bytes per millisecond of the slowest measured path.
    #[must_use]
    pub fn material_bytes_per_ms(&self) -> u64 {
        self.gpu.streamer.bytes_per_ms()
    }

    /// Bytes the last step was willing to admit, after the sustainable cap.
    #[must_use]
    pub fn material_last_admit(&self) -> u64 {
        self.gpu.streamer.last_admit()
    }

    /// Base frame time the last step measured, in milliseconds.
    #[must_use]
    pub fn material_frame_ms(&self) -> f32 {
        self.gpu.streamer.frame_ms()
    }

    /// Eviction victims in the order they were dropped.
    #[must_use]
    pub fn material_evicted(&self) -> Vec<(usize, u32)> {
        self.gpu.streamer.evicted().to_vec()
    }

    /// Counters the next auto-tune reads: committed bytes, the texture target, and the streamer meters.
    #[must_use]
    pub fn material_stats(&self) -> MaterialStats {
        let stream = &self.gpu.streamer;
        MaterialStats {
            committed: stream.committed(),
            budget: self.gpu.vram.texture_target(),
            refused: stream.refused(),
            evictions: stream.evictions(),
            thrash: stream.thrash(),
            holes: stream.holes(),
            rate: stream.rate(),
            stream_ms: stream.frame_ms(),
        }
    }

    /// Replace the queried `heapBudget` and `heapUsage`. `None` uses the device again.
    ///
    /// The pair is `(heap_budget, heap_usage)`. The next frame's texture target
    /// is that budget minus non-texture bytes minus headroom.
    pub fn set_heap_budget_override(&mut self, budget_and_usage: Option<(u64, u64)>) {
        self.gpu.heap_override = budget_and_usage;
    }

    /// Device memory for a texture page. An out-of-device-memory error evicts,
    /// frees that mip's device memory, and retries.
    pub fn allocate_texture_pages(&mut self, size: u64, type_bits: u32) -> Result<(), String> {
        let memory = self.gpu.allocate_texture(size, type_bits)?;
        self.gpu.bind_next_unbacked(memory)
    }

    /// The next `count` device allocations return out of device memory and do
    /// not call the driver.
    pub fn fail_next_device_allocs(&self, count: u32) {
        self.gpu.fail_device_allocs.set(count);
    }

    /// What kind of device this renderer runs on. A check that grades a timing
    /// or a real-GPU picture asks this first: a software device cannot prove it.
    #[must_use]
    pub fn gpu_kind(&self) -> GpuKind {
        self.gpu.gpu_kind
    }

    /// Device bytes still held. This drops only when a free reaches the driver.
    #[must_use]
    pub fn device_bytes(&self) -> u64 {
        self.gpu.device_bytes.get()
    }

    /// Window allocations grouped by call site. Driver heap usage includes
    /// resources outside the allocation tracker. Field and mip bytes overlap sites.
    #[must_use]
    pub fn memory_report(&self) -> String {
        let gpu = &self.gpu;
        let heap = gpu.heap_usage().map_or_else(
            || "budget=unknown".to_owned(),
            |(budget, usage)| format!("budget_bytes={budget} usage_bytes={usage}"),
        );
        let fields = gpu.landscape_layout.2;
        let reserved = gpu.mesh_field_cap;
        let mips = self.material_page_bytes();
        let sites = traffic::local_sites(&gpu.memory_props.types);
        format!("gpu frame={} {heap} field_bytes={fields} field_capacity={reserved} mip_bytes={mips} {sites}", gpu.presented)
    }

    /// Vulkan traffic for the window since process startup. Offscreen devices use
    /// separate entry points. Their memory usage is available via [`Self::device_bytes`].
    #[must_use]
    pub fn vk_traffic(&self) -> VkTraffic {
        let _ = self.gpu.device;
        traffic::snapshot()
    }

    /// Bytes of device memory still bound to streamed mip pages.
    #[must_use]
    pub fn material_page_bytes(&self) -> u64 {
        self.gpu
            .stream_pages
            .iter()
            .filter(|page| !page.memory.is_null())
            .map(|page| page.bytes)
            .sum()
    }

    /// Allocate one device page through the out-of-memory retry, then release
    /// that probe. A drop in `device_bytes` is the mip the retry freed.
    pub fn retry_texture_alloc(&mut self) -> Result<(), String> {
        let memory = self.gpu.allocate_texture(4096, u32::MAX)?;
        self.gpu.release_device(memory, 4096);
        Ok(())
    }

    fn fund_stream_pages(&mut self) -> Result<(), String> {
        if self.gpu.transfer_busy {
            return Ok(());
        }
        self.gpu.prepare_unbacked()?;
        while self.gpu.has_unbacked() {
            let (size, bits) = self.gpu.next_unbacked()?;
            self.allocate_texture_pages(size, bits)?;
        }
        Ok(())
    }

    /// Bucket names, in the order of [`Renderer::lighting_dispatches`].
    pub fn lighting_bucket_names() -> &'static [&'static str] {
        &LIGHTING_BUCKET_NAMES
    }

    /// Draw one frame: the visible objects, lit by the lighting passes.
    ///
    /// When `readback` is set, return tightly packed BGRA8 pixels.
    pub fn draw(
        &mut self,
        world: &World,
        camera: &Camera,
        readback: bool,
    ) -> Result<Option<Vec<u8>>, String> {
        self.draw_with_overlay(world, camera, &[], readback, false)
    }

    /// Pixels of the last presented picture.
    ///
    /// Waits for that draw's graphics fence. Does not wait for a light gather.
    /// A `readback` draw already waited, and its pixels are the finished field.
    /// Grade buffer from the reflection composite. Empty when this frame skipped it.
    ///
    /// A `readback` draw has already waited, so the buffer is the frame that just ran.
    pub fn reflection_grade(&self) -> Result<crate::reflections::ReflectionGrade, String> {
        self.gpu.read_reflection_grade()
    }

    pub fn read_picture(&mut self) -> Result<Vec<u8>, String> {
        self.gpu.copy_last_picture(false)?;
        let pixels = self.gpu.read_color()?;
        self.gpu.free_picture_host();
        Ok(pixels)
    }

    /// Scene-referred radiance of the last compose, before the display transform.
    ///
    /// Empty when lighting has not allocated the image. Each texel goes through
    /// [`scene_read_from_rgba`], which calls [`scene_referred`].
    pub fn read_scene(&mut self) -> Result<crate::hdr_output::SceneRead, String> {
        self.gpu.copy_last_picture(true)?;
        let scene = self.gpu.read_scene_host()?;
        self.gpu.free_picture_host();
        Ok(scene)
    }

    /// Bloom the frame's pyramid wrote. RGBA32F, full resolution, before the
    /// intensity scale. The stored chain is the mip pyramid; this tents the finest mip up.
    pub fn read_bloom(&self) -> Result<Vec<f32>, String> {
        self.gpu.read_bloom_host()
    }

    /// HDR10 PQ or scRGB codes from the display pass. RGBA32F, one texel per pixel.
    /// Empty when that pass did not encode.
    pub fn read_hdr_encode(&self) -> Result<Vec<f32>, String> {
        self.gpu.read_hdr_encode_host()
    }

    /// Draw the world, then screen rectangles. The rectangles ignore the depth test.
    ///
    /// When `wireframe` is true, each floor, wall, and solid draws its vertices and its edges.
    /// The filled shaded triangles stay in use when `wireframe` is false.
    pub fn draw_with_overlay(
        &mut self,
        world: &World,
        camera: &Camera,
        overlay: &[ScreenRect],
        readback: bool,
        wireframe: bool,
    ) -> Result<Option<Vec<u8>>, String> {
        self.timed_draw(world, camera, overlay, readback, wireframe, None)
    }

    /// Work performed by the automatic water path on this renderer.
    #[must_use]
    pub fn water_worker_stats(&self) -> crate::WaterWorkerStats {
        self.water_worker.stats()
    }

    /// Present a complete worker snapshot. No water sampling, grid generation
    /// or worker wait occurs during this call. The overlay can change each draw.
    ///
    /// # Errors
    /// Returns the same upload, draw and presentation errors as `draw_with_overlay`.
    pub fn draw_water_frame(
        &mut self,
        frame: &crate::WaterFrame,
        overlay: &[ScreenRect],
        readback: bool,
        wireframe: bool,
    ) -> Result<Option<Vec<u8>>, String> {
        self.timed_draw(frame.world(), frame.camera(), overlay, readback, wireframe, Some(frame))
    }

    fn timed_draw(
        &mut self,
        world: &World,
        camera: &Camera,
        overlay: &[ScreenRect],
        readback: bool,
        wireframe: bool,
        prepared: Option<&crate::WaterFrame>,
    ) -> Result<Option<Vec<u8>>, String> {
        // The texture streamer admits new mips from the time this call leaves
        // under the frame budget. The time between two calls is not that
        // time: a 60 Hz display paces them 16.7 ms apart however short the
        // draw was, the leftover under 16 ms was always zero, and no texture
        // ever left its coarsest mip (Sponza stayed at mip 12 of its atlas).
        let began = Instant::now();
        let limited = self.gpu.lighting.view_quality.limited_camera(camera);
        let camera = limited.as_ref().unwrap_or(camera);
        // Acquire can fail after the next fence resets, before the flight
        // advances. Only a successful submit gives us a new picture.
        self.earlier_picture = self.kept_picture.take();
        self.gpu.begin_history(camera, world.scene.light_len());
        let result = self.draw_frame(world, camera, overlay, readback, wireframe, prepared);
        self.gpu.end_history(result.as_ref().err().map(String::as_str));
        self.gpu.draw_ms = Some(began.elapsed().as_secs_f32() * 1000.0);
        if result.is_ok() {
            self.gpu.checkpoint_pipeline_cache();
        }
        result
    }

    fn draw_frame(
        &mut self,
        world: &World,
        camera: &Camera,
        overlay: &[ScreenRect],
        readback: bool,
        wireframe: bool,
        prepared: Option<&crate::WaterFrame>,
    ) -> Result<Option<Vec<u8>>, String> {
        let mut timings = (self.gpu.profile.is_some() || self.gpu.gpu_times.as_ref()
            .is_some_and(|times| times.print && times.every == 1))
            .then(|| (std::time::Instant::now(), String::new()));
        let mut checkpoint = |phase: &str| {
            if let Some((last, line)) = &mut timings {
                use std::fmt::Write;
                let now = std::time::Instant::now();
                let _ = write!(line, " {phase}={}", now.duration_since(*last).as_micros());
                *last = now;
            }
        };
        // A different world is a scene switch: the cached texels belong to the
        // old one (docs/systems/lighting/surface-cache-wall-leak.md).
        if world.identity() != self.world_identity {
            if self.world_identity != 0 {
                self.reset_lighting_cache();
            }
            self.gpu.temporal.previous = None;
            self.switch_shape_world(world.identity());
            self.nanite_world.clear();
            self.gpu.invalidate_nanite_cache();
            self.world_identity = world.identity();
        }
        // A lamp added, removed, recoloured or dimmed is followed incrementally
        // (lighting_wrc_note_lamps: the change ring and the settle rounds drain
        // the old bounce), not by dropping the cache: a reset showed the frame
        // after a power step with no bounce at all, a pop below both levels.
        checkpoint("switch");
        self.gpu.sync_materials(world, self.scene_exposure.is_some())?;
        checkpoint("atlas");
        // A resize may arrive before the next snapshot. Keep the projection
        // and the worker's near-plane waterline on the same aspect meanwhile.
        let [width, height] = prepared.map_or([self.width, self.height], crate::WaterFrame::extent);
        let aspect = width as f32 / height.max(1) as f32;
        let native = self.scope.as_ref()
            .filter(|_| self.native_scope && !wireframe && self.gpu.lighting_active())
            .and_then(|view| view.native_mask(camera, height, aspect));
        let monitor = self.monitor.as_ref()
            .filter(|_| self.scope.is_none() && !wireframe && self.gpu.lighting_active())
            .and_then(|view| view.frame(camera, aspect, [width, height]));
        let history = self.scope.as_ref().filter(|_| native.is_none());
        let mut fresh = false;
        if history.is_some_and(crate::scope::ScopeView::temporal) {
            fresh = self.gpu.ensure_lens_history()?;
        }
        let ready = self.gpu.lens_history_ready();
        let mut lens = self.lens_history.advance(history.filter(|_| ready), camera, (self.width, self.height), fresh);
        if let Some(mask) = native {
            lens.shift = mask.shift_px;
        }
        let (projection, relative_z) = world.projection(camera, aspect);
        let temporal = matches!(self.gpu.antialias, Antialias::Taa | Antialias::Fsr | Antialias::Dlaa) && self.gpu.defocus == 0.
            && crate::gate::guard(crate::gate::TEMPORAL_AA)
            && self.gpu.lighting_active() && self.gpu.antialias.fxaa_layout(self.gpu.format).is_some()
            && self.scope.is_none() && monitor.is_none() && !wireframe && camera.parallel_half <= 0.
            && self.debug.view.mode == crate::ViewMode::Full;
        if self.gpu.temporal.mode != self.gpu.antialias {
            self.gpu.temporal.previous = None;
            self.gpu.temporal.mode = self.gpu.antialias;
        }
        let jitter = self.gpu.temporal.begin(camera, temporal);
        let shift = if temporal { jitter } else { lens.jitter };
        let matrix = crate::scope::jitter_view_proj(projection, camera, shift, self.width, self.height);
        let request = if prepared.is_none() {
            self.water_worker.begin(world, camera, relative_z, aspect, &matrix)?
        } else {
            None
        };
        let eye = [camera.position.x, camera.position.y, camera.position.z];
        if let Some(view) = &self.scope {
            self.gpu.scope_portal = view.portal_words(camera);
            self.gpu.scope_lens = view.lens_words(camera.view_tan, aspect, &lens);
        } else {
            self.gpu.scope_portal = [0; crate::scope::PORTAL_WORDS];
            self.gpu.scope_lens = [0; crate::scope::LENS_WORDS];
        }
        self.begin_geometry(world.frame_budget_bytes);
        self.shapes.begin_frame();
        self.shape_keys.resize(world.objects.len(), None);
        self.gpu.scope_mask = native;
        self.gpu.monitor = monitor;
        let zoom = native.map(|mask| {
            self.gpu.scope_lens[7] |= crate::scope::NATIVE;
            mask.project(matrix)
        }).or_else(|| monitor.map(|frame| frame.zoom));
        let mut mirrors = crate::mesh_mirror::visible(world, camera, &matrix, aspect, [self.width, self.height]);
        let single_view = world.reflectors.is_empty() && mirrors.is_empty();
        let opaque = !wireframe && camera.parallel_half <= 0. && self.gpu.lighting_active() && single_view;
        let mask = native.filter(|_| opaque);
        let raster = pack::PlantRaster { opaque, indirect: false, remote: monitor.is_some(), mirrors: &mirrors };
        checkpoint("setup");
        let (pack, ranges, stats) = pack::pack_frame_with_lens(world, &matrix, eye, &mut self.memory, zoom.as_ref(), mask, raster);
        self.plant_stats = stats;
        for key in self.memory.take_dropped() {
            self.shapes.release(key);
        }
        if self.overlay_rects.as_slice() != overlay {
            self.overlay_verts = screen_quads(overlay);
            self.overlay_verts.extend(screen_lines(&self.overlay_lines));
            self.overlay_verts.extend(screen_quads_ext(&self.overlay_quads));
            self.overlay_rects.clear();
            self.overlay_rects.extend_from_slice(overlay);
        }
        let overlay_verts = self.overlay_verts.clone();
        self.wire_on = wireframe;
        checkpoint("pack");
        let demand = self.gpu.demand_cache.views(
            world, camera, ([self.width, self.height], &matrix),
            zoom.as_ref().map(|vp| (vp, monitor.map_or(f32::from_bits(self.gpu.scope_lens[2]), |frame| frame.power))),
            (&pack, readback), &self.gpu.streamer,
        );
        checkpoint("views");
        self.gpu.tick_materials(self.memory.accounted(), &demand.views)?;
        checkpoint("stream");
        self.stream_parts = demand.parts;
        self.fund_stream_pages()?;
        self.gpu.submit_transfer(self.returning_from_preview)?;
        self.returning_from_preview = false;
        let overlay_count = overlay_verts.len() as u32;
        // The dynamic patch belongs to the frame that is about to record.
        checkpoint("materials");
        let slot = self.gpu.flight;
        // A reset fence with no submit is not live. Waiting it hangs. An
        // OUT_OF_DATE acquire leaves the slot in that state.
        if self.gpu.flight_live[slot] {
            self.gpu.wait_flight(slot)?;
        }
        checkpoint("wait");
        self.gpu.bind_flight();
        // Field movers must be noted before instance oid tagging so mesh KEEP
        // ids (10001+) match this frame's live set.
        self.sync_fields(world, &mut checkpoint)?;
        checkpoint("fields");
        let mut dynamic = Vec::new();
        let mut draws = Vec::new();
        let mut instances = vec![identity_instance()];
        let mut skin_bounds = vec![None];
        let profile_geometry = self.gpu.profile.is_some() || self.gpu.gpu_times.as_ref().is_some_and(|t| t.print && t.every == 1);
        let mut misses = 0;
        let mut build_us = 0;
        let mut largest = (0, 0);
        let mut ready = self.prepare_visible(world, &pack.draws);
        checkpoint("prepare");
        let nanite_rigid = self.gpu.lighting_active()
            && !wireframe
            && self.gpu.nanite_caps.atomic_int64_buffer
            && (world.projectors.is_empty() || !crate::gate::guard(crate::gate::PROJECTORS));
        self.nanite_world.begin_frame();
        let mut nanite_skip_instance = Vec::new();
        let mut nanite_plant_candidates = 0_usize;
        for (draw_i, item) in pack.draws.iter().enumerate() {
            match item {
                pack::PackedDraw::Shape {
                    key,
                    model,
                    color,
                    emission,
                    color_rect,
                    normal_rect,
                    cutoff,
                    roughness,
                    metallic,
                    material_flags,
                    source,
                } => {
                    if !self.memory.contains_shape(*key) {
                        continue;
                    }
                    // Stable draw→mover id: occluder KEEP index + 1, or mesh
                    // field KEEP index + 10001. Static / non-KEEP stays 0.
                    let occ = pack.draw_occluder.get(draw_i).copied().flatten();
                    let obj = pack.draw_object.get(draw_i).copied();
                    let object_id = self.gpu.mover_object_id_for_draw(occ, obj);
                    let (skin_base, skin_count) =
                        pack.draw_skin.get(draw_i).copied().unwrap_or((0, 0));
                    let object = obj.and_then(|i| world.objects.get(i));
                    // Only static plant batches use a nonempty palette on a rigid mesh.
                    let plants = skin_count != 0 && matches!(
                        object.map(|o| &o.kind), Some(crate::world::DrawKind::Mesh { .. })
                    );
                    let nanite_plant_eligible = nanite_rigid && plants;
                    if nanite_plant_eligible {
                        let start = usize::try_from(skin_base).unwrap_or(0);
                        let count = usize::try_from(skin_count).unwrap_or(0);
                        let placements = pack
                            .bones
                            .get(start..start.saturating_add(count))
                            .unwrap_or(&[]);
                        nanite_plant_candidates += self.nanite_world.push_plant_batch(
                            world,
                            &crate::nanite_world::NanitePlantInput {
                                key: *key,
                                object_id,
                                color: *color,
                                emission: *emission,
                                roughness: *roughness,
                                metallic: *metallic,
                                material_flags: *material_flags,
                                obj_index: obj,
                                placements,
                                branches: ranges.get(draw_i).copied().unwrap_or_default(),
                                eye,
                            },
                        );
                        if single_view {
                            if let Some(index) = obj {
                                self.shape_keys[index] = Some(*key);
                            }
                            continue;
                        }
                    }
                    let nanite_eligible = nanite_rigid
                        && !plants
                        && !matches!(object.map(|o| &o.kind), Some(crate::world::DrawKind::SkinnedMesh { .. }))
                        && (*material_flags & crate::foliage::MAT_STRAND) == 0
                        && *cutoff <= 0.0
                        && (*material_flags & (1 << 26)) == 0
                        && (*material_flags & crate::world::MAT_DETAIL_HEIGHT) == 0
                        && (*material_flags & 128) == 0
                        && (*material_flags & crate::world::MAT_VIEWMODEL) == 0;
                    if nanite_eligible {
                        let two_sided = match source {
                            pack::ShapeSource::MeshRef { shade, .. }
                            | pack::ShapeSource::Refined { shade, .. } => *shade > 1.15,
                            pack::ShapeSource::Baked(verts) => {
                                verts.first().is_some_and(|v| v.shade > 1.15)
                            }
                            pack::ShapeSource::Floor { .. }
                            | pack::ShapeSource::Ceiling { .. }
                            | pack::ShapeSource::Box { .. }
                            | pack::ShapeSource::Cylinder { .. } => false,
                        };
                        self.nanite_world.push_rigid_shape(
                            world,
                            &crate::nanite_world::NaniteRigidInput {
                                key: *key,
                                model: *model,
                                object_id,
                                color: *color,
                                emission: *emission,
                                color_rect: *color_rect,
                                normal_rect: *normal_rect,
                                roughness: *roughness,
                                metallic: *metallic,
                                material_flags: *material_flags,
                                two_sided,
                                grass_cover: if skin_count == 0
                                    && (*material_flags & crate::MAT_TERRAIN) != 0
                                {
                                    skin_base
                                } else {
                                    0
                                },
                                obj_index: obj,
                                source,
                            },
                        );
                        if single_view {
                            if let Some(index) = obj {
                                self.shape_keys[index] = Some(*key);
                            }
                            continue;
                        }
                    }
                    let miss = (profile_geometry && !self.shapes.contains(*key)).then(std::time::Instant::now);
                    let Some(block) = self.resident_shape(*key, world, source, &mut ready) else {
                        continue;
                    };
                    if let Some(start) = miss {
                        let us = start.elapsed().as_micros();
                        misses += 1;
                        build_us += us;
                        largest = largest.max((us, *key));
                    }
                    let instance = instances.len() as u32;
                    if nanite_eligible || nanite_plant_eligible {
                        nanite_skip_instance.resize(instance as usize + 1, false);
                        nanite_skip_instance[instance as usize] = true;
                    }
                    if let Some(index) = obj {
                        self.shape_keys[index] = Some(*key);
                    }
                    let copies = if plants { skin_count } else {
                        crate::foliage::copies(*material_flags, object)
                    };
                    let palette = if plants { skin_count | (1 << 31) } else { skin_count };
                    skin_bounds.push(object.filter(|o| {
                        copies == 1 && material_flags & crate::foliage::MAT_STRAND == 0
                            && ((skin_count != 0 && matches!(o.kind, crate::DrawKind::SkinnedMesh { .. }))
                                || (opaque && pack.draws.len() >= 256 && !plants
                                    && skin_draws::distant_rigid(o, eye, *material_flags)))
                    }).map(|o| pack::draw_bounds(world, o)));
                    instances.push(InstanceRec {
                        model: *model,
                        // w: emitted light as shared-exponent bits (0: none) for the
                        // GI G-buffer (gbuffer.vert); the picture ignores it.
                        color: [
                            color[0],
                            color[1],
                            color[2],
                            f32::from_bits(crate::mesh_field::pack_rgb9e5(*emission)),
                        ],
                        atlas: *color_rect,
                        normal_atlas: *normal_rect,
                        extra: [*cutoff, *roughness, *metallic, f32::from_bits(*material_flags)],
                        ids: [object_id, 0, skin_base, palette],
                    });
                    // A skinned mesh's hidden regions are skipped triangle ranges.
                    let hidden: &[[u32; 2]] = match obj.and_then(|o| world.objects.get(o)).map(|o| &o.kind) {
                        Some(crate::world::DrawKind::SkinnedMesh { hidden, .. }) => hidden,
                        _ => &[],
                    };
                    let spans = DrawSpan::shape(block, hidden, plants, copies, instance);
                    for span in spans {
                        span.append(&mut draws, ranges.get(draw_i).copied().unwrap_or_default());
                    }
                }
                pack::PackedDraw::Dynamic(verts) => {
                    if verts.is_empty() {
                        continue;
                    }
                    let first = dynamic.len() as u32;
                    dynamic.extend_from_slice(verts);
                    draws.push(DrawSpan {
                        plants: false,
                        lens_only: 0,
                        lens_copies: 1,
                        first_copy: 0,
                        copies: 1,
                        shapes: false,
                        page: 0,
                        index_bytes: None,
                        first,
                        count: verts.len() as u32,
                        instance: 0,
                    });
                }
            }
        }
        if nanite_plant_candidates > 0 {
            self.plant_stats.gpu_candidates = nanite_plant_candidates;
        }
        checkpoint("draws");
        self.memory.finish_frame();
        let radius = self.retain_nearby_shapes(world, eye);
        self.shapes.finish_frame();
        checkpoint("retain");
        let visible_vertices = self.shapes.pending().len();
        if !readback && world.terrain_horizon_m > 0. {
            self.warm_scenery(world, eye, radius, &matrix);
        }
        checkpoint("prefetch");
        if profile_geometry {
            let stride = shapes::STRIDE;
            let visible = visible_vertices as u64 * stride;
            let prefetch = self.shapes.pending().len() as u64 * stride - visible;
            let row = format!("GEOMETRY frame={} misses={misses} build_us={build_us} slowest_us={} key={:x} visible_bytes={visible} speculative_bytes={prefetch} retained_bytes={}\n",
                self.gpu.presented + 1, largest.0, largest.1, self.shapes.retained_vertices() * stride);
            if let Some(profile) = &mut self.gpu.profile {
                profile.push_str(&row);
            } else {
                eprint!("{row}");
            }
        }
        if let Err(error) = self.gpu.upload_shapes(&self.shapes, &mut draws, radius) {
            self.gpu.wait_all_inflight()?;
            self.gpu.release_shape_pages();
            self.shapes = crate::pool::MeshPool::default();
            return Err(error);
        }
        self.shapes.uploaded();
        checkpoint("shapes");
        if wireframe {
            let corners = pack::shape_corners(world, &matrix);
            let wire = crate::wire::mark_vertices(&crate::wire::marks_from_triangles(&corners));
            let count = wire.len() as u32;
            dynamic = wire;
            draws = if count == 0 {
                Vec::new()
            } else {
                vec![DrawSpan {
                    plants: false,
                    lens_only: 0,
                    lens_copies: 0,
                    first_copy: 0,
                    copies: 1,
                    shapes: false,
                    page: 0,
                    index_bytes: None,
                    first: 0,
                    count,
                    instance: 0,
                }]
            };
            instances = vec![identity_instance()];
        }
        let world_dynamic = dynamic.len() as u32;
        let mut dynamic = dynamic;
        dynamic.extend(overlay_verts);
        self.gpu.glass_span = (0, 0);
        if !wireframe && !pack.glass.is_empty() && crate::gate::guard(crate::gate::THIN_GLASS) {
            self.gpu.glass_span = (u32::try_from(dynamic.len()).map_err(|_| "glass offset")?,
                u32::try_from(pack.glass.len()).map_err(|_| "glass count")?);
            dynamic.extend_from_slice(&pack.glass);
        }
        let quad_first = u32::try_from(dynamic.len()).unwrap_or(0);
        dynamic.extend(crate::reflections::reflector_quads(&world.reflectors));
        for mirror in &mut mirrors {
            mirror.upload(&mut dynamic, [self.width, self.height])?;
        }
        self.gpu.reflection.meshes = mirrors;
        let (water, tail) = if let Some(frame) = prepared {
            frame.shifted(dynamic.len())?
        } else if let Some(request) = &request {
            self.water_worker.finish(request, &mut dynamic)?
        } else {
            (crate::water_mesh::WaterDraw::default(), &[][..])
        };
        self.gpu.upload_parts(&dynamic, tail)?;
        let mut pack = pack;
        pack.monitor = monitor.map(|frame| frame.words);
        pack.scope_mask = native.filter(|_| crate::gate::guard(crate::gate::SCOPE_LIGHTING));
        if crate::gate::guard(crate::gate::TERRAIN_DEPTH) {
            pack.relative_z = relative_z;
        }
        checkpoint("parts");
        self.gpu.prepare_skin_cache(&mut pack.bones, &pack.tables)?;
        let batch = !wireframe && zoom.is_none() && single_view;
        self.gpu.prepare_skin_draws(&mut draws, &skin_bounds, batch, opaque, pack.relative_z)?;
        self.gpu.write_bones(&pack.bones, &pack.tables, 0)?;
        if self.nanite_world.needs_grass_cover() {
            self.nanite_world.set_grass_cover(&pack.bones);
        }
        pack.bones.clear();
        self.memory.bone_scratch = std::mem::take(&mut pack.bones);
        checkpoint("palettes");
        self.gpu.write_instances(&instances)?;
        if self.memory.image_uploaded() {
            // The particle image is one shared buffer. Both frames can sample it.
            let (width, height) = self.memory.image_size();
            let bytes = pack::image_bytes(width, height, self.memory.image_pixels());
            let earlier = 1 - slot;
            if self.gpu.flight_live[earlier] {
                self.gpu.wait_flight(earlier)?;
            }
            self.gpu.upload_image(&bytes)?;
            self.memory.clear_image_upload();
        }
        pack::apply_view(&mut pack, camera, aspect);
        if temporal {
            // Raster moved right/down, so a pixel centre sees the ray to its left/up.
            let scale = 2. * camera.view_tan / height.max(1) as f32;
            for axis in 0..3 {
                pack.view_forward[axis] += scale * (jitter[1] * pack.view_up[axis] - jitter[0] * pack.view_right[axis]);
            }
        }
        self.gpu.unfilled_eye = [camera.position.x, camera.position.y, camera.position.z];
        self.gpu.unfilled_yaw = camera.yaw;
        self.gpu.unfilled_pitch = camera.pitch;
        let saved_debug_view = self.debug.view;
        if !crate::gate::guard(crate::gate::BOUNCE_IN_COMPOSE) {
            self.debug.view = crate::DebugView {
                mode: crate::ViewMode::Direct,
                lamp: saved_debug_view.lamp,
            };
        } else if !crate::gate::guard(crate::gate::DIRECT_IN_COMPOSE) {
            self.debug.view = crate::DebugView {
                mode: crate::ViewMode::Bounce,
                lamp: saved_debug_view.lamp,
            };
        }
        self.gpu.cone.debug_view_mode = self.debug.view.mode;
        if world.scene.lighting.cone.enabled
            && matches!(
                self.debug.view.mode,
                crate::ViewMode::Direct
                    | crate::ViewMode::Bounce
                    | crate::ViewMode::Light
                    | crate::ViewMode::Voxels
            )
        {
            self.debug.view.mode = crate::ViewMode::Full;
        }
        self.debug.apply(&mut pack);
        self.debug.view = saved_debug_view;
        self.gpu.upload_scene(&pack)?;
        self.gpu.reflection.relative_z = pack.relative_z;
        self.gpu.note_vertex_count(world_dynamic);
        self.gpu.set_draws(draws);
        self.gpu.nanite_skip_instance = nanite_skip_instance;
        self.gpu.nanite_frame = if self.gpu.lighting_active()
            && !wireframe
            && self.gpu.nanite_caps.atomic_int64_buffer
        {
            Some(self.nanite_world.finish_frame(
                world,
                eye,
                pack.relative_z,
                camera.parallel_half,
                pack.view_forward,
                self.gpu.nanite_uploaded_geometry_hash(),
            ))
        } else {
            None
        };
        self.gpu.note_overlay_count(overlay_count);
        self.gpu
            .note_reflections(world, camera, aspect, quad_first, water);
        self.gpu
            .note_particles(world, camera, aspect);
        self.gpu.wire_on = wireframe;
        self.gpu.copy_picture = readback || self.keep_pictures;
        self.gpu.sync_lighting_settings(&world.scene)?;
        self.gpu.sync_cone(world, [camera.position.x, camera.position.y, camera.position.z])?;
        self.gpu.set_froxel_frame(&world.scene, camera, aspect);
        checkpoint("scene");
        if !self.gpu.record_and_submit(world, &matrix, eye)? {
            return Ok(None);
        }
        self.gpu.temporal.submitted(camera);
        self.kept_picture = self.keep_pictures.then_some(slot);
        let pixels = if readback {
            self.gpu.wait_gpu()?;
            self.gpu.collect_skin_draws(slot)?;
            let pixels = self.gpu.read_color()?;
            if !self.keep_pictures {
                self.gpu.free_picture_host();
            }
            Some(pixels)
        } else {
            None
        };
        checkpoint("submit");
        let result = self.gpu.present_scene(!readback)?;
        checkpoint("present");
        if let Some((_, line)) = timings {
            if let Some(profile) = &mut self.gpu.profile {
                use std::fmt::Write;
                let _ = writeln!(profile, "RENDER_US frame={}{}", self.gpu.presented, line);
            } else {
                eprintln!("RENDER_US frame={}{}", self.gpu.presented, line);
            }
        }
        if result == OUT_OF_DATE || result == SUBOPTIMAL {
            self.gpu.recreate_surface()?;
            self.width = self.gpu.extent_w;
            self.height = self.gpu.extent_h;
        }
        Ok(pixels)
    }

    /// Hand the GPU tracer the world's mesh SDF instances when they changed.
    fn sync_fields(&mut self, world: &World, checkpoint: &mut dyn FnMut(&str)) -> Result<(), String> {
        let live = crate::mesh_field::live_instances(world);
        self.gpu.note_field_movers(&live);
        checkpoint("movers");
        let key = crate::mesh_field::field_key(&live);
        self.gpu.sync_fields(key, &live, crate::landscape::Landscape::new(world))
    }

    /// Write the world into the resident scene buffer. This does not present.
    pub fn retain_scene(&mut self, world: &World) -> Result<(), String> {
        let camera = Camera::opening();
        let matrix = view_proj(&camera, 1.0);
        let eye = [camera.position.x, camera.position.y, camera.position.z];
        self.begin_geometry(world.frame_budget_bytes);
        let mut pack = pack::pack_frame(world, &matrix, eye, &mut self.memory);
        let aspect = self.width as f32 / self.height.max(1) as f32;
        pack::apply_view(&mut pack, &camera, aspect);
        self.gpu.wait_all_inflight()?;
        self.sync_fields(world, &mut |_| {})?;
        self.gpu.upload_scene(&pack)?;
        Ok(())
    }

    /// The picture has stopped changing: the lighting holds its light and a frame
    /// drawn from it is on screen.
    pub fn picture_settled(&self) -> bool {
        self.gpu.lighting_picture_held()
    }

    /// Whether the lighting has settled, for reports and the debug tools.
    pub fn settle_stats(&self) -> SettleStats {
        self.gpu.lighting_stats()
    }

    /// Read the surface-cache cells a still picture would hash at `queries`.
    ///
    /// The device must be idle. The read copies the key table and the stored
    /// records. It does not change the cache.
    ///
    /// # Errors
    ///
    /// Returns an error when the cache is not allocated, a query list is longer
    /// than 32, or the device rejects the copy.
    pub fn read_cache_cells(
        &mut self,
        queries: &[crate::cache_probe::CacheQuery],
    ) -> Result<Vec<crate::cache_probe::StoredCell>, String> {
        self.gpu.read_cache_cells(queries)
    }

    /// Five closed forms from `media_check.comp`. The parity test compares them
    /// with `genos_math::media`. This does not present.
    pub fn media_closed_forms(&mut self) -> Result<[f32; 5], String> {
        self.gpu.media_closed_forms()
    }

    /// Milliseconds of one `media_check.comp` dispatch, from device timestamps.
    /// The fog budget scales this span. Lavapipe is the cloud device.
    pub fn media_dispatch_ms(&mut self, groups: u32) -> Result<f64, String> {
        self.gpu.media_dispatch_ms(groups)
    }

    /// Run the froxel inject and integrate passes and read the columns back.
    ///
    /// # Errors
    ///
    /// Returns an error when the device rejects the dispatch.
    pub fn run_fog(
        &mut self,
        job: &crate::fog_pass::FogDispatch,
    ) -> Result<crate::fog_pass::FogGpu, String> {
        self.gpu.run_fog(job)
    }

    /// Lavapipe timestamp of one fitted froxel sample count. Not an RTX 4070 time.
    ///
    /// # Errors
    ///
    /// Returns an error when the device has no timestamp queries or the dispatch fails.
    pub fn froxel_sample_ms(
        &mut self,
        preset: LightingPreset,
        samples: u32,
    ) -> Result<f64, String> {
        self.gpu.froxel_sample_ms(preset, samples)
    }

    /// Lavapipe timestamp of one full froxel grid. Not an RTX 4070 time.
    ///
    /// # Errors
    ///
    /// Returns an error when the device has no timestamp queries or the dispatch fails.
    pub fn froxel_grid_ms(&mut self, size: crate::fog::GridSize) -> Result<f64, String> {
        self.gpu.froxel_grid_ms(size)
    }

    /// Bytes of the preset froxel allocation. `doubled` allocates a second copy
    /// and adds it, which is the planted VRAM miss.
    ///
    /// # Errors
    ///
    /// Returns an error when the image or buffer allocation fails.
    pub fn froxel_allocation(
        &mut self,
        preset: LightingPreset,
        doubled: bool,
    ) -> Result<u64, String> {
        self.gpu.froxel_allocation(preset, doubled)
    }

    /// Probe for the debug page. `pass_ms` is the last frame's froxel timestamp.
    /// History stays off, so accepts and rejects stay 0.
    #[must_use]
    pub fn fog_frame_probe(
        &self,
        fog: &genos_scene::FogSettings,
        preset: LightingPreset,
    ) -> crate::fog_budget::FogProbe {
        let mut probe = crate::fog_budget::fog_probe(fog, preset);
        if probe.dispatches == 0 || !self.gpu.froxel_wrote {
            probe.dispatches = 0;
            probe.pass_ms = 0.0;
            probe.vram_bytes = 0;
            return probe;
        }
        probe.pass_ms = self.gpu.froxel_pass_ms();
        probe.vram_bytes = self.gpu.froxel_vram();
        probe
    }

    /// Columns written by the last frame dispatch. Empty when that frame skipped fog.
    ///
    /// A flight whose fence was reset and not submitted is not waited.
    ///
    /// # Errors
    ///
    /// Returns an error when the column buffer cannot be mapped.
    pub fn frame_fog_columns(&mut self) -> Result<Vec<crate::fog::FogColumn>, String> {
        self.gpu.read_frame_columns()
    }

    /// CPU shadowed integral of the view the last frame dispatch built.
    ///
    /// `scene` is the scene that frame drew. Empty when that frame did not dispatch.
    #[must_use]
    pub fn frame_fog_reference(&self, scene: &genos_scene::Scene) -> Vec<crate::fog::FogColumn> {
        self.gpu.frame_fog_reference(scene)
    }

    /// One compute pass over the resident occluders. This does not present and does not upload them.
    pub fn transmission_gains(
        &mut self,
        listener: [f32; 3],
        sources: &[[f32; 3]],
    ) -> Result<Vec<f32>, String> {
        self.gpu.transmission_gains(listener, sources)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Blur the scene before overlays. Zero restores normal resolve. Values from one to four widen the blur.
    pub fn set_defocus(&mut self, amount: f32) {
        self.gpu.defocus = if amount.is_finite() && crate::gate::guard(crate::gate::DEFOCUS) {
            amount.clamp(0.0, 4.0)
        } else {
            0.0
        };
    }

    /// Requested defocus on this renderer.
    pub fn defocus(&self) -> f32 {
        self.gpu.defocus
    }

    /// Picture filter for the next draw. The renderer starts at `Off`.
    pub fn set_antialias(&mut self, mode: Antialias) {
        self.gpu.antialias = mode;
    }

    pub fn antialias(&self) -> Antialias {
        self.gpu.antialias
    }

    /// Frames in a row GI has seen the same scene (camera, lights, objects): its
    /// screen probes average that many frames' rays (up to 32), and any change
    /// starts the count, and so the average, over at 0.
    pub fn lighting_still_frames(&self) -> u32 {
        self.gpu.lighting_still_frames()
    }

    /// GI's screen probes in the last frame drawn: the rays they held, kept
    /// strata included, and the probes placed. Rays over probes is each probe's
    /// effective sample count (up to 8 strata of 64). Waits for that frame.
    pub fn lighting_probe_samples(&mut self) -> [u32; 2] {
        self.gpu.lighting_probe_samples()
    }

    /// Dirty-fraction threshold for the a-trous work lists. Overrides
    /// `GENOS_LIGHTING_ATROUS_DIRTY` for later frames. `0` always runs the dense
    /// sweep, `1` keeps the lists up to the storage cap.
    pub fn set_lighting_atrous_dirty(&mut self, fraction: f32) {
        self.gpu.lighting.atrous_dirty = Some(fraction.clamp(0.0, 1.0));
    }

    /// A-trous dirty fraction, chosen mode and threshold for the last frame
    /// drawn. Waits for that frame.
    pub fn lighting_atrous_stats(&mut self) -> LightingAtrousStats {
        self.gpu.lighting_atrous_stats()
    }

    /// Force the picture-wide unhold. The local mask is the default. A test
    /// turns this on for the whole-picture control and compares the pixels
    /// whose tile bit stayed clear.
    pub fn lighting_picture_unhold(&mut self, on: bool) {
        self.gpu.lighting.picture_unhold = on;
    }

    /// Tile bits from the last frame. Word 0 covers tiles 0..31.
    pub fn lighting_reach_mask(&mut self) -> Vec<u32> {
        self.gpu.lighting_reach_mask()
    }

    /// Shadow rays and spatial merges from the last frame. Waits for that frame.
    /// The counters are zero unless `GENOS_LIGHTING_LAMP_PICK_DIAG` was set.
    pub fn lighting_lamp_pick_counts(&mut self) -> LampPickCounts {
        self.gpu.lighting_lamp_pick_counts()
    }

    /// Displaying picture pixels whose fine world-cache read was under a full
    /// set count last frame. A real zero at that count is dark and is not
    /// included. Waits for that frame.
    pub fn lighting_under_trusted_pixels(&mut self) -> u32 {
        self.gpu.lighting_under_trusted_pixels()
    }

    /// Visible surfaces last frame whose published bounce sample was empty.
    /// Waits for that frame.
    pub fn lighting_cascade_gaps(&mut self) -> u32 {
        self.gpu.lighting_cascade_gaps()
    }

    /// Live level-0 voxels from the last finished frame. Waits for that frame.
    pub fn lighting_level0_voxels(&mut self) -> Result<Vec<crate::Level0Voxel>, String> {
        self.gpu.lighting_level0_voxels()
    }

    /// The cone-traced cascades' probe counts, per cascade, from the last
    /// frame. Waits for that frame. Empty when cone mode has not run.
    pub fn cone_stats(&mut self) -> Result<Vec<crate::ConeCascadeStats>, String> {
        self.gpu.cone_stats()
    }

    /// Milliseconds each stage of the last frame's cone passes took on the
    /// GPU. Before the first field upload completes, only `startup_direct` runs.
    /// Waits for that frame. Empty when cone mode has
    /// not run or the device has no timestamps.
    pub fn cone_pass_ms(&mut self) -> Vec<(&'static str, f64)> {
        self.gpu.cone_pass_ms()
    }

    /// What the pixel at `x`, `y` read in the cone shade: its probe levels
    /// and the eight probes about it at each (in the hash, seated, the share
    /// that passed, dark directions). The first call sets the pixel; the
    /// record is `None` until a frame has drawn with it.
    pub fn cone_pick(&mut self, x: u32, y: u32) -> Result<Option<crate::ConePick>, String> {
        self.gpu.cone_pick(x, y)
    }

    /// Lamp points the cone cascades' lamp hash had no slot for last frame.
    pub fn cone_lamp_drops(&mut self) -> Result<u32, String> {
        self.gpu.cone_lamp_drops()
    }

    /// The cone cascades' lamp-map tiles last frame, a level (coarsest
    /// first): asked for with a moved lamp, and listed for tracing.
    pub fn cone_map_tiles(&mut self) -> Result<[[u32; 5]; 2], String> {
        self.gpu.cone_map_tiles()
    }

    /// Pixels with metal the cone cascades marched a specular cone for last
    /// frame (`cone_cascades.specular`).
    pub fn cone_specular_pixels(&mut self) -> Result<u32, String> {
        self.gpu.cone_specular_pixels()
    }

    /// The resident cone field: its points, voxels, bricks, bytes and build
    /// seconds. Empty before the first one is built.
    #[must_use]
    pub fn cone_field_report(&self) -> String {
        let cone = &self.gpu.cone;
        if cone.report.is_empty() {
            return String::new();
        }
        let mut report = format!("{}; visibility capacity {:?} cones per cascade", cone.report, cone.layout.visibility);
        if cone.dispatch.surfaces != 0 || !cone.next.is_empty() {
            use std::fmt::Write as _;
            let _ = write!(report, "; resident paths per sample: {}", 2 * cone.visibility_pairs);
            if !cone.next.is_empty() {
                let _ = write!(report, "; replacement paths per sample: {}", 2 * cone.next_pairs);
            }
        }
        if !cone.field_movers.is_empty() {
            use std::fmt::Write as _;
            let _ = write!(report, "; moving solids left out: {:?}", cone.field_movers);
        }
        report
    }

    /// Whether the cone field in use has its fine levels (the clip volumes
    /// about the eye), not the coarse levels alone of a world's first build,
    /// and no newer field is filling.
    #[must_use]
    pub fn cone_field_fine(&self) -> bool {
        self.gpu.cone.ready && self.gpu.cone.has_fine && self.gpu.cone.next.is_empty() && self.gpu.cone.building.is_none()
    }

    /// Cascade `c`'s probes (key, level, cell, pixels, seat) from the last frame.
    pub fn cone_probes(&mut self, c: u32) -> Result<Vec<crate::ConeProbe>, String> {
        self.gpu.cone_probes(c)
    }

    /// Level-0 voxels inserted and traced last frame. Waits for that frame.
    pub fn lighting_level0_counts(&mut self) -> Result<(u32, u32), String> {
        self.gpu.lighting_level0_counts()
    }

    /// Last frame's cascade GPU times, by level. Waits for that frame.
    pub fn lighting_cascade_times(&mut self) -> crate::CascadeTimes {
        self.gpu.lighting_cascade_times()
    }

    /// Debug/stress upper refresh period: 1, 2, 4, or 10. Default 4.
    pub fn set_cascade_refresh_period(&mut self, period: u32) -> Result<(), String> {
        let mut settings = self.lighting_settings();
        settings.set_key("cascade_refresh_period", &period.to_string())?;
        self.set_lighting_settings(settings);
        Ok(())
    }

    /// Fill scheduler work from the last frame: serial plan iterations, then
    /// the histogram dispatch's group count. Waits for that frame.
    pub fn lighting_fill_compact_work(&mut self) -> [u32; 2] {
        self.gpu.lighting_fill_compact_work()
    }

    /// Last frame: rays, on-screen, remainder, checks, cells committed, live.
    pub fn lighting_fill_ray_split(&mut self) -> [u32; 6] {
        self.gpu.lighting_fill_ray_split()
    }

    /// Last spatial pipeline the product frame bound. 1 is `restir-spatial`
    /// (0–4 neighbours). 2 is `restir-spatial-wide`. 0 before a spatial pass.
    pub fn restir_spatial_bound(&self) -> u8 {
        self.gpu.lighting.restir_spatial_bound
    }

    /// Product frames that missed the reservoir and shaded the labelled exact sum.
    pub fn lighting_restir_prepare_failures(&self) -> u32 {
        self.gpu.lighting_restir_prepare_failures()
    }

    /// The next product prepare shades the labelled exact sum and counts a failure.
    pub fn force_restir_prepare_failure(&mut self, on: bool) {
        self.gpu.force_restir_prepare_failure(on);
    }

    /// Sun-step mark from the last submitted frame. Waits for that frame.
    /// `gpu_sun` is the shader bit. `host_frames` counts frames the CPU took
    /// the small-sun path.
    pub fn lighting_sun_stats(&mut self) -> LightingSunStats {
        self.gpu.lighting_sun_stats()
    }

    /// Individual pipeline durations in registration order. Parallel jobs overlap.
    pub fn pipeline_times(&self) -> Vec<(String, Duration)> {
        self.gpu.pipeline_times.clone()
    }

    /// When on, every frame copies its picture into host memory, so
    /// `read_earlier_frame` can read a frame after the next one is submitted.
    /// Off by default: the copy is a whole picture over the bus each frame.
    pub fn set_keep_pictures(&mut self, on: bool) {
        self.keep_pictures = on;
    }
}

impl genos_window::ShutdownDevice for Renderer {
    fn poll_idle(&mut self) -> bool {
        if let Some(stall) = self.slow_fence.take() {
            // No seat thread. The drain phase's clock includes this wait, and
            // the next seat dispatch records it as the quit gap.
            wait_unpumped(stall);
        }
        self.gpu.poll_idle()
    }

    fn destroy_step(&mut self) -> bool {
        self.gpu.destroy_step()
    }

    fn next_phase(&self) -> &'static str {
        self.gpu.next_shutdown_phase()
    }

    fn plant_slow_fence(&mut self, stall: Duration) {
        self.slow_fence = Some(stall);
    }

    fn release_driver_at_exit(&mut self) {
        self.gpu.release_driver_at_exit();
    }

    fn frames_presented(&self) -> u64 {
        self.gpu.presented
    }
}

/// Wait out `duration` without dispatching the seat.
///
/// A condvar timeout is the wait. `std::thread::sleep` is denied, and this
/// must not run inside `block()`, or the seat thread would hide the stall.
fn wait_unpumped(duration: Duration) {
    if duration.is_zero() {
        return;
    }
    let deadline = Instant::now() + duration;
    let pair = (Mutex::new(()), Condvar::new());
    while Instant::now() < deadline {
        let guard = match pair.0.lock() {
            Ok(guard) => guard,
            Err(poison) => poison.into_inner(),
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        let _ = pair.1.wait_timeout(guard, remaining);
    }
}

/// Host time and device time for one profiled draw.
///
/// `gpu` is `None` until that draw's fence has signaled. It is never a copy of `cpu`.
#[derive(Clone, Copy, Debug)]
pub struct DrawProfile {
    pub cpu: Duration,
    pub gpu: Option<Duration>,
}

/// One axis-aligned rectangle in window pixels. The origin is the top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: [f32; 3],
}

/// A line in window pixels, drawn as a thin quad with the overlay rectangles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenLine {
    pub a: [f32; 2],
    pub b: [f32; 2],
    /// Pixels across.
    pub width: f32,
    pub color: [f32; 3],
}

/// An alpha-blended SDF rounded rectangle, radial glow, or textured RGBA sprite
/// in window pixels (origin top-left).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenQuad {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: [f32; 3],
    pub alpha: f32,
    /// Corner radius in pixels (`>= 0.0` for SDF rounded rect, `< 0.0` for soft radial glow).
    pub radius: f32,
    /// Atlas UV `[u0, v0, u1, v1]` when sampling the overlay sprite atlas, or `None` for SDF shape.
    pub uv: Option<[f32; 4]>,
}

/// CPU-side RGBA8888 sprite sheet uploaded to `overlay.frag` binding 10 on key change.
#[derive(Clone, Debug)]
pub struct OverlayAtlas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub key: u64,
}

#[derive(Clone, Copy)]
struct DrawSpan {
    plants: bool,
    lens_only: u32,
    lens_copies: u32,
    first_copy: u32,
    copies: u32,
    shapes: bool,
    page: usize,
    index_bytes: Option<u64>,
    first: u32,
    count: u32,
    instance: u32,
}

/// Bytes per instance in the SSBO (must match every `struct Instance` in
/// `scene.vert`, `gbuffer.vert`, and `reflections_portal.vert`).
const INSTANCE_REC_BYTES: usize = 144;

struct InstanceRec {
    model: [f32; 16],
    color: [f32; 4],
    /// Colour atlas rect (x, y, w, h). `w == 0` means no texture.
    atlas: [f32; 4],
    normal_atlas: [f32; 4],
    /// x is the alpha cutoff. 0 does not discard.
    extra: [f32; 4],
    /// x = object / transform id for the mover cache (0 = none).
    /// y = top-weight bone id for skinned meshes (0 = use object id).
    ids: [u32; 4],
}

const _: () = assert!(std::mem::size_of::<InstanceRec>() == INSTANCE_REC_BYTES);

fn identity_instance() -> InstanceRec {
    InstanceRec {
        model: crate::world::identity_pose(),
        // w 0: no emitted light (gbuffer.vert).
        color: [1.0, 1.0, 1.0, 0.0],
        atlas: [0.0; 4],
        normal_atlas: [0.0; 4],
        extra: [0.0; 4],
        ids: [0; 4],
    }
}

fn screen_quads(rects: &[ScreenRect]) -> Vec<GpuVertex> {
    let mut verts = Vec::with_capacity(rects.len() * 6);
    for rect in rects {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            continue;
        }
        let x0 = rect.x;
        let y0 = rect.y;
        let x1 = rect.x + rect.w;
        let y1 = rect.y + rect.h;
        let color = rect.color;
        let corner = |x: f32, y: f32| pack::overlay_vertex([x, y, 0.0], color);
        verts.push(corner(x0, y0));
        verts.push(corner(x1, y0));
        verts.push(corner(x1, y1));
        verts.push(corner(x0, y0));
        verts.push(corner(x1, y1));
        verts.push(corner(x0, y1));
    }
    verts
}

/// Each line as two triangles around its segment, `width` pixels across.
fn screen_lines(lines: &[ScreenLine]) -> Vec<GpuVertex> {
    let mut verts = Vec::with_capacity(lines.len() * 6);
    for line in lines {
        let d = [line.b[0] - line.a[0], line.b[1] - line.a[1]];
        let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
        if len <= 1.0e-6 || line.width <= 0.0 || !len.is_finite() {
            continue;
        }
        let h = 0.5 * line.width / len;
        let n = [-d[1] * h, d[0] * h];
        let corner = |p: [f32; 2], s: f32| {
            pack::overlay_vertex([p[0] + n[0] * s, p[1] + n[1] * s, 0.0], line.color)
        };
        let (a0, a1, b0, b1) = (
            corner(line.a, 1.0),
            corner(line.a, -1.0),
            corner(line.b, 1.0),
            corner(line.b, -1.0),
        );
        verts.extend([a0, b0, b1, a0, b1, a1]);
    }
    verts
}

fn screen_quads_ext(quads: &[ScreenQuad]) -> Vec<GpuVertex> {
    let mut verts = Vec::with_capacity(quads.len() * 6);
    for q in quads {
        if q.w <= 0.0 || q.h <= 0.0 || q.alpha <= 0.001 {
            continue;
        }
        let x0 = q.x;
        let y0 = q.y;
        let x1 = q.x + q.w;
        let y1 = q.y + q.h;
        let alpha = q.alpha.clamp(0.0, 1.0);
        if let Some([u0, v0, u1, v1]) = q.uv {
            let shade = -(3.0 + alpha);
            let corner = |x: f32, y: f32, u: f32, v: f32| GpuVertex {
                pos: [x, y, 0.0],
                albedo: q.color,
                normal: [0.0; 3],
                shade,
                uv: [u, v],
                joints: [0; 4],
                weights: [0; 4],
            };
            verts.extend([
                corner(x0, y0, u0, v0),
                corner(x1, y0, u1, v0),
                corner(x1, y1, u1, v1),
                corner(x0, y0, u0, v0),
                corner(x1, y1, u1, v1),
                corner(x0, y1, u0, v1),
            ]);
        } else {
            let hw = q.w * 0.5;
            let hh = q.h * 0.5;
            let shade = -(1.0 + alpha);
            let normal = [hw, hh, q.radius];
            let corner = |x: f32, y: f32, lx: f32, ly: f32| GpuVertex {
                pos: [x, y, 0.0],
                albedo: q.color,
                normal,
                shade,
                uv: [lx, ly],
                joints: [0; 4],
                weights: [0; 4],
            };
            verts.extend([
                corner(x0, y0, -hw, -hh),
                corner(x1, y0, hw, -hh),
                corner(x1, y1, hw, hh),
                corner(x0, y0, -hw, -hh),
                corner(x1, y1, hw, hh),
                corner(x0, y1, -hw, hh),
            ]);
        }
    }
    verts
}

/// Column-major map from pixel space to Vulkan NDC. (0, 0) is the top-left.
fn pixel_matrix(width: f32, height: f32) -> [f32; 16] {
    let mut matrix = [0.0; 16];
    matrix[0] = 2.0 / width.max(1.0);
    matrix[5] = 2.0 / height.max(1.0);
    matrix[10] = 1.0;
    matrix[12] = -1.0;
    matrix[13] = -1.0;
    matrix[15] = 1.0;
    matrix
}

pub(crate) fn extent_needed(old_w: u32, old_h: u32, new_w: u32, new_h: u32) -> bool {
    new_w > 0 && new_h > 0 && (new_w != old_w || new_h != old_h)
}

struct PlantPassCaps {
    supported: bool,
    hiz_supported: bool,
}

impl PlantPassCaps {
    const fn supported(&self) -> bool {
        self.supported
    }
}

#[derive(Default)]
struct LegacyPlantFlag {
    active: bool,
}

#[allow(dead_code)]
struct Gpu {
    diagnostics: diagnostics::Diagnostics,
    get_instance: GetProc,
    get_device: GetProc,
    instance: Handle,
    physical: Handle,
    device: Handle,
    queue: Handle,
    queue_family: u32,
    /// Gather queue. A graphics submit does not wait for this queue.
    compute_queue: Handle,
    compute_family: u32,
    presentation: Option<Presentation>,
    presenter: presenter::Presenter,
    window_owned: bool,
    swapchain: Handle,
    format: i32,
    /// Swapchain color space. sRGB nonlinear until an HDR pair is selected.
    color_space: i32,
    /// Resolved swapchain. SDR until `create_targets` runs.
    hdr_output: crate::hdr_output::HdrSwapchain,
    /// `swapchain_nits` of graphics white for HDR10 and for scRGB.
    pq_white: f64,
    scrgb_white: f64,
    /// `VK_EXT_hdr_metadata` was enabled on the device.
    hdr_metadata: bool,
    native: [u32; 2],
    scale: u32,
    extent_w: u32,
    extent_h: u32,
    /// Swapchain present mode: 0 immediate, 1 mailbox, 2 FIFO.
    present_mode: i32,
    vsync: Option<bool>,
    swap_images: Vec<Handle>,
    color: Image,
    depth: Image,
    framebuffer: Handle,
    host: Buffer,
    /// Alias of `vertices[flight]`. Drop destroys `vertices`, not this copy.
    vertex: Buffer,
    vertices: [Buffer; 2],
    /// Page indices are stable for the lifetime of a resident block.
    shapes: Vec<Buffer>,
    retired_shapes: [Vec<Buffer>; 2],
    shape_upload_bytes: u64,
    shape_copy: Option<(Handle, Handle, Buffer)>,
    /// One instance buffer per frame in flight. The vertex shader reads the
    /// buffer for its flight. A moving box can update the idle flight without
    /// waiting for the frame still on the GPU.
    instance_bufs: [Buffer; 2],
    bone_bufs: [Buffer; 2],
    table_keys: [Vec<u64>; 2],
    skin_cache: skin_cache::Cache,
    skin_draws: skin_draws::Pass,
    draws: Vec<DrawSpan>,
    vertex_count: u32,
    overlay_count: u32,
    render_pass: Handle,
    pipeline: Handle,
    /// Depth only, over the opaque shapes, before `pipeline` (aa_gpu.rs raster_scene).
    depth_pipeline: Handle,
    glass_pipeline: Handle,
    glass_span: (u32, u32),
    overlay_pipeline: Handle,
    wire_pipeline: Handle,
    wire_on: bool,
    /// This frame also copies its picture into host memory, for a readback.
    copy_picture: bool,
    /// Unfilled-on-screen detector. Off does no atomics and no mask copy.
    unfilled: UnfilledControl,
    unfilled_saved: u32,
    last_unfilled: Option<UnfilledStats>,
    unfilled_eye: [f32; 3],
    unfilled_yaw: f32,
    unfilled_pitch: f32,
    /// `--out` from the process arguments. It wins over the environment mirror.
    out_cli: Option<String>,
    /// Directory the next unfilled event is written into.
    debug_out: String,
    layout: Handle,
    pool: Handle,
    cmd: Handle,
    image_ready: Handle,
    render_done: Handle,
    fence: Handle,
    present_index: u32,
    cmds: [Handle; 2],
    fences: [Handle; 2],
    image_readies: [Handle; 2],
    /// Present-wait semaphores, one per swapchain image, indexed by the image
    /// `vkAcquireNextImageKHR` returns. The submit fence does not prove the
    /// presentation engine has finished waiting, so a frames-in-flight semaphore
    /// is still in use when the next submit signals it. `vkDestroySwapchainKHR`
    /// then waits for a present that cannot complete.
    present_sems: Vec<Handle>,
    colors: [Image; 2],
    depths: [Image; 2],
    framebuffers: [Handle; 2],
    hosts: [Buffer; 2],
    flight: usize,
    /// Occluders for audio: the latest scene, written only when audio asks.
    scene_buf: Buffer,
    /// The scene as this frame draws it: lamps, occluders and the view.
    frame_scene: [Buffer; 2],
    /// This frame's scene bytes, written into `frame_scene` once its slot is free.
    frame_bytes: Vec<u8>,
    /// S70C: what the resident scene buffer holds (`frame_scene[0]`, device-local;
    /// `[1]` names the same buffer). A frame copies only the 256-byte blocks that
    /// differ, from the staging buffer, in the frame's command stream.
    scene_shadow: Vec<u8>,
    particle_buf: Buffer,
    overlay_atlas_buf: Buffer,
    overlay_atlas_key: u64,
    /// Device-local atlases the fragment shader loads (bindings 4 and 7).
    /// The transfer queue copies a resident mip and blits it here. The CPU
    /// does not write these texels.
    sampled_color: Image,
    sampled_normal: Image,
    sampled_size: [(u32, u32); 2],
    sampled_layout: [u32; 2],
    sampled_cleared: [bool; 2],
    /// `VkFormat` of the two sampled atlases. 37 is RGBA8.
    sampled_format: [i32; 2],
    sampled_mips: [u32; 2],
    /// Nearest sampler for texelFetch of the atlases.
    atlas_sampler: Handle,
    /// AtlasMode, binding 1.
    atlas_mode: Buffer,
    atlas_linear: u32,
    atlas_lod: [u32; 2],
    plant_hiz: plant_hiz::HiZ,
    nanite_pass: nanite_pass::NanitePass,
    nanite_frame: Option<crate::nanite_world::NaniteFrameUpload>,
    nanite_skip_instance: Vec<bool>,
    plant_pass: PlantPassCaps,
    plant_draw_limit: u32,
    plants: LegacyPlantFlag,
    /// The device enabled `textureCompressionBC`.
    bc_textures: bool,
    nanite_caps: crate::nanite_raster::DeviceRasterCaps,
    draw_indirect_count: bool,
    /// One texel copied from the colour atlas by the transfer. The CPU never
    /// stores a mip byte here.
    atlas_readback: Buffer,
    /// The same texel copied from the device page that was blitted. The CPU
    /// never stores a mip byte here either.
    page_readback: Buffer,
    material_key: u64,
    normal_key: u64,
    /// Keys of [`crate::world::World::stream_textures`], in register order.
    stream_keys: Vec<u64>,
    /// Mip chains registered with the streamer. Parallel to its texture indices.
    stream_sources: Vec<StreamSource>,
    /// Device images that received a real transfer copy.
    stream_pages: Vec<StreamPage>,
    preview_materials: bool,
    saved_materials: std::cell::Cell<Option<Box<preview_materials::Saved>>>,
    /// Signalled by a transfer submit the next graphics submit must see.
    transfer_done: Handle,
    /// The graphics submit waits on `transfer_done` once.
    transfer_wait: bool,
    /// Mesh SDF instances for the software tracer (mesh_field.rs; binding 5).
    /// The shadow covers mutable records. Immutable landscape trees follow
    /// them on the device and share the world's storage until upload.
    mesh_field: Buffer,
    mesh_field_cap: u64,
    instance_trees: crate::landscape::InstanceTrees,
    mesh_field_key: u64,
    mesh_field_layout: u64,
    landscape_pending: Vec<std::sync::Arc<[u32]>>,
    landscape_layout: (u64, usize, usize),
    mesh_field_shadow: Vec<u8>,
    mesh_field_dirty: Vec<(usize, usize)>,
    /// GI frame path (lighting_gpu.rs).
    lighting: Lighting,
    /// The cone-traced cascades (experimental, `cone_gpu.rs`).
    cone: ConeGpu,
    /// Fragment shader for the next raster pipeline built, instead of overlay.frag.
    frag_override: Option<&'static [u8]>,
    /// The vertex shader the next raster pipeline uses instead of scene.vert.
    vert_override: Option<&'static [u8]>,
    /// Pipeline layout for the next raster pipeline. Null uses `layout`.
    layout_override: Handle,
    /// Render pass for the next raster pipeline. Null uses `render_pass`.
    pipe_pass: Handle,
    /// Depth write for the next raster pipeline. `None` follows the depth test.
    depth_write_force: Option<bool>,
    /// The next raster pipeline passes only at the depth the depth pass wrote
    /// (EQUAL) and writes none. The G-buffer pass sets it: its fragment shader
    /// has early tests, so a LESS_OR_EQUAL pass that wrote depth stored the
    /// depth of a masked hole before the shader discarded it, and the surface
    /// behind the hole then failed the test and left an empty record.
    depth_equal_only: bool,
    /// How long each pipeline took to build.
    pipeline_times: Vec<(String, Duration)>,
    /// Driver pipeline cache, persisted across launches.
    pipeline_cache: Handle,
    pipeline_cache_disk: pipeline_cache::DiskCache,
    desc_layout: Handle,
    desc_pool: Handle,
    /// Raster set of the frame being recorded: `raster_sets[flight]`.
    desc_set: Handle,
    raster_sets: [Handle; 2],
    /// Command pool on the compute family (the async light cache rounds).
    compute_pool: Handle,
    /// Clear colour of the picture: the sky's radiance through the tone curve, so a
    /// pixel that meets nothing shows the light a ray that leaves the scene brings.
    background: [f32; 3],
    audio_rays: Buffer,
    audio_gains: Buffer,
    audio_desc_layout: Handle,
    audio_desc_pool: Handle,
    audio_set: Handle,
    audio_layout: Handle,
    audio_pipe: Handle,
    audio_cmd: Handle,
    audio_fence: Handle,
    /// Lazy `media_check.comp` dispatch. Absent until the parity test asks.
    media_check: Option<media_check::Pipe>,
    /// Last `media_check.comp` timestamp span, milliseconds. `None` before a dispatch.
    media_ms: Option<f64>,
    /// Workgroups for the next media dispatch. The parity check uses 1.
    media_groups: u32,
    /// Stage-1 particle buffers. Absent until an emitter dispatches.
    particle_pass: Option<particle_pass::Pass>,
    /// The emitter the next compute step runs. None skips the dispatch.
    effect_bytes: Vec<u8>,
    effect_frame: Option<crate::effects::Frame>,
    particle_job: Option<particle_pass::Job>,
    /// Seconds for the next particle step. Zero does not integrate or emit.
    particle_dt: f32,
    /// Seconds since the previous frame. Auto exposure and the look transition
    /// step by it. 1/60 until [`Renderer::set_frame_dt`] is called.
    frame_dt: f32,
    /// Skip-dead or skip-indirect mutation. None is the specified step.
    particle_fault: crate::particle_sim::ParticleFault,
    /// The 4-byte sync witness. Off in a shipping recording. Tests turn it on.
    particle_sync_witness: bool,
    /// Depth samples uploaded for the next step. Empty skips collision.
    particle_depth: Vec<f32>,
    /// Width and height of `particle_depth`.
    particle_depth_size: (u32, u32),
    /// Last completed particle step.
    particle_stats: crate::particle_sim::ParticleStats,
    /// This frame's command buffer wrote particle timestamps.
    particle_stamped: bool,
    /// The keep pass already drew this frame's particles.
    particle_drawn: bool,
    /// Flight whose compute was recorded into the command buffer just submitted.
    particle_submitted: usize,
    /// This slot's timestamp queries belong to a submission whose fence has been waited.
    particle_query_ready: [bool; 2],
    /// This slot's compute wrote timestamps that no fence wait has collected yet.
    particle_stamps_pending: [bool; 2],
    /// View-projection used by the flight that stored scene depth.
    particle_view_proj: [[f32; 16]; 2],
    monitor: Option<crate::monitor::Frame>,
    scope_mask: Option<crate::scope::ScopeMask>,
    /// The scope portal's fragment push words for this frame (`scope_portal.glsl`).
    scope_portal: [u32; crate::scope::PORTAL_WORDS],
    /// The scope lens's display-pass push words for this frame (`scope_lens.glsl`).
    scope_lens: [u32; crate::scope::LENS_WORDS],
    /// The lens history (`scope_gpu.rs`): a storage buffer, made on first use.
    lens_hist: Buffer,
    /// Only under the `scope_one_view` knockout: a lens image.
    lens_knock: Image,
    /// That flight stored the scene depth image for a later sample.
    particle_depth_retained: [bool; 2],
    /// This frame's scene pass stores depth instead of discarding it.
    store_scene_depth: bool,
    /// Measurement hook. Waits the other flight on the CPU before particle recording.
    particle_cpu_fence: bool,
    /// Froxel targets, pipelines, and the standalone command buffer.
    froxel: Option<fog::Targets>,
    /// What the next frame's froxel pass runs. None skips the pass.
    froxel_frame: Option<fog::FrameJob>,
    /// Last froxel timestamp span, milliseconds. Zero before a dispatch.
    froxel_pass_ms: f64,
    /// Bytes of the live froxel allocation. Zero when the pass is off.
    froxel_vram: u64,
    /// The frame command buffer wrote froxel timestamps that have not been read.
    froxel_pending: bool,
    /// This frame's `record_froxel` copied columns and wrote the compose header.
    froxel_wrote: bool,
    submit_pending: bool,
    /// Frame-slot fence has a submit that has not been waited. A reset fence
    /// with no submit stays false: polling it would wait forever.
    flight_live: [bool; 2],
    /// Test hook. The next acquire resets the fence and returns out of date
    /// without submitting, which is the hang the live check exists for.
    fail_next_acquire: bool,
    /// Live flights were waited and the device idled before this teardown frees.
    teardown_drained: std::cell::Cell<bool>,
    /// A buffer or image was freed during teardown before that drain.
    freed_before_drain: std::cell::Cell<bool>,
    /// Non-null buffers and images freed after the drain. Zero means the
    /// lighting step freed nothing the test can see.
    teardown_frees: std::cell::Cell<u32>,
    /// Queued presents or offscreen draws.
    presented: u64,
    /// The lifecycle is draining and destroying. Lighting waits must not block.
    lifecycle_release: bool,
    /// The instance has been destroyed, or quit left it for process exit.
    torn_down: bool,
    /// Quit will `_exit` and must not wait in `vkDestroyDevice` or
    /// `vkDestroyInstance`. Those two calls share one lavapipe teardown wait.
    exit_release: bool,
    /// 0 yields, 1 destroys lighting, 2 destroys the swapchain, 3 releases
    /// images and pipelines, 4 destroys the surface, 5 the device, then the instance.
    teardown: u8,
    /// The drain submits have been queued.
    shutdown_armed: bool,
    /// Fence for the graphics-queue drain submit.
    shutdown_fence: Handle,
    /// Fence for the compute-queue drain submit, when that queue is distinct.
    shutdown_compute: Handle,
    shutdown_present: Handle,
    max_storage_range: u32,
    max_image_2d: u32,
    atlas_layout: [atlas::Layout; 2],
    timestamp_period: f32,
    timestamp_bits: u32,
    gpu_kind: GpuKind,
    query_pool: Handle,
    /// Two timestamps per frame, bloom start and display end. Independent of `--gpu-times`.
    hdr_time_pool: Handle,
    /// `--gpu-times N`, or `GENOS_GPU_TIMES` when that argument was omitted:
    /// per-pass GPU times of every frame and light build,
    /// averaged and printed every `frames` frames ([`GPU_TIMES_FRAMES`] by default).
    gpu_times: Option<Box<GpuTimes>>,
    profile: Option<String>,
    demand_cache: crate::material_stream::DemandCache,
    profile_submit: bool,
    stamp_pending: [bool; 2],
    inflight: VecDeque<usize>,
    ready: VecDeque<Duration>,
    submitted_slot: Option<usize>,
    antialias: Antialias,
    defocus: f32,
    /// Last known layout of each flight's color image. `0` is undefined. `6` is transfer source.
    color_layout: [u32; 2],
    keep_pass: Handle,
    /// Scene pass that stores depth for the next frame's particle collision.
    render_pass_store: Handle,
    /// Keep pass that loads and stores that depth. The default keep pass discards it.
    keep_pass_store: Handle,
    aa_src: [Buffer; 2],
    aa_dst: [Buffer; 2],
    aa_desc_layout: Handle,
    aa_layout: Handle,
    aa_fxaa: Handle,
    temporal: Temporal,
    aa_pool: Handle,
    aa_sets: [Handle; 2],
    /// Mirror views, water surfaces and the grade buffer.
    reflection: ReflectionGpu,
    fns: Fns,
    memory_props: MemProps,
    /// Upload buffers that went to device-local memory, and all upload buffers.
    upload_local: std::cell::Cell<[u32; 2]>,
    /// `VkMemoryPropertyFlags` of the type the last `alloc` bound.
    last_memory_flags: std::cell::Cell<u32>,
    /// Device allocations to fail with out-of-device-memory before the driver.
    fail_device_allocs: std::cell::Cell<u32>,
    /// Device bytes allocated minus the bytes passed to the free that calls
    /// the driver. Bookkeeping that drops a mip without that free does not move.
    device_bytes: std::cell::Cell<u64>,
    /// Dedicated transfer queue when the device has one, otherwise the graphics queue.
    transfer_queue: Handle,
    transfer_family: u32,
    transfer_pool: Handle,
    transfer_cmd: Handle,
    transfer_fence: Handle,
    transfer_busy: bool,
    transfer_staging: Option<(Buffer, u64)>,
    transfer_bytes: u64,
    transfer_submitted: Option<Instant>,
    materials: genos_load::MaterialSettings,
    vram: genos_load::VramBudget,
    streamer: genos_load::Streamer,
    non_texture_extra: u64,
    budget_tick: u32,
    cached_budget: u64,
    cached_usage: u64,
    /// `(heapBudget, heapUsage)` in place of the device query.
    heap_override: Option<(u64, u64)>,
    budget_extension: bool,
    memory_budget_query: Option<FnMemProps>,
    /// Milliseconds the last draw call took, for the streamer's budget.
    draw_ms: Option<f32>,
    /// Host staging for device uploads. One slot per reused command buffer.
    /// Reset when that buffer's fence has retired, so the copy memory is not
    /// allocated again each frame.
    stage: stage::StageSet,
}

struct Image {
    image: Handle,
    view: Handle,
    memory: Handle,
}

struct Buffer {
    buffer: Handle,
    memory: Handle,
    /// `VkMemoryRequirements.size`. At least the size asked for, and a multiple of `align`.
    size: u64,
    /// `VkMemoryRequirements.alignment`. Zero on an empty buffer.
    align: u64,
}

struct StreamSource {
    index: usize,
    color: bool,
    /// This chain is the image the fragment shader fetches.
    sampled: bool,
    original: [u32; 2],
    chain: crate::material_stream::Chain,
    /// Mip last copied into the device atlas. `None` until the first copy.
    shown: Option<u32>,
}

struct StreamPage {
    index: usize,
    level: u32,
    image: Handle,
    memory: Handle,
    bytes: u64,
    type_bits: u32,
    copied: bool,
    /// Layout after the last transfer command that touched this image.
    layout: u32,
}

/// Device mip image after the staging copy. [`Gpu::publish_resident`] is the
/// only atlas write, and it accepts this handle rather than a buffer.
struct ResidentPage {
    image: Handle,
    width: u32,
    height: u32,
}

struct UnboundImage {
    image: Handle,
    bytes: u64,
    type_bits: u32,
}

#[derive(Clone, Copy)]
struct MemProps {
    count: u32,
    types: [u32; 32],
    device_local_bytes: u64,
}

#[allow(dead_code)]
#[derive(Clone, Copy)]
struct Fns {
    destroy_instance: FnDestroy,
    destroy_device: FnDestroy,
    create_image_view: FnCreateView,
    destroy_image_view: Fn2,
    create_shader: FnShader,
    destroy_shader: Fn2,
    create_layout: FnLayout,
    destroy_layout: Fn2,
    create_render_pass: FnRenderPass,
    destroy_render_pass: Fn2,
    create_pipelines: FnPipelines,
    create_pipeline_cache: FnPool,
    destroy_pipeline_cache: Fn2,
    get_pipeline_cache_data: FnCacheData,
    destroy_pipeline: Fn2,
    create_framebuffer: FnFramebuffer,
    destroy_framebuffer: Fn2,
    create_pool: FnPool,
    destroy_pool: Fn2,
    alloc_cmd: FnAllocCmd,
    begin_cmd: FnBegin,
    end_cmd: FnCmdResult,
    reset_cmd: FnReset,
    cmd_begin_rp: FnBeginRp,
    cmd_end_rp: FnCmd,
    cmd_bind_pipe: FnBindPipe,
    cmd_bind_vb: FnBindVb,
    cmd_bind_index: unsafe extern "system" fn(Handle, Handle, u64, u32),
    cmd_draw_indexed: unsafe extern "system" fn(Handle, u32, u32, u32, i32, u32),
    cmd_draw: FnDraw,
    cmd_draw_indirect: FnDrawIndirect,
    cmd_draw_indexed_indirect: FnDrawIndirect,
    cmd_push: FnPush,
    cmd_viewport: FnViewport,
    cmd_scissor: FnScissor,
    cmd_barrier: FnBarrier,
    cmd_copy_image: FnCopyImage,
    cmd_copy_to_buffer: FnCopyBuf,
    cmd_copy_buffer: FnCopyBuffer,
    cmd_copy_to_image: FnCopyToImage,
    cmd_blit: FnBlit,
    cmd_clear_color: FnClearColor,
    create_sem: FnCreateSem,
    destroy_sem: Fn2,
    create_sampler: FnCreateSem,
    destroy_sampler: Fn2,
    create_fence: FnFence,
    destroy_fence: Fn2,
    wait_fences: FnWait,
    reset_fences: FnResetFences,
    queue_submit: FnSubmit,
    fence_status: FnFenceStatus,
    cmd_bind_set: FnBindSet,
    cmd_dispatch: FnDispatch,
    cmd_dispatch_indirect: FnDispatchIndirect,
    cmd_update_buffer: FnUpdateBuffer,
    cmd_fill_buffer: FnFillBuffer,
    update_desc: FnUpdateDesc,
    create_desc_layout: FnDescLayout,
    destroy_desc_layout: Fn2,
    create_desc_pool: FnDescPool,
    destroy_desc_pool: Fn2,
    alloc_desc: FnAllocDesc,
    create_compute: FnPipelines,
    device_wait: FnDevice,
    create_buffer: FnBuffer,
    destroy_buffer: Fn2,
    buffer_reqs: FnBufReq,
    alloc_mem: FnAlloc,
    free_mem: Fn2,
    bind_buffer: FnBindBuf,
    map_mem: FnMap,
    unmap_mem: FnUnmap,
    create_image: FnImage,
    destroy_image: Fn2,
    image_reqs: FnImgReq,
    bind_image: FnBindImg,
    enumerate_devices: FnEnumDev,
    queue_families: FnQueues,
    mem_props: FnMemProps,
    create_query_pool: FnQueryPool,
    destroy_query_pool: Fn2,
    cmd_reset_query: FnResetQuery,
    cmd_write_timestamp: FnWriteTs,
    get_query_results: FnGetQuery,
}

type GetProc = unsafe extern "system" fn(Handle, *const c_char) -> Pfn;
type FnDestroy = unsafe extern "system" fn(Handle, *const c_void);
type Fn2 = unsafe extern "system" fn(Handle, Handle, *const c_void);
type FnDevice = unsafe extern "system" fn(Handle) -> VkResult;
type FnQueryPool =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnResetQuery = unsafe extern "system" fn(Handle, Handle, u32, u32);
type FnWriteTs = unsafe extern "system" fn(Handle, u32, Handle, u32);
type FnGetQuery =
    unsafe extern "system" fn(Handle, Handle, u32, u32, usize, *mut c_void, u64, u32) -> VkResult;
type FnCmd = unsafe extern "system" fn(Handle);
type FnUpdateBuffer = unsafe extern "system" fn(Handle, Handle, u64, u64, *const c_void);
type FnFillBuffer = unsafe extern "system" fn(Handle, Handle, u64, u64, u32);
type FnCmdResult = unsafe extern "system" fn(Handle) -> VkResult;
type FnCreateDevice =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnGetQueue = unsafe extern "system" fn(Handle, u32, u32, *mut Handle);
type FnWayland =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnSupport = unsafe extern "system" fn(Handle, u32, Handle, *mut u32) -> VkResult;
type FnCaps = unsafe extern "system" fn(Handle, Handle, *mut u8) -> VkResult;
type FnCount = unsafe extern "system" fn(Handle, Handle, *mut u32, *mut u8) -> VkResult;
type FnSwapchain =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnAcquire =
    unsafe extern "system" fn(Handle, Handle, u64, Handle, Handle, *mut u32) -> VkResult;
type FnPresent = unsafe extern "system" fn(Handle, *const u8) -> VkResult;
type FnCreateView =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnShader =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnLayout =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnRenderPass =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnPipelines = unsafe extern "system" fn(
    Handle,
    Handle,
    u32,
    *const u8,
    *const c_void,
    *mut Handle,
) -> VkResult;
type FnCacheData = unsafe extern "system" fn(Handle, Handle, *mut usize, *mut u8) -> VkResult;
type FnFramebuffer =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnPool = unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnAllocCmd = unsafe extern "system" fn(Handle, *const u8, *mut Handle) -> VkResult;
type FnBegin = unsafe extern "system" fn(Handle, *const u8) -> VkResult;
type FnReset = unsafe extern "system" fn(Handle, u32) -> VkResult;
type FnBeginRp = unsafe extern "system" fn(Handle, *const u8, u32);
type FnBindPipe = unsafe extern "system" fn(Handle, u32, Handle);
type FnBindVb = unsafe extern "system" fn(Handle, u32, u32, *const Handle, *const u64);
type FnDraw = unsafe extern "system" fn(Handle, u32, u32, u32, u32);
type FnDrawIndirect = unsafe extern "system" fn(Handle, Handle, u64, u32, u32);
type FnPush = unsafe extern "system" fn(Handle, Handle, u32, u32, u32, *const c_void);
type FnViewport = unsafe extern "system" fn(Handle, u32, u32, *const f32);
type FnScissor = unsafe extern "system" fn(Handle, u32, u32, *const i32);
type FnBarrier = unsafe extern "system" fn(
    Handle,
    u32,
    u32,
    u32,
    u32,
    *const c_void,
    u32,
    *const c_void,
    u32,
    *const u8,
);
type FnCopyImage = unsafe extern "system" fn(Handle, Handle, i32, Handle, i32, u32, *const u8);
type FnCopyBuf = unsafe extern "system" fn(Handle, Handle, i32, Handle, u32, *const u8);
type FnCopyBuffer = unsafe extern "system" fn(Handle, Handle, Handle, u32, *const u8);
type FnCopyToImage = unsafe extern "system" fn(Handle, Handle, Handle, i32, u32, *const u8);
type FnBlit = unsafe extern "system" fn(Handle, Handle, i32, Handle, i32, u32, *const u8, u32);
type FnClearColor = unsafe extern "system" fn(Handle, Handle, i32, *const u8, u32, *const u8);
type FnCreateSem =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnFence = unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnWait = unsafe extern "system" fn(Handle, u32, *const Handle, u32, u64) -> VkResult;
type FnResetFences = unsafe extern "system" fn(Handle, u32, *const Handle) -> VkResult;
type FnSubmit = unsafe extern "system" fn(Handle, u32, *const u8, Handle) -> VkResult;
type FnFenceStatus = unsafe extern "system" fn(Handle, Handle) -> VkResult;
type FnBindSet =
    unsafe extern "system" fn(Handle, u32, Handle, u32, u32, *const Handle, u32, *const u32);
type FnDispatch = unsafe extern "system" fn(Handle, u32, u32, u32);
type FnDispatchIndirect = unsafe extern "system" fn(Handle, Handle, u64);
type FnUpdateDesc = unsafe extern "system" fn(Handle, u32, *const u8, u32, *const u8);
type FnDescLayout =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnDescPool =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnAllocDesc = unsafe extern "system" fn(Handle, *const u8, *mut Handle) -> VkResult;
type FnBuffer =
    unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnBufReq = unsafe extern "system" fn(Handle, Handle, *mut u8);
type FnAlloc = unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnBindBuf = unsafe extern "system" fn(Handle, Handle, Handle, u64) -> VkResult;
type FnMap = unsafe extern "system" fn(Handle, Handle, u64, u64, u32, *mut *mut c_void) -> VkResult;
type FnUnmap = unsafe extern "system" fn(Handle, Handle);
type FnImage = unsafe extern "system" fn(Handle, *const u8, *const c_void, *mut Handle) -> VkResult;
type FnImgReq = unsafe extern "system" fn(Handle, Handle, *mut u8);
type FnBindImg = unsafe extern "system" fn(Handle, Handle, Handle, u64) -> VkResult;
type FnEnumDev = unsafe extern "system" fn(Handle, *mut u32, *mut Handle) -> VkResult;
type FnQueues = unsafe extern "system" fn(Handle, *mut u32, *mut u8);
type FnMemProps = unsafe extern "system" fn(Handle, *mut u8);

impl Gpu {
    #[allow(
        clippy::disallowed_methods,
        reason = "TODO(lint-2026-10-14): read the config struct or a CLI flag, not the environment. docs/LINT_RULES.md"
    )]
    fn open(
        window: Option<(Handle, Handle)>,
        width: u32,
        height: u32,
        opening: &[ScreenRect],
        metrics: bool,
        cache: Option<&std::path::Path>,
    ) -> Result<Self, String> {
        unsafe {
            let get_instance = load_instance_proc()?;
            let enumerate_ext: unsafe extern "system" fn(
                *const c_void,
                *mut u32,
                *mut u8,
            ) -> VkResult = transmute(get_instance(
                std::ptr::null_mut(),
                b"vkEnumerateInstanceExtensionProperties\0".as_ptr() as *const c_char,
            ));
            let create_instance: unsafe extern "system" fn(
                *const u8,
                *const c_void,
                *mut Handle,
            ) -> VkResult = transmute(get_instance(
                std::ptr::null_mut(),
                b"vkCreateInstance\0".as_ptr() as *const c_char,
            ));

            let mut ext_count = 0u32;
            check(
                enumerate_ext(std::ptr::null(), &mut ext_count, std::ptr::null_mut()),
                "extensions",
            )?;
            let mut inst_listed = vec![0u8; ext_count as usize * 260];
            if ext_count > 0 {
                check(
                    enumerate_ext(std::ptr::null(), &mut ext_count, inst_listed.as_mut_ptr()),
                    "instance extension list",
                )?;
            }
            let props2_ext = b"VK_KHR_get_physical_device_properties2\0";
            let has_props2 = extension_listed(
                &inst_listed,
                ext_count,
                b"VK_KHR_get_physical_device_properties2",
            );
            let mut ext_ptrs = Vec::new();
            if window.is_some() {
                ext_ptrs.push(c"VK_KHR_surface".as_ptr());
                ext_ptrs.push(surface_extension_name().as_ptr().cast());
                if extension_listed(&inst_listed, ext_count, b"VK_EXT_swapchain_colorspace") {
                    ext_ptrs.push(c"VK_EXT_swapchain_colorspace".as_ptr());
                }
            }
            if has_props2 {
                ext_ptrs.push(props2_ext.as_ptr() as *const c_char);
            }
            if let Some(extra) = extra_instance_extension() {
                ext_ptrs.push(extra.as_ptr() as *const c_char);
            }
            let app_name = b"genos-camera\0";
            #[repr(C)]
            struct AppInfo {
                s_type: i32,
                next: *const c_void,
                name: *const c_char,
                app_version: u32,
                engine: *const c_char,
                engine_version: u32,
                api: u32,
            }
            let app = AppInfo {
                s_type: 0,
                next: std::ptr::null(),
                name: app_name.as_ptr() as *const c_char,
                app_version: 1,
                engine: app_name.as_ptr() as *const c_char,
                engine_version: 1,
                api: nanite_caps::instance_api_version(get_instance, if native_library(Antialias::Fsr).is_some() || native_library(Antialias::Dlaa).is_some() { API_VERSION | (2 << 12) } else { API_VERSION }),
            };
            #[repr(C)]
            struct InstInfo {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                app: *const AppInfo,
                enabled_layers: u32,
                layer_names: *const *const c_char,
                enabled_exts: u32,
                ext_names: *const *const c_char,
            }
            let info = InstInfo {
                s_type: 1,
                next: std::ptr::null(),
                flags: instance_flags(),
                app: &app,
                enabled_layers: 0,
                layer_names: std::ptr::null(),
                enabled_exts: u32::try_from(ext_ptrs.len()).unwrap_or(0),
                ext_names: ext_ptrs.as_ptr(),
            };
            let mut instance = std::ptr::null_mut();
            check(
                create_instance(
                    &info as *const InstInfo as *const u8,
                    std::ptr::null(),
                    &mut instance,
                ),
                "vkCreateInstance",
            )?;
            let load = |name: &[u8]| get_instance(instance, name.as_ptr() as *const c_char);

            let enumerate_devices: FnEnumDev = transmute(load(b"vkEnumeratePhysicalDevices\0"));
            let queue_families: FnQueues =
                transmute(load(b"vkGetPhysicalDeviceQueueFamilyProperties\0"));
            let mem_props: FnMemProps = transmute(load(b"vkGetPhysicalDeviceMemoryProperties\0"));
            let create_device: FnCreateDevice = transmute(load(b"vkCreateDevice\0"));
            let get_device: GetProc = transmute(load(b"vkGetDeviceProcAddr\0"));
            let destroy_instance: FnDestroy = transmute(load(b"vkDestroyInstance\0"));
            let mut startup = OpeningInstance {
                instance,
                destroy_instance,
                presentation: None,
            };

            let mut dev_count = 0u32;
            check(
                enumerate_devices(instance, &mut dev_count, std::ptr::null_mut()),
                "devices",
            )?;
            if dev_count == 0 {
                return Err("no Vulkan physical device".into());
            }
            let mut devices = vec![std::ptr::null_mut(); dev_count as usize];
            check(
                enumerate_devices(instance, &mut dev_count, devices.as_mut_ptr()),
                "device list",
            )?;

            if let Some((display, native)) = window {
                startup.presentation = Some(Presentation::open(get_instance, instance, display, native)?);
            }

            let get_props: unsafe extern "system" fn(Handle, *mut u8) =
                transmute(load(b"vkGetPhysicalDeviceProperties\0"));
            let mut chosen = None;
            for physical in devices {
                let mut family_count = 0u32;
                queue_families(physical, &mut family_count, std::ptr::null_mut());
                let mut families = vec![0u8; family_count as usize * 24];
                queue_families(physical, &mut family_count, families.as_mut_ptr());
                for index in 0..family_count {
                    let base = index as usize * 24;
                    let flags = u32::from_ne_bytes(families[base..base + 4].try_into().unwrap());
                    let timestamp_bits =
                        u32::from_ne_bytes(families[base + 8..base + 12].try_into().unwrap());
                    if flags & 0x3 != 0x3 {
                        continue;
                    }
                    if let Some(presentation) = startup.presentation {
                        let mut supported = 0u32;
                        check(
                            (presentation.surface_support)(physical, index, presentation.surface, &mut supported),
                            "present support",
                        )?;
                        if supported == 0 {
                            continue;
                        }
                    }
                    chosen = Some((physical, index, timestamp_bits, families, family_count));
                    break;
                }
                if chosen.is_some() {
                    break;
                }
            }
            let Some((physical, queue_family, timestamp_bits, families, family_count)) = chosen
            else {
                return Err(if window.is_some() {
                    "no graphics and compute queue can present".into()
                } else {
                    "no graphics and compute queue".into()
                });
            };
            let mut compute_family = queue_family;
            for index in 0..family_count {
                let base = index as usize * 24;
                let flags = u32::from_ne_bytes(families[base..base + 4].try_into().unwrap());
                // Compute without graphics can run the gather beside the picture.
                if flags & 0x1 == 0 && flags & 0x2 != 0 {
                    compute_family = index;
                    break;
                }
            }
            let gfx_queues = u32::from_ne_bytes(
                families[queue_family as usize * 24 + 4..queue_family as usize * 24 + 8]
                    .try_into()
                    .unwrap(),
            );
            let mut prop_bytes = vec![0u8; 1024];
            get_props(physical, prop_bytes.as_mut_ptr());
            // VkPhysicalDeviceProperties.deviceType sits at byte 16.
            let gpu_kind = GpuKind::from_vk_device_type(u32::from_ne_bytes(
                prop_bytes[16..20].try_into().unwrap(),
            ));
            let timestamp_flag = u32::from_ne_bytes(prop_bytes[716..720].try_into().unwrap());
            let mut timestamp_period = f32::from_ne_bytes(prop_bytes[720..724].try_into().unwrap());
            if timestamp_flag == 0
                || timestamp_bits == 0
                || !(timestamp_period > 0.0 && timestamp_period < 10_000.0)
            {
                timestamp_period = 0.0;
            }

            let mut raw_props = [0u8; 4 + 32 * 8 + 4 + 16 * 16];
            mem_props(physical, raw_props.as_mut_ptr());
            let memory_props = parse_mem_props(&raw_props);

            // The streaming submit blits mips into the atlas (vkCmdBlitImage) and
            // can clear it (vkCmdClearColorImage) and hand it to fragment stages. All need a graphics
            // queue. A transfer-only family (NVIDIA family 1) cannot run them: the
            // submit faults and its fence never signals, so `wait_fence` blocked
            // forever. Streaming stays on the graphics family.
            let transfer_family = queue_family;
            let priorities = [1.0f32, 0.0f32, 1.0f32];
            #[repr(C)]
            struct QueueInfo {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                family: u32,
                count: u32,
                priorities: *const f32,
            }
            let separate = compute_family != queue_family;
            let mut queue_infos = [
                QueueInfo {
                    s_type: 2,
                    next: std::ptr::null(),
                    flags: 0,
                    family: queue_family,
                    count: 1,
                    priorities: priorities.as_ptr(),
                },
                QueueInfo {
                    s_type: 2,
                    next: std::ptr::null(),
                    flags: 0,
                    family: compute_family,
                    count: 1,
                    priorities: priorities.as_ptr().add(1),
                },
                QueueInfo {
                    s_type: 2,
                    next: std::ptr::null(),
                    flags: 0,
                    family: transfer_family,
                    count: 1,
                    priorities: priorities.as_ptr().add(2),
                },
            ];
            let queue_info_count = if separate {
                2
            } else if gfx_queues >= 2 {
                queue_infos[0].count = 2;
                1
            } else {
                1
            };
            // Use another queue in the same present-capable family. The
            // swapchain images stay in that family and need no ownership transfer.
            let present_index = queue_infos[0].count;
            let dedicated = window.is_some() && gfx_queues > present_index
                && surface_extension_name() == b"VK_KHR_wayland_surface\0";
            if dedicated {
                queue_infos[0].count += 1;
            }
            let enumerate_device_ext: unsafe extern "system" fn(
                Handle,
                *const c_char,
                *mut u32,
                *mut u8,
            ) -> VkResult = transmute(load(b"vkEnumerateDeviceExtensionProperties\0"));
            let mut dev_ext_count = 0u32;
            check(
                enumerate_device_ext(
                    physical,
                    std::ptr::null(),
                    &mut dev_ext_count,
                    std::ptr::null_mut(),
                ),
                "device extensions",
            )?;
            let mut dev_listed = vec![0u8; dev_ext_count as usize * 260];
            if dev_ext_count > 0 {
                check(
                    enumerate_device_ext(
                        physical,
                        std::ptr::null(),
                        &mut dev_ext_count,
                        dev_listed.as_mut_ptr(),
                    ),
                    "device extension list",
                )?;
            }
            let budget_query_ptr = load(if has_props2 {
                b"vkGetPhysicalDeviceMemoryProperties2KHR\0"
            } else {
                b"vkGetPhysicalDeviceMemoryProperties2\0"
            });
            let budget_extension =
                extension_listed(&dev_listed, dev_ext_count, b"VK_EXT_memory_budget")
                    && !budget_query_ptr.is_null();
            let memory_budget_query = if budget_extension {
                Some(transmute::<FnMemProps>(budget_query_ptr))
            } else {
                None
            };
            // VkPhysicalDeviceFeatures: fragmentStoresAndAtomics (26), geometryShader (4,
            // gl_PrimitiveID in vis_hw), textureCompressionBC (22), shaderInt64 (40).
            type FnFeatures = unsafe extern "system" fn(Handle, *mut u32);
            let get_features: FnFeatures = transmute(load(b"vkGetPhysicalDeviceFeatures\0"));
            let mut have = [0u32; 55];
            get_features(physical, have.as_mut_ptr());
            let mut features = [0u32; 55];
            features[4] = have[4];
            features[26] = 1;
            if native_library(Antialias::Fsr).is_some() {
                features[29] = have[29]; // shaderStorageImageExtendedFormats
                features[32] = have[32]; // shaderStorageImageWriteWithoutFormat
            }
            features[9] = have[9]; // multiDrawIndirect
            features[10] = have[10]; // drawIndirectFirstInstance
            let bc_textures = have[22] != 0;
            if bc_textures {
                features[22] = 1;
            }
            if have[40] != 0 {
                features[40] = 1;
            }
            let swap_ext = b"VK_KHR_swapchain\0";
            let budget_ext = b"VK_EXT_memory_budget\0";
            let hdr_meta_ext = b"VK_EXT_hdr_metadata\0";
            let mut dev_exts = Vec::new();
            if window.is_some() {
                dev_exts.push(swap_ext.as_ptr().cast::<c_char>());
            }
            if budget_extension {
                dev_exts.push(budget_ext.as_ptr() as *const c_char);
            }
            let hdr_meta = window.is_some()
                && device_extension_present(get_instance, instance, physical, b"VK_EXT_hdr_metadata");
            if hdr_meta {
                dev_exts.push(hdr_meta_ext.as_ptr() as *const c_char);
            }
            let checkpoints = has_props2 && diagnostics::enable(&mut dev_exts, &dev_listed, dev_ext_count);
            push_device_extensions(&mut dev_exts, &dev_listed, dev_ext_count);
            #[repr(C)]
            struct DevInfo {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                queue_count: u32,
                queues: *const QueueInfo,
                layer_count: u32,
                layers: *const c_void,
                ext_count: u32,
                exts: *const *const c_char,
                features: *const c_void,
            }
            let native_address = NativeAddress::enable(&mut dev_exts, &dev_listed, dev_ext_count);
            let mut nanite_enable = nanite_caps::NaniteDeviceEnable::prepare(
                (get_instance, instance, physical), has_props2, &prop_bytes, have[40] != 0,
                &mut dev_exts, &dev_listed, dev_ext_count,
            );
            let dev_info = DevInfo {
                s_type: 3,
                next: nanite_enable.chain_onto(native_address.as_ref().map_or(std::ptr::null(), |a| std::ptr::from_ref(a).cast())),
                flags: 0,
                queue_count: queue_info_count,
                queues: queue_infos.as_ptr(),
                layer_count: 0,
                layers: std::ptr::null(),
                ext_count: u32::try_from(dev_exts.len()).unwrap_or(0),
                exts: dev_exts.as_ptr(),
                features: features.as_ptr() as *const c_void,
            };
            let mut device = std::ptr::null_mut();
            check(
                create_device(
                    physical,
                    &dev_info as *const DevInfo as *const u8,
                    std::ptr::null(),
                    &mut device,
                ),
                "vkCreateDevice",
            )?;
            let dload = |name: &[u8]| get_device(device, name.as_ptr() as *const c_char);
            let get_device_queue: FnGetQueue = transmute(dload(b"vkGetDeviceQueue\0"));
            let mut queue = std::ptr::null_mut();
            get_device_queue(device, queue_family, 0, &mut queue);
            let mut compute_queue = queue;
            if separate {
                get_device_queue(device, compute_family, 0, &mut compute_queue);
            } else if gfx_queues >= 2 {
                get_device_queue(device, queue_family, 1, &mut compute_queue);
            }
            let mut present_queue = std::ptr::null_mut();
            if dedicated {
                get_device_queue(device, queue_family, present_index, &mut present_queue);
            }
            let transfer_queue = queue;
            let materials = genos_load::MaterialSettings::default();

            let mut fns = load_fns(
                dload, destroy_instance, enumerate_devices, queue_families, mem_props,
            );
            if window.is_some() {
                traffic::install(&mut fns);
            }
            let args: Vec<String> = std::env::args().skip(1).collect();
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let mut gpu = Self {
                diagnostics: diagnostics::Diagnostics::new(checkpoints, dload, &prop_bytes),
                get_instance,
                get_device,
                instance,
                physical,
                device,
                queue,
                queue_family,
                compute_queue,
                compute_family,
                presentation: startup.presentation,
                presenter: presenter::Presenter::start(present_queue),
                window_owned: false,
                swapchain: std::ptr::null_mut(),
                format: 44,
                color_space: crate::hdr_output::COLOR_SPACE_SRGB,
                hdr_output: crate::hdr_output::HdrSwapchain::Sdr,
                pq_white: 0.0,
                scrgb_white: 0.0,
                hdr_metadata: hdr_meta,
                native: [width.max(1), height.max(1)],
                scale: 100,
                extent_w: width.max(1),
                extent_h: height.max(1),
                present_mode: 2,
                vsync: None,
                swap_images: Vec::new(),
                color: Image::empty(),
                depth: Image::empty(),
                framebuffer: std::ptr::null_mut(),
                host: Buffer::empty(),
                vertex: Buffer::empty(),
                vertices: [Buffer::empty(), Buffer::empty()],
                shapes: Vec::new(),
                retired_shapes: Default::default(),
                shape_upload_bytes: 0,
                shape_copy: None,
                instance_bufs: [Buffer::empty(), Buffer::empty()],
                bone_bufs: [Buffer::empty(), Buffer::empty()],
                table_keys: Default::default(),
                skin_cache: skin_cache::Cache::default(),
                skin_draws: skin_draws::Pass::default(),
                draws: Vec::new(),
                vertex_count: 0,
                overlay_count: 0,
                render_pass: std::ptr::null_mut(),
                pipeline: std::ptr::null_mut(),
                depth_pipeline: std::ptr::null_mut(),
                glass_pipeline: std::ptr::null_mut(),
                glass_span: (0, 0),
                overlay_pipeline: std::ptr::null_mut(),
                wire_pipeline: std::ptr::null_mut(),
                wire_on: false,
                copy_picture: false,
                unfilled: UnfilledControl::from_env()?,
                unfilled_saved: 0,
                last_unfilled: None,
                unfilled_eye: [0.0; 3],
                unfilled_yaw: 0.0,
                unfilled_pitch: 0.0,
                out_cli: genos_scene::DebugSettings::cli_out(),
                debug_out: String::new(),
                layout: std::ptr::null_mut(),
                pool: std::ptr::null_mut(),
                cmd: std::ptr::null_mut(),
                image_ready: std::ptr::null_mut(),
                render_done: std::ptr::null_mut(),
                fence: std::ptr::null_mut(),
                present_index: 0,
                cmds: [std::ptr::null_mut(); 2],
                fences: [std::ptr::null_mut(); 2],
                image_readies: [std::ptr::null_mut(); 2],
                present_sems: Vec::new(),
                colors: [Image::empty(), Image::empty()],
                depths: [Image::empty(), Image::empty()],
                framebuffers: [std::ptr::null_mut(); 2],
                hosts: [Buffer::empty(), Buffer::empty()],
                flight: 0,
                scene_buf: Buffer::empty(),
                particle_buf: Buffer::empty(),
                overlay_atlas_buf: Buffer::empty(),
                overlay_atlas_key: 0,
                sampled_color: Image::empty(),
                sampled_normal: Image::empty(),
                sampled_size: [(0, 0), (0, 0)],
                sampled_layout: [0, 0],
                sampled_cleared: [false, false],
                sampled_format: [37, 37],
                sampled_mips: [1, 1],
                atlas_sampler: std::ptr::null_mut(),
                atlas_mode: Buffer::empty(),
                atlas_linear: 0,
                atlas_lod: [0, 0],
                plant_hiz: plant_hiz::HiZ::default(),
                nanite_pass: nanite_pass::NanitePass::default(),
                nanite_frame: None,
                nanite_skip_instance: Vec::new(),
                // VkPhysicalDeviceLimits::maxPerStageDescriptorStorageBuffers
                plant_pass: PlantPassCaps {
                    supported: have[10] != 0,
                    hiz_supported: u32::from_ne_bytes(prop_bytes[372..376].try_into().unwrap()) >= 5,
                },
                // VkPhysicalDeviceLimits::maxDrawIndirectCount.
                plant_draw_limit: if have[9] == 0 {
                    1
                } else {
                    u32::from_ne_bytes(prop_bytes[560..564].try_into().unwrap()).max(1)
                },
                plants: LegacyPlantFlag::default(),
                bc_textures,
                nanite_caps: nanite_enable.caps(),
                draw_indirect_count: nanite_enable.draw_indirect_count(),
                atlas_readback: Buffer::empty(),
                page_readback: Buffer::empty(),
                material_key: 0,
                normal_key: 0,
                stream_keys: Vec::new(),
                stream_sources: Vec::new(),
                stream_pages: Vec::new(),
                preview_materials: false,
                saved_materials: std::cell::Cell::new(None),
                transfer_done: std::ptr::null_mut(),
                transfer_wait: false,
                mesh_field: Buffer::empty(),
                mesh_field_cap: 0,
                instance_trees: crate::landscape::InstanceTrees::default(),
                mesh_field_key: 0,
                mesh_field_layout: 0,
                landscape_pending: Vec::new(),
                landscape_layout: (0, 0, 0),
                mesh_field_shadow: Vec::new(),
                mesh_field_dirty: Vec::new(),
                lighting: Lighting::default(),
                cone: ConeGpu::new(),
                frag_override: None,
                vert_override: None,
                layout_override: std::ptr::null_mut(),
                pipe_pass: std::ptr::null_mut(),
                depth_write_force: None,
                depth_equal_only: false,
                pipeline_times: Vec::new(),
                pipeline_cache: std::ptr::null_mut(),
                pipeline_cache_disk: pipeline_cache::DiskCache::from_properties(&prop_bytes, cache),
                desc_layout: std::ptr::null_mut(),
                desc_pool: std::ptr::null_mut(),
                desc_set: std::ptr::null_mut(),
                raster_sets: [std::ptr::null_mut(); 2],
                frame_scene: [Buffer::empty(), Buffer::empty()],
                frame_bytes: Vec::new(),
                scene_shadow: Vec::new(),
                compute_pool: std::ptr::null_mut(),
                background: [0.0; 3],
                audio_rays: Buffer::empty(),
                audio_gains: Buffer::empty(),
                audio_desc_layout: std::ptr::null_mut(),
                audio_desc_pool: std::ptr::null_mut(),
                audio_set: std::ptr::null_mut(),
                audio_layout: std::ptr::null_mut(),
                audio_pipe: std::ptr::null_mut(),
                audio_cmd: std::ptr::null_mut(),
                audio_fence: std::ptr::null_mut(),
                media_check: None,
                media_ms: None,
                media_groups: 1,
                particle_pass: None,
                effect_bytes: Vec::new(),
                effect_frame: None,
                particle_job: None,
                particle_dt: 0.0,
                frame_dt: 1.0 / 60.0,
                particle_fault: crate::particle_sim::ParticleFault::None,
                particle_sync_witness: false,
                particle_depth: Vec::new(),
                particle_depth_size: (0, 0),
                particle_stats: crate::particle_sim::ParticleStats::default(),
                particle_stamped: false,
                particle_drawn: false,
                particle_submitted: 0,
                particle_query_ready: [false, false],
                particle_stamps_pending: [false, false],
                particle_view_proj: [[0.0; 16]; 2],
                monitor: None,
                scope_mask: None,
                scope_portal: [0; crate::scope::PORTAL_WORDS],
                scope_lens: [0; crate::scope::LENS_WORDS],
                lens_hist: Buffer::empty(),
                lens_knock: Image::empty(),
                particle_depth_retained: [false, false],
                store_scene_depth: false,
                particle_cpu_fence: false,
                froxel: None,
                froxel_frame: None,
                froxel_pass_ms: 0.0,
                froxel_vram: 0,
                froxel_pending: false,
                froxel_wrote: false,
                submit_pending: false,
                flight_live: [false, false],
                fail_next_acquire: false,
                teardown_drained: std::cell::Cell::new(false),
                freed_before_drain: std::cell::Cell::new(false),
                teardown_frees: std::cell::Cell::new(0),
                presented: 0,
                lifecycle_release: false,
                torn_down: false,
                exit_release: false,
                teardown: 0,
                shutdown_armed: false,
                shutdown_fence: std::ptr::null_mut(),
                shutdown_compute: std::ptr::null_mut(),
                shutdown_present: std::ptr::null_mut(),
                // VkPhysicalDeviceLimits starts at 296. maxImageDimension2D is its second word.
                max_image_2d: u32::from_ne_bytes(prop_bytes[300..304].try_into().unwrap()),
                atlas_layout: [atlas::Layout::DIRECT; 2],
                // VkPhysicalDeviceProperties.limits.maxStorageBufferRange.
                max_storage_range: u32::from_ne_bytes(prop_bytes[324..328].try_into().unwrap()),
                timestamp_period,
                timestamp_bits,
                gpu_kind,
                query_pool: std::ptr::null_mut(),
                hdr_time_pool: std::ptr::null_mut(),
                demand_cache: {
                    crate::material_stream::DemandCache::new(&refs, std::env::var("GENOS_MIP_MODE").ok().as_deref())
                },
                profile: refs.contains(&"--performance-profile").then(|| {
                    // VkPhysicalDeviceProperties starts with five words and deviceName[256].
                    let word = |i| u32::from_ne_bytes(prop_bytes[i..i+4].try_into().unwrap());
                    let name = String::from_utf8_lossy(&prop_bytes[20..276]);
                    format!(
                        "GPU model={:?} vendor_id={:04x} device_id={:04x} driver_raw={} vulkan_raw={} local_bytes={} timestamps={}\n",
                        name.trim_end_matches('\0'), word(8), word(12), word(4), word(0),
                        memory_props.device_local_bytes, timestamp_period > 0.0
                    )
                }),
                gpu_times: {
                    let env = std::env::var("GENOS_GPU_TIMES").ok();
                    let metrics_env = std::env::var("GENOS_GI_METRICS").ok();
                    let every = gpu_times_every(&refs, env.as_deref())?;
                    let record = metrics || gi_metrics_enabled(&refs, metrics_env.as_deref())?;
                    if every.is_none() && !record && !refs.contains(&"--performance-profile") {
                        None
                    } else {
                        Some(Box::new(GpuTimes {
                            every: every.unwrap_or(u32::MAX),
                            print: every.is_some(),
                            record,
                            ..GpuTimes::default()
                        }))
                    }
                },
                profile_submit: false,
                stamp_pending: [false; 2],
                inflight: VecDeque::new(),
                ready: VecDeque::new(),
                submitted_slot: None,
                antialias: Antialias::Off,
                defocus: 0.0,
                color_layout: [0, 0],
                keep_pass: std::ptr::null_mut(),
                render_pass_store: std::ptr::null_mut(),
                keep_pass_store: std::ptr::null_mut(),
                aa_src: [Buffer::empty(), Buffer::empty()],
                aa_dst: [Buffer::empty(), Buffer::empty()],
                aa_desc_layout: std::ptr::null_mut(),
                aa_layout: std::ptr::null_mut(),
                aa_fxaa: std::ptr::null_mut(),
                temporal: Temporal::new(),
                aa_pool: std::ptr::null_mut(),
                aa_sets: [std::ptr::null_mut(); 2],
                reflection: ReflectionGpu::idle(),
                fns,
                memory_props,
                upload_local: std::cell::Cell::new([0, 0]),
                last_memory_flags: std::cell::Cell::new(0),
                fail_device_allocs: std::cell::Cell::new(0),
                device_bytes: std::cell::Cell::new(0),
                transfer_queue,
                transfer_family,
                transfer_pool: std::ptr::null_mut(),
                transfer_cmd: std::ptr::null_mut(),
                transfer_fence: std::ptr::null_mut(),
                transfer_busy: false,
                transfer_staging: None,
                transfer_bytes: 0,
                transfer_submitted: None,
                materials,
                vram: genos_load::VramBudget::default(),
                streamer: genos_load::Streamer::new(
                    materials.quality_floor(),
                    materials.mip_bias,
                    materials.dwell_frames,
                ),
                non_texture_extra: 0,
                budget_tick: 0,
                cached_budget: 0,
                cached_usage: 0,
                heap_override: None,
                budget_extension,
                memory_budget_query,
                draw_ms: None,
                stage: stage::StageSet::empty(),
            };
            std::mem::forget(startup);
            let open_start = Instant::now();
            gpu.create_pipeline_cache()?;
            gpu.create_static_objects()?;
            note_startup("command resources", open_start);
            let swap = Instant::now();
            gpu.recreate(width, height)?;
            note_startup("render targets", swap);
            if window.is_some() && opening.is_empty() {
                gpu.present_opening(&[])?;
            }
            let pipes = Instant::now();
            gpu.create_startup_pipelines()?;
            if window.is_some() && !opening.is_empty() {
                gpu.present_opening(opening)?;
            }
            block(|| gpu.make_lighting())?;
            note_startup("pipelines", pipes);
            // Before the scene exists. Otherwise a potato launch still builds
            // the High cache once, and lavapipe holds it through quit.
            gpu.apply_launch_preset()?;
            let targets = Instant::now();
            gpu.make_lighting_targets()?;
            note_startup("lighting targets", targets);
            gpu.log_pipeline_times();
            note_startup("renderer open", open_start);
            let launch = genos_scene::DebugSettings::default().effective(gpu.out_cli.as_deref());
            gpu.debug_out = launch.out.clone();
            crate::unfilled::enforce_unfilled_cap(std::path::Path::new(&gpu.debug_out))?;
            Ok(gpu)
        }
    }

    fn create_static_objects(&mut self) -> Result<(), String> {
        unsafe {
            self.render_pass = self.make_render_pass(false, false)?;
            self.keep_pass = self.make_render_pass(true, false)?;
            self.render_pass_store = self.make_render_pass(false, true)?;
            self.keep_pass_store = self.make_render_pass(true, true)?;
            self.desc_layout = self.make_desc_layout()?;
            self.layout = self.make_layout()?;
            #[repr(C)]
            struct PoolInfo {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                family: u32,
            }
            let pool = PoolInfo {
                s_type: 39,
                next: std::ptr::null(),
                flags: 0x2,
                family: self.queue_family,
            };
            check(
                (self.fns.create_pool)(
                    self.device,
                    &pool as *const PoolInfo as *const u8,
                    std::ptr::null(),
                    &mut self.pool,
                ),
                "command pool",
            )?;
            #[repr(C)]
            struct AllocInfo {
                s_type: i32,
                next: *const c_void,
                pool: Handle,
                level: u32,
                count: u32,
            }
            let alloc = AllocInfo {
                s_type: 40,
                next: std::ptr::null(),
                pool: self.pool,
                level: 0,
                count: 2,
            };
            check(
                (self.fns.alloc_cmd)(
                    self.device,
                    &alloc as *const AllocInfo as *const u8,
                    self.cmds.as_mut_ptr(),
                ),
                "command buffer",
            )?;
            self.cmd = self.cmds[0];
            #[repr(C)]
            struct FenceInfo {
                s_type: i32,
                next: *const c_void,
                flags: u32,
            }
            let fence = FenceInfo {
                s_type: 8,
                next: std::ptr::null(),
                flags: 0x1,
            };
            for slot in 0..2 {
                if self.presentation.is_some() {
                    self.image_readies[slot] = self.make_sem()?;
                }
                check(
                    (self.fns.create_fence)(
                        self.device,
                        &fence as *const FenceInfo as *const u8,
                        std::ptr::null(),
                        &mut self.fences[slot],
                    ),
                    "fence",
                )?;
            }
            self.image_ready = self.image_readies[0];
            self.fence = self.fences[0];
            let transfer_pool = PoolInfo {
                s_type: 39,
                next: std::ptr::null(),
                flags: 0x2,
                family: self.transfer_family,
            };
            check(
                (self.fns.create_pool)(
                    self.device,
                    &transfer_pool as *const PoolInfo as *const u8,
                    std::ptr::null(),
                    &mut self.transfer_pool,
                ),
                "transfer pool",
            )?;
            let transfer_alloc = AllocInfo {
                s_type: 40,
                next: std::ptr::null(),
                pool: self.transfer_pool,
                level: 0,
                count: 1,
            };
            check(
                (self.fns.alloc_cmd)(
                    self.device,
                    &transfer_alloc as *const AllocInfo as *const u8,
                    &mut self.transfer_cmd,
                ),
                "transfer command buffer",
            )?;
            check(
                (self.fns.create_fence)(
                    self.device,
                    &fence as *const FenceInfo as *const u8,
                    std::ptr::null(),
                    &mut self.transfer_fence,
                ),
                "transfer fence",
            )?;
            self.transfer_done = self.make_sem()?;
            if self.timestamp_period > 0.0 {
                self.query_pool = self.make_query_pool()?;
                self.hdr_time_pool = self.make_query_pool_n(4)?;
                if self.gpu_times.is_some() {
                    let pool = self.make_query_pool_n(2 * FRAME_STAMPS)?;
                    let lighting_pool = self.make_query_pool_n(2 * LIGHTING_STAMPS)?;
                    if let Some(times) = self.gpu_times.as_mut() {
                        times.pool = pool;
                        times.lighting_pool = lighting_pool;
                    }
                }
            } else if self.gpu_times.take().is_some() {
                eprintln!("GI metrics: this device has no timestamp queries");
            }
            let start = Instant::now();
            self.make_scene_buffers()?;
            self.note_pipeline_time("scene buffers", start);
        }
        Ok(())
    }

    /// Raster and AA pipelines, after the first clear present.
    fn create_startup_pipelines(&mut self) -> Result<(), String> {
        let start = Instant::now();
        self.pipeline = block(|| self.make_pipeline(true, true, false))?;
        self.note_pipeline_time("scene", start);
        let start = Instant::now();
        self.depth_pipeline = block(|| self.make_depth_pipeline())?;
        self.note_pipeline_time("depth", start);
        let start = Instant::now();
        self.overlay_pipeline = block(|| self.make_pipeline(false, true, false))?;
        self.note_pipeline_time("overlay", start);
        let start = Instant::now();
        self.wire_pipeline = block(|| self.make_pipeline(false, false, true))?;
        self.note_pipeline_time("wire", start);
        let start = Instant::now();
        self.make_aa_pipes()?;
        self.note_pipeline_time("aa", start);
        if !self.aa_src[0].buffer.is_null() {
            self.write_aa_sets()?;
        }
        Ok(())
    }

    fn log_pipeline_times(&self) {
        let mut total = Duration::ZERO;
        for (name, took) in &self.pipeline_times {
            total += *took;
            eprintln!(
                "genos-startup pipeline {name}: {:.1} ms",
                took.as_secs_f64() * 1000.0
            );
        }
        eprintln!(
            "genos-startup pipeline total: {:.1} ms ({} pipes, overlapping worker times)",
            total.as_secs_f64() * 1000.0,
            self.pipeline_times.len()
        );
    }

    fn destroy_pipeline_cache(&mut self) {
        if self.pipeline_cache.is_null() || self.device.is_null() {
            return;
        }
        unsafe {
            (self.fns.destroy_pipeline_cache)(
                self.device,
                self.pipeline_cache,
                std::ptr::null(),
            );
        }
        self.pipeline_cache = std::ptr::null_mut();
    }

    fn recreate(&mut self, width: u32, height: u32) -> Result<(), String> {
        self.idle_device();
        self.destroy_targets();
        self.destroy_swapchain();
        self.create_targets(width, height)
    }

    fn query_surface_formats(&self, target: Presentation) -> Result<Vec<u8>, String> {
        unsafe {
            let mut format_count = 0u32;
            check(
                (target.surface_formats)(
                    self.physical,
                    target.surface,
                    &mut format_count,
                    std::ptr::null_mut(),
                ),
                "formats",
            )?;
            let mut formats = vec![0u8; format_count as usize * 8];
            if format_count > 0 {
                check(
                    (target.surface_formats)(
                        self.physical,
                        target.surface,
                        &mut format_count,
                        formats.as_mut_ptr(),
                    ),
                    "format list",
                )?;
            }
            Ok(formats)
        }
    }

    /// 44, then 37, ignoring color space. An HDR pair replaces that only when listed.
    fn choose_surface(&self, formats: &[u8]) -> (i32, i32, crate::hdr_output::HdrSwapchain) {
        let mut sdr_format = 44;
        let mut found = false;
        for chunk in formats.chunks(8) {
            let Ok(bytes) = chunk[0..4].try_into() else {
                continue;
            };
            let format = i32::from_ne_bytes(bytes);
            if format == 44 || format == 37 {
                sdr_format = format;
                found = true;
                if format == 44 {
                    break;
                }
            }
        }
        if !found && formats.len() >= 4 {
            sdr_format = i32::from_ne_bytes(formats[0..4].try_into().unwrap());
        }
        let mut listed = Vec::new();
        for chunk in formats.chunks(8) {
            if chunk.len() < 8 {
                continue;
            }
            let format = i32::from_ne_bytes(chunk[0..4].try_into().unwrap());
            let color_space = i32::from_ne_bytes(chunk[4..8].try_into().unwrap());
            listed.push(crate::hdr_output::ListedFormat {
                format,
                color_space,
            });
        }
        let hdr10_listed = listed.iter().any(|item| {
            (item.format == crate::hdr_output::FORMAT_A2B10
                || item.format == crate::hdr_output::FORMAT_A2R10)
                && item.color_space == crate::hdr_output::COLOR_SPACE_HDR10
        });
        let force_sdr = if self.lighting.hdr.legacy_bytes {
            true
        } else {
            let preset = self.lighting.settings.preset;
            let named = matches!(
                preset,
                genos_scene::LightingPreset::Fallback | genos_scene::LightingPreset::Low            );
            named
                && crate::hdr_output::post_locks_sdr(
                    &self.lighting.hdr,
                    preset,
                    crate::hdr_output::deck_panel(),
                    hdr10_listed,
                )
        };
        crate::hdr_output::surface_choice(
            sdr_format,
            &listed,
            crate::hdr_output::present_host(),
            self.lighting.hdr.output,
            force_sdr,
        )
    }

    /// Recreate the color targets when the listed pair is not the one in use.
    fn refresh_hdr_surface(&mut self) -> Result<(), String> {
        let Some(target) = self.presentation else {
            return Ok(());
        };
        let formats = self.query_surface_formats(target)?;
        let (format, space, mode) = self.choose_surface(&formats);
        if format == self.format && space == self.color_space && mode == self.hdr_output {
            return Ok(());
        }
        self.idle_device();
        self.destroy_targets();
        self.destroy_swapchain();
        self.destroy_color_pipelines();
        self.format = format;
        self.color_space = space;
        self.hdr_output = mode;
        self.destroy_particle_pass();
        self.render_pass = self.make_render_pass(false, false)?;
        self.keep_pass = self.make_render_pass(true, false)?;
        self.render_pass_store = self.make_render_pass(false, true)?;
        self.keep_pass_store = self.make_render_pass(true, true)?;
        self.pipeline = block(|| self.make_pipeline(true, true, false))?;
        self.depth_pipeline = block(|| self.make_depth_pipeline())?;
        self.overlay_pipeline = block(|| self.make_pipeline(false, true, false))?;
        self.wire_pipeline = block(|| self.make_pipeline(false, false, true))?;
        self.remake_gbuffer_pipe()?;
        self.create_targets(self.native[0], self.native[1])
    }

    fn destroy_color_pipelines(&mut self) {
        unsafe {
            for pipe in [
                &mut self.pipeline,
                &mut self.depth_pipeline,
                &mut self.glass_pipeline,
                &mut self.overlay_pipeline,
                &mut self.wire_pipeline,
                &mut self.lighting.gbuffer_pipe,
            ] {
                if !pipe.is_null() {
                    (self.fns.destroy_pipeline)(self.device, *pipe, std::ptr::null());
                    *pipe = std::ptr::null_mut();
                }
            }
            if !self.render_pass.is_null() {
                (self.fns.destroy_render_pass)(self.device, self.render_pass, std::ptr::null());
                self.render_pass = std::ptr::null_mut();
            }
            if !self.keep_pass.is_null() {
                (self.fns.destroy_render_pass)(self.device, self.keep_pass, std::ptr::null());
                self.keep_pass = std::ptr::null_mut();
            }
            if !self.render_pass_store.is_null() {
                (self.fns.destroy_render_pass)(
                    self.device,
                    self.render_pass_store,
                    std::ptr::null(),
                );
                self.render_pass_store = std::ptr::null_mut();
            }
            if !self.keep_pass_store.is_null() {
                (self.fns.destroy_render_pass)(self.device, self.keep_pass_store, std::ptr::null());
                self.keep_pass_store = std::ptr::null_mut();
            }
        }
    }

    /// BT.2020 primaries, peak 1000 nits. Only when the created image is HDR10.
    fn write_hdr_metadata(&self) {
        if !self.hdr_metadata || self.hdr_output != crate::hdr_output::HdrSwapchain::Hdr10 {
            return;
        }
        unsafe {
            let raw = (self.get_device)(
                self.device,
                b"vkSetHdrMetadataEXT\0".as_ptr() as *const c_char,
            );
            if raw.is_null() {
                return;
            }
            type SetMeta = unsafe extern "system" fn(Handle, u32, *const Handle, *const HdrMeta);
            let set: SetMeta = transmute(raw);
            #[repr(C)]
            struct Xy {
                x: f32,
                y: f32,
            }
            #[repr(C)]
            struct HdrMeta {
                s_type: i32,
                next: *const c_void,
                red: Xy,
                green: Xy,
                blue: Xy,
                white: Xy,
                max_luminance: f32,
                min_luminance: f32,
                max_cll: f32,
                max_fall: f32,
            }
            let meta = HdrMeta {
                s_type: 1_000_105_000,
                next: std::ptr::null(),
                red: Xy { x: 0.708, y: 0.292 },
                green: Xy { x: 0.170, y: 0.797 },
                blue: Xy { x: 0.131, y: 0.046 },
                white: Xy {
                    x: 0.3127,
                    y: 0.3290,
                },
                max_luminance: 1000.0,
                min_luminance: 0.0,
                max_cll: 1000.0,
                max_fall: 1000.0,
            };
            let swap = self.swapchain;
            set(self.device, 1, &swap, &meta);
        }
    }

    fn create_swapchain(&mut self, target: Presentation, width: u32, height: u32) -> Result<(), String> {
        unsafe {
            let mut caps = [0u8; 64];
            check(
                (target.surface_caps)(self.physical, target.surface, caps.as_mut_ptr()),
                "caps",
            )?;
            let min_images = u32::from_ne_bytes(caps[0..4].try_into().unwrap());
            let max_images = u32::from_ne_bytes(caps[4..8].try_into().unwrap());
            let current_w = u32::from_ne_bytes(caps[8..12].try_into().unwrap());
            let current_h = u32::from_ne_bytes(caps[12..16].try_into().unwrap());
            let mut image_count = min_images.max(2);
            if max_images > 0 && image_count > max_images {
                image_count = max_images;
            }
            if current_w != u32::MAX && current_w > 0 {
                self.extent_w = current_w;
                self.extent_h = current_h;
            } else {
                self.extent_w = width.max(1);
                self.extent_h = height.max(1);
            }
            let formats = self.query_surface_formats(target)?;
            let (format, space, mode) = self.choose_surface(&formats);
            self.format = format;
            self.color_space = space;
            self.hdr_output = mode;
            // HDR replaces the SDR search only when that pair is listed. The search
            // itself still takes 44, then 37, and does not look at the color space.
            self.pq_white = crate::hdr_output::swapchain_nits(
                crate::hdr_output::HdrSwapchain::Hdr10,
                crate::hdr_output::GRAPHICS_WHITE_NITS,
            );
            self.scrgb_white = crate::hdr_output::swapchain_nits(
                crate::hdr_output::HdrSwapchain::Scrgb,
                crate::hdr_output::GRAPHICS_WHITE_NITS,
            );

            #[repr(C)]
            struct SwapInfo {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                surface: Handle,
                min_count: u32,
                format: i32,
                color_space: i32,
                width: u32,
                height: u32,
                layers: u32,
                usage: u32,
                sharing: u32,
                queue_count: u32,
                queues: *const u32,
                transform: u32,
                alpha: u32,
                present: i32,
                clipped: u32,
                old: Handle,
            }
            // One wl_surface carries one wp_fifo. A second live swapchain on
            // the same surface is a protocol error on drivers that use
            // fifo-v1, and the surface is lost.
            if !self.swapchain.is_null() {
                return Err("swapchain: the previous swapchain is still live".into());
            }
            let present = self.choose_present(target)?;
            self.present_mode = present;
            // Mailbox needs a free image while one image is queued and one is on screen.
            if present == 1 {
                image_count = min_images.max(3);
                if max_images > 0 && image_count > max_images {
                    image_count = max_images;
                }
            }
            let transform = u32::from_ne_bytes(caps[36..40].try_into().unwrap());
            let swap = SwapInfo {
                s_type: 1000001000,
                next: std::ptr::null(),
                flags: 0,
                surface: target.surface,
                min_count: image_count,
                format: self.format,
                color_space: self.color_space,
                width: self.extent_w,
                height: self.extent_h,
                layers: 1,
                usage: 0x10 | 0x2,
                sharing: 0,
                queue_count: 0,
                queues: std::ptr::null(),
                transform,
                alpha: 1,
                present,
                clipped: 1,
                old: std::ptr::null_mut(),
            };
            check(
                traffic::counted_create_swapchain(
                    target.create_swapchain,
                    self.device,
                    &swap as *const SwapInfo as *const u8,
                    std::ptr::null(),
                    &mut self.swapchain,
                ),
                "swapchain",
            )?;
            self.write_hdr_metadata();
            let mut count = 0u32;
            check(
                (target.swapchain_images)(
                    self.device,
                    self.swapchain,
                    &mut count,
                    std::ptr::null_mut(),
                ),
                "image count",
            )?;
            self.swap_images = vec![std::ptr::null_mut(); count as usize];
            check(
                (target.swapchain_images)(
                    self.device,
                    self.swapchain,
                    &mut count,
                    self.swap_images.as_mut_ptr() as *mut u8,
                ),
                "image list",
            )?;
            self.apply_scale(&formats);
            self.make_present_sems()
        }
    }

    fn create_targets(&mut self, width: u32, height: u32) -> Result<(), String> {
        if let Some(target) = self.presentation {
            self.create_swapchain(target, width, height)?;
        } else {
            self.native = [width, height];
            self.extent_w = width;
            self.extent_h = height;
        }
        for slot in 0..2 {
            self.colors[slot] = self.make_image(
                self.format,
                0x10 | 0x4 | 0x1 | 0x2,
                1,
                self.extent_w,
                self.extent_h,
            )?;
            // Sampled as well as attached: the next frame's particle compute reads it.
            self.depths[slot] =
                self.make_image(126, 0x20 | 0x1 | 0x4, 2, self.extent_w, self.extent_h)?;
            self.color = copy_image(&self.colors[slot]);
            self.depth = copy_image(&self.depths[slot]);
            self.framebuffers[slot] = self.make_framebuffer()?;
            self.hosts[slot] = Buffer::empty();
        }
        self.color = copy_image(&self.colors[0]);
        self.depth = copy_image(&self.depths[0]);
        self.framebuffer = self.framebuffers[0];
        self.host = copy_buffer(&self.hosts[0]);
        self.make_aa_targets()?;
        self.make_lighting_targets()?;
        Ok(())
    }

    fn upload(&mut self, verts: &[GpuVertex]) -> Result<(), String> {
        self.upload_parts(verts, &[])
    }

    fn set_draws(&mut self, draws: Vec<DrawSpan>) {
        self.draws = draws;
    }

    // Upload and draw are ordered on the graphics queue by the vertex
    // input barrier. Keep the staging slab and command pool until the
    // copy fence retires, even if acquiring the next image fails.
    fn finish_shape_copy(&mut self) -> Result<(), String> {
        if let Some((fence, pool, mut buffer)) = self.shape_copy.take() {
            let result = self.wait_fence(fence, "shape copy");
            self.drop_copy_pool(pool);
            self.destroy_buffer(&mut buffer);
            unsafe { (self.fns.destroy_fence)(self.device, fence, std::ptr::null()) };
            result?;
        }
        Ok(())
    }

    fn upload_verts_to_device(
        &mut self,
        verts: &[GpuVertex],
        spans: &[(usize, u32, u32)],
    ) -> Result<(), String> {
        let stride = std::mem::size_of::<GpuVertex>() as u64;
        let mut total = 0u64;
        for &(page, offset, count) in spans {
            if count == 0 {
                continue;
            }
            let end = (u64::from(offset) + u64::from(count)) * stride;
            if self.shapes[page].size < end {
                return Err("shape buffer is smaller than the block".into());
            }
            total = total.saturating_add(u64::from(count) * stride);
        }
        if total != std::mem::size_of_val(verts) as u64 {
            return Err("shape staging spans do not match the pending records".into());
        }
        self.finish_shape_copy()?;
        let mut staging = if total == 0 {
            Buffer::empty()
        } else {
            self.make_buffer(total, 0x1, Memory::Staging)?
        };
        let mut copies = Vec::with_capacity(spans.len());
        let upload_res = (|| -> Result<(), String> {
            if total > 0 {
                unsafe {
                    let mut mapped = std::ptr::null_mut();
                    check(
                        (self.fns.map_mem)(self.device, staging.memory, 0, total, 0, &mut mapped),
                        "map shape staging",
                    )?;
                    copy_to_mapped(mapped.cast(), verts.as_ptr().cast(), std::mem::size_of_val(verts));
                    (self.fns.unmap_mem)(self.device, staging.memory);
                }
                let mut cursor = 0;
                for &(_, offset, count) in spans {
                    let size = u64::from(count) * stride;
                    copies.push(BufferCopy { src: cursor, dst: u64::from(offset) * stride, size });
                    cursor += size;
                }
            }
            let pool = self.cache_copy_pool()?;
            let cmd = match self.cache_copy_cmd(pool) {
                Ok(cmd) => cmd,
                Err(err) => {
                    self.drop_copy_pool(pool);
                    return Err(err);
                }
            };
            self.diagnostics.pass(cmd, "shape_copy_begin");
            self.oracle_barrier(cmd, 0x4000, 0x1000, 0x4000, 0x800);
            let mut first = 0;
            for run in spans.chunk_by(|a, b| a.0 == b.0) {
                self.diagnostics.page("copy_dst", run[0].0, &self.shapes[run[0].0]);
                unsafe {
                    (self.fns.cmd_copy_buffer)(
                        cmd,
                        staging.buffer,
                        self.shapes[run[0].0].buffer,
                        u32::try_from(run.len()).unwrap_or(0),
                        copies[first..].as_ptr().cast(),
                    );
                }
                first += run.len();
            }
            // TRANSFER_WRITE -> VERTEX_INPUT / VERTEX_ATTRIBUTE_READ | INDEX_READ.
            self.oracle_barrier(cmd, 0x1000, 0x4, 0x1000, 0x6);
            self.diagnostics.pass(cmd, "shape_copy_end");
            let ended = unsafe { check((self.fns.end_cmd)(cmd), "end shape copy") };
            let fence = match ended.and_then(|()| self.make_plain_fence()) {
                Ok(fence) => fence,
                Err(err) => {
                    self.drop_copy_pool(pool);
                    return Err(err);
                }
            };
            if let Err(err) = self.submit_copy(cmd, fence) {
                unsafe { (self.fns.destroy_fence)(self.device, fence, std::ptr::null()) };
                self.drop_copy_pool(pool);
                return Err(err);
            }
            self.shape_copy = Some((fence, pool, std::mem::replace(&mut staging, Buffer::empty())));
            Ok(())
        })();
        self.destroy_buffer(&mut staging);
        upload_res
    }

    fn bind_flight(&mut self) {
        let slot = self.flight;
        self.cmd = self.cmds[slot];
        self.fence = self.fences[slot];
        self.image_ready = self.image_readies[slot];
        self.color = copy_image(&self.colors[slot]);
        self.depth = copy_image(&self.depths[slot]);
        self.framebuffer = self.framebuffers[slot];
        self.host = copy_buffer(&self.hosts[slot]);
        self.vertex = copy_buffer(&self.vertices[slot]);
    }

    /// Record `cmd` again. The caller has waited this buffer's fence and reset
    /// it. Flags stay 0.
    ///
    /// `VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT` makes the NVIDIA driver
    /// drop that recording's backing store. The stores are freed in
    /// `vkDestroyDevice`, so the quit stall grew with the frame count.
    fn begin_reused(&mut self, cmd: Handle) -> Result<(), String> {
        self.stage_reset(cmd);
        #[repr(C)]
        struct BeginInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            inherit: *const c_void,
        }
        let begin = BeginInfo {
            s_type: 42,
            next: std::ptr::null(),
            flags: 0,
            inherit: std::ptr::null(),
        };
        unsafe {
            check(
                (self.fns.begin_cmd)(cmd, &begin as *const BeginInfo as *const u8),
                "begin cmd",
            )
        }
    }

    fn stage_slot(&self, cmd: Handle) -> Option<usize> {
        if cmd.is_null() {
            return None;
        }
        if cmd == self.cmds[0] {
            return Some(0);
        }
        if cmd == self.cmds[1] {
            return Some(1);
        }
        if cmd == self.lighting.world_cmd {
            return Some(2);
        }
        if cmd == self.audio_cmd {
            return Some(3);
        }
        if self
            .froxel
            .as_ref()
            .is_some_and(|targets| targets.cmd == cmd)
        {
            return Some(4);
        }
        if self
            .media_check
            .as_ref()
            .is_some_and(|pipe| pipe.cmd == cmd)
        {
            return Some(5);
        }
        // The seed check records its own buffer and does not stage uploads.
        // The stage table has six slots (0-5). A seventh index would panic.
        None
    }

    fn stage_families(&self, index: usize) -> Vec<u32> {
        if index == 2 {
            self.light_families()
        } else {
            Vec::new()
        }
    }

    fn make_stage(&self, size: u64, families: &[u32]) -> Result<stage::Staged, String> {
        // Only the transfer reads this buffer. Keep the high-water mark of
        // a large scene upload out of the heap used for shader inputs.
        let buffer = self.make_buffer_queues(size, 1, Memory::Staging, families)?;
        let mut mapped = std::ptr::null_mut();
        let result = unsafe {
            (self.fns.map_mem)(self.device, buffer.memory, 0, buffer.size, 0, &mut mapped)
        };
        if result != VK_SUCCESS {
            let mut buffer = buffer;
            self.destroy_buffer(&mut buffer);
            return Err(format!("map stage {result}"));
        }
        Ok(stage::Staged {
            buffer,
            mapped: mapped.cast(),
        })
    }

    fn drop_staged(&self, staged: &mut stage::Staged) {
        if !staged.mapped.is_null() && !staged.buffer.memory.is_null() && !self.device.is_null() {
            unsafe {
                (self.fns.unmap_mem)(self.device, staged.buffer.memory);
            }
        }
        staged.mapped = std::ptr::null_mut();
        self.destroy_buffer(&mut staged.buffer);
    }

    fn drop_stages(&mut self) {
        for index in 0..self.stage.slots.len() {
            let mut overflow = std::mem::take(&mut self.stage.slots[index].overflow);
            for extra in &mut overflow {
                self.drop_staged(extra);
            }
            let mut main =
                std::mem::replace(&mut self.stage.slots[index].main, stage::Staged::empty());
            self.drop_staged(&mut main);
        }
    }

    /// The fence for `cmd` has retired. Drop overflow copies and grow the
    /// standing buffer when the last recording did not fit.
    fn stage_reset(&mut self, cmd: Handle) {
        let Some(index) = self.stage_slot(cmd) else {
            return;
        };
        let families = self.stage_families(index);
        let filled = self.stage.slots[index].filled;
        let main_size = self.stage.slots[index].main.buffer.size;
        let mut overflow = std::mem::take(&mut self.stage.slots[index].overflow);
        for extra in &mut overflow {
            self.drop_staged(extra);
        }
        if filled > main_size && main_size > 0 {
            let cap = filled
                .max(4096)
                .checked_next_power_of_two()
                .unwrap_or(filled);
            if let Ok(created) = self.make_stage(cap, &families) {
                let mut old = std::mem::replace(&mut self.stage.slots[index].main, created);
                self.drop_staged(&mut old);
            }
        }
        self.stage.slots[index].cursor = 0;
        self.stage.slots[index].filled = 0;
    }

    fn stage_reserve(&mut self, index: usize, size: u64) -> Result<(Handle, u64, *mut u8), String> {
        let families = self.stage_families(index);
        if self.stage.slots[index].main.buffer.buffer.is_null() {
            self.stage.slots[index].main = self.make_stage(256u64 * 1024, &families)?;
        }
        let aligned = {
            let slot = &self.stage.slots[index];
            let cursor = slot.cursor.saturating_add(3) & !3;
            if cursor.saturating_add(size) <= slot.main.buffer.size {
                Some(cursor)
            } else {
                None
            }
        };
        if let Some(aligned) = aligned {
            let slot = &mut self.stage.slots[index];
            slot.cursor = aligned.saturating_add(size);
            slot.filled = slot.filled.max(slot.cursor);
            let offset = usize::try_from(aligned).unwrap_or(0);
            let ptr = unsafe { slot.main.mapped.add(offset) };
            return Ok((slot.main.buffer.buffer, aligned, ptr));
        }
        let cap = size.max(4096).checked_next_power_of_two().unwrap_or(size);
        let extra = self.make_stage(cap, &families)?;
        let handle = extra.buffer.buffer;
        let ptr = extra.mapped;
        self.stage.slots[index].overflow.push(extra);
        let slot = &mut self.stage.slots[index];
        slot.filled = slot.filled.saturating_add(size);
        Ok((handle, 0, ptr))
    }

    /// Copy `bytes` into the staging slot for `cmd` and record a buffer copy.
    /// `vkCmdUpdateBuffer` embeds the host bytes in the command buffer. NVIDIA
    /// frees that copy in `vkDestroyDevice`.
    fn write_device(
        &mut self,
        cmd: Handle,
        dst: Handle,
        offset: u64,
        bytes: &[u8],
    ) -> Result<(), String> {
        if dst.is_null() || bytes.is_empty() {
            return Ok(());
        }
        let size = u64::try_from(bytes.len()).unwrap_or(0) & !3;
        if size == 0 {
            return Ok(());
        }
        if offset & 3 != 0 {
            return Err("device upload offset is not a multiple of 4".into());
        }
        let Some(index) = self.stage_slot(cmd) else {
            return Err("device upload has no staging slot".into());
        };
        let (src, src_offset, ptr) = self.stage_reserve(index, size)?;
        let count = usize::try_from(size).unwrap_or(0);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, count);
        }
        // Host write makes the staging bytes visible. Transfer write orders the
        // previous copy of this destination: another flight may still be
        // uploading it, and two copies in one recording share no other barrier.
        self.barrier_on(cmd, 0x4000 | 0x1000, 0x1000, 0x4000 | 0x1000, 0x800 | 0x1000);
        #[repr(C)]
        struct Region {
            src: u64,
            dst: u64,
            size: u64,
        }
        let region = Region {
            src: src_offset,
            dst: offset,
            size,
        };
        unsafe {
            (self.fns.cmd_copy_buffer)(cmd, src, dst, 1, &region as *const Region as *const u8);
        }
        Ok(())
    }

    /// One swapchain image, or `VK_ERROR_OUT_OF_DATE_KHR` when the surface moved.
    fn acquire_index(&self, target: Presentation) -> (i32, u32) {
        let previous = self.presenter.before_acquire();
        if previous != VK_SUCCESS {
            if self.presenter.driver_replied() {
                self.note_device_loss(previous, "async present");
            }
            return (previous, 0);
        }
        let mut index = 0u32;
        let result = unsafe {
            traffic::counted_acquire(
                target.acquire,
                self.device,
                self.swapchain,
                u64::MAX,
                self.image_ready,
                std::ptr::null_mut(),
                &mut index,
            )
        };
        self.note_device_loss(result, "acquire");
        (result, index)
    }

    fn acquire_swap_image(&mut self, target: Presentation) -> Result<Option<Handle>, String> {
        if self.fail_next_acquire {
            self.fail_next_acquire = false;
            return Err("out of date".into());
        }
        let (mut acquire, mut index) = self.acquire_index(target);
        if acquire == OUT_OF_DATE {
            if self.extent_w == 0 || self.extent_h == 0 {
                return Ok(None);
            }
            self.recreate_surface()?;
            self.bind_flight();
            (acquire, index) = self.acquire_index(target);
        }
        if acquire == OUT_OF_DATE {
            return Ok(None);
        }
        if acquire != VK_SUCCESS && acquire != SUBOPTIMAL {
            check(acquire, "acquire")?;
        }
        let image = usize::try_from(index).unwrap_or(usize::MAX);
        let Some(present_sem) = self.present_sems.get(image).copied() else {
            return Err(format!(
                "swapchain image {index} has no present semaphore"
            ));
        };
        // This image was reacquired, so the presentation engine has released
        // the semaphore it waited on for the previous present of this image.
        self.render_done = present_sem;
        self.present_index = index;
        Ok(Some(self.swap_images[image]))
    }

    fn record_and_submit(&mut self, world: &World, matrix: &[f32; 16], eye: [f32; 3]) -> Result<bool, String> {
        if self.unfilled.dump_pct.is_some() {
            self.copy_picture = true;
        }
        let profiled = self.profile_submit;
        self.profile_submit = false;
        if profiled && (self.query_pool.is_null() || self.timestamp_period <= 0.0) {
            return Err("Vulkan timestamp queries are not available on this device".into());
        }
        self.bind_flight();
        let slot = self.flight;
        // The fence is reset below, before acquire. OUT_OF_DATE returns without
        // a submit, so this slot is not live and the next call must not wait.
        if self.flight_live[slot] {
            self.wait_fence(self.fence, "wait fence")?;
            self.flight_live[slot] = false;
        }
        // The other flight stays on the GPU. Particle compute waits its writes
        // with a pipeline barrier, not this fence. The hook below times the old fence.
        if self.particle_cpu_fence && self.particle_pass.is_some() {
            let other = 1 - slot;
            if self.flight_live[other] {
                self.wait_flight(other)?;
                self.flight_live[other] = false;
            }
        }
        self.store_scene_depth = self.particle_job.is_some_and(|job| job.depth_collision);
        if self.store_scene_depth {
            self.particle_view_proj[slot] = *matrix;
        } else {
            self.particle_depth_retained[slot] = false;
        }
        let fences = [self.fence];
        unsafe {
            self.collect_slot_after_wait(slot)?;
            self.collect_landscape_cost(slot);
            if self.lighting_active() {
                self.take_unfilled(slot);
            }
            self.collect_hdr_time(slot);
            self.collect_froxel_time();
            if self.particle_stamps_pending[slot] {
                self.particle_query_ready[slot] = true;
                self.particle_stamps_pending[slot] = false;
            }
            self.collect_particle_stats();
            self.collect_frame_times(slot);
            self.desc_set = self.raster_sets[slot];
            check(
                (self.fns.reset_fences)(self.device, 1, fences.as_ptr()),
                "reset fence",
            )?;
            let swap = if let Some(target) = self.presentation {
                let Some(image) = self.acquire_swap_image(target)? else {
                    return Ok(false);
                };
                Some(image)
            } else {
                None
            };
            self.bind_skin_draws(matrix)?;
            check((self.fns.reset_cmd)(self.cmd, 0), "reset cmd")?;
            self.begin_reused(self.cmd)?;
            let measure = self.lighting.settings.cone.enabled && !self.query_pool.is_null();
            self.cone.budget.work[slot] = None;
            if profiled || measure {
                self.reset_queries(slot);
                // Top of pipe, before the GPU work. The value is device ticks.
                self.write_stamp(slot, 0, 1);
            }
            self.frame_stamp(slot, FrameStamp::Start);
            self.write_atlas_mode()?;
            self.init_fresh_atlas();
            self.diagnostics.pass(self.cmd, "scene_upload");
            self.update_resident_scene()?;
            self.update_resident_fields()?;
            self.cone.view_proj = *matrix;
            self.diagnostics.pass(self.cmd, "field_upload");
            self.cone_upload()?;
            if let Some(image) = swap {
                // The first transition must wait at the acquire semaphore's color output stage.
                self.image_barrier(image, 0, 7, 0x400, 0x1000, 0, 0x1000);
            }
            let resolve = if self.defocus > 0.0 { Antialias::Fxaa } else { self.antialias };
            let fxaa = resolve.fxaa_layout(self.format);
            let filtering = fxaa.is_some();
            {
                let lighting = self.lighting_active();
                if lighting {
                    self.lighting_begin(slot)?;
                }
                self.frame_stamp(slot, FrameStamp::Setup);
                self.diagnostics.pass(self.cmd, "particles");
                self.record_particle_compute()?;
                self.diagnostics.pass(self.cmd, "skin");
                self.record_skin_cache();
                if !self.skin_draws.hiz { self.record_skin_draws(); }
                if self.has_nanite_work(world) {
                    self.clear_scene_targets(self.framebuffer, self.extent_w, self.extent_h);
                    self.diagnostics.pass(self.cmd, "nanite");
                    let pending_shade = self.record_nanite_vis_and_depth(
                        world,
                        self.extent_w,
                        self.extent_h,
                        matrix,
                        eye,
                    )?;
                    self.diagnostics.pass(self.cmd, "raster");
                    self.raster_scene_after_nanite(
                        self.framebuffer,
                        self.extent_w,
                        self.extent_h,
                        matrix,
                        !filtering && !lighting && self.glass_span.1 == 0,
                    );
                    if let Some(shade) = pending_shade {
                        self.diagnostics.pass(self.cmd, "nanite_shade");
                        self.record_nanite_deferred_shade(&shade);
                    }
                } else {
                    self.diagnostics.pass(self.cmd, "raster");
                    self.raster_scene(
                        self.framebuffer,
                        self.extent_w,
                        self.extent_h,
                        matrix,
                        !filtering && !lighting && self.glass_span.1 == 0,
                    );
                }
                self.color_layout[slot] = 6;
                self.frame_stamp(slot, FrameStamp::Gbuffer);
                self.froxel_wrote = false;
                self.diagnostics.pass(self.cmd, "froxel");
                self.record_froxel()?;
                if !self.froxel_wrote {
                    self.release_froxel_header()?;
                }
                if lighting {
                    self.diagnostics.pass(self.cmd, "lighting");
                    self.lighting_passes(slot)?;
                }
                self.frame_stamp(slot, FrameStamp::Lighting);
                self.reflections_after_lighting(matrix)?;
                self.frame_stamp(slot, FrameStamp::Reflections);
                if self.glass_span.1 > 0 {
                    self.ensure_glass_pipeline()?;
                    self.begin_target_pass(self.keep_pass_store, self.framebuffer, false);
                    self.raster_world(self.extent_w, self.extent_h, matrix, RasterStage::Glass);
                    (self.fns.cmd_end_rp)(self.cmd);
                }
                self.frame_stamp(slot, FrameStamp::Glass);
                // No antialias: the overlay is its own pass, after lighting, so its
                // time stays out of the lighting span.
                if (lighting || self.glass_span.1 > 0) && !filtering && self.overlay_count > 0 {
                    self.raster_overlay();
                }
                if lighting && !filtering {
                    self.record_particle_draw();
                }
                self.frame_stamp(slot, FrameStamp::EarlyOverlay);
                if let Some(layout) = fxaa {
                    self.resolve_aa(slot, layout)?;
                }
            }
            self.frame_stamp(slot, FrameStamp::Resolve);
            if filtering && self.overlay_count > 0 {
                self.raster_overlay();
            }
            if filtering || !self.lighting_active() {
                self.record_particle_draw();
            }
            self.finish_hdr(slot);
            self.frame_stamp(slot, FrameStamp::Overlay);
            if let Some(image) = swap {
                self.present_color(image);
                self.image_barrier(image, 7, 1000001002, 0x1000, 0x2000, 0x1000, 0);
            }
            // The host copy is a whole picture over the bus; only a readback pays it.
            if self.copy_picture {
                self.ensure_picture_host()?;
                self.copy_color_to_buffer();
            }
            self.frame_stamp(slot, FrameStamp::Copy);
            if profiled || measure {
                // Bottom of pipe, after the draw and the copies.
                // The value is device ticks, not the CPU time spent in submit.
                self.write_stamp(slot, 1, 0x2000);
            }
            self.signal_particle_depth(slot);
            check((self.fns.end_cmd)(self.cmd), "end cmd")?;

            let wait_stage = [0x400u32, pass_sync::ATLAS_READERS];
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
            let wait_sem = [self.image_ready, self.transfer_done];
            let first_wait = usize::from(swap.is_none());
            let present_count = u32::from(swap.is_some());
            let wait_count = present_count + u32::from(std::mem::take(&mut self.transfer_wait));
            let signal_sem = [self.render_done];
            let cmd = [self.cmd];
            let submit = Submit {
                s_type: 4,
                next: std::ptr::null(),
                wait_count,
                waits: wait_sem[first_wait..].as_ptr(),
                stages: wait_stage[first_wait..].as_ptr(),
                cmd_count: 1,
                cmds: cmd.as_ptr(),
                signal_count: present_count,
                signals: signal_sem.as_ptr(),
            };
            self.check_gpu(
                (self.fns.queue_submit)(
                    self.queue,
                    1,
                    &submit as *const Submit as *const u8,
                    self.fence,
                ),
                "submit",
            )?;
            self.flight_live[slot] = true;
            self.history_submitted();
            self.cone.budget.pending[slot] = measure;
            if let Some(frame) = &self.effect_frame {
                frame.consume();
            }
            self.particle_stamps_pending[slot] = self.particle_stamped;
            self.particle_query_ready[slot] = false;
            let status = (self.fns.fence_status)(self.device, self.fence);
            self.note_device_loss(status, "submit fence");
            self.submit_pending = status == 1;
            if profiled {
                self.stamp_pending[slot] = true;
                self.inflight.push_back(slot);
                self.submitted_slot = Some(slot);
            } else {
                self.submitted_slot = None;
            }
            self.flight = 1 - self.flight;
        }
        Ok(true)
    }

    fn make_query_pool(&mut self) -> Result<Handle, String> {
        self.make_query_pool_n(4)
    }

    fn make_query_pool_n(&mut self, count: u32) -> Result<Handle, String> {
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            query_type: u32,
            query_count: u32,
            pipeline_statistics: u32,
        }
        let info = Info {
            s_type: 11,
            next: std::ptr::null(),
            flags: 0,
            // VK_QUERY_TYPE_TIMESTAMP is 2. Type 1 is pipeline statistics.
            query_type: 2,
            query_count: count,
            pipeline_statistics: 0,
        };
        let mut pool = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_query_pool)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut pool,
                ),
                "query pool",
            )?;
        }
        Ok(pool)
    }

    /// A frame timestamp for `GENOS_GPU_TIMES`, at the end of everything recorded so far.
    fn frame_stamp(&self, slot: usize, stamp: FrameStamp) {
        self.diagnostics.frame(self.cmd, stamp);
        let Some(times) = self.gpu_times.as_ref() else {
            return;
        };
        let first = slot as u32 * FRAME_STAMPS;
        unsafe {
            if stamp == FrameStamp::Start {
                (self.fns.cmd_reset_query)(self.cmd, times.pool, first, FRAME_STAMPS);
                (self.fns.cmd_write_timestamp)(self.cmd, 0x1, times.pool, first);
            } else {
                (self.fns.cmd_write_timestamp)(self.cmd, 0x2000, times.pool, first + stamp as u32);
            }
        }
    }

    /// Bloom and display timestamps from the previous frame. Zero when the device
    /// has no timestamp queries or the pair was not written.
    fn collect_hdr_time(&mut self, slot: usize) {
        let base = self.lighting.hdr_query[slot];
        if self.hdr_time_pool.is_null() || base == u32::MAX || self.timestamp_period <= 0.0 {
            self.lighting.hdr_ms = 0.0;
            return;
        }
        let mut raw = [0u64; 2];
        let got = unsafe {
            (self.fns.get_query_results)(
                self.device,
                self.hdr_time_pool,
                base,
                2,
                16,
                raw.as_mut_ptr() as *mut c_void,
                8,
                0x1,
            )
        };
        self.lighting.hdr_ms = if got == 0 {
            tick_delta(raw[0], raw[1], self.timestamp_bits) as f64
                * f64::from(self.timestamp_period)
                / 1.0e6
        } else {
            0.0
        };
    }

    /// Read a finished frame's stamps (its fence has been waited) and print the averages
    /// every `every` frames.
    #[allow(
        clippy::disallowed_methods,
        reason = "TODO(lint-2026-10-14): read the config struct or a CLI flag, not the environment. docs/LINT_RULES.md"
    )]
    fn collect_frame_times(&mut self, slot: usize) {
        let bits = self.timestamp_bits;
        let period = f64::from(self.timestamp_period);
        let antialias = self.antialias;
        // The print below borrows `gpu_times`. Read the diag counters first.
        let lamp_pick_line = if genos_scene::lighting_env_os("GENOS_LIGHTING_LAMP_PICK_DIAG")
            .is_some()
            && self.gpu_times.as_ref().is_some_and(|times| {
                times.print && times.written[slot] && times.frames.saturating_add(1) >= times.every
            }) {
            let c = self.lighting_lamp_pick_counts();
            format!(
                " lamp_px={} lamp_kept={} lamp_fill={} lamp_cache={} \
                 hit_kept_live={} hit_kept_due={} hit_kept_shade={} hit_fill_live={} hit_fill_shade={} \
                 hit_near_tests={} px_lamps={} hit_lamps={} \
                 restir_hist_accept={} restir_hist_reject={} restir_point_adds={}",
                c.pixels,
                c.kept,
                c.fills,
                c.cache,
                c.kept_live,
                c.kept_due,
                c.kept_shade,
                c.fill_live,
                c.fill_shade,
                c.near_tests,
                c.px_lamps,
                c.hit_lamps,
                c.history_accepts,
                c.history_rejects,
                c.restir_point_adds
            )
        } else {
            String::new()
        };
        let stats_words = if self
            .gpu_times
            .as_ref()
            .is_some_and(|times| times.record && times.written[slot])
        {
            self.read_stats16(self.lighting.stats[slot].memory)
                .unwrap_or([0; LIGHTING_STATS_WORDS])
        } else {
            [0; LIGHTING_STATS_WORDS]
        };
        let cascade = if self.gpu_times.as_ref().is_some_and(|times| times.print) {
            self.read_cascade_times();
            Some(self.lighting.cascade_times)
        } else {
            None
        };
        let Some(times) = self.gpu_times.as_mut() else {
            return;
        };
        if let Some(c) = cascade {
            let row = [c.claim_ms, c.upper_coarse_ms, c.upper_mid_ms, c.upper_fine_ms, c.l0_ms];
            // A reset pool reads as a huge wrapped delta. Leave that frame out.
            if row.iter().all(|v| v.is_finite() && *v >= 0.0 && *v < 1000.0) {
                for (sum, v) in times.cascade.iter_mut().zip(row) {
                    *sum += v;
                }
                times.cascade_frames += 1;
            }
        }
        if !times.written[slot] {
            times.written[slot] = true;
            return;
        }
        let mut raw = [0u64; FRAME_STAMPS as usize];
        let got = unsafe {
            (self.fns.get_query_results)(
                self.device,
                times.pool,
                slot as u32 * FRAME_STAMPS,
                FRAME_STAMPS,
                8 * raw.len(),
                raw.as_mut_ptr() as *mut c_void,
                8,
                0x1,
            )
        };
        if got != 0 {
            return;
        }
        if let Some(profile) = &mut self.profile {
            use std::fmt::Write;
            let spans = std::array::from_fn(|i| {
                tick_delta(raw[i], raw[i + 1], bits) as f64 * period / 1.0e6
            });
            let p = pass_times(&spans);
            let _ = writeln!(profile,
                "GPU_MS collected_at={} slot={slot} frame={:.3} setup={:.3} gbuffer={:.3} lighting={:.3} reflections={:.3} glass={:.3} aa({antialias:?})={:.3} overlay={:.3} copy={:.3}",
                self.presented, p.frame, p.setup, p.gbuffer, p.lighting, p.reflections,
                p.glass, p.aa, p.overlay, p.copy);
        }
        let mut lighting_span = 0.0;
        if times.print {
            for (k, w) in raw.windows(2).enumerate() {
                let ms = tick_delta(w[0], w[1], bits) as f64 * period / 1.0e6;
                // Span 2 is gbuffer bottom to lighting bottom: the GPU_MS lighting column.
                if k == 2 {
                    lighting_span = ms;
                }
                times.frame[k] += ms;
            }
            times
                .frame_spans
                .push((raw[0], raw[FRAME_STAMPS as usize - 1]));
        }
        let ids = std::mem::take(&mut times.lighting_ids[slot]);
        let geom = std::mem::take(&mut times.lighting_geom[slot]);
        let tags = std::mem::take(&mut self.lighting.frame_tags[slot]);
        let shadow = self.lighting.frame_shadow[slot];
        let prefill = self.lighting.frame_prefill[slot];
        let counts = self.lighting.frame_counts[slot];
        let mut bucket_ms = [0.0f64; BUCKETS];
        if !ids.is_empty() && !times.lighting_pool.is_null() {
            // Pass stamps stop before the ReSTIR queries. A longer list is not timed.
            let stamp_n = (ids.len() + 1).min(RESTIR_STAMP_AT as usize);
            let mut g = vec![0u64; stamp_n];
            // One cast for both query ranges. A second `slot as u32` is a new
            // lossy-cast line, and the baseline does not allow it.
            let stamp_base = slot as u32 * LIGHTING_STAMPS;
            let got = unsafe {
                (self.fns.get_query_results)(
                    self.device,
                    times.lighting_pool,
                    stamp_base,
                    g.len() as u32,
                    8 * g.len(),
                    g.as_mut_ptr() as *mut c_void,
                    8,
                    0x1,
                )
            };
            if got == 0 {
                if times.print && times.lighting_disp.len() != ids.len() {
                    times.lighting_disp = ids.iter().map(|&p| (p, 0.0)).collect();
                    times.lighting_shape = geom;
                }
                let mut shade_ms = 0.0;
                let mut pass_id_ms = [0.0f64; 10];
                for (i, (&pass, w)) in ids.iter().zip(g.windows(2)).enumerate() {
                    let ms = tick_delta(w[0], w[1], bits) as f64 * period / 1.0e6;
                    if pass < pass_id_ms.len() {
                        pass_id_ms[pass] += ms;
                    }
                    if times.print && pass < times.lighting.len() {
                        times.lighting[pass] += ms;
                    }
                    if times.print {
                        times.lighting_disp[i].1 += ms;
                    }
                    let tag = tags.get(i).copied().unwrap_or(pass as u8) as usize;
                    if tag < BUCKETS {
                        bucket_ms[tag] += ms;
                        if times.print {
                            times.lighting_bucket[tag] += ms;
                        }
                    }
                    if tag == B_DIRECT as usize {
                        shade_ms += ms;
                    }
                    if shadow && (tag == B_DIRECT as usize || tag == B_HIT as usize) {
                        bucket_ms[B_SHADOWS as usize] += ms;
                    }
                }
                let restir_at = self.lighting.restir_query[slot];
                if restir_at != u32::MAX {
                    let mut raw = [0u64; 4];
                    let restir_got = unsafe {
                        (self.fns.get_query_results)(
                            self.device,
                            times.lighting_pool,
                            restir_at,
                            4,
                            32,
                            raw.as_mut_ptr().cast::<c_void>(),
                            8,
                            0x1,
                        )
                    };
                    let mut prepare_raw = [0u64; 2];
                    let prepare_got = unsafe {
                        (self.fns.get_query_results)(
                            self.device,
                            times.lighting_pool,
                            stamp_base + RESTIR_PREPARE_AT,
                            2,
                            16,
                            prepare_raw.as_mut_ptr().cast::<c_void>(),
                            8,
                            0x1,
                        )
                    };
                    if restir_got == 0 {
                        let part = |a, b| tick_delta(a, b, bits) as f64 * period / 1.0e6;
                        let parts = [
                            part(raw[0], raw[1]),
                            part(raw[1], raw[2]),
                            part(raw[2], raw[3]),
                        ];
                        let sum = parts[0] + parts[1] + parts[2];
                        bucket_ms[B_DIRECT as usize] += sum;
                        let prepare_ms = if prepare_got == 0 {
                            part(prepare_raw[0], prepare_raw[1])
                        } else {
                            0.0
                        };
                        let frame_parts = [parts[0], parts[1], parts[2], prepare_ms, shade_ms];
                        self.lighting.restir_ms_last = frame_parts;
                        for (i, ms) in frame_parts.into_iter().enumerate() {
                            self.lighting.restir_ms_sum[i] += ms;
                        }
                        self.lighting.restir_ms_frames =
                            self.lighting.restir_ms_frames.saturating_add(1);
                        if times.print {
                            times.lighting[3] += sum;
                            times.lighting_bucket[B_DIRECT as usize] += sum;
                            times.restir[0] += parts[0];
                            times.restir[1] += parts[1];
                            times.restir[2] += parts[2];
                            if prepare_got == 0 {
                                times.restir[3] += part(prepare_raw[0], prepare_raw[1]);
                            }
                            times.restir[4] += shade_ms;
                            times.restir_frames += 1;
                        }
                    }
                }
                if times.print {
                    times.lighting_frames += 1;
                    if prefill {
                        times.prefill_frames += 1;
                    }
                }
                self.lighting.last_ms = bucket_ms;
                self.lighting.last_dispatches = counts;
                self.lighting.pass_id_ms = pass_id_ms;
                self.lighting.span_ms = lighting_span;
                self.lighting.pass_samples = self.lighting.pass_samples.saturating_add(1);
                if times.record {
                    let world_rays = std::mem::take(&mut times.pending_world_rays);
                    let world_relit = std::mem::take(&mut times.pending_world_relit);
                    times.recorded += 1;
                    let sample = gi_sample_from(
                        times.recorded,
                        &bucket_ms,
                        &stats_words,
                        world_rays,
                        world_relit,
                    );
                    times.samples.push_back(sample);
                    while times.samples.len() > GI_SAMPLE_CAP {
                        times.samples.pop_front();
                    }
                }
            }
        }
        if !times.print {
            return;
        }
        times.frames += 1;
        let since = *times.since.get_or_insert_with(std::time::Instant::now);
        if times.frames < times.every {
            return;
        }
        let n = f64::from(times.frames);
        let seconds = since.elapsed().as_secs_f64().max(1.0e-6);
        let f = times.frame.map(|v| v / n);
        let passes = pass_times(&f);
        eprintln!(
            "GPU_MS frames={} size={}x{} present={} setup={:.3} gbuffer={:.3} aa({:?})={:.3} overlay={:.3} copy={:.3} nonlight={:.3} lighting={:.3} frame={:.3} hdr={:.3} reflections={:.3} glass={:.3} | fps={:.0}",
            times.frames,
            self.extent_w,
            self.extent_h,
            present_name(self.present_mode),
            passes.setup,
            passes.gbuffer,
            antialias,
            passes.aa,
            passes.overlay,
            passes.copy,
            passes.nonlight,
            passes.lighting,
            passes.frame,
            self.lighting.hdr_ms,
            passes.reflections,
            passes.glass,
            n / seconds,
        );
        if times.lighting_frames > 0 && std::env::var_os("GENOS_GPU_DISPATCH").is_some() {
            let lf = f64::from(times.lighting_frames);
            let parts: Vec<String> = times
                .lighting_disp
                .iter()
                .enumerate()
                .map(|(i, (p, ms))| {
                    let (gx, gy) = times.lighting_shape.get(i).copied().unwrap_or((0, 0));
                    let shape = if gy == LIGHTING_DENSE_ENTRIES {
                        // gx is the resolve phase. The group count is the
                        // indirect word, one group per 64 traced rays, and
                        // each thread takes one ray.
                        format!("phase={gx} groups=indirect local=64 trip=1")
                    } else if gy == LIGHTING_DENSE_RAYS {
                        "groups=indirect local=64".to_string()
                    } else if gy >= 1u32 << 30 {
                        format!("groups={gx}x1 local=64")
                    } else if *p == 8 && gy > 1 {
                        format!("groups={gx}x{gy} local=8x8")
                    } else {
                        format!("groups={gx}x{gy} local=64")
                    };
                    format!("{i}:p{p}={:.3} {shape}", ms / lf)
                })
                .collect();
            eprintln!("LIGHTING_DISPATCH {}", parts.join(" "));
            times.lighting_disp.clear();
        }
        if times.lighting_frames > 0 {
            let g = times.lighting.map(|v| v / f64::from(times.lighting_frames));
            eprintln!(
                "LIGHTING_MS frames={} compact={:.3} place={:.3} trace={:.3} light={:.3} gather={:.3} filter={:.3} cache={:.3} compose={:.3} atrous={:.3} total={:.3} async_rounds={} async_ms={:.3} async_compact={:.3} async_trace={:.3} async_light={:.3} async_cache={:.3} cache_rays={:.3} light_px={:.3} light_hit={:.3} prefill={:.3}{}{}{}",
                times.lighting_frames,
                g[0],
                g[1],
                g[2],
                g[3],
                g[4],
                g[5],
                g[6],
                g[7],
                g[8],
                g.iter().sum::<f64>(),
                times.world_runs,
                times.world_ms / f64::from(times.world_runs.max(1)),
                times.world_pass[0] / f64::from(times.world_runs.max(1)),
                times.world_pass[1] / f64::from(times.world_runs.max(1)),
                times.world_pass[2] / f64::from(times.world_runs.max(1)),
                times.world_pass[3] / f64::from(times.world_runs.max(1)),
                times.lighting_bucket[B_CACHE_RAYS as usize] / f64::from(times.lighting_frames),
                // `light=` splits into pixels + kept hits and cache-ray hits. The
                // shadows bucket only mirrors those two dispatches (it is not a
                // pass), so it is left out of this line to avoid a double count.
                times.lighting_bucket[B_DIRECT as usize] / f64::from(times.lighting_frames),
                times.lighting_bucket[B_HIT as usize] / f64::from(times.lighting_frames),
                times.prefill_frames as f64 / f64::from(times.lighting_frames),
                self.last_unfilled
                    .map_or_else(String::new, |stats| format!(" | {}", stats.line())),
                lamp_pick_line,
                if times.restir_frames > 0 {
                    let n = f64::from(times.restir_frames);
                    format!(
                        " restir_prepare={:.3} restir_initial={:.3} restir_temporal={:.3} restir_spatial={:.3} restir_shade={:.3}",
                        times.restir[3] / n,
                        times.restir[0] / n,
                        times.restir[1] / n,
                        times.restir[2] / n,
                        times.restir[4] / n
                    )
                } else {
                    String::new()
                }
            );
        }
        if times.cascade_frames > 0 {
            let c = times.cascade.map(|v| v / f64::from(times.cascade_frames));
            eprintln!(
                "CASCADE_MS frames={} claim={:.3} upper_coarse={:.3} upper_mid={:.3} upper_fine={:.3} l0={:.3} total={:.3} (inside compose=)",
                times.cascade_frames,
                c[0],
                c[1],
                c[2],
                c[3],
                c[4],
                c.iter().sum::<f64>(),
            );
        }
        if !times.light_spans.is_empty() {
            let (light, inside) = overlap_ms(&times.light_spans, &times.frame_spans, period);
            eprintln!(
                "GPU_OVERLAP async_light_ms={light:.2} while_a_frame_ran_ms={inside:.2} share={:.2}",
                inside / light.max(1.0e-9)
            );
        }
        if !times.placed {
            let [local, all] = self.upload_local.get();
            eprintln!("GPU_MEM upload buffers in device-local memory: {local} of {all}");
        }
        roll_printed_times(times);
    }

    fn reset_queries(&self, slot: usize) {
        unsafe {
            (self.fns.cmd_reset_query)(self.cmd, self.query_pool, (slot * 2) as u32, 2);
        }
    }

    fn write_stamp(&self, slot: usize, index: u32, stage: u32) {
        unsafe {
            (self.fns.cmd_write_timestamp)(
                self.cmd,
                stage,
                self.query_pool,
                (slot * 2) as u32 + index,
            );
        }
    }

    /// The slot fence has already been waited. Read the timestamp span if this slot still owes one.
    fn collect_slot_after_wait(&mut self, slot: usize) -> Result<(), String> {
        if !self.stamp_pending[slot] {
            return Ok(());
        }
        if self.inflight.front().copied() != Some(slot) {
            return Err("profile slot finished out of order".into());
        }
        let duration = self.read_span(slot)?;
        self.stamp_pending[slot] = false;
        self.inflight.pop_front();
        self.ready.push_back(duration);
        Ok(())
    }

    fn collect_submitted_if_ready(&mut self) -> Result<Option<Duration>, String> {
        let Some(slot) = self.submitted_slot else {
            return Ok(None);
        };
        if self.inflight.front().copied() != Some(slot) || !self.stamp_pending[slot] {
            return Ok(None);
        }
        let status = unsafe { (self.fns.fence_status)(self.device, self.fences[slot]) };
        if status == 1 {
            return Ok(None);
        }
        self.check_gpu(status, "timestamp fence")?;
        let duration = self.read_span(slot)?;
        self.stamp_pending[slot] = false;
        self.inflight.pop_front();
        Ok(Some(duration))
    }

    fn collect_ready(&mut self, wait: bool) -> Result<(), String> {
        while let Some(slot) = self.inflight.front().copied() {
            if !self.stamp_pending[slot] {
                self.inflight.pop_front();
                continue;
            }
            let fence = self.fences[slot];
            if wait {
                self.wait_fence(fence, "profile fence")?;
            } else {
                let status = unsafe { (self.fns.fence_status)(self.device, fence) };
                if status == 1 {
                    break;
                }
                self.check_gpu(status, "profile fence")?;
            }
            let duration = self.read_span(slot)?;
            self.stamp_pending[slot] = false;
            self.inflight.pop_front();
            self.ready.push_back(duration);
        }
        Ok(())
    }

    fn read_span(&self, slot: usize) -> Result<Duration, String> {
        let mut raw = [0u64; 2];
        let waited = unsafe {
            (self.fns.get_query_results)(
                self.device,
                self.query_pool,
                (slot * 2) as u32,
                2,
                std::mem::size_of::<[u64; 2]>(),
                raw.as_mut_ptr() as *mut c_void,
                8,
                0x1 | 0x2,
            )
        };
        check(waited, "timestamp query")?;
        let delta = tick_delta(raw[0], raw[1], self.timestamp_bits);
        if raw[0] == 0 || raw[1] == 0 || delta == 0 {
            return Err("timestamp query returned no device time".into());
        }
        let nanos = delta as f64 * f64::from(self.timestamp_period);
        if !nanos.is_finite() || nanos < 0.0 || nanos > u64::MAX as f64 {
            return Err("timestamp period produced a bad duration".into());
        }
        Ok(Duration::from_nanos(nanos.round() as u64))
    }

    fn idle_device(&self) {
        self.presenter.wait();
        let wait = self.fns.device_wait;
        let device = self.device;
        block(|| unsafe { wait(device) });
    }

    /// Wait until `fence` signals. A short wait stays on this thread. A longer
    /// one dispatches the seat so a ping is not missed.
    fn wait_fence(&self, fence: Handle, what: &str) -> Result<(), String> {
        if fence.is_null() {
            return Ok(());
        }
        let status = unsafe { (self.fns.fence_status)(self.device, fence) };
        if status == VK_SUCCESS {
            return Ok(());
        }
        self.note_device_loss(status, what);
        let timed = unsafe { (self.fns.wait_fences)(self.device, 1, &fence, 1, FENCE_BUDGET_NS) };
        if timed == VK_SUCCESS {
            return Ok(());
        }
        if timed != VK_TIMEOUT && timed != VK_NOT_READY {
            return self.check_gpu(timed, what);
        }
        self.note_slow_wait(fence, what);
        let wait = self.fns.wait_fences;
        let device = self.device;
        let mut result = VK_SUCCESS;
        block(|| {
            result = unsafe { wait(device, 1, &fence, 1, u64::MAX) };
        });
        self.check_gpu(result, what)
    }

    fn wait_flight(&mut self, slot: usize) -> Result<(), String> {
        self.wait_fence(self.fences[slot], "flight wait")
    }

    /// Wait `fence` when it belongs to a flight that has a submit in flight.
    ///
    /// An out-of-date acquire resets the fence and returns before submit, so
    /// the slot is not live. Waiting that fence never returns.
    fn wait_live_fence(&mut self, fence: Handle, what: &str) -> Result<(), String> {
        if let Some(slot) = (0..2).find(|&slot| std::ptr::eq(self.fences[slot], fence)) {
            if !self.flight_live[slot] {
                return Ok(());
            }
        }
        self.wait_fence(fence, what)
    }

    fn wait_all_inflight(&mut self) -> Result<(), String> {
        for slot in 0..2 {
            if self.flight_live[slot] {
                self.wait_flight(slot)?;
            }
        }
        Ok(())
    }

    pub(crate) fn teardown_drained(&self) -> bool {
        self.teardown_drained.get()
    }

    pub(crate) fn freed_before_drain(&self) -> bool {
        self.freed_before_drain.get()
    }

    pub(crate) fn teardown_frees(&self) -> u32 {
        self.teardown_frees.get()
    }

    /// The next frame resets its fence and returns out of date before submit.
    pub(crate) fn fail_next_acquire(&mut self) {
        self.fail_next_acquire = true;
    }

    fn read_host(&mut self, slot: usize) -> Result<Vec<u8>, String> {
        // Recreating the swapchain can release a previously retained host.
        if self.hosts[slot].memory.is_null() || self.hosts[slot].size < self.picture_host_bytes() {
            return Err(format!("earlier picture unavailable in flight {slot}"));
        }
        self.wait_live_fence(self.fences[slot], "earlier frame")?;
        let saved = copy_buffer(&self.host);
        self.host = copy_buffer(&self.hosts[slot]);
        let pixels = self.read_color()?;
        let freed = self.hosts[slot].buffer;
        let mut host = std::mem::replace(&mut self.hosts[slot], Buffer::empty());
        self.destroy_buffer(&mut host);
        self.host = if saved.buffer.is_null() || saved.buffer == freed {
            Buffer::empty()
        } else {
            saved
        };
        Ok(pixels)
    }

    fn wait_gpu(&mut self) -> Result<(), String> {
        self.wait_fence(self.fence, "present wait")?;
        let submitted = 1 - self.flight.min(1);
        self.flight_live[submitted] = false;
        self.collect_froxel_time();
        // This fence is the submission just recorded. Its stamps are done.
        // The slot still in flight is not read.
        if self.particle_stamps_pending[submitted] {
            self.particle_query_ready[submitted] = true;
            self.particle_stamps_pending[submitted] = false;
            self.collect_particle_stats_slot(submitted);
        }
        Ok(())
    }

    fn present(&mut self) -> Result<VkResult, String> {
        self.present_scene(false)
    }

    fn present_scene(&mut self, overlap: bool) -> Result<VkResult, String> {
        let result = self.send_present(overlap)?;
        if result != OUT_OF_DATE {
            self.presented += 1;
            if self.presented == 1 || self.presented.is_multiple_of(300) {
                self.log_memory("sample");
            }
        }
        Ok(result)
    }

    fn queue_present(&self) -> Result<VkResult, String> {
        self.send_present(false)
    }

    fn send_present(&self, overlap: bool) -> Result<VkResult, String> {
        let Some(target) = self.presentation else { return Ok(VK_SUCCESS) };
        let request = presenter::Request {
            call: target.present,
            queue: self.queue,
            swap: self.swapchain,
            index: self.present_index,
            wait: self.render_done,
        };
        let result = self.presenter.submit(request, overlap)?;
        self.note_device_loss(result, "present");
        match result {
            VK_SUCCESS | SUBOPTIMAL | OUT_OF_DATE => Ok(result),
            _ => Err(format!("present failed: {result}")),
        }
    }

    /// Copy the last frame's picture into host memory, after that frame's fence.
    ///
    /// Reuses that frame's command buffer and fence; the next frame on this flight
    /// waits for the fence as usual.
    fn copy_last_picture(&mut self, with_scene: bool) -> Result<(), String> {
        self.wait_gpu()?;
        self.ensure_picture_host()?;
        unsafe {
            let fences = [self.fence];
            check(
                (self.fns.reset_fences)(self.device, 1, fences.as_ptr()),
                "reset fence",
            )?;
            check((self.fns.reset_cmd)(self.cmd, 0), "reset cmd")?;
            self.begin_reused(self.cmd)?;
            self.copy_color_to_buffer();
            if with_scene {
                self.copy_scene_for_readback();
            }
            check((self.fns.end_cmd)(self.cmd), "end cmd")?;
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
            let cmd = [self.cmd];
            let submit = Submit {
                s_type: 4,
                next: std::ptr::null(),
                wait_count: 0,
                waits: std::ptr::null(),
                stages: std::ptr::null(),
                cmd_count: 1,
                cmds: cmd.as_ptr(),
                signal_count: 0,
                signals: std::ptr::null(),
            };
            self.check_gpu(
                (self.fns.queue_submit)(
                    self.queue,
                    1,
                    &submit as *const Submit as *const u8,
                    self.fence,
                ),
                "submit copy",
            )?;
        }
        self.wait_gpu()
    }

    fn read_color(&self) -> Result<Vec<u8>, String> {
        let bytes = self.extent_w as usize * self.extent_h as usize * 4;
        if self.hdr_output != crate::hdr_output::HdrSwapchain::Sdr {
            return self.read_color_of_hdr(bytes);
        }
        let mut out = vec![0u8; bytes];
        unsafe {
            let mut mapped = std::ptr::null_mut();
            check(
                (self.fns.map_mem)(
                    self.device,
                    self.host.memory,
                    0,
                    self.host.size,
                    0,
                    &mut mapped,
                ),
                "map readback",
            )?;
            std::ptr::copy_nonoverlapping(mapped as *const u8, out.as_mut_ptr(), bytes);
            (self.fns.unmap_mem)(self.device, self.host.memory);
        }
        Ok(out)
    }

    /// BGRA8 picture of an HDR frame. The swapchain holds PQ or fp16 words, so
    /// the display pass stores the SDR bytes after the packed fp16 image.
    fn read_color_of_hdr(&self, bytes: usize) -> Result<Vec<u8>, String> {
        let pixels = bytes / 4;
        let tail = pixels.saturating_mul(8);
        let need = tail.saturating_add(bytes);
        let buffer = self.lighting.hdr_encode.buffer;
        let size = self.lighting.hdr_encode.size;
        if buffer.is_null() || usize::try_from(size).unwrap_or(0) < need {
            return Err("hdr readback: encode buffer missing".to_string());
        }
        self.copy_device_range(
            buffer,
            u64::try_from(tail).unwrap_or(0),
            u64::try_from(bytes).unwrap_or(0),
        )
    }

    fn picture_host_bytes(&self) -> u64 {
        let bpp = if self.format == crate::hdr_output::FORMAT_R16F {
            8
        } else {
            4
        };
        u64::from(self.extent_w)
            .saturating_mul(u64::from(self.extent_h))
            .saturating_mul(bpp)
    }

    /// The picture readback buffer is allocated for the copy and freed after the read.
    fn ensure_picture_host(&mut self) -> Result<(), String> {
        let bytes = self.picture_host_bytes();
        if bytes == 0 {
            return Ok(());
        }
        let slot = self.flight;
        if self.hosts[slot].size < bytes {
            let next = self.make_buffer(bytes, 0x2, Memory::Readback)?;
            let mut old = std::mem::replace(&mut self.hosts[slot], next);
            self.destroy_buffer(&mut old);
        }
        self.host = copy_buffer(&self.hosts[slot]);
        Ok(())
    }

    fn free_picture_host(&mut self) {
        let handle = self.host.buffer;
        if handle.is_null() {
            return;
        }
        for slot in 0..2 {
            if self.hosts[slot].buffer == handle {
                let mut host = std::mem::replace(&mut self.hosts[slot], Buffer::empty());
                self.destroy_buffer(&mut host);
            }
        }
        self.host = Buffer::empty();
    }

    /// Device scene image to the host buffer. The fence has already waited.
    /// The host buffer is allocated here and freed by [`Self::read_scene_host`].
    fn copy_scene_for_readback(&mut self) {
        let src = self.lighting.scene_lin.buffer;
        let need = self.lighting.scene_lin.size;
        if src.is_null() || need == 0 {
            return;
        }
        if self.lighting.scene_host.buffer.is_null() || self.lighting.scene_host.size < need {
            let Ok(host) = self.make_buffer(need, 0x2, Memory::Readback) else {
                return;
            };
            let mut old = std::mem::replace(&mut self.lighting.scene_host, host);
            self.destroy_buffer(&mut old);
        }
        let dst = self.lighting.scene_host.buffer;
        if dst.is_null() {
            return;
        }
        let size = need.min(self.lighting.scene_host.size);
        if size == 0 {
            return;
        }
        #[repr(C)]
        struct Region {
            src: u64,
            dst: u64,
            size: u64,
        }
        let region = Region {
            src: 0,
            dst: 0,
            size,
        };
        unsafe {
            (self.fns.cmd_copy_buffer)(
                self.cmd,
                src,
                dst,
                1,
                &region as *const Region as *const u8,
            );
        }
    }

    fn read_scene_host(&mut self) -> Result<crate::hdr_output::SceneRead, String> {
        let width = usize::try_from(self.extent_w).unwrap_or(0);
        let height = usize::try_from(self.extent_h).unwrap_or(0);
        let pixels = width.saturating_mul(height);
        let bytes = u64::try_from(pixels.saturating_mul(8)).unwrap_or(0);
        let empty = crate::hdr_output::SceneRead {
            width: 0,
            height: 0,
            rgb: Vec::new(),
            distance_m: Vec::new(),
        };
        if bytes == 0
            || self.lighting.scene_host.memory.is_null()
            || self.lighting.scene_host.size < bytes
        {
            return Ok(empty);
        }
        let size = usize::try_from(bytes).unwrap_or(0);
        let mut raw = vec![0u8; size];
        unsafe {
            let mut mapped = std::ptr::null_mut();
            if (self.fns.map_mem)(
                self.device,
                self.lighting.scene_host.memory,
                0,
                bytes,
                0,
                &mut mapped,
            ) != 0
            {
                return Ok(empty);
            }
            std::ptr::copy_nonoverlapping(mapped.cast::<u8>(), raw.as_mut_ptr(), size);
            (self.fns.unmap_mem)(self.device, self.lighting.scene_host.memory);
        }
        let values = crate::hdr_output::rgba_f32_from_rgba16f(&raw, pixels);
        let read = crate::hdr_output::scene_read_from_rgba(self.extent_w, self.extent_h, &values);
        let mut host = std::mem::replace(&mut self.lighting.scene_host, Buffer::empty());
        self.destroy_buffer(&mut host);
        Ok(read)
    }

    /// One binary semaphore per current swapchain image. Replaces any previous set.
    fn make_present_sems(&mut self) -> Result<(), String> {
        self.destroy_present_sems();
        let count = self.swap_images.len();
        self.present_sems.reserve(count);
        for _ in 0..count {
            let sem = self.make_sem()?;
            self.present_sems.push(sem);
        }
        if let Some(sem) = self.present_sems.first().copied() {
            self.render_done = sem;
        }
        Ok(())
    }

    fn destroy_present_sems(&mut self) {
        if self.device.is_null() {
            self.present_sems.clear();
            return;
        }
        let sems = std::mem::take(&mut self.present_sems);
        for sem in sems {
            if !sem.is_null() {
                unsafe {
                    (self.fns.destroy_sem)(self.device, sem, std::ptr::null());
                }
            }
        }
    }

    fn make_sem(&mut self) -> Result<Handle, String> {
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
        }
        let info = Info {
            s_type: 9,
            next: std::ptr::null(),
            flags: 0,
        };
        let mut sem = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_sem)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut sem,
                ),
                "semaphore",
            )?;
        }
        Ok(sem)
    }

    fn make_scene_buffers(&mut self) -> Result<(), String> {
        self.scene_buf = self.make_buffer(pack::SCENE_CAPACITY as u64, 0x20, Memory::Upload)?;
        let share = self.light_families();
        self.instance_bufs = [
            self.make_buffer_queues(5120, 0x20, Memory::Upload, &share)?,
            self.make_buffer_queues(5120, 0x20, Memory::Upload, &share)?,
        ];
        self.make_bone_buffers(&share)?;
        self.particle_buf =
            self.make_buffer_queues(16 + 256 * 256 * 4, 0x20, Memory::Upload, &share)?;
        self.overlay_atlas_buf = self.make_buffer_queues(16, 0x20, Memory::Upload, &share)?;
        self.write_buffer(&self.overlay_atlas_buf, &[0u8; 16])?;
        self.atlas_sampler = self.make_sampler()?;
        self.atlas_mode = self.make_buffer(atlas::MODE_SIZE, 0x10, Memory::Upload)?;
        self.write_atlas_mode()?;
        self.sampled_color = self.make_atlas_image(1, 1, 37, 1)?;
        self.sampled_normal = self.make_atlas_image(1, 1, 37, 1)?;
        self.sampled_size = [(1, 1), (1, 1)];
        self.sampled_format = [37, 37];
        self.sampled_mips = [1, 1];
        self.atlas_readback = self.make_buffer(4, 0x2, Memory::Readback)?;
        self.page_readback = self.make_buffer(4, 0x2, Memory::Readback)?;
        // The CPU never stores a mip here. A skipped copy reads back as zero.
        self.write_buffer(&self.atlas_readback, &[0, 0, 0, 0])?;
        self.write_buffer(&self.page_readback, &[0, 0, 0, 0])?;
        // S70C: one resident scene, written by deltas in the frame's command stream.
        self.frame_scene[0] =
            self.make_buffer(pack::SCENE_CAPACITY as u64, 0x20 | 0x2, Memory::Device)?;
        self.frame_scene[1] = copy_buffer(&self.frame_scene[0]);
        self.scene_shadow.clear();
        self.write_buffer(&self.particle_buf, &vec![0u8; 16])?;
        self.mesh_field_cap = 1 << 16;
        self.mesh_field =
            self.make_buffer_queues(self.mesh_field_cap, 0x20 | 0x2, Memory::Device, &share)?;
        // The empty set, recorded by the first frame.
        self.mesh_field_layout = 0;
        let header = crate::mesh_field::FIELD_HEADER * 4;
        self.mesh_field_shadow = vec![0u8; header];
        self.mesh_field_dirty = vec![(0, header)];
        #[repr(C)]
        struct Size {
            kind: u32,
            count: u32,
        }
        #[repr(C)]
        struct PoolInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            max_sets: u32,
            size_count: u32,
            sizes: *const Size,
        }
        // Two raster sets: storage buffers, the atlas-mode uniform, and two samplers.
        let sizes = [
            Size { kind: 7, count: 20 },
            Size { kind: 6, count: 4 },
            Size { kind: 1, count: 8 },
        ];
        let pool = PoolInfo {
            s_type: 33,
            next: std::ptr::null(),
            flags: 0,
            max_sets: 2,
            size_count: sizes.len() as u32,
            sizes: sizes.as_ptr(),
        };
        unsafe {
            check(
                (self.fns.create_desc_pool)(
                    self.device,
                    &pool as *const PoolInfo as *const u8,
                    std::ptr::null(),
                    &mut self.desc_pool,
                ),
                "descriptor pool",
            )?;
            #[repr(C)]
            struct Alloc {
                s_type: i32,
                next: *const c_void,
                pool: Handle,
                count: u32,
                layouts: *const Handle,
            }
            let layouts = [self.desc_layout; 2];
            let alloc = Alloc {
                s_type: 34,
                next: std::ptr::null(),
                pool: self.desc_pool,
                count: 2,
                layouts: layouts.as_ptr(),
            };
            let mut sets = [std::ptr::null_mut(); 2];
            check(
                (self.fns.alloc_desc)(
                    self.device,
                    &alloc as *const Alloc as *const u8,
                    sets.as_mut_ptr(),
                ),
                "descriptor set",
            )?;
            self.raster_sets = sets;
        }
        self.desc_set = self.raster_sets[0];
        self.log_bindings();
        self.write_raster_sets()?;
        self.write_buffer(&self.scene_buf, &vec![0u8; pack::SCENE_TAIL])?;
        self.make_compute_pool()?;
        self.make_audio()?;
        Ok(())
    }

    /// The command pool on the compute family, for the async light cache rounds.
    fn make_compute_pool(&mut self) -> Result<(), String> {
        #[repr(C)]
        struct PoolInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            family: u32,
        }
        let pool = PoolInfo {
            s_type: 39,
            next: std::ptr::null(),
            flags: 0x2,
            family: self.compute_family,
        };
        unsafe {
            check(
                (self.fns.create_pool)(
                    self.device,
                    &pool as *const PoolInfo as *const u8,
                    std::ptr::null(),
                    &mut self.compute_pool,
                ),
                "compute command pool",
            )
        }
    }

    /// Queue families that share the lighting's buffers (graphics, and compute when
    /// it is a separate family).
    fn light_families(&self) -> Vec<u32> {
        if self.compute_family == self.queue_family {
            Vec::new()
        } else {
            vec![self.queue_family, self.compute_family]
        }
    }

    /// Point both frames' raster sets at the scene, the particle image, that frame's
    /// instances, the traced meshes, the G-buffer, and the device atlases.
    fn write_raster_sets(&self) -> Result<(), String> {
        for slot in 0..2 {
            self.write_descriptors(
                self.raster_sets[slot],
                &self.frame_scene[slot],
                &self.instance_bufs[slot],
                &self.bone_bufs[slot],
                self.skin_cache.output(slot, &self.bone_bufs[slot]),
            )?;
        }
        Ok(())
    }

    fn make_audio(&mut self) -> Result<(), String> {
        self.audio_rays = self.make_buffer(8192, 0x20, Memory::Upload)?;
        self.audio_gains = self.make_buffer(4096, 0x20, Memory::Readback)?;
        #[repr(C)]
        struct Binding {
            binding: u32,
            kind: u32,
            count: u32,
            stages: u32,
            samplers: *const c_void,
        }
        #[repr(C)]
        struct SetInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            count: u32,
            bindings: *const Binding,
        }
        let bindings = [
            Binding {
                binding: 0,
                kind: 7,
                count: 1,
                stages: 0x20,
                samplers: std::ptr::null(),
            },
            Binding {
                binding: 1,
                kind: 7,
                count: 1,
                stages: 0x20,
                samplers: std::ptr::null(),
            },
            Binding {
                binding: 2,
                kind: 7,
                count: 1,
                stages: 0x20,
                samplers: std::ptr::null(),
            },
        ];
        let set_info = SetInfo {
            s_type: 32,
            next: std::ptr::null(),
            flags: 0,
            count: 3,
            bindings: bindings.as_ptr(),
        };
        unsafe {
            check(
                (self.fns.create_desc_layout)(
                    self.device,
                    &set_info as *const SetInfo as *const u8,
                    std::ptr::null(),
                    &mut self.audio_desc_layout,
                ),
                "audio descriptor layout",
            )?;
        }
        #[repr(C)]
        struct LayoutInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            set_count: u32,
            sets: *const Handle,
            push_count: u32,
            push: *const c_void,
        }
        let sets = [self.audio_desc_layout];
        let layout = LayoutInfo {
            s_type: 30,
            next: std::ptr::null(),
            flags: 0,
            set_count: 1,
            sets: sets.as_ptr(),
            push_count: 0,
            push: std::ptr::null(),
        };
        unsafe {
            check(
                (self.fns.create_layout)(
                    self.device,
                    &layout as *const LayoutInfo as *const u8,
                    std::ptr::null(),
                    &mut self.audio_layout,
                ),
                "audio pipeline layout",
            )?;
        }
        let module = self.shader(AUDIO_SPV)?;
        #[repr(C)]
        struct Stage {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            stage: u32,
            module: Handle,
            name: *const i8,
            spec: *const c_void,
        }
        #[repr(C)]
        struct Pipe {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            stage: Stage,
            layout: Handle,
            base: Handle,
            base_index: i32,
        }
        let pipe = Pipe {
            s_type: 29,
            next: std::ptr::null(),
            flags: 0,
            stage: Stage {
                s_type: 18,
                next: std::ptr::null(),
                flags: 0,
                stage: 0x20,
                module,
                name: b"main\0".as_ptr() as *const i8,
                spec: std::ptr::null(),
            },
            layout: self.audio_layout,
            base: std::ptr::null_mut(),
            base_index: -1,
        };
        unsafe {
            let result = (self.fns.create_compute)(
                self.device,
                self.pipeline_cache,
                1,
                &pipe as *const Pipe as *const u8,
                std::ptr::null(),
                &mut self.audio_pipe,
            );
            (self.fns.destroy_shader)(self.device, module, std::ptr::null());
            check(result, "audio pipeline")?;
        }
        #[repr(C)]
        struct Size {
            kind: u32,
            count: u32,
        }
        #[repr(C)]
        struct PoolInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            max_sets: u32,
            size_count: u32,
            sizes: *const Size,
        }
        let size = Size { kind: 7, count: 3 };
        let pool = PoolInfo {
            s_type: 33,
            next: std::ptr::null(),
            flags: 0,
            max_sets: 1,
            size_count: 1,
            sizes: &size,
        };
        unsafe {
            check(
                (self.fns.create_desc_pool)(
                    self.device,
                    &pool as *const PoolInfo as *const u8,
                    std::ptr::null(),
                    &mut self.audio_desc_pool,
                ),
                "audio descriptor pool",
            )?;
            #[repr(C)]
            struct Alloc {
                s_type: i32,
                next: *const c_void,
                pool: Handle,
                count: u32,
                layouts: *const Handle,
            }
            let alloc = Alloc {
                s_type: 34,
                next: std::ptr::null(),
                pool: self.audio_desc_pool,
                count: 1,
                layouts: sets.as_ptr(),
            };
            check(
                (self.fns.alloc_desc)(
                    self.device,
                    &alloc as *const Alloc as *const u8,
                    &mut self.audio_set,
                ),
                "audio descriptor set",
            )?;
            #[repr(C)]
            struct CmdAlloc {
                s_type: i32,
                next: *const c_void,
                pool: Handle,
                level: u32,
                count: u32,
            }
            let cmd_alloc = CmdAlloc {
                s_type: 40,
                next: std::ptr::null(),
                pool: self.pool,
                level: 0,
                count: 1,
            };
            check(
                (self.fns.alloc_cmd)(
                    self.device,
                    &cmd_alloc as *const CmdAlloc as *const u8,
                    &mut self.audio_cmd,
                ),
                "audio command buffer",
            )?;
            #[repr(C)]
            struct FenceInfo {
                s_type: i32,
                next: *const c_void,
                flags: u32,
            }
            let fence = FenceInfo {
                s_type: 8,
                next: std::ptr::null(),
                flags: 0x1,
            };
            check(
                (self.fns.create_fence)(
                    self.device,
                    &fence as *const FenceInfo as *const u8,
                    std::ptr::null(),
                    &mut self.audio_fence,
                ),
                "audio fence",
            )?;
        }
        self.write_audio_descriptors()
    }

    fn write_audio_descriptors(&self) -> Result<(), String> {
        #[repr(C)]
        struct BufInfo {
            buffer: Handle,
            offset: u64,
            range: u64,
        }
        #[repr(C)]
        struct Write {
            s_type: i32,
            next: *const c_void,
            set: Handle,
            binding: u32,
            element: u32,
            count: u32,
            kind: u32,
            image: *const c_void,
            buffer: *const BufInfo,
            texel: *const c_void,
        }
        let infos = [
            BufInfo {
                buffer: self.scene_buf.buffer,
                offset: 0,
                range: u64::MAX,
            },
            BufInfo {
                buffer: self.audio_rays.buffer,
                offset: 0,
                range: u64::MAX,
            },
            BufInfo {
                buffer: self.audio_gains.buffer,
                offset: 0,
                range: u64::MAX,
            },
        ];
        let writes = [
            Write {
                s_type: 35,
                next: std::ptr::null(),
                set: self.audio_set,
                binding: 0,
                element: 0,
                count: 1,
                kind: 7,
                image: std::ptr::null(),
                buffer: &infos[0],
                texel: std::ptr::null(),
            },
            Write {
                s_type: 35,
                next: std::ptr::null(),
                set: self.audio_set,
                binding: 1,
                element: 0,
                count: 1,
                kind: 7,
                image: std::ptr::null(),
                buffer: &infos[1],
                texel: std::ptr::null(),
            },
            Write {
                s_type: 35,
                next: std::ptr::null(),
                set: self.audio_set,
                binding: 2,
                element: 0,
                count: 1,
                kind: 7,
                image: std::ptr::null(),
                buffer: &infos[2],
                texel: std::ptr::null(),
            },
        ];
        unsafe {
            (self.fns.update_desc)(
                self.device,
                3,
                writes.as_ptr() as *const u8,
                0,
                std::ptr::null(),
            );
        }
        Ok(())
    }

    fn transmission_gains(
        &mut self,
        listener: [f32; 3],
        sources: &[[f32; 3]],
    ) -> Result<Vec<f32>, String> {
        if sources.len() > 256 {
            return Err("too many audio sources".into());
        }
        if sources.is_empty() {
            return Ok(Vec::new());
        }
        self.sync_audio_scene()?;
        self.write_buffer(&self.audio_rays, &ray_bytes(listener, sources))?;
        self.write_buffer(&self.audio_gains, &vec![0u8; sources.len() * 4])?;
        self.wait_fence(self.audio_fence, "audio wait")?;
        let fences = [self.audio_fence];
        unsafe {
            check(
                (self.fns.reset_fences)(self.device, 1, fences.as_ptr()),
                "audio reset fence",
            )?;
            check((self.fns.reset_cmd)(self.audio_cmd, 0), "audio reset")?;
            self.begin_reused(self.audio_cmd)?;
            self.diagnostics.pass(self.audio_cmd, "audio_begin");
            #[repr(C)]
            struct MemBar {
                s_type: i32,
                next: *const c_void,
                src_access: u32,
                dst_access: u32,
            }
            let host = MemBar {
                s_type: 46,
                next: std::ptr::null(),
                src_access: 0x4000,
                dst_access: 0x20,
            };
            (self.fns.cmd_barrier)(
                self.audio_cmd,
                0x4000,
                0x800,
                0,
                1,
                &host as *const MemBar as *const c_void,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
            );
            (self.fns.cmd_bind_pipe)(self.audio_cmd, 1, self.audio_pipe);
            (self.fns.cmd_bind_set)(
                self.audio_cmd,
                1,
                self.audio_layout,
                0,
                1,
                &self.audio_set,
                0,
                std::ptr::null(),
            );
            let groups = (sources.len() as u32).div_ceil(64);
            (self.fns.cmd_dispatch)(self.audio_cmd, groups, 1, 1);
            let back = MemBar {
                s_type: 46,
                next: std::ptr::null(),
                src_access: 0x40,
                dst_access: 0x10,
            };
            (self.fns.cmd_barrier)(
                self.audio_cmd,
                0x800,
                0x4000,
                0,
                1,
                &back as *const MemBar as *const c_void,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
            );
            self.diagnostics.pass(self.audio_cmd, "audio_end");
            check((self.fns.end_cmd)(self.audio_cmd), "audio end")?;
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
            let cmd = [self.audio_cmd];
            let submit = Submit {
                s_type: 4,
                next: std::ptr::null(),
                wait_count: 0,
                waits: std::ptr::null(),
                stages: std::ptr::null(),
                cmd_count: 1,
                cmds: cmd.as_ptr(),
                signal_count: 0,
                signals: std::ptr::null(),
            };
            self.check_gpu(
                (self.fns.queue_submit)(
                    self.queue,
                    1,
                    &submit as *const Submit as *const u8,
                    self.audio_fence,
                ),
                "audio submit",
            )?;
            self.wait_fence(self.audio_fence, "audio done")?;
        }
        let memory = self.audio_gains.memory;
        let device = self.device;
        let map = self.fns.map_mem;
        let unmap = self.fns.unmap_mem;
        read_f32s(map, unmap, device, memory, sources.len())
    }

    /// Record the field's marked ranges into this frame (before any pass reads it).
    fn update_resident_fields(&mut self) -> Result<(), String> {
        const RUN: usize = 65536;
        if self.mesh_field.buffer.is_null()
            || (self.mesh_field_dirty.is_empty() && self.landscape_pending.is_empty())
        {
            return Ok(());
        }
        if self.lighting.async_on {
            // The async light cache reads the field too: let its round finish, and
            // hold the next one until this frame is done.
            self.wait_lighting_world();
            self.lighting.world_hold = self.lighting.world_hold.max(2);
        }
        let mut ranges = std::mem::take(&mut self.mesh_field_dirty);
        ranges.sort_unstable();
        // Transfer is in the source: the other flight may still be copying this
        // buffer. Queue order is not a memory dependency.
        self.memory_barrier(0x10000 | 0x1000, 0x1000, 0x20 | 0x8 | 0x1000, 0x1000);
        let mut sent = 0usize;
        for &(start, stop) in &ranges {
            let stop = stop.min(self.mesh_field_shadow.len());
            let mut at = start & !3;
            while at < stop {
                let end = (at + RUN)
                    .min(stop + 3 & !3)
                    .min(self.mesh_field_shadow.len());
                if end <= at {
                    break;
                }
                let chunk = self.mesh_field_shadow[at..end].to_vec();
                let cmd = self.cmd;
                let dst = self.mesh_field.buffer;
                let Ok(offset) = u64::try_from(at) else {
                    break;
                };
                self.write_device(cmd, dst, offset, &chunk)?;
                self.memory_barrier(0x1000, 0x1000, 0x1000, 0x1000);
                sent += end - at;
                at = end;
            }
        }
        let mut offset = self.mesh_field_shadow.len();
        let mut trees = std::mem::take(&mut self.landscape_pending).into_iter().peekable();
        let mut batch = Vec::new();
        while let Some(tree) = trees.next() {
            batch.extend(tree.iter().flat_map(|w| w.to_le_bytes()));
            if batch.len() >= 4 << 20 || trees.peek().is_none() {
                self.write_device(self.cmd, self.mesh_field.buffer, offset as u64, &batch)?;
                offset += batch.len();
                sent += batch.len();
                batch.clear();
            }
        }
        self.memory_barrier(0x1000, 0x10000, 0x1000, 0x20 | 0x8);
        self.diagnostics.mesh_upload(sent);
        if crate::scene_delta_trace() {
            eprintln!(
                "field delta runs {} bytes {} of {}",
                ranges.len(),
                sent,
                self.landscape_layout.2.max(offset)
            );
        }
        Ok(())
    }

    fn upload_scene(&mut self, pack: &Pack) -> Result<(), String> {
        let bytes = pack::scene_bytes(pack);
        self.frame_bytes.clone_from(&bytes);
        self.lighting.light_scene = lighting_scene_key(pack, &bytes);
        self.lighting.trace_key = lighting_trace_key(pack);
        if self.cone.occluders != pack.occs {
            self.cone.occluders.clone_from(&pack.occs);
            self.cone.occluders_changed = true;
        }
        self.note_lighting_sun(pack);
        self.background = pack.sky.map(crate::mesh::tone);
        Ok(())
    }

    /// Bring audio's copy of the occluders up to the latest scene (only when audio
    /// asks: the frame itself reads the resident scene).
    fn sync_audio_scene(&self) -> Result<(), String> {
        if self.frame_bytes.is_empty() {
            return Ok(());
        }
        let len = self.frame_bytes.len().min(self.scene_buf.size as usize);
        self.write_buffer(&self.scene_buf, &self.frame_bytes[..len])
    }

    fn upload_image(&self, bytes: &[u8]) -> Result<(), String> {
        self.write_buffer(&self.particle_buf, bytes)
    }

    fn upload_overlay_atlas(&mut self, bytes: &[u8]) -> Result<(), String> {
        let need = bytes.len() as u64;
        if self.overlay_atlas_buf.size < need {
            self.wait_all_inflight()?;
            let share = self.light_families();
            let next = self.make_buffer_queues(need.next_multiple_of(4096), 0x20, Memory::Upload, &share)?;
            let mut old = std::mem::replace(&mut self.overlay_atlas_buf, next);
            self.destroy_buffer(&mut old);
            self.write_raster_sets()?;
        }
        self.write_buffer(&self.overlay_atlas_buf, bytes)
    }

    /// S70C: bring the resident scene up to this frame's bytes, copying only the
    /// 256-byte blocks that changed (runs up to 64 KiB).
    fn update_resident_scene(&mut self) -> Result<(), String> {
        const BLOCK: usize = 256;
        const RUN: usize = 65536;
        let bytes = std::mem::take(&mut self.frame_bytes);
        if bytes.is_empty() || self.frame_scene[0].buffer.is_null() {
            self.frame_bytes = bytes;
            return Ok(());
        }
        let len = bytes.len().min(self.frame_scene[0].size as usize) & !3;
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut at = 0;
        while at < len {
            let end = (at + BLOCK).min(len);
            let same =
                self.scene_shadow.len() >= end && self.scene_shadow[at..end] == bytes[at..end];
            if !same {
                match runs.last_mut() {
                    Some((start, stop)) if *stop == at && end - *start <= RUN => *stop = end,
                    _ => runs.push((at, end)),
                }
            }
            at = end;
        }
        if !runs.is_empty() {
            // The other flight may still be copying this buffer. Transfer is in
            // the source because queue order is not a memory dependency.
            self.memory_barrier(0x10000 | 0x1000, 0x1000, 0x20 | 0x8 | 0x1000, 0x1000);
            for &(start, stop) in &runs {
                let cmd = self.cmd;
                let dst = self.frame_scene[0].buffer;
                let Ok(offset) = u64::try_from(start) else {
                    continue;
                };
                self.write_device(cmd, dst, offset, &bytes[start..stop])?;
                self.memory_barrier(0x1000, 0x1000, 0x1000, 0x1000);
            }
            self.memory_barrier(0x1000, 0x10000, 0x1000, 0x20 | 0x8);
            if self.scene_shadow.len() < len {
                self.scene_shadow.resize(len, 0);
            }
            for &(start, stop) in &runs {
                self.scene_shadow[start..stop].copy_from_slice(&bytes[start..stop]);
            }
            if crate::scene_delta_trace() {
                let sent: usize = runs.iter().map(|(a, b)| b - a).sum();
                eprintln!("scene delta runs {} bytes {} of {}", runs.len(), sent, len);
            }
        } else {
            // The other flight can supply the last transfer even when this
            // frame has no deltas. Make it visible to fragment storage reads.
            self.buffer_barrier(self.frame_scene[0].buffer, 0x1000, 0x80, 0x1000, 0x20);
        }
        self.frame_bytes = bytes;
        Ok(())
    }

    fn sync_materials(&mut self, world: &World, preview: bool) -> Result<(), String> {
        let entering = preview && !self.preview_materials;
        self.preview_materials = preview;
        if self.materials_current(world) {
            if !preview {
                self.discard_saved_materials();
            }
            return Ok(());
        }
        self.idle_device();
        self.transfer_busy = false;
        self.transfer_bytes = 0;
        if !preview && self.restore_materials(world) {
            return self.write_raster_sets();
        }
        if entering {
            self.save_materials(world)?;
        }
        self.drop_stream_resources();
        self.streamer.replace_atlas();
        // The last draw timed the old atlas. Give the new one its normal first frame.
        self.draw_ms = None;
        self.bind_atlas(true, &world.color_atlas, true)?;
        self.bind_atlas(false, &world.normal_atlas, true)?;
        self.stream_keys.clear();
        for streamed in &world.stream_textures {
            self.bind_atlas(true, &streamed.atlas, false)?;
            self.stream_keys.push(streamed.atlas.key);
        }
        self.material_key = world.color_atlas.key;
        self.normal_key = world.normal_atlas.key;
        self.write_raster_sets()
    }

    fn materials_current(&self, world: &World) -> bool {
        self.material_key == world.color_atlas.key
            && self.normal_key == world.normal_atlas.key
            && self.stream_keys.len() == world.stream_textures.len()
            && self
                .stream_keys
                .iter()
                .zip(&world.stream_textures)
                .all(|(key, streamed)| *key == streamed.atlas.key)
    }

    /// Register the atlas mip chain. The device image starts empty; the transfer fills it.
    /// `sampled` is the colour or normal image the fragment shader loads. Extra
    /// chains still get device mips; they do not replace that image.
    fn bind_atlas(
        &mut self,
        color: bool,
        atlas: &crate::world::MaterialAtlas,
        sampled: bool,
    ) -> Result<(), String> {
        let Some((layout, chain)) = atlas::Layout::prepare(atlas, self.max_image_2d)? else {
            return Ok(());
        };
        if sampled {
            self.atlas_layout[usize::from(!color)] = layout;
            self.ensure_sampled(
                color,
                chain.width,
                chain.height,
                chain.format,
                u32::try_from(chain.levels.len()).unwrap_or(1),
            )?;
            if color && chain.format == 146 {
                self.atlas_linear = 1;
            }
            if color && chain.format == 37 {
                self.atlas_linear = 0;
                self.atlas_lod[0] = 0;
            }
            if !color && chain.format == 37 {
                self.atlas_lod[1] = 0;
            }
        }
        let started = Instant::now();
        let bytes = chain.level_bytes();
        let total = bytes.iter().sum();
        let index = self.streamer.texture_count();
        // UV derivatives are normalized to the source atlas, before folding.
        let logical = [(atlas.width >> layout.base).max(1), (atlas.height >> layout.base).max(1)];
        self.streamer.add_texture(logical[0], logical[1], &bytes);
        let elapsed = started.elapsed().as_millis().max(1);
        let ms = u32::try_from(elapsed).unwrap_or(u32::MAX);
        self.streamer.observe_disk(total, ms);
        self.streamer.observe_decode(total, ms);
        self.stream_sources.push(StreamSource {
            index,
            color,
            sampled,
            original: [atlas.width, atlas.height],
            chain,
            shown: None,
        });
        Ok(())
    }

    fn ensure_sampled(
        &mut self,
        color: bool,
        width: u32,
        height: u32,
        format: i32,
        mips: u32,
    ) -> Result<(), String> {
        let slot = usize::from(!color);
        if self.sampled_size[slot] == (width, height)
            && self.sampled_format[slot] == format
            && self.sampled_mips[slot] == mips.max(1)
            && !self.sampled_image(color).image.is_null()
        {
            return Ok(());
        }
        let image = self.make_atlas_image(width, height, format, mips)?;
        self.sampled_format[slot] = format;
        self.sampled_mips[slot] = mips.max(1);
        let mut old = if color {
            std::mem::replace(&mut self.sampled_color, image)
        } else {
            std::mem::replace(&mut self.sampled_normal, image)
        };
        self.destroy_image(&mut old);
        self.sampled_size[slot] = (width, height);
        self.sampled_layout[slot] = 0;
        self.sampled_cleared[slot] = false;
        Ok(())
    }

    fn sampled_image(&self, color: bool) -> &Image {
        if color {
            &self.sampled_color
        } else {
            &self.sampled_normal
        }
    }

    fn atlas_readback_texel(&self) -> u8 {
        self.readback_texel(&self.atlas_readback)
    }

    fn page_readback_texel(&self) -> u8 {
        self.readback_texel(&self.page_readback)
    }

    fn readback_texel(&self, buffer: &Buffer) -> u8 {
        if buffer.memory.is_null() || buffer.size < 4 {
            return 0;
        }
        unsafe {
            let mut mapped = std::ptr::null_mut();
            if (self.fns.map_mem)(self.device, buffer.memory, 0, 4, 0, &mut mapped) != 0
                || mapped.is_null()
            {
                return 0;
            }
            let byte = *mapped.cast::<u8>();
            (self.fns.unmap_mem)(self.device, buffer.memory);
            byte
        }
    }

    fn write_memory(&self, memory: Handle, bytes: &[u8]) -> Result<(), String> {
        unsafe {
            let mut mapped = std::ptr::null_mut();
            check(
                (self.fns.map_mem)(self.device, memory, 0, bytes.len() as u64, 0, &mut mapped),
                "map gpu buffer",
            )?;
            copy_to_mapped(mapped as *mut u8, bytes.as_ptr(), bytes.len());
            (self.fns.unmap_mem)(self.device, memory);
        }
        Ok(())
    }

    fn write_buffer(&self, buffer: &Buffer, bytes: &[u8]) -> Result<(), String> {
        self.write_buffer_at(buffer, 0, bytes)
    }

    fn write_buffer_at(&self, buffer: &Buffer, offset: u64, bytes: &[u8]) -> Result<(), String> {
        if offset.saturating_add(bytes.len() as u64) > buffer.size {
            return Err("gpu buffer is too small".into());
        }
        unsafe {
            let mut mapped = std::ptr::null_mut();
            check(
                (self.fns.map_mem)(
                    self.device,
                    buffer.memory,
                    offset,
                    bytes.len() as u64,
                    0,
                    &mut mapped,
                ),
                "map gpu buffer",
            )?;
            copy_to_mapped(mapped as *mut u8, bytes.as_ptr(), bytes.len());
            (self.fns.unmap_mem)(self.device, buffer.memory);
        }
        Ok(())
    }

    fn make_layout(&mut self) -> Result<Handle, String> {
        #[repr(C)]
        struct Range {
            stage: u32,
            offset: u32,
            size: u32,
        }
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            set_count: u32,
            sets: *const c_void,
            push_count: u32,
            push: *const Range,
        }
        // The vertex stage's view_proj, then the fragment stage's scope portal
        // (scope_portal.glsl, `crate::scope::PORTAL_BYTES`).
        let ranges = [
            Range {
                stage: 1,
                offset: 0,
                size: 64,
            },
            Range {
                stage: 16,
                offset: 64,
                size: crate::scope::PORTAL_BYTES,
            },
        ];
        let sets = [self.desc_layout];
        let info = Info {
            s_type: 30,
            next: std::ptr::null(),
            flags: 0,
            set_count: 1,
            sets: sets.as_ptr() as *const c_void,
            push_count: 2,
            push: ranges.as_ptr(),
        };
        let mut layout = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_layout)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut layout,
                ),
                "layout",
            )?;
        }
        Ok(layout)
    }

    fn make_render_pass(&mut self, keep: bool, store_depth: bool) -> Result<Handle, String> {
        #[repr(C)]
        struct Att {
            flags: u32,
            format: i32,
            samples: u32,
            load: u32,
            store: u32,
            stencil_load: u32,
            stencil_store: u32,
            initial: u32,
            final_layout: u32,
        }
        #[repr(C)]
        struct Ref {
            attachment: u32,
            layout: u32,
        }
        #[repr(C)]
        struct Subpass {
            flags: u32,
            pipeline: u32,
            input_count: u32,
            input: *const Ref,
            color_count: u32,
            color: *const Ref,
            resolve: *const Ref,
            depth: *const Ref,
            preserve_count: u32,
            preserve: *const u32,
        }
        #[repr(C)]
        struct Dep {
            src: u32,
            dst: u32,
            src_stage: u32,
            dst_stage: u32,
            src_access: u32,
            dst_access: u32,
            flags: u32,
        }
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            att_count: u32,
            atts: *const Att,
            sub_count: u32,
            subs: *const Subpass,
            dep_count: u32,
            deps: *const Dep,
        }
        let color_load = if keep { 0 } else { 1 };
        let color_initial = if keep { 6 } else { 0 };
        // Default frames discard depth, matching the pre-particle pass. A
        // depth-collision frame stores it and the keep pass loads it back.
        let (depth_load, depth_store, depth_initial) = if store_depth && keep {
            (0, 0, 3)
        } else if store_depth {
            (1, 0, 0)
        } else if keep {
            // The scene pass ends in depth-attachment layout. Matching it here
            // keeps the keep pass from transitioning the image out of nowhere.
            (2, 1, 3)
        } else {
            (1, 1, 0)
        };
        // Final layout cannot be undefined. The overlay pass discards depth
        // unless this frame is keeping it for the next particle step.
        let depth_final = 3;
        // Both variants share one external dependency so the keep and clear
        // passes stay render-pass compatible (VUID-VkRenderPassBeginInfo-renderPass-00904,
        // VUID-vkCmdDraw-renderPass-02684): framebuffers and pipelines are made
        // against one variant and used with the other. The filter leaves the
        // color image visible to a transfer read; the clear pass waits on the
        // previous frame's color output.
        let into = pass_sync::scene_pass_in();
        let out = pass_sync::scene_pass_out();
        let atts = [
            Att {
                flags: 0,
                format: self.format,
                samples: 1,
                load: color_load,
                store: 0,
                stencil_load: 1,
                stencil_store: 1,
                initial: color_initial,
                final_layout: 6,
            },
            Att {
                flags: 0,
                format: 126,
                samples: 1,
                load: depth_load,
                store: depth_store,
                stencil_load: 1,
                stencil_store: 1,
                initial: depth_initial,
                final_layout: depth_final,
            },
        ];
        let color = Ref {
            attachment: 0,
            layout: 2,
        };
        let depth = Ref {
            attachment: 1,
            layout: 3,
        };
        let sub = Subpass {
            flags: 0,
            pipeline: 0,
            input_count: 0,
            input: std::ptr::null(),
            color_count: 1,
            color: &color,
            resolve: std::ptr::null(),
            depth: &depth,
            preserve_count: 0,
            preserve: std::ptr::null(),
        };
        let deps = [
            Dep {
                src: u32::MAX,
                dst: 0,
                src_stage: into.src_stage,
                dst_stage: into.dst_stage,
                src_access: into.src_access,
                dst_access: into.dst_access,
                flags: 0,
            },
            Dep {
                src: 0,
                dst: u32::MAX,
                src_stage: out.src_stage,
                dst_stage: out.dst_stage,
                src_access: out.src_access,
                dst_access: out.dst_access,
                flags: 0,
            },
        ];
        let info = Info {
            s_type: 38,
            next: std::ptr::null(),
            flags: 0,
            att_count: 2,
            atts: atts.as_ptr(),
            sub_count: 1,
            subs: &sub,
            dep_count: 2,
            deps: deps.as_ptr(),
        };
        let mut pass = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_render_pass)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut pass,
                ),
                "render pass",
            )?;
        }
        Ok(pass)
    }

    fn make_pipeline(
        &mut self,
        depth_test: bool,
        blend_on: bool,
        additive: bool,
    ) -> Result<Handle, String> {
        self.make_raster_pipeline(depth_test, blend_on, additive, false)
    }

    /// The depth of the opaque shapes alone: no fragment shader, no color. The scene
    /// pass after it tests equal-or-nearer, so each pixel shades one opaque surface
    /// however the shapes overlap or are ordered.
    fn make_depth_pipeline(&mut self) -> Result<Handle, String> {
        self.make_raster_pipeline(true, false, false, true)
    }

    fn make_raster_pipeline(
        &mut self,
        depth_test: bool,
        blend_on: bool,
        additive: bool,
        depth_only: bool,
    ) -> Result<Handle, String> {
        unsafe {
            let vert = self.shader(if additive {
                WIRE_VERT_SPV
            } else {
                self.vert_override.unwrap_or(VERT_SPV)
            })?;
            let plant_depth = depth_only && self.vert_override.is_some();
            let frag = self.shader(if plant_depth {
                PLANT_DEPTH_FRAG
            } else if depth_only {
                DEPTH_MASK_SPV
            } else if additive {
                WIRE_FRAG_SPV
            } else {
                self.frag_override.unwrap_or(FRAG_SPV)
            })?;
            #[repr(C)]
            struct Stage {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                stage: u32,
                module: Handle,
                name: *const i8,
                spec: *const c_void,
            }
            let entry = b"main\0".as_ptr() as *const i8;
            let stages = [
                Stage {
                    s_type: 18,
                    next: std::ptr::null(),
                    flags: 0,
                    stage: 1,
                    module: vert,
                    name: entry,
                    spec: std::ptr::null(),
                },
                Stage {
                    s_type: 18,
                    next: std::ptr::null(),
                    flags: 0,
                    stage: 16,
                    module: frag,
                    name: entry,
                    spec: std::ptr::null(),
                },
            ];
            #[repr(C)]
            struct Bind {
                binding: u32,
                stride: u32,
                rate: u32,
            }
            #[repr(C)]
            struct Attr {
                location: u32,
                binding: u32,
                format: i32,
                offset: u32,
            }
            #[repr(C)]
            struct VertInfo {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                bind_count: u32,
                binds: *const Bind,
                attr_count: u32,
                attrs: *const Attr,
            }
            let bind = Bind {
                binding: 0,
                stride: 64,
                rate: 0,
            };
            let attrs = [
                Attr {
                    location: 0,
                    binding: 0,
                    format: 106,
                    offset: 0,
                },
                Attr {
                    location: 1,
                    binding: 0,
                    format: 106,
                    offset: 12,
                },
                Attr {
                    location: 2,
                    binding: 0,
                    format: 106,
                    offset: 24,
                },
                Attr {
                    location: 3,
                    binding: 0,
                    format: 100,
                    offset: 36,
                },
                Attr {
                    location: 4,
                    binding: 0,
                    format: 103,
                    offset: 40,
                },
                Attr {
                    location: 5,
                    binding: 0,
                    format: 95,
                    offset: 48,
                },
                Attr {
                    location: 6,
                    binding: 0,
                    format: 91,
                    offset: 56,
                },
            ];
            let vert_info = VertInfo {
                s_type: 19,
                next: std::ptr::null(),
                flags: 0,
                bind_count: 1,
                binds: &bind,
                attr_count: if plant_depth { 1 } else { 7 },
                attrs: attrs.as_ptr(),
            };
            #[repr(C)]
            struct Ia {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                topo: u32,
                restart: u32,
            }
            let ia = Ia {
                s_type: 20,
                next: std::ptr::null(),
                flags: 0,
                topo: 3,
                restart: 0,
            };
            #[repr(C)]
            struct ViewportState {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                vp_count: u32,
                vps: *const c_void,
                sc_count: u32,
                scs: *const c_void,
            }
            let vp = ViewportState {
                s_type: 22,
                next: std::ptr::null(),
                flags: 0,
                vp_count: 1,
                vps: std::ptr::null(),
                sc_count: 1,
                scs: std::ptr::null(),
            };
            #[repr(C)]
            struct Raster {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                depth_clamp: u32,
                discard: u32,
                poly: u32,
                cull: u32,
                front: u32,
                depth_bias: u32,
                bias_const: f32,
                bias_clamp: f32,
                bias_slope: f32,
                line: f32,
            }
            let raster = Raster {
                s_type: 23,
                next: std::ptr::null(),
                flags: 0,
                depth_clamp: 0,
                discard: 0,
                poly: 0,
                cull: 0,
                front: 0,
                depth_bias: 0,
                bias_const: 0.0,
                bias_clamp: 0.0,
                bias_slope: 0.0,
                line: 1.0,
            };
            #[repr(C)]
            struct Ms {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                samples: u32,
                sample_shading: u32,
                min_sample: f32,
                mask: *const u32,
                alpha_to_cov: u32,
                alpha_to_one: u32,
            }
            let ms = Ms {
                s_type: 24,
                next: std::ptr::null(),
                flags: 0,
                samples: 1,
                sample_shading: 0,
                min_sample: 0.0,
                mask: std::ptr::null(),
                alpha_to_cov: 0,
                alpha_to_one: 0,
            };
            #[repr(C)]
            struct Depth {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                test: u32,
                write: u32,
                compare: u32,
                bounds: u32,
                stencil: u32,
                front_fail: u32,
                front_pass: u32,
                front_depth_fail: u32,
                front_compare: u32,
                front_cmp_mask: u32,
                front_write_mask: u32,
                front_ref: u32,
                back_fail: u32,
                back_pass: u32,
                back_depth_fail: u32,
                back_compare: u32,
                back_cmp_mask: u32,
                back_write_mask: u32,
                back_ref: u32,
                min: f32,
                max: f32,
            }
            let depth_on = if depth_test { 1 } else { 0 };
            let depth_write = u32::from(
                !self.depth_equal_only && self.depth_write_force.unwrap_or(depth_test),
            );
            let depth = Depth {
                s_type: 25,
                next: std::ptr::null(),
                flags: 0,
                test: depth_on,
                write: depth_write,
                // GREATER for the reversed-Z depth pass, GREATER_OR_EQUAL after it:
                // the same shape (scene.vert's invariant position) passes at the depth it wrote.
                // EQUAL for a pass that only shades what the depth pass kept.
                compare: if depth_only {
                    4
                } else if self.depth_equal_only {
                    2
                } else {
                    6
                },
                bounds: 0,
                stencil: 0,
                front_fail: 0,
                front_pass: 0,
                front_depth_fail: 0,
                front_compare: 0,
                front_cmp_mask: 0,
                front_write_mask: 0,
                front_ref: 0,
                back_fail: 0,
                back_pass: 0,
                back_depth_fail: 0,
                back_compare: 0,
                back_cmp_mask: 0,
                back_write_mask: 0,
                back_ref: 0,
                min: 0.0,
                max: 1.0,
            };
            #[repr(C)]
            struct BlendAtt {
                enable: u32,
                src: u32,
                dst: u32,
                op: u32,
                src_a: u32,
                dst_a: u32,
                op_a: u32,
                mask: u32,
            }
            #[repr(C)]
            struct Blend {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                logic: u32,
                logic_op: u32,
                att_count: u32,
                atts: *const BlendAtt,
                blend: [f32; 4],
            }
            let batt = if additive {
                // Additive. A second copy of the same edge stays brighter than one copy.
                BlendAtt {
                    enable: 1,
                    src: 1,
                    dst: 1,
                    op: 0,
                    src_a: 1,
                    dst_a: 1,
                    op_a: 0,
                    mask: 0xf,
                }
            } else if blend_on {
                // Premultiplied. Opaque output uses alpha 1, so it replaces the target.
                // Fog output uses alpha = 1 - transmittance and rgb = in-scatter.
                BlendAtt {
                    enable: 1,
                    src: 1,
                    dst: 7,
                    op: 0,
                    src_a: 1,
                    dst_a: 7,
                    op_a: 0,
                    mask: 0xf,
                }
            } else {
                BlendAtt {
                    enable: 0,
                    src: 1,
                    dst: 0,
                    op: 0,
                    src_a: 1,
                    dst_a: 0,
                    op_a: 0,
                    mask: if depth_only { 0 } else { 0xf },
                }
            };
            let blend = Blend {
                s_type: 26,
                next: std::ptr::null(),
                flags: 0,
                logic: 0,
                logic_op: 0,
                att_count: 1,
                atts: &batt,
                blend: [0.0; 4],
            };
            #[repr(C)]
            struct Dyn {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                count: u32,
                states: *const u32,
            }
            let states = [0u32, 1];
            let dyn_state = Dyn {
                s_type: 27,
                next: std::ptr::null(),
                flags: 0,
                count: 2,
                states: states.as_ptr(),
            };
            #[repr(C)]
            struct Pipe {
                s_type: i32,
                next: *const c_void,
                flags: u32,
                stage_count: u32,
                stages: *const Stage,
                vertex: *const VertInfo,
                ia: *const Ia,
                tess: *const c_void,
                viewport: *const ViewportState,
                raster: *const Raster,
                ms: *const Ms,
                depth: *const Depth,
                blend: *const Blend,
                dynamic: *const Dyn,
                layout: Handle,
                pass: Handle,
                subpass: u32,
                base: Handle,
                base_index: i32,
            }
            let pipe = Pipe {
                s_type: 28,
                next: std::ptr::null(),
                flags: 0,
                // The depth pass samples masked materials, so it runs a fragment
                // shader. Colour writes stay masked off.
                stage_count: 2,
                stages: stages.as_ptr(),
                vertex: &vert_info,
                ia: &ia,
                tess: std::ptr::null(),
                viewport: &vp,
                raster: &raster,
                ms: &ms,
                depth: &depth,
                blend: &blend,
                dynamic: &dyn_state,
                layout: if self.layout_override.is_null() {
                    self.layout
                } else {
                    self.layout_override
                },
                pass: if self.pipe_pass.is_null() {
                    self.render_pass
                } else {
                    self.pipe_pass
                },
                subpass: 0,
                base: std::ptr::null_mut(),
                base_index: -1,
            };
            let mut pipeline = std::ptr::null_mut();
            let result = (self.fns.create_pipelines)(
                self.device,
                self.pipeline_cache,
                1,
                &pipe as *const Pipe as *const u8,
                std::ptr::null(),
                &mut pipeline,
            );
            (self.fns.destroy_shader)(self.device, vert, std::ptr::null());
            (self.fns.destroy_shader)(self.device, frag, std::ptr::null());
            check(result, "pipeline")?;
            Ok(pipeline)
        }
    }

    fn shader(&self, code: &[u8]) -> Result<Handle, String> {
        compute_batch::Compiler::new(self).shader(code)
    }

    #[track_caller]
    fn make_image(
        &self,
        format: i32,
        usage: u32,
        aspect: u32,
        width: u32,
        height: u32,
    ) -> Result<Image, String> {
        #[repr(C)]
        struct Extent {
            w: u32,
            h: u32,
            d: u32,
        }
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            image_type: u32,
            format: i32,
            extent: Extent,
            mips: u32,
            layers: u32,
            samples: u32,
            tiling: u32,
            usage: u32,
            sharing: u32,
            queue_count: u32,
            queues: *const u32,
            initial: u32,
        }
        let info = Info {
            s_type: 14,
            next: std::ptr::null(),
            flags: 0,
            image_type: 1,
            format,
            extent: Extent {
                w: width,
                h: height,
                d: 1,
            },
            mips: 1,
            layers: 1,
            samples: 1,
            tiling: 0,
            usage,
            sharing: 0,
            queue_count: 0,
            queues: std::ptr::null(),
            initial: 0,
        };
        let mut image = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_image)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut image,
                ),
                "image",
            )?;
            let mut req = [0u8; 24];
            (self.fns.image_reqs)(self.device, image, req.as_mut_ptr());
            let size = u64::from_ne_bytes(req[0..8].try_into().unwrap());
            let bits = u32::from_ne_bytes(req[16..20].try_into().unwrap());
            let memory = self.alloc(size, bits, Memory::Device, "image")?;
            check(
                (self.fns.bind_image)(self.device, image, memory, 0),
                "bind image",
            )?;
            let view = self.make_view(image, format, aspect, 1)?;
            Ok(Image {
                image,
                view,
                memory,
            })
        }
    }

    /// Device-local atlas the fragment shader fetches. Transfer is the only writer.
    #[track_caller]
    fn make_atlas_image(
        &self,
        width: u32,
        height: u32,
        format: i32,
        mips: u32,
    ) -> Result<Image, String> {
        if width.max(height) > self.max_image_2d {
            return Err(format!("material image {width}x{height} exceeds maxImageDimension2D={}", self.max_image_2d));
        }
        #[repr(C)]
        struct Extent {
            w: u32,
            h: u32,
            d: u32,
        }
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            image_type: u32,
            format: i32,
            extent: Extent,
            mips: u32,
            layers: u32,
            samples: u32,
            tiling: u32,
            usage: u32,
            sharing: u32,
            queue_count: u32,
            queues: *const u32,
            initial: u32,
        }
        let families = [self.queue_family, self.transfer_family];
        let shared = self.queue_family != self.transfer_family;
        let info = Info {
            s_type: 14,
            next: std::ptr::null(),
            flags: 0,
            image_type: 1,
            format,
            extent: Extent {
                w: width.max(1),
                h: height.max(1),
                d: 1,
            },
            mips: mips.max(1),
            layers: 1,
            samples: 1,
            tiling: 0,
            // TRANSFER_SRC | TRANSFER_DST | SAMPLED. Block formats are not storage images.
            usage: 0x1 | 0x2 | 0x4,
            sharing: u32::from(shared),
            queue_count: if shared { 2 } else { 0 },
            queues: if shared {
                families.as_ptr()
            } else {
                std::ptr::null()
            },
            initial: 0,
        };
        let mut image = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_image)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut image,
                ),
                "atlas image",
            )?;
            let mut req = [0u8; 24];
            (self.fns.image_reqs)(self.device, image, req.as_mut_ptr());
            let size = u64::from_ne_bytes(req[0..8].try_into().unwrap());
            let bits = u32::from_ne_bytes(req[16..20].try_into().unwrap());
            let memory = self.alloc(size, bits, Memory::Device, "atlas")?;
            check(
                (self.fns.bind_image)(self.device, image, memory, 0),
                "bind atlas",
            )?;
            let view = self.make_view(image, format, 1, mips.max(1))?;
            Ok(Image {
                image,
                view,
                memory,
            })
        }
    }

    fn make_view(
        &self,
        image: Handle,
        format: i32,
        aspect: u32,
        levels: u32,
    ) -> Result<Handle, String> {
        #[repr(C)]
        struct Comp {
            r: u32,
            g: u32,
            b: u32,
            a: u32,
        }
        #[repr(C)]
        struct Range {
            aspect: u32,
            mip: u32,
            levels: u32,
            layer: u32,
            layers: u32,
        }
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            image: Handle,
            view_type: u32,
            format: i32,
            comp: Comp,
            range: Range,
        }
        let info = Info {
            s_type: 15,
            next: std::ptr::null(),
            flags: 0,
            image,
            view_type: 1,
            format,
            comp: Comp {
                r: 0,
                g: 0,
                b: 0,
                a: 0,
            },
            range: Range {
                aspect,
                mip: 0,
                levels: levels.max(1),
                layer: 0,
                layers: 1,
            },
        };
        let mut view = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_image_view)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut view,
                ),
                "image view",
            )?;
        }
        Ok(view)
    }

    fn make_framebuffer(&self) -> Result<Handle, String> {
        let views = [self.color.view, self.depth.view];
        self.make_framebuffer_for(self.render_pass, &views, self.extent_w, self.extent_h)
    }

    fn make_framebuffer_for(
        &self,
        pass: Handle,
        views: &[Handle],
        width: u32,
        height: u32,
    ) -> Result<Handle, String> {
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            pass: Handle,
            count: u32,
            views: *const Handle,
            width: u32,
            height: u32,
            layers: u32,
        }
        let info = Info {
            s_type: 37,
            next: std::ptr::null(),
            flags: 0,
            pass,
            count: views.len() as u32,
            views: views.as_ptr(),
            width,
            height,
            layers: 1,
        };
        let mut fb = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_framebuffer)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut fb,
                ),
                "framebuffer",
            )?;
        }
        Ok(fb)
    }

    #[track_caller]
    fn make_buffer(&self, size: u64, usage: u32, memory: Memory) -> Result<Buffer, String> {
        self.make_buffer_queues(size, usage, memory, &[])
    }

    #[track_caller]
    fn make_buffer_queues(
        &self,
        size: u64,
        usage: u32,
        memory: Memory,
        families: &[u32],
    ) -> Result<Buffer, String> {
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            size: u64,
            usage: u32,
            sharing: u32,
            queue_count: u32,
            queues: *const u32,
        }
        let shared = families.len() > 1;
        let info = Info {
            s_type: 12,
            next: std::ptr::null(),
            flags: 0,
            size,
            usage,
            sharing: u32::from(shared),
            queue_count: if shared { families.len() as u32 } else { 0 },
            queues: if shared {
                families.as_ptr()
            } else {
                std::ptr::null()
            },
        };
        let mut buffer = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_buffer)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut buffer,
                ),
                "buffer",
            )?;
            let mut req = [0u8; 24];
            (self.fns.buffer_reqs)(self.device, buffer, req.as_mut_ptr());
            let req_size = u64::from_ne_bytes(req[0..8].try_into().unwrap());
            let align = u64::from_ne_bytes(req[8..16].try_into().unwrap());
            let bits = u32::from_ne_bytes(req[16..20].try_into().unwrap());
            let memory_kind = memory;
            let memory = match self.alloc(req_size, bits, memory_kind, "buffer") {
                Ok(memory) => memory,
                Err(err) => {
                    (self.fns.destroy_buffer)(self.device, buffer, std::ptr::null());
                    return Err(err);
                }
            };
            if let Err(err) = check(
                (self.fns.bind_buffer)(self.device, buffer, memory, 0),
                "bind buffer",
            ) {
                (self.fns.destroy_buffer)(self.device, buffer, std::ptr::null());
                (self.fns.free_mem)(self.device, memory, std::ptr::null());
                return Err(err);
            }
            let created = Buffer {
                buffer,
                memory,
                size: req_size,
                align,
            };
            // CI GPU path: fill new host-visible buffers with NaN/garbage so
            // out-of-bounds or uninitialised reads fail on lavapipe like NVIDIA.
            self.poison_new_buffer(&created, memory_kind);
            Ok(created)
        }
    }

    fn poison_new_buffer(&self, buffer: &Buffer, memory_kind: Memory) {
        if memory_kind == Memory::Device {
            return;
        }
        if genos_scene::lighting_env_os("GENOS_BUFFER_POISON").is_none() {
            return;
        }
        let size = buffer.size;
        if size == 0 || buffer.memory.is_null() {
            return;
        }
        unsafe {
            let mut mapped = std::ptr::null_mut();
            if (self.fns.map_mem)(self.device, buffer.memory, 0, size, 0, &mut mapped) != 0
                || mapped.is_null()
            {
                return;
            }
            // 0xFFFFFFFF is NaN for f32 and ~0 for uint — never a quiet zero.
            let words = (size / 4) as usize;
            let ptr = mapped as *mut u32;
            for i in 0..words {
                *ptr.add(i) = 0xFFFF_FFFF;
            }
            let rem = (size % 4) as usize;
            if rem > 0 {
                let bytes = mapped as *mut u8;
                for i in 0..rem {
                    *bytes.add(words * 4 + i) = 0xFF;
                }
            }
            (self.fns.unmap_mem)(self.device, buffer.memory);
        }
    }

    fn note_vertex_count(&mut self, count: u32) {
        self.vertex_count = count;
    }

    fn note_overlay_count(&mut self, count: u32) {
        self.overlay_count = count;
    }

    #[track_caller]
    fn alloc(&self, size: u64, type_bits: u32, memory: Memory, resource: &'static str) -> Result<Handle, String> {
        if memory == Memory::Device {
            let pending = self.fail_device_allocs.get();
            if pending > 0 {
                self.fail_device_allocs.set(pending - 1);
                self.log_failure(size, memory, resource, None, "injected");
                return Err("out of device memory".into());
            }
        }
        // Buffers the CPU only writes go in memory the GPU reads at full speed when the
        // device has it (resizable BAR, or the 256 MB BAR window): from plain host memory
        // every probe, scene and tier read crossed PCIe. Readbacks want cached host memory.
        let first = match memory {
            Memory::Device | Memory::Staging => None,
            Memory::Upload => Some(1 | 2 | 4),
            Memory::Readback => Some(2 | 4 | 8),
        };
        if memory == Memory::Upload {
            let [local, all] = self.upload_local.get();
            self.upload_local.set([local, all + 1]);
        }
        if let Some(want) = first {
            if let Some(index) = self.memory_index(type_bits, want) {
                if let Ok(handle) = self.alloc_index(size, index, memory, resource) {
                    self.note_memory_type(index);
                    if memory == Memory::Upload {
                        let [local, all] = self.upload_local.get();
                        self.upload_local.set([local + 1, all]);
                    }
                    return Ok(handle);
                }
            }
        }
        let host = memory != Memory::Device;
        let want = if host { 2 | 4 } else { 1 };
        let mut index = if memory == Memory::Staging {
            (0..self.memory_props.count).find(|&i| {
                type_bits & (1 << i) != 0 && self.memory_props.types[i as usize] & 7 == 6
            })
        } else {
            None
        }.or_else(|| self.memory_index(type_bits, want));
        if index.is_none() && !host {
            for i in 0..self.memory_props.count {
                if type_bits & (1 << i) != 0 {
                    index = Some(i);
                    break;
                }
            }
        }
        let Some(index) = index else {
            return Err("no memory type".into());
        };
        let handle = self.alloc_index(size, index, memory, resource)?;
        self.note_memory_type(index);
        if memory == Memory::Device {
            self.device_bytes
                .set(self.device_bytes.get().saturating_add(size));
        }
        Ok(handle)
    }

    fn note_memory_type(&self, index: u32) {
        let flags = usize::try_from(index)
            .ok()
            .and_then(|slot| self.memory_props.types.get(slot).copied())
            .unwrap_or(0);
        self.last_memory_flags.set(flags);
    }

    /// The first memory type allowed by `type_bits` with every flag in `want`.
    fn memory_index(&self, type_bits: u32, want: u32) -> Option<u32> {
        (0..self.memory_props.count).find(|&i| {
            type_bits & (1 << i) != 0 && self.memory_props.types[i as usize] & want == want
        })
    }

    #[track_caller]
    fn alloc_index(&self, size: u64, index: u32, kind: Memory, resource: &'static str) -> Result<Handle, String> {
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            size: u64,
            index: u32,
        }
        let info = Info {
            s_type: 5,
            next: std::ptr::null(),
            size,
            index,
        };
        let mut memory = std::ptr::null_mut();
        unsafe {
            let mut result = (self.fns.alloc_mem)(
                self.device,
                &info as *const Info as *const u8,
                std::ptr::null(),
                &mut memory,
            );
            if result == VK_ERROR_OUT_OF_DEVICE_MEMORY && self.discard_saved_materials() {
                traffic::free_parked(self.device);
                result = (self.fns.alloc_mem)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut memory,
                );
            }
            if result != VK_SUCCESS {
                self.log_failure(size, kind, resource, Some(index), &result.to_string());
            }
            if result == VK_ERROR_OUT_OF_DEVICE_MEMORY {
                return Err("out of device memory".into());
            }
            check(result, "allocate")?;
            if self.presentation.is_some() {
                traffic::label_memory(memory, kind, resource);
            }
        }
        Ok(memory)
    }

    fn apply_material_settings(&mut self, settings: genos_load::MaterialSettings) {
        self.streamer.set_quality_floor(settings.quality_floor());
        self.streamer.set_bias(settings.mip_bias);
        self.streamer.set_dwell(settings.dwell_frames);
        self.materials = settings;
    }

    /// Poll the transfer fence, refresh the budget, and admit what the frame can hold.
    fn tick_materials(
        &mut self,
        accounted: u64,
        views: &[genos_load::TextureView],
    ) -> Result<(), String> {
        // The last draw call's own time, not the gap between calls.
        let base_ms = self.draw_ms.unwrap_or(STREAM_FIRST_FRAME_MS);
        let pixels = u64::from(self.extent_w)
            .saturating_mul(u64::from(self.extent_h))
            .saturating_mul(16);
        let non_texture = accounted
            .saturating_add(self.non_texture_extra)
            .saturating_add(pixels);
        self.refresh_vram(non_texture);
        if self.preview_materials && self.vram.heap_usage > self.vram.ceiling() {
            self.discard_saved_materials();
        }
        let ready = self.transfer_signaled();
        if self.transfer_busy && ready {
            if self.transfer_bytes > 0 {
                let elapsed = self
                    .transfer_submitted
                    .map_or(1, |start| start.elapsed().as_millis());
                let ms = u32::try_from(elapsed).unwrap_or(u32::MAX).max(1);
                self.streamer.observe_transfer(self.transfer_bytes, ms);
            }
            self.transfer_busy = false;
            self.transfer_bytes = 0;
        }
        self.streamer
            .set_transfer_ready(!self.transfer_busy || ready);
        let budget = self.vram;
        self.streamer.step(&budget, views, base_ms, FRAME_BUDGET_MS);
        self.reclaim_unheld();
        Ok(())
    }

    fn refresh_vram(&mut self, non_texture: u64) {
        self.budget_tick = self.budget_tick.wrapping_add(1);
        if self.heap_override.is_none()
            && (self.budget_tick == 1 || self.budget_tick.is_multiple_of(4))
        {
            self.query_heaps();
        }
        let headroom = genos_load::Headroom::from_mb(
            self.materials.headroom_percent,
            self.materials.headroom_floor_mb,
        );
        if let Some((budget, usage)) = self.heap_override {
            self.vram = genos_load::VramBudget::from_heaps(
                &[genos_load::HeapSlice {
                    budget,
                    usage,
                    device_local: true,
                }],
                non_texture,
                headroom,
                true,
            );
            return;
        }
        self.vram = if self.budget_extension {
            genos_load::VramBudget::from_heaps(
                &[genos_load::HeapSlice {
                    budget: self.cached_budget,
                    usage: self.cached_usage,
                    device_local: true,
                }],
                non_texture,
                headroom,
                true,
            )
        } else {
            genos_load::VramBudget::from_heap_size(
                self.memory_props.device_local_bytes,
                self.cached_usage,
                non_texture,
                headroom,
            )
        };
    }

    fn query_heaps(&mut self) {
        self.budget_extension = false;
        if let Some((budget, usage)) = self.heap_usage() {
            self.cached_budget = budget;
            self.cached_usage = usage;
            self.budget_extension = true;
        }
    }

    fn transfer_signaled(&self) -> bool {
        if self.transfer_fence.is_null() {
            return true;
        }
        let status = unsafe { (self.fns.fence_status)(self.device, self.transfer_fence) };
        self.note_device_loss(status, "texture fence");
        status == VK_SUCCESS
    }

    /// Copy staging mip bytes into device images, then blit the finest resident
    /// mip into the device atlas. The fence is polled on the next tick.
    fn submit_transfer(&mut self, returning: bool) -> Result<(), String> {
        if self.transfer_cmd.is_null() || self.transfer_fence.is_null() {
            return Ok(());
        }
        if self.transfer_busy && !self.transfer_signaled() {
            return Ok(());
        }
        let (due, size) = self.uncopied_pages();
        if due.is_empty() {
            self.release_transfer_staging();
            if self.ready_to_show(false).is_empty() {
                return Ok(());
            }
        } else {
            self.stage_pages(&due, size)?;
        }
        unsafe {
            check(
                (self.fns.reset_fences)(self.device, 1, &self.transfer_fence),
                "transfer reset fence",
            )?;
            check((self.fns.reset_cmd)(self.transfer_cmd, 0), "transfer reset")?;
            self.begin_reused(self.transfer_cmd)?;
            self.diagnostics.pass(self.transfer_cmd, "textures_begin");
        }
        let mut copied = 0u64;
        if let Some((staging, _)) = &self.transfer_staging {
            let buffer = staging.buffer;
            self.transfer_buffer_barrier(buffer, 0x4000, 0x1000, 0x4000, 0x800);
            for (slot, offset) in due {
                let page = &self.stream_pages[slot];
                let chain = &self.stream_sources[page.index].chain;
                let mip = &chain.levels[page.level as usize];
                self.transfer_to_image(
                    buffer,
                    offset,
                    page.image,
                    page.layout,
                    mip.width.max(1),
                    mip.height.max(1),
                    block_texel(chain.format),
                );
                copied += mip.rgba.len() as u64;
                self.stream_pages[slot].copied = true;
                self.stream_pages[slot].layout = 6;
            }
            // The page images now hold the texels. Wipe staging before the atlas
            // write so a buffer copy into the atlas cannot supply them.
            self.transfer_buffer_barrier(buffer, 0x1000, 0x1000, 0x800, 0x1000);
            unsafe {
                (self.fns.cmd_fill_buffer)(self.transfer_cmd, buffer, 0, size, 0);
            }
            self.transfer_buffer_barrier(buffer, 0x1000, 0x1000, 0x1000, 0x800);
        }
        self.prepare_atlas_draw(true);
        self.prepare_atlas_draw(false);
        let show = self.ready_to_show(returning);
        let mut last_page = None;
        for (index, level) in &show {
            if let Some(image) = self.record_mip_blit(*index, *level) {
                last_page = Some(image);
            }
        }
        // One readback for the submit. Copying every page into the same
        // 4-byte buffer was a WRITE_AFTER_WRITE (the allocation is often 16
        // bytes). The host reads the last page.
        if let Some(image) = last_page {
            self.copy_page_texel(image);
        }
        let mut updated = [false; 2];
        for (index, level) in show {
            if let Some(source) = self
                .stream_sources
                .iter_mut()
                .find(|source| source.index == index)
            {
                source.shown = Some(level);
                updated[usize::from(!source.color)] |= source.sampled;
            }
        }
        for source in &self.stream_sources {
            // RGBA blits the resident mip up to mip 0. Block formats are copied
            // into the matching mip, so the fetch lod is that level.
            if source.sampled && block_texel(source.chain.format) {
                if let Some(level) = source.shown {
                    self.atlas_lod[usize::from(!source.color)] = level;
                }
            }
        }
        self.finish_atlas_draw(true, true);
        self.finish_atlas_draw(false, false);
        if updated[0] {
            self.filter_atlas(true);
        }
        if updated[1] {
            self.filter_atlas(false);
        }
        unsafe {
            self.diagnostics.pass(self.transfer_cmd, "textures_end");
            check((self.fns.end_cmd)(self.transfer_cmd), "transfer end")?;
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
            let cmd = [self.transfer_cmd];
            let signal = [self.transfer_done];
            let submit = Submit {
                s_type: 4,
                next: std::ptr::null(),
                wait_count: 0,
                waits: std::ptr::null(),
                stages: std::ptr::null(),
                cmd_count: 1,
                cmds: cmd.as_ptr(),
                signal_count: 1,
                signals: signal.as_ptr(),
            };
            self.check_gpu(
                (self.fns.queue_submit)(
                    self.transfer_queue,
                    1,
                    &submit as *const Submit as *const u8,
                    self.transfer_fence,
                ),
                "transfer submit",
            )?;
        }
        self.transfer_wait = true;
        self.transfer_busy = true;
        self.transfer_bytes = copied;
        self.transfer_submitted = Some(Instant::now());
        Ok(())
    }

    /// Finest usable mips whose device image already holds a copy and whose
    /// atlas blit is stale.
    fn ready_to_show(&self, returning: bool) -> Vec<(usize, u32)> {
        let mut out = Vec::new();
        for source in &self.stream_sources {
            let Some(level) = self.streamer.finest_resident(source.index) else {
                continue;
            };
            // A new sampled atlas otherwise shows its 1x1 mip for one frame.
            // Copies earlier in this command buffer are visible to the blit,
            // and the draw already waits for this transfer's semaphore.
            let level = if returning && source.sampled && source.shown.is_none() {
                (0..level).find(|&mip| self.page_copied(source.index, mip)).unwrap_or(level)
            } else {
                level
            };
            if source.shown == Some(level) {
                continue;
            }
            if self.page_copied(source.index, level) {
                out.push((source.index, level));
            }
        }
        out
    }

    fn page_copied(&self, index: usize, level: u32) -> bool {
        self.stream_pages
            .iter()
            .any(|page| page.index == index && page.level == level && page.copied)
    }

    fn uncopied_pages(&self) -> (Vec<(usize, u64)>, u64) {
        let mut due = Vec::new();
        let mut size = 0;
        for (slot, page) in self.stream_pages.iter().enumerate() {
            if page.memory.is_null() || page.copied {
                continue;
            }
            let chain = &self.stream_sources[page.index].chain;
            let len = chain.levels[page.level as usize].rgba.len() as u64;
            if len != 0 {
                due.push((slot, size));
                size += len.next_multiple_of(16);
            }
        }
        (due, size)
    }

    fn release_transfer_staging(&mut self) {
        if let Some((mut buffer, _)) = self.transfer_staging.take() {
            self.destroy_buffer(&mut buffer);
        }
    }

    fn stage_pages(&mut self, due: &[(usize, u64)], size: u64) -> Result<(), String> {
        if self.transfer_staging.as_ref().is_some_and(|(_, capacity)| *capacity < size) {
            self.release_transfer_staging();
        }
        if self.transfer_staging.is_none() {
            let buffer = self.make_buffer(size, 0x1 | 0x2, Memory::Staging)?;
            self.transfer_staging = Some((buffer, size));
        }
        let (buffer, _) = self.transfer_staging.as_ref().unwrap();
        for &(slot, offset) in due {
            let page = &self.stream_pages[slot];
            let chain = &self.stream_sources[page.index].chain;
            self.write_buffer_at(buffer, offset, &chain.levels[page.level as usize].rgba)?;
        }
        Ok(())
    }

    fn copies_due(&self) -> Vec<(usize, u32)> {
        let mut due = Vec::new();
        for copy in self.streamer.pending_copies() {
            if !self.page_has(copy.index, copy.level) {
                due.push((copy.index, copy.level));
            }
        }
        let count = self.streamer.texture_count();
        for index in 0..count {
            let levels = self.streamer.level_count(index);
            for level in 0..levels {
                if self.streamer.is_resident(index, level)
                    && self.needs_resident_page(index, level)
                    && !self.page_has(index, level)
                    && !due.contains(&(index, level))
                {
                    due.push((index, level));
                }
            }
        }
        due
    }

    /// After the transfer fence, the sampled atlas owns the visible texels.
    /// Keep small fallbacks ready for pressure changes. Rebuild larger ones
    /// from the source chain only when a change of level needs another blit.
    fn needs_resident_page(&self, index: usize, level: u32) -> bool {
        let source = &self.stream_sources[index];
        !source.sampled
            || source.chain.levels[level as usize].rgba.len() < 1024 * 1024
            || (source.shown != Some(level) && self.streamer.finest_resident(index) == Some(level))
    }

    fn page_has(&self, index: usize, level: u32) -> bool {
        self.stream_pages
            .iter()
            .any(|page| page.index == index && page.level == level)
    }

    /// Move the atlas to transfer-dest and clear it once. A later blit overwrites
    /// the texels a copy actually delivered. A skipped copy leaves this clear.
    fn prepare_atlas_draw(&mut self, color: bool) {
        let slot = usize::from(!color);
        let image = self.sampled_image(color).image;
        if image.is_null() {
            return;
        }
        let old = self.sampled_layout[slot];
        if old != 7 {
            let src_access = if old == 0 { 0 } else { pass_sync::SHADER_READ | pass_sync::TRANSFER_READ };
            self.cmd_image_barrier(
                self.transfer_cmd,
                image,
                old,
                7,
                pass_sync::ATLAS_READERS | pass_sync::TRANSFER,
                pass_sync::TRANSFER,
                src_access,
                0x1000,
            );
            self.sampled_layout[slot] = 7;
        }
        if !self.sampled_cleared[slot] {
            if !block_texel(self.sampled_format[slot]) {
                self.clear_color(self.transfer_cmd, image, 7);
                self.cmd_image_barrier(
                    self.transfer_cmd, image, 7, 7,
                    pass_sync::TRANSFER, pass_sync::TRANSFER,
                    pass_sync::TRANSFER_WRITE, pass_sync::TRANSFER_WRITE,
                );
            }
            self.sampled_cleared[slot] = true;
        }
    }

    /// A fresh atlas (startup, or a resize) starts UNDEFINED, but the main pass
    /// descriptors name it GENERAL (VUID-vkCmdDraw-None-09600). Clear it and move
    /// it to GENERAL on the frame command buffer: the clear needs a graphics or
    /// compute queue, which a dedicated transfer family is not.
    fn init_fresh_atlas(&mut self) {
        for color in [true, false] {
            let slot = usize::from(!color);
            let image = self.sampled_image(color).image;
            if image.is_null() || self.sampled_layout[slot] != 0 {
                continue;
            }
            self.cmd_image_barrier(self.cmd, image, 0, 7, 0x1, 0x1000, 0, 0x1000);
            if !block_texel(self.sampled_format[slot]) {
                self.clear_color(self.cmd, image, 7);
            }
            self.cmd_image_barrier(self.cmd, image, 7, 1, 0x1000, pass_sync::ATLAS_READERS, 0x1000, 0x20);
            self.sampled_layout[slot] = 1;
            self.sampled_cleared[slot] = true;
        }
    }

    /// Leave the atlas in general layout so the fragment shader can load it.
    /// The colour atlas also copies texel (0, 0) into the readback buffer.
    fn finish_atlas_draw(&mut self, color: bool, readback: bool) {
        let slot = usize::from(!color);
        if self.sampled_layout[slot] != 7 {
            return;
        }
        let image = self.sampled_image(color).image;
        if image.is_null() {
            return;
        }
        self.cmd_image_barrier(
            self.transfer_cmd,
            image,
            7,
            1,
            0x1000,
            0x1000,
            0x1000,
            // The readback reads mip zero. Each following blit reads
            // one level and writes the next. Fragment reads wait on the submit.
            pass_sync::TRANSFER_READ | pass_sync::TRANSFER_WRITE,
        );
        self.sampled_layout[slot] = 1;
        if readback && !block_texel(self.sampled_format[0]) {
            self.copy_atlas_texel(image);
        }
    }

    fn copy_page_texel(&self, image: Handle) {
        self.copy_image_texel(image, 6, &self.page_readback);
    }

    /// Blit one resident page. Returns the page image when it is a colour page
    /// the host can read, so the submit copies that texel once.
    fn record_mip_blit(&self, index: usize, level: u32) -> Option<Handle> {
        let source = self.stream_sources.iter().find(|source| source.index == index)?;
        let slot = usize::try_from(level).ok()?;
        let mip = source.chain.levels.get(slot)?;
        let page = self.copied_page(index, level, mip.width.max(1), mip.height.max(1))?;
        let color = source.color;
        self.publish_resident(&page, color, level);
        let atlas_slot = usize::from(!color);
        let readable = color && !block_texel(self.sampled_format[atlas_slot]);
        readable.then_some(page.image)
    }

    /// A device page after `vkCmdCopyBufferToImage`. An atlas write takes this
    /// handle and not a staging buffer.
    fn copied_page(
        &self,
        index: usize,
        level: u32,
        width: u32,
        height: u32,
    ) -> Option<ResidentPage> {
        let page = self.stream_pages.iter().find(|page| {
            page.index == index && page.level == level && page.copied && !page.image.is_null()
        })?;
        Some(ResidentPage {
            image: page.image,
            width,
            height,
        })
    }

    /// Blit `page` into the device atlas. This is the only atlas write.
    fn publish_resident(&self, page: &ResidentPage, color: bool, level: u32) {
        let slot = usize::from(!color);
        let atlas = self.sampled_image(color).image;
        let (atlas_w, atlas_h) = self.sampled_size[slot];
        if atlas.is_null() || page.image.is_null() {
            return;
        }
        if block_texel(self.sampled_format[slot]) {
            self.copy_same_size(page.image, atlas, page.width, page.height, level);
        } else {
            self.blit_atlas(
                (page.image, 6, 0, page.width, page.height),
                (atlas, 7, 0, atlas_w.max(1), atlas_h.max(1)),
                u32::from(crate::gate::guard(crate::gate::ATLAS_LINEAR_STRETCH)),
            );
        }
    }

    fn transfer_buffer_barrier(
        &self,
        buffer: Handle,
        src_stage: u32,
        dst_stage: u32,
        src_access: u32,
        dst_access: u32,
    ) {
        #[repr(C)]
        struct Bar {
            s_type: i32,
            next: *const c_void,
            src_access: u32,
            dst_access: u32,
            src_queue: u32,
            dst_queue: u32,
            buffer: Handle,
            offset: u64,
            size: u64,
        }
        let bar = Bar {
            s_type: 44,
            next: std::ptr::null(),
            src_access,
            dst_access,
            src_queue: u32::MAX,
            dst_queue: u32::MAX,
            buffer,
            offset: 0,
            size: u64::MAX, // VK_WHOLE_SIZE excludes allocation padding.
        };
        unsafe {
            (self.fns.cmd_barrier)(
                self.transfer_cmd,
                src_stage,
                dst_stage,
                0,
                0,
                std::ptr::null(),
                1,
                &bar as *const Bar as *const c_void,
                0,
                std::ptr::null(),
            );
        }
    }

    fn clear_color(&self, cmd: Handle, image: Handle, layout: u32) {
        let color = [0.0f32; 4];
        #[repr(C)]
        struct Range {
            aspect: u32,
            mip: u32,
            levels: u32,
            layer: u32,
            layers: u32,
        }
        let range = Range {
            aspect: 1,
            mip: 0,
            levels: 1,
            layer: 0,
            layers: 1,
        };
        unsafe {
            (self.fns.cmd_clear_color)(
                cmd,
                image,
                layout as i32,
                color.as_ptr().cast(),
                1,
                &range as *const Range as *const u8,
            );
        }
    }

    fn copy_atlas_texel(&self, image: Handle) {
        self.copy_image_texel(image, 1, &self.atlas_readback);
    }

    fn copy_image_texel(&self, image: Handle, layout: i32, buffer: &Buffer) {
        #[repr(C)]
        struct Layers {
            aspect: u32,
            mip: u32,
            layer: u32,
            count: u32,
        }
        #[repr(C)]
        struct Offset {
            x: i32,
            y: i32,
            z: i32,
        }
        #[repr(C)]
        struct Extent {
            w: u32,
            h: u32,
            d: u32,
        }
        #[repr(C)]
        struct Region {
            offset: u64,
            row: u32,
            height: u32,
            layers: Layers,
            image_offset: Offset,
            extent: Extent,
        }
        let region = Region {
            offset: 0,
            row: 0,
            height: 0,
            layers: Layers {
                aspect: 1,
                mip: 0,
                layer: 0,
                count: 1,
            },
            image_offset: Offset { x: 0, y: 0, z: 0 },
            extent: Extent { w: 1, h: 1, d: 1 },
        };
        unsafe {
            (self.fns.cmd_copy_to_buffer)(
                self.transfer_cmd,
                image,
                layout,
                buffer.buffer,
                1,
                &region as *const Region as *const u8,
            );
        }
    }

    fn create_unbound_image(
        &self,
        width: u32,
        height: u32,
        format: i32,
    ) -> Result<UnboundImage, String> {
        if width.max(height) > self.max_image_2d {
            return Err(format!("material image {width}x{height} exceeds maxImageDimension2D={}", self.max_image_2d));
        }
        #[repr(C)]
        struct Extent {
            w: u32,
            h: u32,
            d: u32,
        }
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            image_type: u32,
            format: i32,
            extent: Extent,
            mips: u32,
            layers: u32,
            samples: u32,
            tiling: u32,
            usage: u32,
            sharing: u32,
            queue_count: u32,
            queues: *const u32,
            initial: u32,
        }
        let info = Info {
            s_type: 14,
            next: std::ptr::null(),
            flags: 0,
            image_type: 1,
            format,
            extent: Extent {
                w: width,
                h: height,
                d: 1,
            },
            mips: 1,
            layers: 1,
            samples: 1,
            tiling: 0,
            usage: 0x1 | 0x2,
            sharing: 0,
            queue_count: 0,
            queues: std::ptr::null(),
            initial: 0,
        };
        let mut image = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_image)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut image,
                ),
                "mip image",
            )?;
            let mut req = [0u8; 24];
            (self.fns.image_reqs)(self.device, image, req.as_mut_ptr());
            let bytes = u64::from_ne_bytes(req[0..8].try_into().unwrap());
            let type_bits = u32::from_ne_bytes(req[16..20].try_into().unwrap());
            Ok(UnboundImage {
                image,
                bytes,
                type_bits,
            })
        }
    }

    fn transfer_to_image(
        &self,
        buffer: Handle,
        offset: u64,
        image: Handle,
        old_layout: u32,
        width: u32,
        height: u32,
        block: bool,
    ) {
        #[repr(C)]
        struct Range {
            aspect: u32,
            mip: u32,
            levels: u32,
            layer: u32,
            layers: u32,
        }
        #[repr(C)]
        struct Barrier {
            s_type: i32,
            next: *const c_void,
            src_access: u32,
            dst_access: u32,
            old: u32,
            new: u32,
            src_queue: u32,
            dst_queue: u32,
            image: Handle,
            range: Range,
        }
        let barrier = Barrier {
            s_type: 45,
            next: std::ptr::null(),
            src_access: 0,
            dst_access: 0x1000,
            old: old_layout,
            new: 7,
            src_queue: u32::MAX,
            dst_queue: u32::MAX,
            image,
            range: Range {
                aspect: 1,
                mip: 0,
                levels: 1,
                layer: 0,
                layers: 1,
            },
        };
        let order = Barrier {
            s_type: 45,
            next: std::ptr::null(),
            src_access: 0x1000,
            dst_access: 0x1000,
            old: 7,
            new: 7,
            src_queue: u32::MAX,
            dst_queue: u32::MAX,
            image,
            range: Range {
                aspect: 1,
                mip: 0,
                levels: 1,
                layer: 0,
                layers: 1,
            },
        };
        let to_src = Barrier {
            s_type: 45,
            next: std::ptr::null(),
            src_access: 0x1000,
            dst_access: 0x800,
            old: 7,
            new: 6,
            src_queue: u32::MAX,
            dst_queue: u32::MAX,
            image,
            range: Range {
                aspect: 1,
                mip: 0,
                levels: 1,
                layer: 0,
                layers: 1,
            },
        };
        #[repr(C)]
        struct Region {
            buffer_offset: u64,
            row_length: u32,
            image_height: u32,
            aspect: u32,
            mip: u32,
            layer: u32,
            layers: u32,
            x: i32,
            y: i32,
            z: i32,
            w: u32,
            h: u32,
            d: u32,
        }
        let region = Region {
            buffer_offset: offset,
            row_length: 0,
            image_height: 0,
            aspect: 1,
            mip: 0,
            layer: 0,
            layers: 1,
            x: 0,
            y: 0,
            z: 0,
            w: width,
            h: height,
            d: 1,
        };
        unsafe {
            if old_layout != 7 {
                (self.fns.cmd_barrier)(
                    self.transfer_cmd,
                    0x1,
                    0x1000,
                    0,
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    1,
                    &barrier as *const Barrier as *const u8,
                );
            }
            // Zero first on an uncompressed page. A block image cannot be cleared
            // with vkCmdClearColorImage. Skipping the copy leaves the previous texel.
            if !block {
                self.clear_color(self.transfer_cmd, image, 7);
            }
            (self.fns.cmd_barrier)(
                self.transfer_cmd,
                0x1000,
                0x1000,
                0,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                1,
                &order as *const Barrier as *const u8,
            );
            (self.fns.cmd_copy_to_image)(
                self.transfer_cmd,
                buffer,
                image,
                7,
                1,
                &region as *const Region as *const u8,
            );
            (self.fns.cmd_barrier)(
                self.transfer_cmd,
                0x1000,
                0x1000,
                0,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                1,
                &to_src as *const Barrier as *const u8,
            );
        }
    }

    fn drop_stream_resources(&mut self) {
        let pages = std::mem::take(&mut self.stream_pages);
        for mut page in pages {
            self.free_page(&mut page);
        }
        self.stream_sources.clear();
        self.release_transfer_staging();
    }

    fn free_page(&self, page: &mut StreamPage) {
        unsafe {
            if !page.image.is_null() {
                (self.fns.destroy_image)(self.device, page.image, std::ptr::null());
                page.image = std::ptr::null_mut();
            }
            if !page.memory.is_null() {
                self.release_device(page.memory, page.bytes);
                page.memory = std::ptr::null_mut();
            }
        }
    }

    /// Free device memory and drop those bytes from the running total.
    fn release_device(&self, memory: Handle, bytes: u64) {
        if memory.is_null() {
            return;
        }
        unsafe { (self.fns.free_mem)(self.device, memory, std::ptr::null()) };
        self.device_bytes
            .set(self.device_bytes.get().saturating_sub(bytes));
    }

    fn allocate_texture(&mut self, size: u64, type_bits: u32) -> Result<Handle, String> {
        let mut left = 4u32;
        loop {
            match self.alloc(size, type_bits, Memory::Device, "texture") {
                Ok(memory) => return Ok(memory),
                Err(err)
                    if err == "out of device memory" && left > 0 && self.evict_for_device() =>
                {
                    left -= 1;
                }
                Err(err) => return Err(err),
            }
        }
    }

    /// Drop the lowest-priority mip and release its device memory.
    fn evict_for_device(&mut self) -> bool {
        if !self.streamer.evict_for_oom() {
            return false;
        }
        self.reclaim_unheld();
        true
    }

    fn reclaim_unheld(&mut self) {
        if self.transfer_busy && !self.transfer_signaled() {
            return;
        }
        let pages = std::mem::take(&mut self.stream_pages);
        let mut keep = Vec::new();
        for mut page in pages {
            if self.streamer.holds_memory(page.index, page.level)
                && (!self.streamer.is_resident(page.index, page.level)
                    || self.needs_resident_page(page.index, page.level))
            {
                keep.push(page);
            } else {
                self.free_page(&mut page);
            }
        }
        self.stream_pages = keep;
    }

    fn has_unbacked(&self) -> bool {
        self.stream_pages.iter().any(|page| page.memory.is_null())
    }

    fn next_unbacked(&self) -> Result<(u64, u32), String> {
        self.stream_pages
            .iter()
            .find(|page| page.memory.is_null())
            .map(|page| (page.bytes, page.type_bits))
            .ok_or_else(|| "no mip is waiting for memory".to_string())
    }

    fn bind_next_unbacked(&mut self, memory: Handle) -> Result<(), String> {
        let Some(page) = self
            .stream_pages
            .iter_mut()
            .find(|page| page.memory.is_null())
        else {
            unsafe { (self.fns.free_mem)(self.device, memory, std::ptr::null()) };
            return Err("no mip is waiting for memory".into());
        };
        let image = page.image;
        page.memory = memory;
        unsafe {
            check(
                (self.fns.bind_image)(self.device, image, memory, 0),
                "bind mip",
            )?;
        }
        Ok(())
    }

    fn prepare_unbacked(&mut self) -> Result<(), String> {
        let due = self.copies_due();
        for (index, level) in due {
            if self
                .stream_pages
                .iter()
                .any(|page| page.index == index && page.level == level)
            {
                continue;
            }
            let Some(source) = self
                .stream_sources
                .iter()
                .find(|source| source.index == index)
            else {
                continue;
            };
            let Some(slot) = usize::try_from(level).ok() else {
                continue;
            };
            let Some(mip) = source.chain.levels.get(slot) else {
                continue;
            };
            let image = self.create_unbound_image(
                mip.width.max(1),
                mip.height.max(1),
                source.chain.format,
            )?;
            self.stream_pages.push(StreamPage {
                index,
                level,
                image: image.image,
                memory: std::ptr::null_mut(),
                bytes: image.bytes,
                type_bits: image.type_bits,
                copied: false,
                layout: 0,
            });
        }
        Ok(())
    }

    fn image_barrier(
        &self,
        image: Handle,
        old: u32,
        new: u32,
        src_stage: u32,
        dst_stage: u32,
        src_access: u32,
        dst_access: u32,
    ) {
        self.cmd_image_barrier(
            self.cmd, image, old, new, src_stage, dst_stage, src_access, dst_access,
        );
    }

    fn cmd_image_barrier(
        &self,
        cmd: Handle,
        image: Handle,
        old: u32,
        new: u32,
        src_stage: u32,
        dst_stage: u32,
        src_access: u32,
        dst_access: u32,
    ) {
        #[repr(C)]
        struct Range {
            aspect: u32,
            mip: u32,
            levels: u32,
            layer: u32,
            layers: u32,
        }
        #[repr(C)]
        struct Barrier {
            s_type: i32,
            next: *const c_void,
            src_access: u32,
            dst_access: u32,
            old: u32,
            new: u32,
            src_queue: u32,
            dst_queue: u32,
            image: Handle,
            range: Range,
        }
        let barrier = Barrier {
            s_type: 45,
            next: std::ptr::null(),
            src_access,
            dst_access,
            old,
            new,
            src_queue: u32::MAX,
            dst_queue: u32::MAX,
            image,
            range: Range {
                aspect: 1,
                mip: 0,
                levels: u32::MAX,
                layer: 0,
                layers: 1,
            },
        };
        unsafe {
            (self.fns.cmd_barrier)(
                cmd,
                src_stage,
                dst_stage,
                0,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                1,
                &barrier as *const Barrier as *const u8,
            );
        }
    }

    fn copy_color_to(&self, target: Handle) {
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Layers {
            aspect: u32,
            mip: u32,
            layer: u32,
            count: u32,
        }
        #[repr(C)]
        struct Offset {
            x: i32,
            y: i32,
            z: i32,
        }
        #[repr(C)]
        struct Extent {
            w: u32,
            h: u32,
            d: u32,
        }
        #[repr(C)]
        struct Region {
            src_layers: Layers,
            src_offset: Offset,
            dst_layers: Layers,
            dst_offset: Offset,
            extent: Extent,
        }
        let layers = Layers {
            aspect: 1,
            mip: 0,
            layer: 0,
            count: 1,
        };
        let region = Region {
            src_layers: layers,
            src_offset: Offset { x: 0, y: 0, z: 0 },
            dst_layers: layers,
            dst_offset: Offset { x: 0, y: 0, z: 0 },
            extent: Extent {
                w: self.extent_w,
                h: self.extent_h,
                d: 1,
            },
        };
        unsafe {
            (self.fns.cmd_copy_image)(
                self.cmd,
                self.color.image,
                6,
                target,
                7,
                1,
                &region as *const Region as *const u8,
            );
        }
    }

    fn copy_color_to_buffer(&self) {
        #[repr(C)]
        struct Layers {
            aspect: u32,
            mip: u32,
            layer: u32,
            count: u32,
        }
        #[repr(C)]
        struct Offset {
            x: i32,
            y: i32,
            z: i32,
        }
        #[repr(C)]
        struct Extent {
            w: u32,
            h: u32,
            d: u32,
        }
        #[repr(C)]
        struct Region {
            offset: u64,
            row: u32,
            height: u32,
            layers: Layers,
            image_offset: Offset,
            extent: Extent,
        }
        let region = Region {
            offset: 0,
            row: 0,
            height: 0,
            layers: Layers {
                aspect: 1,
                mip: 0,
                layer: 0,
                count: 1,
            },
            image_offset: Offset { x: 0, y: 0, z: 0 },
            extent: Extent {
                w: self.extent_w,
                h: self.extent_h,
                d: 1,
            },
        };
        unsafe {
            (self.fns.cmd_copy_to_buffer)(
                self.cmd,
                self.color.image,
                6,
                self.host.buffer,
                1,
                &region as *const Region as *const u8,
            );
        }
    }

    fn destroy_targets(&mut self) {
        unsafe {
            self.destroy_aa_targets();
            self.destroy_reflection_targets();
            for slot in 0..2 {
                if !self.framebuffers[slot].is_null() {
                    (self.fns.destroy_framebuffer)(
                        self.device,
                        self.framebuffers[slot],
                        std::ptr::null(),
                    );
                    self.framebuffers[slot] = std::ptr::null_mut();
                }
                let mut color = std::mem::replace(&mut self.colors[slot], Image::empty());
                let mut depth = std::mem::replace(&mut self.depths[slot], Image::empty());
                let mut host = std::mem::replace(&mut self.hosts[slot], Buffer::empty());
                self.destroy_image(&mut color);
                self.destroy_image(&mut depth);
                self.destroy_buffer(&mut host);
            }
            self.framebuffer = std::ptr::null_mut();
            self.color = Image::empty();
            self.depth = Image::empty();
            self.host = Buffer::empty();
            self.particle_depth_retained = [false, false];
        }
    }

    /// Live flight fences, then every queue. Lighting is the first resource
    /// this teardown frees, and `wait_lighting_world` returns without waiting
    /// once shutdown has started, so this runs before that free. The 48 ms
    /// drain poll may already have given up. A fence that was reset and not
    /// submitted is not live.
    fn drain_for_teardown(&mut self) {
        if self.device.is_null() || !self.lifecycle_release || self.teardown_drained.get() {
            return;
        }
        self.retire_live_flights();
        self.idle_device();
        self.teardown_drained.set(true);
    }

    fn note_teardown_free(&self, live: bool) {
        if !live || !self.lifecycle_release {
            return;
        }
        if self.teardown_drained.get() {
            self.teardown_frees.set(self.teardown_frees.get().saturating_add(1));
        } else {
            self.freed_before_drain.set(true);
        }
    }

    fn retire_live_flights(&mut self) {
        for slot in 0..2 {
            if !self.flight_live[slot] {
                continue;
            }
            let fence = self.fences[slot];
            if self.wait_fence(fence, "retire flight").is_err() {
                return;
            }
            self.flight_live[slot] = false;
        }
        // The present semaphore stays until after vkDestroySwapchainKHR.
        // Destroying it here makes that call wait for a present that cannot
        // finish, which is the teardown hang on a slow last frame.
    }

    /// Presentation images. The seat is dispatched around this call: the
    /// driver round-trips the Wayland socket before it returns, and a client
    /// that does not read the socket waits out the driver timeout.
    fn destroy_swapchain(&mut self) {
        // Lighting already drained. A teardown that skipped it still has to
        // finish the queues before the swapchain images go away.
        self.drain_for_teardown();
        if self.device.is_null() || self.swapchain.is_null() {
            self.swapchain = std::ptr::null_mut();
            self.swap_images.clear();
            self.destroy_present_sems();
            return;
        }
        let swapchain = self.swapchain;
        self.swapchain = std::ptr::null_mut();
        unsafe {
            if let Some(target) = self.presentation {
                traffic::counted_destroy_swapchain(
                    target.destroy_swapchain, self.device, swapchain, std::ptr::null(),
                );
            }
        }
        self.swap_images.clear();
        self.destroy_present_sems();
    }

    fn destroy_image(&self, image: &mut Image) {
        self.note_teardown_free(!image.image.is_null() || !image.view.is_null() || !image.memory.is_null());
        unsafe {
            if !image.view.is_null() {
                (self.fns.destroy_image_view)(self.device, image.view, std::ptr::null());
            }
            if !image.image.is_null() {
                (self.fns.destroy_image)(self.device, image.image, std::ptr::null());
            }
            if !image.memory.is_null() {
                (self.fns.free_mem)(self.device, image.memory, std::ptr::null());
            }
        }
        *image = Image::empty();
    }

    fn destroy_buffer(&self, buffer: &mut Buffer) {
        self.note_teardown_free(!buffer.buffer.is_null() || !buffer.memory.is_null());
        unsafe {
            if !buffer.buffer.is_null() {
                (self.fns.destroy_buffer)(self.device, buffer.buffer, std::ptr::null());
            }
            if !buffer.memory.is_null() {
                (self.fns.free_mem)(self.device, buffer.memory, std::ptr::null());
            }
        }
        *buffer = Buffer::empty();
    }
}

fn copy_image(image: &Image) -> Image {
    Image {
        image: image.image,
        view: image.view,
        memory: image.memory,
    }
}

fn ray_bytes(listener: [f32; 3], sources: &[[f32; 3]]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(16 + 16 + 256 * 16);
    for value in [listener[0], listener[1], listener[2], 0.0] {
        bytes.extend_from_slice(&value.to_ne_bytes());
    }
    for value in [sources.len() as u32, 0, 0, 0] {
        bytes.extend_from_slice(&value.to_ne_bytes());
    }
    for index in 0..256 {
        let source = sources.get(index).copied().unwrap_or([0.0; 3]);
        for value in [source[0], source[1], source[2], 0.0] {
            bytes.extend_from_slice(&value.to_ne_bytes());
        }
    }
    bytes
}

fn read_f32s(
    map: FnMap,
    unmap: FnUnmap,
    device: Handle,
    memory: Handle,
    count: usize,
) -> Result<Vec<f32>, String> {
    let bytes = count * 4;
    let mut raw = vec![0u8; bytes];
    unsafe {
        let mut mapped = std::ptr::null_mut();
        check(
            map(device, memory, 0, bytes as u64, 0, &mut mapped),
            "read audio gains",
        )?;
        std::ptr::copy_nonoverlapping(mapped as *const u8, raw.as_mut_ptr(), bytes);
        unmap(device, memory);
    }
    Ok(raw
        .chunks_exact(4)
        .map(|chunk| f32::from_ne_bytes(chunk.try_into().unwrap()))
        .collect())
}

fn pod_bytes<T>(value: &T) -> &[u8] {
    unsafe {
        std::slice::from_raw_parts(
            std::ptr::from_ref(value).cast::<u8>(),
            std::mem::size_of::<T>(),
        )
    }
}

pub(crate) fn float_bytes(values: &[f32]) -> &[u8] {
    pod_slice(values)
}

fn pod_slice<T>(values: &[T]) -> &[u8] {
    unsafe {
        std::slice::from_raw_parts(values.as_ptr().cast::<u8>(), std::mem::size_of_val(values))
    }
}

fn copy_buffer(buffer: &Buffer) -> Buffer {
    Buffer {
        buffer: buffer.buffer,
        memory: buffer.memory,
        size: buffer.size,
        align: buffer.align,
    }
}

impl Image {
    fn empty() -> Self {
        Self {
            image: std::ptr::null_mut(),
            view: std::ptr::null_mut(),
            memory: std::ptr::null_mut(),
        }
    }
}

impl Buffer {
    fn empty() -> Self {
        Self {
            buffer: std::ptr::null_mut(),
            memory: std::ptr::null_mut(),
            size: 0,
            align: 0,
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        self.presenter.wait();
        if self.torn_down {
            return;
        }
        if !self.window_owned {
            self.lifecycle_release = true;
        }
        if !self.lifecycle_release {
            // A null device was never opened. Already unwinding: leak. An idle wait is the stall.
            if self.device.is_null() || std::thread::panicking() {
                return;
            }
            panic!("genos-render: the device was dropped outside the app lifecycle");
        }
        // The device pointer is cleared before the surface and the instance,
        // so a null device here still has those two calls left.
        self.finish_teardown();
    }
}

impl Gpu {
    /// `true` when the queues that presented and built lighting have retired.
    ///
    /// An empty submit on each queue, after the last present, is ordered after
    /// that present. Frame fences are polled only when a submit is in flight.
    /// A reset fence with no submit stays unsignaled, so it is not polled.
    /// The transfer queue is separate from graphics and compute.
    pub(crate) fn poll_idle(&mut self) -> bool {
        if self.device.is_null() || self.torn_down {
            return true;
        }
        if !self.shutdown_armed && !self.arm_shutdown() {
            return false;
        }
        self.frames_retired()
            && self.transfer_retired()
            && self.fence_retired(self.shutdown_fence)
            && self.fence_retired(self.shutdown_compute)
            && self.fence_retired(self.shutdown_present)
            && (!self.lighting.world_busy || self.fence_retired(self.lighting.world_fence))
    }

    fn frames_retired(&self) -> bool {
        (0..2).all(|slot| !self.flight_live[slot] || self.fence_retired(self.fences[slot]))
    }

    fn transfer_retired(&self) -> bool {
        !self.transfer_busy || self.fence_retired(self.transfer_fence)
    }

    /// Leave `vkDestroyDevice` and `vkDestroyInstance` for process exit.
    pub(crate) fn release_driver_at_exit(&mut self) {
        self.exit_release = true;
    }

    /// Name of the group the next [`Self::destroy_step`] call destroys.
    pub(crate) fn next_shutdown_phase(&self) -> &'static str {
        if self.exit_release && self.teardown >= 5 {
            return "driver_release";
        }
        match self.teardown {
            0 => "destroy_yield",
            1 => "destroy_lighting",
            2 => "destroy_swapchain",
            3 => "destroy_objects",
            4 => "destroy_surface",
            5 => "destroy_device",
            _ => "destroy_instance",
        }
    }

    /// Destroy one group and return. `true` when the instance is gone.
    pub(crate) fn destroy_step(&mut self) -> bool {
        if self.torn_down {
            return true;
        }
        self.lifecycle_release = true;
        match self.teardown {
            0 => {
                self.log_memory("shutdown");
                self.teardown = 1;
                false
            }
            1 => {
                // The seat thread dispatches while the driver call runs. On a
                // real device these calls wait for the compositor, and a missed
                // ping makes that wait hit the driver timeout. Lighting is the
                // first free. `destroy_lighting` drains the queues before it
                // frees, including when the 48 ms poll already gave up.
                block(|| self.destroy_lighting());
                self.teardown = 2;
                false
            }
            2 => {
                block(|| self.destroy_swapchain());
                self.teardown = 3;
                false
            }
            3 => {
                block(|| self.destroy_gpu_objects());
                self.teardown = 4;
                false
            }
            4 => {
                // The surface goes before the device. Its swapchain is already
                // gone, so this is legal, and it lets the WSI layer release the
                // compositor's buffers on its own step instead of inside
                // vkDestroyDevice, where a wait on them looked like a driver
                // stall of up to 20 s on the 4070.
                block(|| self.destroy_surface_handle());
                self.teardown = 5;
                false
            }
            5 => {
                if self.release_instead_of_driver_destroy() {
                    return true;
                }
                block(|| self.destroy_device_handle());
                self.teardown = 6;
                false
            }
            _ => {
                if self.release_instead_of_driver_destroy() {
                    return true;
                }
                block(|| self.destroy_instance_handle());
                true
            }
        }
    }

    fn finish_teardown(&mut self) {
        if self.torn_down {
            return;
        }
        if self.teardown < 2 {
            self.destroy_lighting();
            self.teardown = 2;
        }
        if self.teardown < 3 {
            self.destroy_swapchain();
            self.teardown = 3;
        }
        if self.teardown < 4 {
            self.destroy_gpu_objects();
            self.teardown = 4;
        }
        if self.teardown < 5 {
            self.destroy_surface_handle();
            self.teardown = 5;
        }
        // A quit drop can reach here with `exit_release` set and the device
        // still alive. Destroying it now is the same wait the quit skipped.
        if self.exit_release {
            let _ = self.release_instead_of_driver_destroy();
            return;
        }
        if self.teardown < 6 {
            self.destroy_device_handle();
            self.teardown = 6;
        }
        self.destroy_instance_handle();
    }

    fn fence_retired(&self, fence: Handle) -> bool {
        if fence.is_null() || self.device.is_null() {
            return true;
        }
        let status = unsafe { (self.fns.fence_status)(self.device, fence) };
        status != VK_NOT_READY
    }

    fn arm_shutdown(&mut self) -> bool {
        if !self.presenter.poll() {
            return false;
        }
        if self.shutdown_armed {
            return true;
        }
        let Ok(graphics) = self.make_plain_fence() else {
            return false;
        };
        self.shutdown_fence = graphics;
        let distinct =
            !self.compute_queue.is_null() && !std::ptr::eq(self.compute_queue, self.queue);
        if distinct {
            let Ok(fence) = self.make_plain_fence() else {
                self.destroy_shutdown_fences();
                return false;
            };
            self.shutdown_compute = fence;
        }
        if self.presenter.queue().is_some() {
            let Ok(fence) = self.make_plain_fence() else {
                self.destroy_shutdown_fences();
                return false;
            };
            self.shutdown_present = fence;
        }
        // The queue can block in the driver until the compositor releases a
        // buffer. The seat thread answers that while this thread waits.
        let graphics_submitted = block(|| self.submit_empty(self.queue, self.shutdown_fence));
        if !graphics_submitted {
            self.destroy_shutdown_fences();
            return false;
        }
        let compute_submitted =
            !distinct || block(|| self.submit_empty(self.compute_queue, self.shutdown_compute));
        if distinct && !compute_submitted {
            unsafe {
                (self.fns.destroy_fence)(self.device, self.shutdown_compute, std::ptr::null());
            }
            self.shutdown_compute = std::ptr::null_mut();
        }
        if let Some(queue) = self.presenter.queue() {
            if !block(|| self.submit_empty(queue, self.shutdown_present)) {
                unsafe {
                    (self.fns.destroy_fence)(self.device, self.shutdown_present, std::ptr::null());
                }
                self.shutdown_present = std::ptr::null_mut();
            }
        }
        self.shutdown_armed = true;
        true
    }

    fn make_plain_fence(&mut self) -> Result<Handle, String> {
        #[repr(C)]
        struct FenceInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
        }
        let info = FenceInfo {
            s_type: 8,
            next: std::ptr::null(),
            flags: 0,
        };
        let mut fence = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_fence)(
                    self.device,
                    &info as *const FenceInfo as *const u8,
                    std::ptr::null(),
                    &mut fence,
                ),
                "shutdown fence",
            )?;
        }
        Ok(fence)
    }

    fn submit_empty(&self, queue: Handle, fence: Handle) -> bool {
        if queue.is_null() || fence.is_null() {
            return false;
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
        let submit = Submit {
            s_type: 4,
            next: std::ptr::null(),
            wait_count: 0,
            waits: std::ptr::null(),
            stages: std::ptr::null(),
            cmd_count: 0,
            cmds: std::ptr::null(),
            signal_count: 0,
            signals: std::ptr::null(),
        };
        let result = unsafe {
            (self.fns.queue_submit)(queue, 1, &submit as *const Submit as *const u8, fence)
        };
        result == VK_SUCCESS
    }

    fn destroy_shutdown_fences(&mut self) {
        for fence in [&mut self.shutdown_fence, &mut self.shutdown_compute, &mut self.shutdown_present] {
            if !self.device.is_null() && !fence.is_null() {
                unsafe {
                    (self.fns.destroy_fence)(self.device, *fence, std::ptr::null());
                }
            }
            *fence = std::ptr::null_mut();
        }
    }

    /// Images, buffers, and pipelines. The device, surface, and instance stay.
    fn destroy_gpu_objects(&mut self) {
        if self.device.is_null() {
            return;
        }
        self.lifecycle_release = true;
        // Finish the queues before freeing what they still reference. Lighting
        // already did this. A path that skipped it still must not free over a
        // live frame. A fence that was reset and not submitted is not live.
        self.drain_for_teardown();
        self.save_pipeline_cache();
        self.destroy_pipeline_cache();
        // Stream pages and staging buffers are device memory. Free them here,
        // on the lifecycle step, instead of waiting idle in Drop.
        teardown_phase("drop_stages", || self.drop_stages());
        teardown_phase("drop_stream_resources", || {
            self.discard_saved_materials();
            self.drop_stream_resources();
        });
        let rest = Instant::now();
        unsafe {
            self.destroy_targets();
            self.vertex = Buffer::empty();
            let mut vertices =
                std::mem::replace(&mut self.vertices, [Buffer::empty(), Buffer::empty()]);
            let mut scene_buf = std::mem::replace(&mut self.scene_buf, Buffer::empty());
            let mut frame_scene =
                std::mem::replace(&mut self.frame_scene, [Buffer::empty(), Buffer::empty()]);
            let mut particle_buf = std::mem::replace(&mut self.particle_buf, Buffer::empty());
            let mut overlay_atlas_buf =
                std::mem::replace(&mut self.overlay_atlas_buf, Buffer::empty());
            let mut mesh_field = std::mem::replace(&mut self.mesh_field, Buffer::empty());
            let mut audio_rays = std::mem::replace(&mut self.audio_rays, Buffer::empty());
            let mut audio_gains = std::mem::replace(&mut self.audio_gains, Buffer::empty());
            self.destroy_buffer(&mut vertices[0]);
            self.destroy_buffer(&mut vertices[1]);
            self.release_shape_pages();
            let mut instance_bufs =
                std::mem::replace(&mut self.instance_bufs, [Buffer::empty(), Buffer::empty()]);
            self.destroy_buffer(&mut instance_bufs[0]);
            self.destroy_buffer(&mut instance_bufs[1]);
            self.destroy_skin_draws();
            self.destroy_bone_buffers();
            self.destroy_buffer(&mut scene_buf);
            // [1] names the same buffer as [0] (S70C).
            self.destroy_buffer(&mut frame_scene[0]);
            self.destroy_buffer(&mut particle_buf);
            self.destroy_buffer(&mut overlay_atlas_buf);
            let mut sampled_color = std::mem::replace(&mut self.sampled_color, Image::empty());
            let mut sampled_normal = std::mem::replace(&mut self.sampled_normal, Image::empty());
            let mut atlas_readback = std::mem::replace(&mut self.atlas_readback, Buffer::empty());
            let mut page_readback = std::mem::replace(&mut self.page_readback, Buffer::empty());
            self.destroy_image(&mut sampled_color);
            self.destroy_image(&mut sampled_normal);
            self.destroy_buffer(&mut atlas_readback);
            self.destroy_buffer(&mut page_readback);
            let mut atlas_mode = std::mem::replace(&mut self.atlas_mode, Buffer::empty());
            self.destroy_buffer(&mut atlas_mode);
            if !self.atlas_sampler.is_null() {
                (self.fns.destroy_sampler)(self.device, self.atlas_sampler, std::ptr::null());
                self.atlas_sampler = std::ptr::null_mut();
            }
            if !self.transfer_done.is_null() {
                (self.fns.destroy_sem)(self.device, self.transfer_done, std::ptr::null());
                self.transfer_done = std::ptr::null_mut();
            }
            self.destroy_buffer(&mut mesh_field);
            if let Some(times) = self.gpu_times.as_ref() {
                if !times.pool.is_null() {
                    (self.fns.destroy_query_pool)(self.device, times.pool, std::ptr::null());
                }
                if !times.lighting_pool.is_null() {
                    (self.fns.destroy_query_pool)(
                        self.device,
                        times.lighting_pool,
                        std::ptr::null(),
                    );
                }
            }
            if !self.compute_pool.is_null() {
                (self.fns.destroy_pool)(self.device, self.compute_pool, std::ptr::null());
            }
            if !self.transfer_fence.is_null() {
                (self.fns.destroy_fence)(self.device, self.transfer_fence, std::ptr::null());
            }
            if !self.transfer_pool.is_null() {
                (self.fns.destroy_pool)(self.device, self.transfer_pool, std::ptr::null());
            }
            self.destroy_buffer(&mut audio_rays);
            self.destroy_buffer(&mut audio_gains);
            self.destroy_media_check();
            self.destroy_hiz();
            self.destroy_nanite_pass();
            self.destroy_particle_pass();
            self.destroy_froxel();
            if !self.audio_fence.is_null() {
                (self.fns.destroy_fence)(self.device, self.audio_fence, std::ptr::null());
            }
            if !self.audio_pipe.is_null() {
                (self.fns.destroy_pipeline)(self.device, self.audio_pipe, std::ptr::null());
            }
            if !self.audio_layout.is_null() {
                (self.fns.destroy_layout)(self.device, self.audio_layout, std::ptr::null());
            }
            if !self.audio_desc_pool.is_null() {
                (self.fns.destroy_desc_pool)(self.device, self.audio_desc_pool, std::ptr::null());
            }
            if !self.audio_desc_layout.is_null() {
                (self.fns.destroy_desc_layout)(
                    self.device,
                    self.audio_desc_layout,
                    std::ptr::null(),
                );
            }
            for slot in 0..2 {
                if !self.fences[slot].is_null() {
                    (self.fns.destroy_fence)(self.device, self.fences[slot], std::ptr::null());
                }
                if !self.image_readies[slot].is_null() {
                    (self.fns.destroy_sem)(self.device, self.image_readies[slot], std::ptr::null());
                }
            }
            self.destroy_present_sems();
            if !self.desc_pool.is_null() {
                (self.fns.destroy_desc_pool)(self.device, self.desc_pool, std::ptr::null());
            }
            if !self.desc_layout.is_null() {
                (self.fns.destroy_desc_layout)(self.device, self.desc_layout, std::ptr::null());
            }
            if !self.pool.is_null() {
                (self.fns.destroy_pool)(self.device, self.pool, std::ptr::null());
            }
            if !self.query_pool.is_null() {
                (self.fns.destroy_query_pool)(self.device, self.query_pool, std::ptr::null());
            }
            if !self.hdr_time_pool.is_null() {
                (self.fns.destroy_query_pool)(self.device, self.hdr_time_pool, std::ptr::null());
            }
            if !self.wire_pipeline.is_null() {
                (self.fns.destroy_pipeline)(self.device, self.wire_pipeline, std::ptr::null());
            }
            if !self.glass_pipeline.is_null() {
                (self.fns.destroy_pipeline)(self.device, self.glass_pipeline, std::ptr::null());
            }
            if !self.overlay_pipeline.is_null() {
                (self.fns.destroy_pipeline)(self.device, self.overlay_pipeline, std::ptr::null());
            }
            if !self.depth_pipeline.is_null() {
                (self.fns.destroy_pipeline)(self.device, self.depth_pipeline, std::ptr::null());
            }
            if !self.pipeline.is_null() {
                (self.fns.destroy_pipeline)(self.device, self.pipeline, std::ptr::null());
            }
            if !self.layout.is_null() {
                (self.fns.destroy_layout)(self.device, self.layout, std::ptr::null());
            }
            if !self.keep_pass.is_null() {
                (self.fns.destroy_render_pass)(self.device, self.keep_pass, std::ptr::null());
            }
            if !self.render_pass.is_null() {
                (self.fns.destroy_render_pass)(self.device, self.render_pass, std::ptr::null());
            }
            if !self.keep_pass_store.is_null() {
                (self.fns.destroy_render_pass)(self.device, self.keep_pass_store, std::ptr::null());
            }
            if !self.render_pass_store.is_null() {
                (self.fns.destroy_render_pass)(
                    self.device,
                    self.render_pass_store,
                    std::ptr::null(),
                );
            }
            if !self.temporal.pipe.is_null() {
                (self.fns.destroy_pipeline)(self.device, self.temporal.pipe, std::ptr::null());
            }
            if !self.aa_fxaa.is_null() {
                (self.fns.destroy_pipeline)(self.device, self.aa_fxaa, std::ptr::null());
            }
            if !self.aa_layout.is_null() {
                (self.fns.destroy_layout)(self.device, self.aa_layout, std::ptr::null());
            }
            if !self.aa_pool.is_null() {
                (self.fns.destroy_desc_pool)(self.device, self.aa_pool, std::ptr::null());
            }
            if !self.aa_desc_layout.is_null() {
                (self.fns.destroy_desc_layout)(self.device, self.aa_desc_layout, std::ptr::null());
            }
            self.destroy_shutdown_fences();
            self.destroy_reflection();
        }
        eprintln!(
            "vk_teardown phase=buffers_images_pipelines_pools ms={:.2}",
            rest.elapsed().as_secs_f64() * 1000.0
        );
    }

    fn destroy_device_handle(&mut self) {
        if self.device.is_null() {
            return;
        }
        let device = self.device;
        self.device = std::ptr::null_mut();
        if self.window_owned {
            let traffic = traffic::snapshot();
            eprintln!("vk_traffic {}", traffic.line());
            eprintln!("vk_memory {}", traffic::memory_line());
            eprintln!("vk_traffic_run {}", traffic::rate_line());
            eprintln!("vk_teardown_by_type{}", traffic::destroy_line());
        }
        let wait = self.fns.device_wait;
        teardown_phase("device_wait_idle", || unsafe {
            wait(device);
        });
        teardown_phase("free_parked_memory", || traffic::free_parked(device));
        let destroy = self.fns.destroy_device;
        teardown_phase("vk_destroy_device", || unsafe {
            destroy(device, std::ptr::null());
        });
    }

    fn destroy_surface_handle(&mut self) {
        if let Some(presentation) = self.presentation.take() {
            presentation.close(self.instance);
        }
    }

    /// Skip `vkDestroyDevice` and `vkDestroyInstance` on the player quit.
    ///
    /// On lavapipe those calls take one shared teardown lock: the threaded
    /// submit join, the llvmpipe thread pool, or the shader-cache queue.
    /// The wait is tens of milliseconds up to about 150 ms, and it shows up
    /// on whichever of the two calls acquires the lock. While the instance
    /// destroy holds the Wayland display lock, the seat thread cannot mark,
    /// so the ping gap becomes that wait. This step runs before the unmap.
    /// Skipping the calls keeps that wait off both the ping gap and the
    /// window-gone-to-exit span. `_exit` reclaims the device.
    fn release_instead_of_driver_destroy(&mut self) -> bool {
        if !self.exit_release {
            return false;
        }
        if !self.torn_down {
            use std::io::Write;
            println!("{}", genos_window::DRIVER_RELEASE_LINE);
            let _ = std::io::stdout().flush();
            self.torn_down = true;
            self.lifecycle_release = true;
        }
        true
    }

    fn destroy_instance_handle(&mut self) {
        if self.instance.is_null() {
            self.torn_down = true;
            return;
        }
        let instance = self.instance;
        self.instance = std::ptr::null_mut();
        unsafe {
            (self.fns.destroy_instance)(instance, std::ptr::null());
        }
        self.torn_down = true;
    }
}

fn extension_name_eq(row: &[u8], name: &[u8]) -> bool {
    row.len() >= name.len()
        && row.get(..name.len()) == Some(name)
        && row.get(name.len()).copied().unwrap_or(1) == 0
}

fn extension_present(bytes: &[u8], count: u32, name: &[u8]) -> bool {
    let stride = 260usize;
    let listed = usize::try_from(count).unwrap_or(0);
    for index in 0..listed {
        let start = index.saturating_mul(stride);
        let Some(row) = bytes.get(start..start.saturating_add(256)) else {
            break;
        };
        if extension_name_eq(row, name) {
            return true;
        }
    }
    false
}

fn device_extension_present(
    get_instance: GetProc,
    instance: Handle,
    physical: Handle,
    name: &[u8],
) -> bool {
    unsafe {
        let raw = get_instance(
            instance,
            b"vkEnumerateDeviceExtensionProperties\0".as_ptr() as *const c_char,
        );
        if raw.is_null() {
            return false;
        }
        type Enumerate =
            unsafe extern "system" fn(Handle, *const c_void, *mut u32, *mut u8) -> VkResult;
        let enumerate: Enumerate = transmute(raw);
        let mut count = 0u32;
        if enumerate(physical, std::ptr::null(), &mut count, std::ptr::null_mut()) != 0
            || count == 0
        {
            return false;
        }
        let bytes_len = usize::try_from(count).unwrap_or(0).saturating_mul(260);
        let mut bytes = vec![0u8; bytes_len];
        if enumerate(physical, std::ptr::null(), &mut count, bytes.as_mut_ptr()) != 0 {
            return false;
        }
        extension_present(&bytes, count, name)
    }
}

fn check(result: VkResult, what: &str) -> Result<(), String> {
    if result == VK_SUCCESS {
        Ok(())
    } else {
        Err(format!("{what} failed: {result}"))
    }
}

unsafe fn transmute<T>(ptr: Pfn) -> T {
    if ptr.is_null() {
        panic!("missing Vulkan entry point");
    }
    std::mem::transmute_copy(&ptr)
}

fn parse_mem_props(raw: &[u8]) -> MemProps {
    if raw.len() < 4 {
        return MemProps {
            count: 0,
            types: [0; 32],
            device_local_bytes: 0,
        };
    }
    let count = u32::from_ne_bytes(raw[0..4].try_into().unwrap()).min(32);
    let mut types = [0u32; 32];
    for i in 0..count as usize {
        let offset = 4 + i * 8;
        if raw.len() < offset + 4 {
            break;
        }
        types[i] = u32::from_ne_bytes(raw[offset..offset + 4].try_into().unwrap());
    }
    let mut device_local_bytes = 0u64;
    if raw.len() >= 264 {
        let heap_count = u32::from_ne_bytes(raw[260..264].try_into().unwrap()).min(16);
        for index in 0..heap_count as usize {
            let base = 264 + index * 16;
            if raw.len() < base + 12 {
                break;
            }
            let size = u64::from_ne_bytes(raw[base..base + 8].try_into().unwrap());
            let flags = u32::from_ne_bytes(raw[base + 8..base + 12].try_into().unwrap());
            if flags & 1 != 0 {
                device_local_bytes = device_local_bytes.saturating_add(size);
            }
        }
    }
    MemProps {
        count,
        types,
        device_local_bytes,
    }
}

fn extension_listed(bytes: &[u8], count: u32, name: &[u8]) -> bool {
    for index in 0..count as usize {
        let start = index * 260;
        let end = start + name.len();
        if bytes.len() <= end {
            return false;
        }
        if &bytes[start..end] == name && bytes[end] == 0 {
            return true;
        }
    }
    false
}

fn load_fns(
    dload: impl Fn(&[u8]) -> Pfn,
    destroy_instance: FnDestroy,
    enumerate_devices: FnEnumDev,
    queue_families: FnQueues,
    mem_props: FnMemProps,
) -> Fns {
    unsafe {
        macro_rules! d {
            ($name:literal) => {
                transmute(dload(concat!($name, "\0").as_bytes()))
            };
        }
        Fns {
            destroy_instance,
            destroy_device: d!("vkDestroyDevice"),
            create_image_view: d!("vkCreateImageView"),
            destroy_image_view: d!("vkDestroyImageView"),
            create_shader: d!("vkCreateShaderModule"),
            destroy_shader: d!("vkDestroyShaderModule"),
            create_layout: d!("vkCreatePipelineLayout"),
            destroy_layout: d!("vkDestroyPipelineLayout"),
            create_render_pass: d!("vkCreateRenderPass"),
            destroy_render_pass: d!("vkDestroyRenderPass"),
            create_pipelines: d!("vkCreateGraphicsPipelines"),
            create_pipeline_cache: d!("vkCreatePipelineCache"),
            destroy_pipeline_cache: d!("vkDestroyPipelineCache"),
            get_pipeline_cache_data: d!("vkGetPipelineCacheData"),
            destroy_pipeline: d!("vkDestroyPipeline"),
            create_framebuffer: d!("vkCreateFramebuffer"),
            destroy_framebuffer: d!("vkDestroyFramebuffer"),
            create_pool: d!("vkCreateCommandPool"),
            destroy_pool: d!("vkDestroyCommandPool"),
            alloc_cmd: d!("vkAllocateCommandBuffers"),
            begin_cmd: d!("vkBeginCommandBuffer"),
            end_cmd: d!("vkEndCommandBuffer"),
            reset_cmd: d!("vkResetCommandBuffer"),
            cmd_begin_rp: d!("vkCmdBeginRenderPass"),
            cmd_end_rp: d!("vkCmdEndRenderPass"),
            cmd_bind_pipe: d!("vkCmdBindPipeline"),
            cmd_bind_vb: d!("vkCmdBindVertexBuffers"),
            cmd_bind_index: d!("vkCmdBindIndexBuffer"),
            cmd_draw_indexed: d!("vkCmdDrawIndexed"),
            cmd_draw: d!("vkCmdDraw"),
            cmd_draw_indirect: d!("vkCmdDrawIndirect"),
            cmd_draw_indexed_indirect: d!("vkCmdDrawIndexedIndirect"),
            cmd_push: d!("vkCmdPushConstants"),
            cmd_viewport: d!("vkCmdSetViewport"),
            cmd_scissor: d!("vkCmdSetScissor"),
            cmd_barrier: d!("vkCmdPipelineBarrier"),
            cmd_copy_image: d!("vkCmdCopyImage"),
            cmd_copy_to_buffer: d!("vkCmdCopyImageToBuffer"),
            cmd_copy_buffer: d!("vkCmdCopyBuffer"),
            cmd_copy_to_image: d!("vkCmdCopyBufferToImage"),
            cmd_blit: d!("vkCmdBlitImage"),
            cmd_clear_color: d!("vkCmdClearColorImage"),
            create_sem: d!("vkCreateSemaphore"),
            destroy_sem: d!("vkDestroySemaphore"),
            create_sampler: d!("vkCreateSampler"),
            destroy_sampler: d!("vkDestroySampler"),
            create_fence: d!("vkCreateFence"),
            destroy_fence: d!("vkDestroyFence"),
            wait_fences: d!("vkWaitForFences"),
            reset_fences: d!("vkResetFences"),
            queue_submit: d!("vkQueueSubmit"),
            fence_status: d!("vkGetFenceStatus"),
            cmd_bind_set: d!("vkCmdBindDescriptorSets"),
            cmd_dispatch: d!("vkCmdDispatch"),
            cmd_dispatch_indirect: d!("vkCmdDispatchIndirect"),
            cmd_update_buffer: d!("vkCmdUpdateBuffer"),
            cmd_fill_buffer: d!("vkCmdFillBuffer"),
            update_desc: d!("vkUpdateDescriptorSets"),
            create_desc_layout: d!("vkCreateDescriptorSetLayout"),
            destroy_desc_layout: d!("vkDestroyDescriptorSetLayout"),
            create_desc_pool: d!("vkCreateDescriptorPool"),
            destroy_desc_pool: d!("vkDestroyDescriptorPool"),
            alloc_desc: d!("vkAllocateDescriptorSets"),
            create_compute: d!("vkCreateComputePipelines"),
            device_wait: d!("vkDeviceWaitIdle"),
            create_buffer: d!("vkCreateBuffer"),
            destroy_buffer: d!("vkDestroyBuffer"),
            buffer_reqs: d!("vkGetBufferMemoryRequirements"),
            alloc_mem: d!("vkAllocateMemory"),
            free_mem: d!("vkFreeMemory"),
            bind_buffer: d!("vkBindBufferMemory"),
            map_mem: d!("vkMapMemory"),
            unmap_mem: d!("vkUnmapMemory"),
            create_image: d!("vkCreateImage"),
            destroy_image: d!("vkDestroyImage"),
            image_reqs: d!("vkGetImageMemoryRequirements"),
            bind_image: d!("vkBindImageMemory"),
            enumerate_devices,
            queue_families,
            mem_props,
            create_query_pool: d!("vkCreateQueryPool"),
            destroy_query_pool: d!("vkDestroyQueryPool"),
            cmd_reset_query: d!("vkCmdResetQueryPool"),
            cmd_write_timestamp: d!("vkCmdWriteTimestamp"),
            get_query_results: d!("vkGetQueryPoolResults"),
        }
    }
}

fn tick_delta(start: u64, end: u64, bits: u32) -> u64 {
    if bits == 0 || bits >= 64 {
        return end.wrapping_sub(start);
    }
    let mask = (1u64 << bits) - 1;
    end.wrapping_sub(start) & mask
}

include!("aa_gpu.rs");
include!("temporal.rs");
include!("native_aa.rs");
include!("scope_gpu.rs");
include!("lighting_gpu.rs");
include!("cone_gpu.rs");
include!("reflections_frame.rs");
include!("vk_platform.rs");

/// `Some(true)` when `arg` is `--gpu-times` and the count is the next argument.
/// `Some(false)` when the flag already includes its value. `None` otherwise.
pub fn gpu_times_flag_needs_value(arg: &str) -> Option<bool> {
    let (name, inline) = gpu_times_dash(arg)?;
    (name == "gpu-times").then_some(inline.is_none())
}

/// Reject a bad `--gpu-times` argument. `next` is the following argument when
/// [`gpu_times_flag_needs_value`] is `Some(true)`.
pub fn check_gpu_times_arg(arg: &str, next: Option<&str>) -> Result<(), String> {
    parse_gpu_times_flag(arg, next).map(|_| ())
}

/// Frames per printed line. `Some` turns the timestamps on. An argument wins.
/// `GENOS_GPU_TIMES` applies only when `--gpu-times` was omitted. A mirror that
/// is not a number uses [`GPU_TIMES_FRAMES`].
fn gpu_times_every(args: &[&str], env: Option<&str>) -> Result<Option<u32>, String> {
    let mut chosen = None;
    let mut i = 0;
    while i < args.len() {
        let next = args.get(i + 1).copied();
        match parse_gpu_times_flag(args[i], next)? {
            None => i += 1,
            Some(every) => {
                let extra = gpu_times_flag_needs_value(args[i]).unwrap_or(false);
                chosen = Some(every);
                i += 1 + usize::from(extra);
            }
        }
    }
    if let Some(every) = chosen {
        return Ok(Some(every.max(1)));
    }
    Ok(env.map(|value| value.parse().unwrap_or(GPU_TIMES_FRAMES).max(1)))
}

fn gpu_times_dash(arg: &str) -> Option<(&str, Option<&str>)> {
    let rest = arg.strip_prefix("--")?;
    if rest.is_empty() {
        return None;
    }
    match rest.split_once('=') {
        Some((name, value)) => Some((name, Some(value))),
        None => Some((rest, None)),
    }
}

fn parse_gpu_times_flag(arg: &str, next: Option<&str>) -> Result<Option<u32>, String> {
    let Some((name, inline)) = gpu_times_dash(arg) else {
        return Ok(None);
    };
    if name != "gpu-times" {
        return Ok(None);
    }
    let value = match inline {
        Some(value) => value,
        None => next.ok_or_else(|| "--gpu-times needs a value".to_string())?,
    };
    if value.is_empty() {
        return Err("--gpu-times needs a value".into());
    }
    let every = value
        .parse::<u32>()
        .map_err(|_| format!("--gpu-times {value} is not a number"))?;
    Ok(Some(every))
}

/// Frame timestamps per flight slot for `GENOS_GPU_TIMES`.
const FRAME_STAMPS: u32 = 10;
/// Intervals between [`FRAME_STAMPS`] (one fewer than the stamps).
const FRAME_SPANS: usize = FRAME_STAMPS as usize - 1;
/// Frames averaged per `GENOS_GPU_TIMES` line unless it gives a number.
const GPU_TIMES_FRAMES: u32 = 120;

/// `Some(true)` when `arg` is `--gi-metrics` and the switch is the next argument.
/// `Some(false)` when the flag already includes its value. `None` otherwise.
///
/// A bare `--gi-metrics` is on and takes no value. `--gi-metrics=on` and
/// `--gi-metrics=off` carry the switch.
pub fn gi_metrics_flag_needs_value(arg: &str) -> Option<bool> {
    let (name, _) = gpu_times_dash(arg)?;
    (name == "gi-metrics").then_some(false)
}

/// Reject a bad `--gi-metrics` argument.
pub fn check_gi_metrics_arg(arg: &str, next: Option<&str>) -> Result<(), String> {
    parse_gi_metrics_flag(arg, next).map(|_| ())
}

/// `--gi-metrics` wins. `GENOS_GI_METRICS` applies only when the argument was
/// omitted. `0`, `off`, `false`, and `no` are off. Anything else set is on.
fn gi_metrics_enabled(args: &[&str], env: Option<&str>) -> Result<bool, String> {
    let mut chosen = None;
    for arg in args {
        if let Some(on) = parse_gi_metrics_flag(arg, None)? {
            chosen = Some(on);
        }
    }
    if let Some(on) = chosen {
        return Ok(on);
    }
    Ok(env.is_some_and(gi_metrics_env_on))
}

fn gi_metrics_env_on(value: &str) -> bool {
    !matches!(value.trim(), "" | "0" | "off" | "false" | "no")
}

fn parse_gi_metrics_flag(arg: &str, _next: Option<&str>) -> Result<Option<bool>, String> {
    let Some((name, inline)) = gpu_times_dash(arg) else {
        return Ok(None);
    };
    if name != "gi-metrics" {
        return Ok(None);
    }
    // A bare `--gi-metrics` is on. It does not take the next argument.
    let Some(value) = inline else {
        return Ok(Some(true));
    };
    if value.is_empty() {
        return Err("--gi-metrics needs on or off".into());
    }
    match value {
        "1" | "on" | "true" | "yes" => Ok(Some(true)),
        "0" | "off" | "false" | "no" => Ok(Some(false)),
        other => Err(format!("--gi-metrics {other} is not on or off")),
    }
}

/// Where a frame timestamp sits. Lighting is its own span so `GPU_MS` does not
/// fold it into the raster.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameStamp {
    Start = 0,
    /// After the resident updates, the swapchain barrier, and `lighting_begin`.
    Setup = 1,
    /// After the depth prepass and the shaded scene raster.
    Gbuffer = 2,
    /// After `lighting_passes` (no overlay, no antialias).
    Lighting = 3,
    Reflections = 4,
    Glass = 5,
    /// After the overlay that runs when lighting is on and antialias is off.
    EarlyOverlay = 6,
    /// After the antialias resolve.
    Resolve = 7,
    /// After the overlay that runs when antialias is on.
    Overlay = 8,
    /// After the swapchain copy and the optional host copy.
    Copy = 9,
}

/// `GPU_MS` buckets. `nonlight` is every pass except the lighting span.
struct PassTimes {
    setup: f64,
    gbuffer: f64,
    aa: f64,
    reflections: f64,
    glass: f64,
    overlay: f64,
    copy: f64,
    nonlight: f64,
    lighting: f64,
    frame: f64,
}

fn present_name(mode: i32) -> &'static str {
    match mode {
        0 => "immediate",
        1 => "mailbox",
        _ => "fifo",
    }
}

/// Split one frame's stamp intervals into the `GPU_MS` line.
///
/// `span` is setup, gbuffer, lighting, reflections, glass, early overlay, antialias, late overlay, copy.
fn pass_times(span: &[f64; FRAME_SPANS]) -> PassTimes {
    let setup = span[0];
    let gbuffer = span[1];
    let lighting = span[2];
    let reflections = span[3];
    let glass = span[4];
    let overlay = span[5] + span[7];
    let aa = span[6];
    let copy = span[8];
    let nonlight = setup + gbuffer + reflections + glass + aa + overlay + copy;
    PassTimes {
        setup,
        gbuffer,
        reflections,
        glass,
        aa,
        overlay,
        copy,
        nonlight,
        lighting,
        frame: nonlight + lighting,
    }
}

/// Running sums for `GENOS_GPU_TIMES`.
/// Where a buffer lives: GPU-only, written by the CPU and read by the GPU, or read back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Memory {
    Device,
    Upload,
    Staging,
    Readback,
}

struct GpuTimes {
    pool: Handle,
    /// Frames per printed line.
    every: u32,
    /// `--gpu-times` asked for the `GPU_MS` line. Metrics-only runs stay quiet.
    print: bool,
    /// `--gi-metrics` records one [`GiSample`] per collected lighting frame.
    record: bool,
    samples: VecDeque<GiSample>,
    recorded: u64,
    /// Async cache-round rays and relit entries not yet folded into a sample.
    pending_world_rays: u32,
    pending_world_relit: u32,
    /// A slot's stamps hold a frame that has not been read yet.
    written: [bool; 2],
    frames: u32,
    /// Setup, gbuffer, lighting, reflections, glass, early overlay, antialias, late overlay, copy.
    frame: [f64; FRAME_SPANS],
    /// When this line's first frame was read: frames per second count from there.
    since: Option<std::time::Instant>,
    /// The memory placement line has been printed.
    placed: bool,
    /// GI pass stamps (2 slots x LIGHTING_STAMPS), whether a slot holds a full frame's
    /// passes, and the per-pass sums over `lighting_frames`.
    lighting_pool: Handle,
    lighting_ids: [Vec<usize>; 2],
    /// Dispatch width and height beside `lighting_ids`, same slots.
    lighting_geom: [Vec<(u32, u32)>; 2],
    // GENOS_GPU_DISPATCH: per-dispatch ms (pass id, summed ms) in dispatch order.
    lighting_disp: Vec<(usize, f64)>,
    /// gx, gy for each `lighting_disp` row. Indirect kinds use gy past 1<<30.
    lighting_shape: Vec<(u32, u32)>,
    lighting_frames: u32,
    lighting: [f64; 9],
    /// Per-bucket sums, including cache rays and hit light. The shadows slot stays
    /// zero: it would only mirror the direct and hit-light dispatches.
    lighting_bucket: [f64; 12],
    /// ReSTIR sums over `restir_frames`: initial, temporal, spatial, prepare, shade.
    restir: [f64; 5],
    restir_frames: u32,
    /// Frames in this line whose prefill scout was due. Printed as a fraction,
    /// not a millisecond: the scout shares the cache-ray dispatch.
    prefill_frames: u32,
    /// Async light cache rounds (GI) and their GPU time.
    world_runs: u32,
    world_ms: f64,
    /// The async round's passes: compact, trace, light, cache (sums over world_runs).
    world_pass: [f64; 4],
    /// Absolute GPU spans (ticks) of frames and async light cache rounds since the last
    /// line, to show how much of that work ran while a frame was on the GPU.
    frame_spans: Vec<(u64, u64)>,
    light_spans: Vec<(u64, u64)>,
    /// Cascade stamp sums over `cascade_frames`: claim and pick, the coarse,
    /// mid and fine upper bands, then level 0. They sit inside the compose stamp.
    cascade: [f64; 5],
    cascade_frames: u32,
}

/// Stamps per frame for the GI passes, plus two for bloom and the display pass.
/// One before the passes, one after each dispatch, then the HDR pair when it fits.
/// ReSTIR uses four pass queries at [`RESTIR_STAMP_AT`] and two prepare
/// queries at [`RESTIR_PREPARE_AT`], past the pass list.
const LIGHTING_STAMPS: u32 = 38;
/// Before initial, after initial, after temporal, after spatial.
const RESTIR_STAMP_AT: u32 = 32;
/// Before the prefix upload, and after it. Shade is the direct-pass sum, not a query.
const RESTIR_PREPARE_AT: u32 = 36;

/// Frames kept for a gate's p50 and p99. One scenario is shorter than this.
const GI_SAMPLE_CAP: usize = 16_384;

/// Drop the printed sums. The other flight slot's pass list is still unread.
///
/// A print every frame used to replace `lighting_ids` with two empty vecs.
/// The slot that had not been collected yet then had no pass list, the
/// lighting queries were skipped, and `pass_samples` moved once per run.
fn roll_printed_times(times: &mut GpuTimes) {
    let pool = times.pool;
    let lighting_pool = times.lighting_pool;
    let written = times.written;
    let every = times.every;
    let print = times.print;
    let record = times.record;
    let samples = std::mem::take(&mut times.samples);
    let recorded = times.recorded;
    let pending_world_rays = times.pending_world_rays;
    let pending_world_relit = times.pending_world_relit;
    let lighting_ids = std::mem::take(&mut times.lighting_ids);
    let lighting_geom = std::mem::take(&mut times.lighting_geom);
    *times = GpuTimes {
        pool,
        lighting_pool,
        written,
        every,
        placed: true,
        print,
        record,
        samples,
        recorded,
        pending_world_rays,
        pending_world_relit,
        lighting_ids,
        lighting_geom,
        ..GpuTimes::default()
    };
}

/// Milliseconds of `spans` that fall inside any of `within` (ticks, `period` ns each).
fn overlap_ms(spans: &[(u64, u64)], within: &[(u64, u64)], period: f64) -> (f64, f64) {
    let mut total = 0.0;
    let mut inside = 0.0;
    for &(a, b) in spans {
        if b <= a {
            continue;
        }
        total += (b - a) as f64;
        for &(c, d) in within {
            let lo = a.max(c);
            let hi = b.min(d);
            if hi > lo {
                inside += (hi - lo) as f64;
            }
        }
    }
    (total * period / 1.0e6, inside * period / 1.0e6)
}

impl Default for GpuTimes {
    fn default() -> Self {
        Self {
            pool: std::ptr::null_mut(),
            every: GPU_TIMES_FRAMES,
            print: true,
            record: false,
            samples: VecDeque::new(),
            recorded: 0,
            pending_world_rays: 0,
            pending_world_relit: 0,
            written: [false; 2],
            frames: 0,
            frame: [0.0; FRAME_SPANS],
            since: None,
            placed: false,
            lighting_pool: std::ptr::null_mut(),
            lighting_ids: [Vec::new(), Vec::new()],
            lighting_geom: [Vec::new(), Vec::new()],
            lighting_disp: Vec::new(),
            lighting_shape: Vec::new(),
            world_runs: 0,
            world_ms: 0.0,
            world_pass: [0.0; 4],
            lighting_frames: 0,
            lighting: [0.0; 9],
            lighting_bucket: [0.0; 12],
            restir: [0.0; 5],
            restir_frames: 0,
            prefill_frames: 0,
            frame_spans: Vec::new(),
            light_spans: Vec::new(),
            cascade: [0.0; 5],
            cascade_frames: 0,
        }
    }
}

/// Run one teardown call and print how long it took, so a slow quit names
/// the driver call that owns the time.
fn note_startup(name: &str, start: Instant) {
    eprintln!(
        "genos-startup {name}: {:.1} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
}

fn teardown_phase(name: &str, f: impl FnOnce()) {
    let start = Instant::now();
    f();
    eprintln!(
        "vk_teardown phase={name} ms={:.2}",
        start.elapsed().as_secs_f64() * 1000.0
    );
}

#[cfg(test)]
mod pass_time_tests {
    use super::pass_times;

    #[test]
    fn nonlight_leaves_out_the_lighting_span() {
        // setup, gbuffer, lighting, reflections, glass, early overlay, aa, late overlay, copy.
        let span = [0.20, 1.50, 8.00, 2.00, 0.40, 0.05, 0.30, 0.10, 0.15];
        let times = pass_times(&span);
        assert!((times.lighting - 8.0).abs() < 1e-9);
        assert!((times.reflections - 2.0).abs() < 1e-9);
        assert!((times.glass - 0.40).abs() < 1e-9);
        assert!((times.overlay - 0.15).abs() < 1e-9);
        assert!((times.gbuffer - 1.50).abs() < 1e-9);
        assert!((times.aa - 0.30).abs() < 1e-9);
        assert!((times.copy - 0.15).abs() < 1e-9);
        assert!((times.setup - 0.20).abs() < 1e-9);
        let nonlight = 0.20 + 1.50 + 2.00 + 0.40 + 0.30 + 0.15 + 0.15;
        assert!((times.nonlight - nonlight).abs() < 1e-9);
        assert!((times.frame - (nonlight + 8.0)).abs() < 1e-9);
    }

    #[test]
    fn a_print_keeps_the_unread_slot_pass_list() {
        let mut times = super::GpuTimes::default();
        times.every = 1;
        times.lighting_ids[1] = vec![3, 9, 7];
        let _taken = std::mem::take(&mut times.lighting_ids[0]);
        super::roll_printed_times(&mut times);
        assert!(
            times.lighting_ids[0].is_empty(),
            "the slot just collected stays empty until the next record"
        );
        assert_eq!(
            times.lighting_ids[1],
            vec![3, 9, 7],
            "the other slot's pass list is read on the next frame"
        );
        assert!(times.placed);
        assert_eq!(times.every, 1);
    }
}

#[cfg(test)]
mod gpu_times_launch {
    use super::{check_gpu_times_arg, gpu_times_every, gpu_times_flag_needs_value};

    #[test]
    fn arguments_win_and_env_is_the_mirror() {
        assert_eq!(gpu_times_every(&[], None).unwrap(), None);
        assert_eq!(gpu_times_every(&[], Some("30")).unwrap(), Some(30));
        assert_eq!(gpu_times_every(&[], Some("nope")).unwrap(), Some(120));
        assert_eq!(
            gpu_times_every(&["--gpu-times", "10"], Some("30")).unwrap(),
            Some(10)
        );
        assert_eq!(
            gpu_times_every(&["--gpu-times=4"], Some("30")).unwrap(),
            Some(4)
        );
        assert_eq!(
            gpu_times_every(&["--scale", "big"], Some("8")).unwrap(),
            Some(8)
        );
        assert_eq!(
            gpu_times_every(&["--gpu-times", "0"], None).unwrap(),
            Some(1)
        );
        assert!(gpu_times_flag_needs_value("--gpu-times").unwrap());
        assert!(gpu_times_flag_needs_value("--gpu-times=3").is_some_and(|needs| !needs));
        assert!(gpu_times_flag_needs_value("--preset").is_none());
        assert_eq!(
            check_gpu_times_arg("--gpu-times", None).unwrap_err(),
            "--gpu-times needs a value"
        );
        assert_eq!(
            check_gpu_times_arg("--gpu-times", Some("nope")).unwrap_err(),
            "--gpu-times nope is not a number"
        );
        assert_eq!(
            check_gpu_times_arg("--gpu-times=", None).unwrap_err(),
            "--gpu-times needs a value"
        );
        assert!(check_gpu_times_arg("--gpu-times", Some("30")).is_ok());
    }
}

#[cfg(test)]
mod gi_metrics_launch {
    use super::{check_gi_metrics_arg, gi_metrics_enabled, gi_metrics_flag_needs_value};

    #[test]
    fn the_argument_wins_and_the_env_is_the_mirror() {
        assert!(!gi_metrics_enabled(&[], None).unwrap());
        assert!(gi_metrics_enabled(&[], Some("1")).unwrap());
        assert!(gi_metrics_enabled(&[], Some("on")).unwrap());
        assert!(!gi_metrics_enabled(&[], Some("0")).unwrap());
        assert!(!gi_metrics_enabled(&[], Some("off")).unwrap());
        assert!(!gi_metrics_enabled(&[], Some("false")).unwrap());
        assert!(gi_metrics_enabled(&["--gi-metrics"], Some("0")).unwrap());
        assert!(!gi_metrics_enabled(&["--gi-metrics=off"], Some("1")).unwrap());
        assert!(gi_metrics_enabled(&["--gi-metrics=on"], Some("0")).unwrap());
        assert!(gi_metrics_enabled(&["--preset", "high", "--gi-metrics"], None).unwrap());
        assert!(!gi_metrics_enabled(&["--preset", "high"], Some("no")).unwrap());
        assert!(gi_metrics_flag_needs_value("--gi-metrics").is_some_and(|needs| !needs));
        assert!(gi_metrics_flag_needs_value("--gi-metrics=on").is_some_and(|needs| !needs));
        assert!(gi_metrics_flag_needs_value("--preset").is_none());
        assert_eq!(
            check_gi_metrics_arg("--gi-metrics=maybe", None).unwrap_err(),
            "--gi-metrics maybe is not on or off"
        );
        assert_eq!(
            check_gi_metrics_arg("--gi-metrics=", None).unwrap_err(),
            "--gi-metrics needs on or off"
        );
        assert!(check_gi_metrics_arg("--gi-metrics", None).is_ok());
        assert!(check_gi_metrics_arg("--gi-metrics=off", None).is_ok());
    }
}

#[cfg(test)]
mod memory_props {
    use super::{extension_listed, parse_mem_props};

    #[test]
    fn a_device_local_heap_is_counted_and_a_host_heap_is_not() {
        let mut raw = vec![0u8; 520];
        raw[0..4].copy_from_slice(&1u32.to_ne_bytes());
        raw[4..8].copy_from_slice(&1u32.to_ne_bytes());
        raw[260..264].copy_from_slice(&2u32.to_ne_bytes());
        raw[264..272].copy_from_slice(&1000u64.to_ne_bytes());
        raw[272..276].copy_from_slice(&1u32.to_ne_bytes());
        raw[280..288].copy_from_slice(&50u64.to_ne_bytes());
        let props = parse_mem_props(&raw);
        assert_eq!(props.count, 1);
        assert_eq!(props.types[0], 1);
        assert_eq!(props.device_local_bytes, 1000);
        let name = b"VK_EXT_memory_budget";
        let mut listed = vec![0u8; 260];
        listed[..name.len()].copy_from_slice(name);
        assert!(extension_listed(&listed, 1, name));
        assert!(!extension_listed(&listed, 1, b"VK_KHR_swapchain"));
    }
}

/// The device a frame was drawn on. Results from `Software` (lavapipe) prove
/// correctness on that driver only; timings and real-GPU picture gates need `Hardware`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuKind {
    /// `VK_PHYSICAL_DEVICE_TYPE_CPU`, e.g. lavapipe.
    Software,
    /// Integrated, discrete or virtual GPU.
    Hardware,
}

impl GpuKind {
    /// `VK_PHYSICAL_DEVICE_TYPE_*`. `4` is `CPU` (lavapipe, llvmpipe).
    #[must_use]
    pub fn from_vk_device_type(device_type: u32) -> Self {
        // VK_PHYSICAL_DEVICE_TYPE_CPU = 4.
        if device_type == 4 {
            Self::Software
        } else {
            Self::Hardware
        }
    }

    /// 1.50 ms is the 4070-at-1440p and Deck-at-800p ceiling. A software
    /// rasterizer still needs a finite positive timestamp. It is not that score.
    #[must_use]
    pub fn post_ms_passes(self, value: f64, ceiling: f64) -> bool {
        if !value.is_finite() || value <= 0.0 {
            return false;
        }
        match self {
            Self::Software => true,
            Self::Hardware => value <= ceiling,
        }
    }
}

fn block_texel(format: i32) -> bool {
    matches!(format, 141 | 145 | 146 | 157 | 158)
}
