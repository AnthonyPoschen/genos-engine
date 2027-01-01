//! GPU timestamp buckets, `--gpu-times` / `--gi-metrics` CLI flag parsing, and rolling accumulators.

use std::collections::VecDeque;

use super::{GiSample, Handle};

/// Frame timestamps per flight slot for `GENOS_GPU_TIMES`.
pub(super) const FRAME_STAMPS: u32 = 15;
/// Intervals between [`FRAME_STAMPS`] (one fewer than the stamps).
const FRAME_SPANS: usize = FRAME_STAMPS as usize - 1;
/// Frames averaged per `GENOS_GPU_TIMES` line unless it gives a number.
pub(super) const GPU_TIMES_FRAMES: u32 = 120;

/// Stamps per frame for the GI passes, plus two for bloom and the display pass.
pub(super) const LIGHTING_STAMPS: u32 = 38;
/// Before initial, after initial, after temporal, after spatial.
pub(super) const RESTIR_STAMP_AT: u32 = 32;
/// Before the prefix upload, and after it. Shade is the direct-pass sum, not a query.
pub(super) const RESTIR_PREPARE_AT: u32 = 36;
/// Frames kept for a gate's p50 and p99. One scenario is shorter than this.
pub(super) const GI_SAMPLE_CAP: usize = 16_384;

/// `Some(true)` when `arg` is `--gpu-times` and the count is the next argument.
/// `Some(false)` when the flag already includes its value. `None` otherwise.
#[must_use]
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
pub(super) fn gpu_times_every(args: &[&str], env: Option<&str>) -> Result<Option<u32>, String> {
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

/// `Some(true)` when `arg` is `--gi-metrics` and the switch is the next argument.
/// `Some(false)` when the flag already includes its value. `None` otherwise.
///
/// A bare `--gi-metrics` is on and takes no value. `--gi-metrics=on` and
/// `--gi-metrics=off` carry the switch.
#[must_use]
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
pub(super) fn gi_metrics_enabled(args: &[&str], env: Option<&str>) -> Result<bool, String> {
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
pub(super) enum FrameStamp {
    Start = 0,
    Setup = 1,
    Gbuffer = 2,
    Lighting = 3,
    Reflections = 4,
    Glass = 5,
    EarlyOverlay = 6,
    Resolve = 7,
    Overlay = 8,
    Copy = 9,
    Froxel = 10,
    WeatherStart = 11,
    WeatherSky = 12,
    WeatherShelter = 13,
    WeatherShadow = 14,
}

impl FrameStamp {
    /// Keep diagnostic checkpoint IDs stable. Only the timestamp pool splits setup and lighting.
    pub(super) const fn query_index(self) -> u32 {
        match self {
            Self::Start => 0,
            Self::WeatherStart | Self::WeatherSky | Self::WeatherShelter | Self::WeatherShadow =>
                self as u32 - Self::WeatherStart as u32 + 1,
            Self::Setup | Self::Gbuffer => self as u32 + 4,
            Self::Froxel => Self::Gbuffer as u32 + 5,
            Self::Lighting | Self::Reflections | Self::Glass | Self::EarlyOverlay
            | Self::Resolve | Self::Overlay | Self::Copy => self as u32 + 5,
        }
    }
}

/// `GPU_MS` buckets. `nonlight` is every pass except the lighting span.
pub(super) struct PassTimes {
    pub(super) setup: f64,
    // Subintervals of setup, excluding the shared scene upload.
    pub(super) weather_sky: f64,
    pub(super) weather_shelter: f64,
    pub(super) weather_shadow: f64,
    pub(super) gbuffer: f64,
    pub(super) aa: f64,
    pub(super) reflections: f64,
    pub(super) glass: f64,
    pub(super) overlay: f64,
    pub(super) copy: f64,
    pub(super) nonlight: f64,
    /// From the G-buffer through froxel processing or header release, included in lighting.
    pub(super) froxel: f64,
    pub(super) lighting: f64,
    /// Includes sky and sun transmission from setup, plus reflections and glass.
    pub(super) lighting_total: f64,
    pub(super) frame: f64,
}

pub(super) const fn present_name(mode: i32) -> &'static str {
    match mode {
        0 => "immediate",
        1 => "mailbox",
        _ => "fifo",
    }
}

/// Split one frame's stamp intervals into the `GPU_MS` line.
pub(super) fn pass_times(span: &[f64; FRAME_SPANS]) -> PassTimes {
    let [upload, weather_sky, weather_shelter, weather_shadow, rest, gbuffer, froxel,
        remaining_light, reflections, glass, early, aa, late, copy] = *span;
    let setup = upload + weather_sky + weather_shelter + weather_shadow + rest;
    let lighting = froxel + remaining_light;
    let overlay = early + late;
    let nonlight = setup + gbuffer + reflections + glass + aa + overlay + copy;
    PassTimes {
        setup,
        weather_sky,
        weather_shelter,
        weather_shadow,
        gbuffer,
        reflections,
        glass,
        aa,
        overlay,
        copy,
        nonlight,
        froxel,
        lighting,
        lighting_total: weather_sky + weather_shadow + lighting + reflections + glass,
        frame: nonlight + lighting,
    }
}

#[derive(Default, Copy, Clone)]
pub(super) struct FieldTimes {
    pub(super) elapsed: f64,
    pub(super) overlap: f64,
    pub(super) tail: f64,
}

impl FieldTimes {
    pub(super) fn measure(field: [u64; 3], geometry: (u64, u64), period: f64) -> Self {
        let [start, _, end] = field;
        let (elapsed, overlap) = overlap_ms(&[(start, end)], &[geometry], period);
        let tail = ticks_to_f64(end.saturating_sub(start.max(geometry.1))) * period / 1.0e6;
        Self { elapsed, overlap, tail }
    }

    pub(super) fn charge(&self, passes: &mut PassTimes) {
        // The graphics interval from Gbuffer to Froxel already includes
        // the wait for any field work that outlasted geometry.
        passes.lighting_total += self.elapsed - self.tail;
    }

    pub(super) fn add(&mut self, field: Self) {
        self.elapsed += field.elapsed;
        self.overlap += field.overlap;
        self.tail += field.tail;
    }
}

pub(super) struct GpuTimes {
    pub(super) field: FieldTimes,
    pub(super) pool: Handle,
    pub(super) every: u32,
    pub(super) print: bool,
    pub(super) record: bool,
    pub(super) samples: VecDeque<GiSample>,
    pub(super) recorded: u64,
    pub(super) pending_world_rays: u32,
    pub(super) pending_world_relit: u32,
    pub(super) written: [bool; 2],
    pub(super) frames: u32,
    pub(super) frame: [f64; FRAME_SPANS],
    pub(super) since: Option<std::time::Instant>,
    pub(super) placed: bool,
    pub(super) lighting_pool: Handle,
    pub(super) lighting_ids: [Vec<usize>; 2],
    pub(super) lighting_geom: [Vec<(u32, u32)>; 2],
    pub(super) lighting_disp: Vec<(usize, f64)>,
    pub(super) lighting_shape: Vec<(u32, u32)>,
    pub(super) lighting_frames: u32,
    pub(super) lighting: [f64; 9],
    pub(super) lighting_bucket: [f64; 12],
    pub(super) restir: [f64; 5],
    pub(super) restir_frames: u32,
    pub(super) prefill_frames: u32,
    pub(super) world_runs: u32,
    pub(super) world_ms: f64,
    pub(super) world_pass: [f64; 4],
    pub(super) frame_spans: Vec<(u64, u64)>,
    pub(super) light_spans: Vec<(u64, u64)>,
    pub(super) cascade: [f64; 5],
    pub(super) cascade_frames: u32,
}

/// Drop the printed sums. The other flight slot's pass list is still unread.
pub(super) fn roll_printed_times(times: &mut GpuTimes) {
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

fn ticks_to_f64(ticks: u64) -> f64 {
    let hi = u32::try_from(ticks >> 32).unwrap_or(0);
    let lo = u32::try_from(ticks & 0xFFFF_FFFF).unwrap_or(0);
    f64::from(hi) * 4_294_967_296.0 + f64::from(lo)
}

/// Milliseconds of `spans` that fall inside any of `within` (ticks, `period` ns each).
pub(super) fn overlap_ms(spans: &[(u64, u64)], within: &[(u64, u64)], period: f64) -> (f64, f64) {
    let mut total = 0.0;
    let mut inside = 0.0;
    for &(a, b) in spans {
        if b <= a {
            continue;
        }
        total += ticks_to_f64(b - a);
        for &(c, d) in within {
            let lo = a.max(c);
            let hi = b.min(d);
            if hi > lo {
                inside += ticks_to_f64(hi - lo);
            }
        }
    }
    (total * period / 1.0e6, inside * period / 1.0e6)
}

impl Default for GpuTimes {
    fn default() -> Self {
        Self {
            field: FieldTimes::default(),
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

impl super::Gpu {
    /// A frame timestamp for `GENOS_GPU_TIMES`, at the end of everything recorded so far.
    pub(super) fn frame_stamp(&self, slot: usize, stamp: FrameStamp) {
        if (stamp as u32) <= FrameStamp::Copy as u32 {
            self.diagnostics.frame(self.cmd, stamp);
        }
        let Some(times) = self.gpu_times.as_ref() else {
            return;
        };
        let Ok(slot) = u32::try_from(slot) else { return };
        let first = slot * FRAME_STAMPS;
        unsafe {
            if stamp == FrameStamp::Start {
                (self.fns.cmd_reset_query)(self.cmd, times.pool, first, FRAME_STAMPS);
                (self.fns.cmd_write_timestamp)(self.cmd, 0x1, times.pool, first);
            } else {
                (self.fns.cmd_write_timestamp)(self.cmd, 0x2000, times.pool, first + stamp.query_index());
            }
        }
    }

    /// Bloom and display timestamps from the previous frame. Zero when the device
    /// has no timestamp queries or the pair was not written.
    pub(super) fn collect_hdr_time(&mut self, slot: usize) {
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
                raw.as_mut_ptr() as *mut std::ffi::c_void,
                8,
                0x1,
            )
        };
        self.lighting.hdr_ms = if got == 0 {
            super::tick_delta(raw[0], raw[1], self.timestamp_bits) as f64
                * f64::from(self.timestamp_period)
                / 1.0e6
        } else {
            0.0
        };
    }
}

#[cfg(test)]
mod pass_time_tests {
    use super::{FrameStamp, pass_times};

    #[test]
    fn froxel_splits_the_interval_between_gbuffer_and_lighting() {
        use FrameStamp::*;
        let stamps = [Start, WeatherStart, WeatherSky, WeatherShelter, WeatherShadow, Setup, Gbuffer, Froxel, Lighting, Reflections, Glass, EarlyOverlay, Resolve, Overlay, Copy];
        assert!(stamps.iter().map(|s| s.query_index()).eq(0..super::FRAME_STAMPS));
    }

    #[test]
    fn nonlight_leaves_out_the_lighting_span() {
        let span = [0.01, 0.09, 0.02, 0.05, 0.03, 1.50, 0.75, 7.25, 2.00, 0.40, 0.05, 0.30, 0.10, 0.15];
        let times = pass_times(&span);
        assert!((times.froxel - 0.75).abs() < 1e-9);
        assert!((times.lighting - 8.0).abs() < 1e-9);
        assert!((times.lighting_total - 10.54).abs() < 1e-9);
        assert!((times.reflections - 2.0).abs() < 1e-9);
        assert!((times.glass - 0.40).abs() < 1e-9);
        assert!((times.overlay - 0.15).abs() < 1e-9);
        assert!((times.gbuffer - 1.50).abs() < 1e-9);
        assert!((times.aa - 0.30).abs() < 1e-9);
        assert!((times.copy - 0.15).abs() < 1e-9);
        assert_eq!(times.weather_sky, 0.09);
        assert_eq!(times.weather_shelter, 0.02);
        assert_eq!(times.weather_shadow, 0.05);
        assert!((times.setup - 0.20).abs() < 1e-9);
        let nonlight = 0.20 + 1.50 + 2.00 + 0.40 + 0.30 + 0.15 + 0.15;
        assert!((times.nonlight - nonlight).abs() < 1e-9);
        assert!((times.frame - (nonlight + 8.0)).abs() < 1e-9);
    }

    #[test]
    fn async_field_charges_light_once_without_extending_the_frame() {
        let mut span = [0.; super::FRAME_SPANS];
        span[5] = 4.;
        span[6] = 2.;
        span[7] = 3.;
        let mut passes = pass_times(&span);
        let field = super::FieldTimes::measure([2000, 4500, 6000], (1000, 5000), 1000.);
        field.charge(&mut passes);
        assert_eq!(field.elapsed, 4.);
        assert_eq!(field.overlap, 3.);
        assert_eq!(field.tail, 1.);
        assert_eq!(passes.lighting_total, 8.);
        assert_eq!(passes.frame, 9.);
    }

    #[test]
    fn a_print_keeps_the_unread_slot_pass_list() {
        let mut times = super::GpuTimes {
            every: 1,
            ..super::GpuTimes::default()
        };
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
        assert_eq!(gpu_times_every(&[], None).ok(), Some(None));
        assert_eq!(gpu_times_every(&[], Some("30")).ok(), Some(Some(30)));
        assert_eq!(gpu_times_every(&[], Some("nope")).ok(), Some(Some(120)));
        assert_eq!(gpu_times_every(&["--gpu-times", "10"], Some("30")).ok(), Some(Some(10)));
        assert_eq!(gpu_times_every(&["--gpu-times=4"], Some("30")).ok(), Some(Some(4)));
        assert_eq!(gpu_times_every(&["--scale", "big"], Some("8")).ok(), Some(Some(8)));
        assert_eq!(gpu_times_every(&["--gpu-times", "0"], None).ok(), Some(Some(1)));
        assert_eq!(gpu_times_flag_needs_value("--gpu-times"), Some(true));
        assert_eq!(gpu_times_flag_needs_value("--gpu-times=3"), Some(false));
        assert!(gpu_times_flag_needs_value("--preset").is_none());
        assert_eq!(
            check_gpu_times_arg("--gpu-times", None).err().as_deref(),
            Some("--gpu-times needs a value")
        );
        assert_eq!(
            check_gpu_times_arg("--gpu-times", Some("nope")).err().as_deref(),
            Some("--gpu-times nope is not a number")
        );
        assert_eq!(
            check_gpu_times_arg("--gpu-times=", None).err().as_deref(),
            Some("--gpu-times needs a value")
        );
        assert!(check_gpu_times_arg("--gpu-times", Some("30")).is_ok());
    }
}

#[cfg(test)]
mod gi_metrics_launch {
    use super::{check_gi_metrics_arg, gi_metrics_enabled, gi_metrics_flag_needs_value};

    #[test]
    fn the_argument_wins_and_the_env_is_the_mirror() {
        assert_eq!(gi_metrics_enabled(&[], None).ok(), Some(false));
        assert_eq!(gi_metrics_enabled(&[], Some("1")).ok(), Some(true));
        assert_eq!(gi_metrics_enabled(&[], Some("on")).ok(), Some(true));
        assert_eq!(gi_metrics_enabled(&[], Some("0")).ok(), Some(false));
        assert_eq!(gi_metrics_enabled(&[], Some("off")).ok(), Some(false));
        assert_eq!(gi_metrics_enabled(&[], Some("false")).ok(), Some(false));
        assert_eq!(gi_metrics_enabled(&["--gi-metrics"], Some("0")).ok(), Some(true));
        assert_eq!(gi_metrics_enabled(&["--gi-metrics=off"], Some("1")).ok(), Some(false));
        assert_eq!(gi_metrics_enabled(&["--gi-metrics=on"], Some("0")).ok(), Some(true));
        assert_eq!(
            gi_metrics_enabled(&["--preset", "high", "--gi-metrics"], None).ok(),
            Some(true)
        );
        assert_eq!(
            gi_metrics_enabled(&["--preset", "high"], Some("no")).ok(),
            Some(false)
        );
        assert_eq!(gi_metrics_flag_needs_value("--gi-metrics"), Some(false));
        assert_eq!(gi_metrics_flag_needs_value("--gi-metrics=on"), Some(false));
        assert!(gi_metrics_flag_needs_value("--preset").is_none());
        assert_eq!(
            check_gi_metrics_arg("--gi-metrics=maybe", None).err().as_deref(),
            Some("--gi-metrics maybe is not on or off")
        );
        assert_eq!(
            check_gi_metrics_arg("--gi-metrics=", None).err().as_deref(),
            Some("--gi-metrics needs on or off")
        );
        assert!(check_gi_metrics_arg("--gi-metrics", None).is_ok());
        assert!(check_gi_metrics_arg("--gi-metrics=off", None).is_ok());
    }
}
