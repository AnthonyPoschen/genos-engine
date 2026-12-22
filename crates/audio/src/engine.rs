//! The `genos-audio` thread. It mixes one quantum and writes the device.
//!
//! The callback does not allocate and does not lock. Commands arrive on
//! [`CommandRing`]. The listener is a latest-wins slot.

use std::sync::atomic::{fence, AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{Builder, JoinHandle};

use genos_load::{CookedAudio, Pcm};
use genos_math::Vec3;

use crate::bus::{Bus, BusGain, BusGains};
use crate::disk::{spawn_reader, SampleRing};
use crate::dsp::{Rack, Reading, Return, Track};
use crate::mix::{quantize_into, render_pitched, Barrier, Listener, Source};
use crate::modulation::{Modulation, PitchHistory};
use crate::path::DevicePath;
use crate::ring::{Command, CommandRing};

pub(crate) const VOICES: usize = 32;

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    clip: u16,
    bus: Bus,
    positional: bool,
    looping: bool,
    gain: f32,
    position: Vec3,
    velocity: Vec3,
    transmission: Option<f32>,
    cursor: f64,
    modulation: Modulation,
    propagation: Option<crate::Propagation>,
    fade: u16,
    last: f32,
}

impl Voice {
    const fn silent() -> Self {
        Self {
            active: false,
            clip: 0,
            bus: Bus::Music,
            positional: false,
            looping: false,
            gain: 1.0,
            position: Vec3::new(0.0, 0.0, 0.0),
            velocity: Vec3::new(0.0, 0.0, 0.0),
            transmission: None,
            cursor: 0.0,
            modulation: Modulation::new(),
            propagation: None,
            fade: 64,
            last: 0.0,
        }
    }
}

const INITIAL_LISTENER: Listener = Listener {
    position: Vec3::ZERO,
    facing: Vec3::new(0.0, 0.0, -1.0),
    velocity: Vec3::ZERO,
};

struct ListenerSlot {
    seq: AtomicU64,
    bits: [AtomicU32; 9],
}

impl ListenerSlot {
    fn new() -> Self {
        let slot = Self {
            seq: AtomicU64::new(0),
            bits: std::array::from_fn(|_| AtomicU32::new(0)),
        };
        slot.store(&INITIAL_LISTENER);
        slot
    }

    fn store(&self, listener: &Listener) {
        let seq = self.seq.load(Ordering::Relaxed);
        self.seq.store(seq.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        store_vec(&self.bits, 0, listener.position);
        store_vec(&self.bits, 3, listener.facing);
        store_vec(&self.bits, 6, listener.velocity);
        fence(Ordering::Release);
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }

    fn try_load(&self) -> Option<Listener> {
        let start = self.seq.load(Ordering::Acquire);
        if start & 1 != 0 {
            return None;
        }
        let pose = Listener {
            position: load_vec(&self.bits, 0),
            facing: load_vec(&self.bits, 3),
            velocity: load_vec(&self.bits, 6),
        };
        fence(Ordering::Acquire);
        (self.seq.load(Ordering::Relaxed) == start).then_some(pose)
    }
}

fn store_vec(bits: &[AtomicU32; 9], at: usize, value: Vec3) {
    bits[at].store(value.x.to_bits(), Ordering::Relaxed);
    bits[at + 1].store(value.y.to_bits(), Ordering::Relaxed);
    bits[at + 2].store(value.z.to_bits(), Ordering::Relaxed);
}

fn load_vec(bits: &[AtomicU32; 9], at: usize) -> Vec3 {
    Vec3::new(
        f32::from_bits(bits[at].load(Ordering::Relaxed)),
        f32::from_bits(bits[at + 1].load(Ordering::Relaxed)),
        f32::from_bits(bits[at + 2].load(Ordering::Relaxed)),
    )
}

pub(crate) struct Counters {
    pub(crate) frame: AtomicU64,
    pub(crate) late: AtomicU64,
    pub(crate) max_us: AtomicU64,
    pub(crate) starts: [AtomicU64; VOICES],
    pub(crate) meters: [Reading; 17],
    period_frames: AtomicU32,
    xrun: AtomicU64,
    periods: AtomicU64,
    rate_rejected: AtomicU64,
    voice_drop: AtomicU64,
    underrun: AtomicU64,
    listener_reuse: AtomicU64,
    history_misses: AtomicU64,
    muffle: AtomicU32,
    peak_limit: AtomicU32,
    world_gain: AtomicU32,
    music_gain: AtomicU32,
    ui_gain: AtomicU32,
}

/// Probes the device thread publishes.
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioStats {
    pub device_period_frames: u32,
    pub device_xrun: u64,
    pub audio_command_drop: u64,
    pub periods_written: u64,
    pub device_rate_rejected: u64,
    pub audio_voice_drop: u64,
    pub audio_underrun: u64,
    /// Quanta that kept the previous pose while the frame thread published a new one.
    pub audio_listener_reuse: u64,
    /// Voice buffers with a delay longer than the available pitch automation history.
    pub audio_pitch_history_misses: u64,
    pub disk_queued: u64,
    /// World bus amplitude. The probe for `SetBusGain` on World.
    pub world_gain: f32,
    /// Requested high-frequency attenuation on the output mix.
    pub muffle: f32,
    /// Requested stereo sample ceiling as a fraction of full scale. Zero bypasses it.
    pub peak_limit: f32,
    /// Music bus amplitude. Zero silences non-positional music.
    pub music_gain: f32,
    /// UI bus amplitude. UI is summed after the world tail.
    pub ui_gain: f32,
}

/// A running mix thread and its command ring.
pub struct Stream {
    pub(crate) commands: Arc<CommandRing>,
    listener: Arc<ListenerSlot>,
    pub(crate) counters: Arc<Counters>,
    pub(crate) impulses: usize,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    io: Option<JoinHandle<()>>,
    disk: Option<Arc<SampleRing>>,
}

impl Stream {
    /// Set the transient low-pass intensity on this stream. Zero bypasses it.
    pub fn set_muffle(&self, amount: f32) {
        let level = if amount.is_finite() {
            amount.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.counters
            .muffle
            .store(level.to_bits(), Ordering::Relaxed);
    }

    /// Limit stereo peaks before quantization. The ceiling is a fraction of full
    /// scale in (0, 1]. Zero (the default) and invalid values bypass limiting.
    pub fn set_peak_limit(&self, ceiling: f32) {
        let level = if ceiling > 0.0 && ceiling <= 1.0 {
            ceiling
        } else {
            0.0
        };
        self.counters
            .peak_limit
            .store(level.to_bits(), Ordering::Relaxed);
    }

    /// Latest listener. This is not a ring entry.
    pub fn set_listener(&self, listener: Listener) {
        self.listener.store(&listener);
    }

    /// Enqueue one command. A full ring drops it and counts `audio_command_drop`.
    #[must_use]
    pub fn push(&self, command: Command) -> bool {
        self.commands.push(&command)
    }

    /// Publish all commands together. If the ring lacks space, publish none
    /// and count every dropped command in `audio_command_drop`.
    #[must_use]
    pub fn push_batch(&self, commands: &[Command]) -> bool {
        self.commands.push_batch(commands)
    }

    #[must_use]
    pub fn stats(&self) -> AudioStats {
        AudioStats {
            device_period_frames: self.counters.period_frames.load(Ordering::Relaxed),
            device_xrun: self.counters.xrun.load(Ordering::Relaxed),
            audio_command_drop: self.commands.dropped(),
            periods_written: self.counters.periods.load(Ordering::Relaxed),
            device_rate_rejected: self.counters.rate_rejected.load(Ordering::Relaxed),
            audio_voice_drop: self.counters.voice_drop.load(Ordering::Relaxed),
            audio_underrun: self.counters.underrun.load(Ordering::Relaxed),
            audio_listener_reuse: self.counters.listener_reuse.load(Ordering::Relaxed),
            audio_pitch_history_misses: self.counters.history_misses.load(Ordering::Relaxed),
            disk_queued: self
                .disk
                .as_ref()
                .map_or(0, |ring| u64::try_from(ring.filled()).unwrap_or(0)),
            muffle: gain_of(&self.counters.muffle),
            peak_limit: gain_of(&self.counters.peak_limit),
            world_gain: gain_of(&self.counters.world_gain),
            music_gain: gain_of(&self.counters.music_gain),
            ui_gain: gain_of(&self.counters.ui_gain),
        }
    }

    /// Ask the thread to finish the current quantum and join it.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        if let Some(thread) = self.io.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct Library {
    returns: Vec<Return>,
    live: Option<Arc<crate::game::Live>>,
    resident: Vec<Pcm>,
    disk: Option<Arc<SampleRing>>,
    disk_rate: u32,
    disk_channels: u16,
}

fn clip_count(library: &Library) -> usize {
    library.resident.len() + usize::from(library.disk.is_some())
}

/// Start `genos-audio` on `device`.
///
/// `clips` and `barriers` are fixed for the life of the stream. The thread
/// calls `device.open` once and keeps that device until [`Stream::stop`].
///
/// # Errors
///
/// Returns the device's open error, or a thread-start error when the
/// operating system refuses the thread.
pub fn start_with<D: DevicePath + 'static>(
    device: D,
    clips: Vec<Pcm>,
    barriers: &[Barrier],
) -> Result<Stream, String> {
    start_resident(device, clips, barriers, None)
}

/// Starts with up to eight normalized stereo impulse responses at 48 kHz.
/// Trim the direct path and budget 256 frames of return latency.
///
/// # Errors
/// Rejects invalid responses or a failed device or thread start.
pub fn start_with_impulses<D: DevicePath + 'static>(
    device: D,
    clips: Vec<Pcm>,
    barriers: &[Barrier],
    impulses: &[Vec<[f32; 2]>],
) -> Result<Stream, String> {
    start_inner(
        device,
        Library {
            returns: Return::prepare(impulses)?,
            live: None,
            resident: clips,
            disk: None,
            disk_rate: 48000,
            disk_channels: 1,
        },
        None,
        barriers,
    )
}
pub(crate) fn start_resident<D: DevicePath + 'static>(
    device: D,
    clips: Vec<Pcm>,
    barriers: &[Barrier],
    live: Option<Arc<crate::game::Live>>,
) -> Result<Stream, String> {
    start_inner(
        device,
        Library {
            returns: Vec::new(),
            live,
            resident: clips,
            disk: None,
            disk_rate: 48_000,
            disk_channels: 1,
        },
        None,
        barriers,
    )
}

/// Start `genos-audio` and `genos-audio-io` for one cooked clip.
///
/// `fill` false leaves the ring empty so the voice underruns. The clip is
/// index 0. A clip longer than 2 seconds and 256 KiB is the disk-fed case.
///
/// # Errors
///
/// Returns the device's open error, or a thread-start error when the
/// operating system refuses a thread.
pub fn start_disk<D: DevicePath + 'static>(
    device: D,
    cooked: CookedAudio,
    barriers: &[Barrier],
    fill: bool,
) -> Result<Stream, String> {
    let ring = Arc::new(SampleRing::new(cooked.rate(), cooked.channels()));
    start_inner(
        device,
        Library {
            returns: Vec::new(),
            live: None,
            resident: Vec::new(),
            disk: Some(Arc::clone(&ring)),
            disk_rate: cooked.rate(),
            disk_channels: cooked.channels(),
        },
        Some((cooked, ring, fill)),
        barriers,
    )
}

fn start_inner<D: DevicePath + 'static>(
    mut device: D,
    mut library: Library,
    feed: Option<(CookedAudio, Arc<SampleRing>, bool)>,
    barriers: &[Barrier],
) -> Result<Stream, String> {
    let commands = Arc::new(CommandRing::new());
    let listener = Arc::new(ListenerSlot::new());
    let impulses = library.returns.len();
    let counters = Arc::new(Counters {
        frame: AtomicU64::new(0),
        late: AtomicU64::new(0),
        max_us: AtomicU64::new(0),
        starts: std::array::from_fn(|_| AtomicU64::new(0)),
        meters: std::array::from_fn(|_| Reading::default()),
        period_frames: AtomicU32::new(0),
        xrun: AtomicU64::new(0),
        periods: AtomicU64::new(0),
        rate_rejected: AtomicU64::new(0),
        voice_drop: AtomicU64::new(0),
        underrun: AtomicU64::new(0),
        listener_reuse: AtomicU64::new(0),
        history_misses: AtomicU64::new(0),
        muffle: AtomicU32::new(0),
        peak_limit: AtomicU32::new(0),
        world_gain: AtomicU32::new(1.0f32.to_bits()),
        music_gain: AtomicU32::new(1.0f32.to_bits()),
        ui_gain: AtomicU32::new(1.0f32.to_bits()),
    });
    let stop = Arc::new(AtomicBool::new(false));
    let disk = library.disk.clone();
    let io = if let Some((cooked, ring, fill)) = feed {
        Some(spawn_reader(cooked, ring, Arc::clone(&stop), fill)?)
    } else {
        None
    };
    let (tx, rx) = mpsc::sync_channel(1);
    let commands_thread = Arc::clone(&commands);
    let listener_thread = Arc::clone(&listener);
    let counters_thread = Arc::clone(&counters);
    let stop_thread = Arc::clone(&stop);
    let barriers = barriers.to_vec();
    let spawned = Builder::new()
        .name(String::from("genos-audio"))
        .spawn(move || {
            run_device(
                &mut device,
                &mut library,
                &barriers,
                &ThreadIn {
                    commands: &commands_thread,
                    listener: &listener_thread,
                    counters: &counters_thread,
                    stop: &stop_thread,
                    opened: &tx,
                },
            );
        });
    let handle = match spawned {
        Ok(handle) => handle,
        Err(err) => {
            stop.store(true, Ordering::Release);
            if let Some(thread) = io {
                let _ = thread.join();
            }
            return Err(err.to_string());
        }
    };
    match rx.recv() {
        Ok(Ok(())) => Ok(Stream {
            impulses,
            commands,
            listener,
            counters,
            stop,
            thread: Some(handle),
            io,
            disk,
        }),
        Ok(Err(err)) => {
            stop.store(true, Ordering::Release);
            let _ = handle.join();
            if let Some(thread) = io {
                let _ = thread.join();
            }
            Err(err)
        }
        Err(err) => {
            stop.store(true, Ordering::Release);
            let _ = handle.join();
            if let Some(thread) = io {
                let _ = thread.join();
            }
            Err(err.to_string())
        }
    }
}

#[derive(Clone, Copy)]
struct ThreadIn<'a> {
    commands: &'a CommandRing,
    listener: &'a ListenerSlot,
    counters: &'a Counters,
    stop: &'a AtomicBool,
    opened: &'a mpsc::SyncSender<Result<(), String>>,
}

fn run_device<D: DevicePath>(
    device: &mut D,
    clips: &mut Library,
    barriers: &[Barrier],
    thread: &ThreadIn<'_>,
) {
    let ThreadIn {
        commands,
        listener,
        counters,
        stop,
        opened,
    } = thread;
    let format = match device.open() {
        Ok(format) => format,
        Err(err) => {
            let _ = opened.send(Err(err));
            return;
        }
    };
    counters
        .period_frames
        .store(format.period_frames, Ordering::Relaxed);
    if format.rate != 48_000 {
        counters.rate_rejected.store(1, Ordering::Relaxed);
    }
    if opened.send(Ok(())).is_err() {
        device.close();
        return;
    }
    let frames = usize::try_from(format.period_frames).unwrap_or(0);
    let mut acc = vec![0.0f32; frames.saturating_mul(2)];
    let mut pcm = vec![0i16; frames.saturating_mul(2)];
    let mut window = Pcm {
        sample_rate: clips.disk_rate,
        channels: clips.disk_channels.max(1),
        samples: vec![0; frames.saturating_mul(2)],
    };
    let mut pool = Pool::new(frames, std::mem::take(&mut clips.returns));
    let mut ear = INITIAL_LISTENER;
    let mut previous = [0.0; 2];
    let release_step = genos_math::f32_from_f64(1.0 / (0.080 * f64::from(format.rate)));
    let mut limiter_gain = 1.0_f32;
    while !stop.load(Ordering::Acquire) {
        if !device.ready() {
            std::hint::spin_loop();
            continue;
        }
        let started = std::time::Instant::now();
        counters.frame.store(
            pool.now.saturating_add(u64::from(format.period_frames)),
            Ordering::Relaxed,
        );
        for _ in 0..commands.ready() {
            let Some(command) = commands.pop() else { break };
            pool.command(&command, clips, counters);
        }
        if let Some(next) = listener.try_load() {
            ear = next;
        } else {
            counters.listener_reuse.fetch_add(1, Ordering::Relaxed);
        }
        let active = pool.render(
            clips,
            counters,
            &ear,
            barriers,
            format.rate,
            (&mut acc, &mut window),
        );
        let amount = gain_of(&counters.muffle);
        muffle(&mut acc, &mut previous, amount);
        let mut audition_previous = pool.rack.monitor_previous;
        muffle(pool.rack.audition(), &mut audition_previous, amount);
        pool.rack.monitor_previous = audition_previous;
        let ceiling = gain_of(&counters.peak_limit) * f32::from(i16::MAX);
        if ceiling > 0.0 {
            limiter_gain = limit_peaks(
                &mut acc,
                pool.rack.audition(),
                ceiling,
                limiter_gain,
                release_step,
            );
        } else {
            limiter_gain = 1.0;
        }
        pool.rack
            .finish(&mut acc, &counters.meters[16], active, limiter_gain);
        quantize_into(&acc, &mut pcm);
        pool.now = pool.now.saturating_add(u64::from(format.period_frames));
        counters.max_us.fetch_max(
            u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
        if device.write(&pcm).is_err() {
            counters.xrun.fetch_add(1, Ordering::Relaxed);
        }
        counters.periods.fetch_add(1, Ordering::Relaxed);
    }
    device.close();
}

struct Pool {
    voices: Vec<Voice>,
    rack: Rack,
    tracks: Vec<Track>,
    fading: Vec<(Voice, Track, f32, f32)>,
    scratch: Vec<f32>,
    routed: bool,
    now: u64,
    histories: Vec<PitchHistory>,
    bus_gains: BusGains,
}

impl Pool {
    fn new(frames: usize, returns: Vec<Return>) -> Self {
        Self {
            voices: vec![Voice::silent(); VOICES],
            rack: Rack::new(frames, returns),
            tracks: vec![Track::default(); VOICES],
            fading: vec![(Voice::silent(), Track::default(), 0., 0.); VOICES],
            scratch: vec![0.; frames * 2],
            routed: false,
            now: 0,
            histories: vec![PitchHistory::new(); VOICES],
            bus_gains: BusGains::UNITY,
        }
    }
    fn fade(&mut self, voice: u8, clips: &Library) {
        let i = usize::from(voice);
        if i < VOICES
            && self.rack.release > 0.
            && self.tracks[i].began
            && self.voices[i].active
            && clips.live.is_none()
            && usize::from(self.voices[i].clip) < clips.resident.len()
        {
            self.fading[i] = (
                self.voices[i],
                self.tracks[i],
                self.rack.release,
                self.rack.release,
            );
        }
    }
    fn command(&mut self, command: &Command, clips: &Library, counters: &Counters) {
        match *command {
            Command::Configure(update) => {
                self.routed = true;
                self.rack.update(update);
            }
            Command::Monitor(mode) => {
                self.routed = true;
                self.rack.monitor(mode);
            }
            Command::Spatial {
                voice,
                start_frame,
                headphones,
                transmission_hz,
            } => {
                self.routed = true;
                if let Some(t) = self.tracks.get_mut(usize::from(voice)) {
                    if !t.began {
                        t.start = start_frame;
                        if start_frame != 0 && start_frame < self.now {
                            counters.late.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    t.headphones = headphones;
                    t.transmission_hz = transmission_hz.clamp(0., 24000.);
                }
            }
            Command::Route {
                voice,
                group,
                event,
                layer,
                effects,
                pitch,
            } => {
                self.routed = true;
                if let Some(t) = self
                    .tracks
                    .get_mut(usize::from(voice))
                    .filter(|_| group < 16 && effects.valid() && (0.25..=4.).contains(&pitch))
                {
                    t.group = group;
                    t.event = event;
                    t.layer = layer;
                    t.effects = effects;
                    t.pitch = pitch;
                } else {
                    counters.voice_drop.fetch_add(1, Ordering::Relaxed);
                }
            }
            Command::Reverb {
                voice,
                impulse,
                gain,
            } => {
                self.routed = true;
                if let Some(send) = self
                    .tracks
                    .get_mut(usize::from(voice))
                    .and_then(|t| t.sends.get_mut(usize::from(impulse)))
                    .filter(|_| (0.0..=8.).contains(&gain))
                {
                    *send = gain;
                }
            }
            Command::Play { voice, clip, .. } | Command::PlayPropagated { voice, clip, .. }
                if usize::from(voice) < VOICES && usize::from(clip) < clip_count(clips) =>
            {
                self.fade(voice, clips);
                let i = usize::from(voice);
                self.tracks[i] = Track::default();
            }
            Command::Stop { voice } => self.fade(voice, clips),
            Command::Play { .. }
            | Command::PlayPropagated { .. }
            | Command::SetBusGain { .. }
            | Command::SetPose { .. }
            | Command::SetTransmission { .. }
            | Command::SetPaths { .. } => {}
        }
        apply(
            command,
            &mut self.voices,
            clips,
            counters,
            &mut self.bus_gains,
        );
    }
    fn render(
        &mut self,
        clips: &Library,
        counters: &Counters,
        ear: &Listener,
        barriers: &[Barrier],
        rate: u32,
        (acc, window): (&mut [f32], &mut Pcm),
    ) -> u32 {
        let Self {
            voices,
            tracks,
            rack,
            scratch,
            fading,
            histories,
            ..
        } = self;
        let (routed, now, bus_gains) = (self.routed, self.now, self.bus_gains);
        let frames = acc.len() / 2;
        acc.fill(0.0);
        let mut levels = clips.live.as_ref().map(|live| live.levels());
        let mut active = 0;
        let dry = routed && rack.dry();
        if routed {
            rack.reset();
        }
        for (index, voice) in voices.iter_mut().enumerate() {
            let (old, old_track, left, total) = &mut fading[index];
            for (v, t, tail) in [(old, old_track, true), (voice, &mut tracks[index], false)] {
                if !v.active {
                    continue;
                }
                let skip = usize::try_from(t.start.saturating_sub(now)).unwrap_or(usize::MAX);
                if skip >= frames {
                    continue;
                }
                if !t.began {
                    t.began = true;
                    counters.starts[index].store(t.start.max(now), Ordering::Relaxed);
                }
                let buffer = if routed {
                    scratch.fill(0.);
                    &mut *scratch
                } else {
                    &mut *acc
                };
                let output = &mut buffer[2 * skip..];
                let draining = t.drain > 0;
                if !draining {
                    render_voice(
                        index,
                        v,
                        clips,
                        &mut MixIn {
                            history: &mut histories[index],
                            levels: levels.as_mut(),
                            listener: ear,
                            barriers,
                            rate,
                            pitch: if t.pitch == 0. { 1. } else { t.pitch },
                            acc: output,
                            window,
                            counters,
                        },
                        bus_gains,
                    );
                }
                active += 1;
                if routed {
                    t.ear.process(
                        output,
                        ear,
                        v.position,
                        rate,
                        t.headphones,
                        t.transmission_hz,
                    );
                    if draining {
                        t.drain = t.drain.saturating_sub(output.len() / 2);
                        v.active = t.drain > 0;
                    } else if !v.active && (t.headphones || t.transmission_hz > 0.) {
                        t.drain = 64;
                        v.active = true;
                    }
                    if tail {
                        for frame in output.as_chunks_mut::<2>().0 {
                            for x in frame {
                                *x *= *left / *total;
                            }
                            *left = (*left - 1.).max(0.);
                        }
                        if *left == 0. {
                            v.active = false;
                        }
                    }
                    rack.add(t, v.clip, buffer);
                    if dry {
                        for (dst, x) in acc.iter_mut().zip(scratch.iter()) {
                            *dst += *x;
                        }
                    }
                }
            }
        }
        if routed {
            active = rack.mix(acc, &counters.meters, dry);
        }

        active
    }
}
fn muffle(data: &mut [f32], previous: &mut [f32; 2], amount: f32) {
    if amount > 0.0 {
        let pole = amount * 0.96;
        for pair in data.as_chunks_mut::<2>().0 {
            for (sample, last) in pair.iter_mut().zip(&mut *previous) {
                *last = *sample + pole * (*last - *sample);
                *sample = *last;
            }
        }
    } else if let Some(last) = data.as_chunks::<2>().0.last() {
        *previous = *last;
    }
}
fn limit_peaks(
    samples: &mut [f32],
    monitor: &mut [f32],
    ceiling: f32,
    mut limiter_gain: f32,
    release_step: f32,
) -> f32 {
    let mut monitor = monitor.as_chunks_mut::<2>().0.iter_mut();
    for [left, right] in samples.as_chunks_mut::<2>().0 {
        let peak = left.abs().max(right.abs());
        limiter_gain = (limiter_gain + release_step).min(1.0);
        if peak * limiter_gain > ceiling {
            limiter_gain = ceiling / peak;
        }
        *left *= limiter_gain;
        *right *= limiter_gain;
        if let Some([l, r]) = monitor.next() {
            *l *= limiter_gain;
            *r *= limiter_gain;
        }
    }
    limiter_gain
}

struct MixIn<'a> {
    pitch: f32,
    history: &'a mut PitchHistory,
    levels: Option<&'a mut crate::game::Levels>,
    listener: &'a Listener,
    barriers: &'a [Barrier],
    rate: u32,
    acc: &'a mut [f32],
    window: &'a mut Pcm,
    counters: &'a Counters,
}

fn render_voice(
    index: usize,
    voice: &mut Voice,
    clips: &Library,
    mix: &mut MixIn<'_>,
    gains: BusGains,
) {
    if !voice.active {
        return;
    }
    if let Some(ring) = clips.disk.as_ref() {
        if usize::from(voice.clip) == clips.resident.len() {
            render_disk(voice, ring, clips, mix, gains);
            return;
        }
    }
    let Some(clip) = clips.resident.get(usize::from(voice.clip)) else {
        voice.active = false;
        return;
    };
    if let (Some(live), Some(levels)) = (&clips.live, &mut mix.levels) {
        let (volume, pitch, stopping) = live.parameters(index, levels);
        voice.modulation.target(volume, pitch, mix.rate);
        let active = if let Some(playback) = &mut voice.propagation {
            let (active, missed) = playback.mix_modulated(
                mix.acc,
                clip,
                voice.looping,
                &mut voice.modulation,
                mix.history,
                mix.rate,
            );
            if missed {
                mix.counters.history_misses.fetch_add(1, Ordering::Relaxed);
            }
            active
        } else {
            let source = Source {
                pcm: clip,
                position: voice.position,
                velocity: voice.velocity,
                looping: voice.looping,
                positional: false,
                bus: voice.bus,
                transmission: None,
            };
            let next = crate::mix::render_modulated(
                mix.acc,
                &source,
                mix.listener,
                mix.rate,
                &mut voice.modulation,
                voice.cursor,
            );
            voice.cursor = next.unwrap_or_default();
            next.is_some()
        };
        voice.active = active && !(stopping && voice.modulation.silent());
        if !voice.active {
            live.finish(index);
        }
        return;
    }
    let gain = output_gain(voice, gains);
    if let Some(playback) = &mut voice.propagation {
        voice.active = playback.mix_into(mix.acc, clip, voice.looping, gain, mix.rate);
        return;
    }
    let source = Source {
        pcm: clip,
        position: voice.position,
        velocity: voice.velocity,
        looping: voice.looping,
        positional: voice.positional,
        bus: voice.bus,
        transmission: voice.transmission,
    };
    voice.cursor = render_pitched(
        mix.acc,
        &source,
        mix.listener,
        mix.barriers,
        mix.rate,
        gain,
        (voice.cursor, f64::from(mix.pitch)),
    );
    if !voice.looping
        && voice.cursor
            >= crate::mix::f64_from_usize(clip.samples.len() / usize::from(clip.channels.max(1)))
    {
        voice.active = false;
    }
}

fn render_disk(
    voice: &mut Voice,
    ring: &SampleRing,
    clips: &Library,
    mix: &mut MixIn<'_>,
    gains: BusGains,
) {
    let channels = usize::from(clips.disk_channels).max(1);
    let frames = mix.acc.len() / 2;
    let need = frames.saturating_mul(channels);
    mix.window.sample_rate = clips.disk_rate;
    mix.window.channels = clips.disk_channels.max(1);
    mix.window.samples.clear();
    let mut got = 0usize;
    while got < need {
        let Some(sample) = ring.pop() else {
            break;
        };
        let mut one = [0i16; 1];
        quantize_into(std::slice::from_ref(&sample), &mut one);
        mix.window.samples.push(one[0]);
        voice.last = sample;
        voice.fade = 64;
        got += 1;
    }
    if got < need {
        mix.counters.underrun.fetch_add(1, Ordering::Relaxed);
        while mix.window.samples.len() < need {
            let level = f32::from(voice.fade) / 64.0;
            let sample = voice.last * level;
            let mut one = [0i16; 1];
            quantize_into(std::slice::from_ref(&sample), &mut one);
            mix.window.samples.push(one[0]);
            voice.last = sample;
            if voice.fade > 0 {
                voice.fade -= 1;
            }
        }
    }
    let source = Source {
        pcm: mix.window,
        position: voice.position,
        velocity: voice.velocity,
        looping: false,
        positional: voice.positional,
        bus: voice.bus,
        transmission: voice.transmission,
    };
    let _ = crate::mix::render_source(
        mix.acc,
        &source,
        mix.listener,
        mix.barriers,
        mix.rate,
        output_gain(voice, gains),
        0.0,
    );
}

fn output_gain(voice: &Voice, gains: BusGains) -> f32 {
    voice.gain * gains.get(voice.bus).factor()
}

fn gain_of(slot: &AtomicU32) -> f32 {
    f32::from_bits(slot.load(Ordering::Relaxed))
}

fn publish_gain(counters: &Counters, bus: Bus, gain: BusGain) {
    let bits = gain.factor().to_bits();
    match bus {
        Bus::World => counters.world_gain.store(bits, Ordering::Relaxed),
        Bus::Music => counters.music_gain.store(bits, Ordering::Relaxed),
        Bus::Ui => counters.ui_gain.store(bits, Ordering::Relaxed),
    }
}

fn apply(
    command: &Command,
    voices: &mut [Voice],
    clips: &Library,
    counters: &Counters,
    gains: &mut BusGains,
) {
    match *command {
        Command::Configure(_)
        | Command::Route { .. }
        | Command::Reverb { .. }
        | Command::Spatial { .. }
        | Command::Monitor(_) => {}
        Command::Play {
            voice,
            clip,
            bus,
            positional,
            looping,
            gain,
            position,
            velocity,
        } => {
            let Some(slot) = voices.get_mut(usize::from(voice)) else {
                counters.voice_drop.fetch_add(1, Ordering::Relaxed);
                return;
            };
            if usize::from(clip) >= clip_count(clips) {
                counters.voice_drop.fetch_add(1, Ordering::Relaxed);
                return;
            }
            *slot = Voice {
                active: true,
                clip,
                bus,
                positional,
                looping,
                gain,
                position,
                velocity,
                transmission: None,
                cursor: 0.0,
                modulation: Modulation::new(),
                propagation: None,
                fade: 64,
                last: 0.0,
            };
        }
        Command::PlayPropagated {
            voice,
            clip,
            looping,
            gain,
            paths,
        } => {
            let Some(slot) = voices
                .get_mut(usize::from(voice))
                .filter(|_| usize::from(clip) < clips.resident.len())
            else {
                counters.voice_drop.fetch_add(1, Ordering::Relaxed);
                return;
            };
            *slot = Voice {
                active: true,
                clip,
                looping,
                gain,
                bus: Bus::World,
                propagation: Some(crate::Propagation::new(&paths)),
                ..Voice::silent()
            };
        }
        Command::SetPaths { voice, paths } => {
            if let Some(state) = voices
                .get_mut(usize::from(voice))
                .filter(|slot| slot.active)
                .and_then(|slot| slot.propagation.as_mut())
            {
                state.update(&paths);
            }
        }
        Command::Stop { voice } => {
            if let Some(slot) = voices.get_mut(usize::from(voice)) {
                slot.active = false;
            }
        }
        Command::SetPose {
            voice,
            position,
            velocity,
        } => {
            if let Some(slot) = voices.get_mut(usize::from(voice)) {
                slot.position = position;
                slot.velocity = velocity;
            }
        }
        Command::SetTransmission { voice, gain } => {
            if let Some(slot) = voices.get_mut(usize::from(voice)) {
                slot.transmission = Some(gain.max(0.0));
            }
        }
        Command::SetBusGain { bus, gain } => {
            *gains = gains.set(bus, gain);
            publish_gain(counters, bus, gain);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{start_with, store_vec, Bus, Command, Listener, Ordering, Pcm, Vec3};
    use crate::FakeDevice;
    use std::time::{Duration, Instant};

    #[test]
    fn a_paused_pose_writer_cannot_hold_up_the_device() -> Result<(), String> {
        let (device, capture) = FakeDevice::new(32, 96);
        capture.hold();
        let pcm = Pcm {
            sample_rate: 48_000,
            channels: 1,
            samples: vec![8000],
        };
        let stream = start_with(device, vec![pcm], &[])?;
        let write_block = |count| {
            capture.release(1);
            let start = Instant::now();
            while capture.filled() < count && start.elapsed() < Duration::from_secs(1) {
                std::thread::yield_now();
            }
            capture.filled() >= count
        };
        let pose = Listener {
            position: Vec3::X,
            facing: -Vec3::Z,
            velocity: Vec3::ZERO,
        };
        stream.set_listener(pose);
        assert!(stream.push(Command::Play {
            voice: 0,
            clip: 0,
            bus: Bus::World,
            looping: true,
            positional: true,
            gain: 1.0,
            position: Vec3::ZERO,
            velocity: Vec3::ZERO
        }));
        assert!(write_block(64));
        stream.listener.seq.fetch_add(1, Ordering::Release);
        store_vec(&stream.listener.bits, 0, -Vec3::X);
        let on_time = write_block(128);
        stream.listener.seq.fetch_add(1, Ordering::Release);
        assert!(on_time, "the writer blocked device output");
        assert!(write_block(192));
        assert_eq!(stream.stats().audio_listener_reuse, 1);
        stream.stop();
        let frames = capture.samples().as_chunks::<2>().0;
        assert!(frames[..64].iter().all(|sample| *sample == [8000, 0]));
        assert!(frames[64..].iter().all(|sample| *sample == [0, 8000]));
        Ok(())
    }
}
