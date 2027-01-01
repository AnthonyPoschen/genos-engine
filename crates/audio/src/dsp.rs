//! Stereo submix processing for the 48 kHz resident stream.
//! Group numbers are stable project IDs. Names and persistence belong to the project.
mod convolution;
mod effects;
mod limiter;
pub(crate) use limiter::Limiter;
mod rack;
use crate::{Command, Stream};
pub use convolution::Return as Convolution;
pub(crate) use convolution::Return;
pub(crate) use rack::{Rack, Track};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

pub const MASTER: u8 = 16;
const COUNT: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Compressor {
    pub threshold_db: f32,
    pub ratio: f32,
    pub knee_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub makeup_db: f32,
    /// Peak detector on the sidechain group's current input, before processing.
    pub sidechain: Option<u8>,
}
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Effects {
    /// High-pass cutoff in Hz. Zero bypasses.
    pub high_hz: f32,
    /// Low-pass cutoff in Hz. Zero bypasses.
    pub low_hz: f32,
    pub eq_db: f32,
    pub eq_hz: f32,
    pub transient: f32,
    pub drive: f32,
    pub compressor: Option<Compressor>,
}
impl Effects {
    fn bypassed(self) -> bool {
        self.eq_db == 0. && Self { eq_hz: 0., ..self } == Self::default()
    }
    #[must_use]
    pub fn valid(self) -> bool {
        (0.0..=22000.).contains(&self.high_hz)
            && (0.0..=22000.).contains(&self.low_hz)
            && (0.0..=22000.).contains(&self.eq_hz)
            && (self.eq_db == 0. || self.eq_hz >= 20.)
            && (-24.0..=24.).contains(&self.eq_db)
            && (-1.0..=4.).contains(&self.transient)
            && (0.0..=20.).contains(&self.drive)
            && self.compressor.is_none_or(|c| {
                (-96.0..=0.).contains(&c.threshold_db)
                    && (1.0..=100.).contains(&c.ratio)
                    && (0.0..=48.).contains(&c.knee_db)
                    && (0.01..=500.).contains(&c.attack_ms)
                    && (0.1..=5000.).contains(&c.release_ms)
                    && (-24.0..=24.).contains(&c.makeup_db)
                    && c.sidechain.is_none_or(|i| i < MASTER)
            })
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Send {
    pub target: u8,
    pub gain: f32,
    pub pre: bool,
}
#[derive(Debug, Clone, Copy)]
pub struct Group {
    pub gain: f32,
    pub width: f32,
    pub effects: Effects,
    pub send: Option<Send>,
    /// Route this group's sum only to the specified convolution return.
    pub impulse: Option<u8>,
}
impl Default for Group {
    fn default() -> Self {
        Self {
            gain: 1.,
            width: 1.,
            effects: Effects::default(),
            send: None,
            impulse: None,
        }
    }
}
#[derive(Debug, Clone, Copy, Default)]
pub struct Mix {
    pub groups: [Group; COUNT],
    pub release_ms: f32,
    /// Linear stereo true-peak threshold. Zero bypasses the 16-frame delay.
    pub ceiling: f32,
}

#[derive(Debug, Clone, Copy)]
pub enum Filter {
    Group(u8),
    Clip(u16),
    Layer(u8),
    Event(u64),
}
#[derive(Debug, Clone, Copy, Default)]
pub enum Monitor {
    #[default]
    All,
    Solo(Filter),
    Mute(Filter),
}

#[derive(Debug, Clone, Copy)]
pub struct Update {
    index: usize,
    group: Group,
    release_ms: f32,
    ceiling: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Meter {
    pub peak: f32,
    pub rms: f32,
    pub reduction_db: f32,
    pub clips: u64,
    pub active: u32,
}
#[derive(Default)]
pub(crate) struct Reading {
    peak: AtomicU32,
    rms: AtomicU32,
    reduction: AtomicU32,
    clips: AtomicU64,
    active: AtomicU32,
}
impl Reading {
    fn publish(&self, buf: &[f32], active: u32, reduction: f32) {
        let mut peak = 0f32;
        let mut energy = 0.;
        let mut clips = 0;
        for x in buf {
            let n = x / 32767.;
            peak = peak.max(n.abs());
            energy += n * n;
            clips += u64::from(n.abs() > 1.);
        }
        let rms = (energy / genos_math::f32_from_f64(crate::mix::f64_from_usize(buf.len().max(1))))
            .sqrt();
        self.peak.store(peak.to_bits(), Relaxed);
        self.rms.store(rms.to_bits(), Relaxed);
        self.reduction.store(reduction.to_bits(), Relaxed);
        self.clips.fetch_add(clips, Relaxed);
        self.active.store(active, Relaxed);
    }
    fn read(&self) -> Meter {
        Meter {
            peak: f32::from_bits(self.peak.load(Relaxed)),
            rms: f32::from_bits(self.rms.load(Relaxed)),
            reduction_db: f32::from_bits(self.reduction.load(Relaxed)),
            clips: self.clips.load(Relaxed),
            active: self.active.load(Relaxed),
        }
    }
}

impl Mix {
    /// # Errors
    /// Reject invalid settings or cycles for streams without impulses.
    pub fn validate(&self) -> Result<(), &'static str> {
        self.compile(0).map(|_| ())
    }
    fn compile(&self, impulses: usize) -> Result<[Command; COUNT], &'static str> {
        if !(0.0..=100.).contains(&self.release_ms) || !(0.0..=1.).contains(&self.ceiling) {
            return Err("invalid release or ceiling");
        }
        let mut pending = [true; COUNT];
        let mut commands = [Command::Monitor(Monitor::All); COUNT];
        for slot in commands.iter_mut().rev() {
            let Some(i) = (0..COUNT).find(|&i| {
                pending[i]
                    && self.groups[i]
                        .send
                        .is_none_or(|s| s.target < MASTER && !pending[usize::from(s.target)])
            }) else {
                return Err("cyclic or unknown send");
            };
            pending[i] = false;
            let g = self.groups[i];
            if !(0.0..=8.).contains(&g.gain)
                || !(0.0..=2.).contains(&g.width)
                || !g.effects.valid()
                || g.send.is_some_and(|s| !(0.0..=4.).contains(&s.gain))
                || g.impulse.is_some_and(|id| usize::from(id) >= impulses)
            {
                return Err("invalid submix");
            }
            *slot = Command::Configure(Update {
                index: i,
                group: g,
                release_ms: self.release_ms,
                ceiling: self.ceiling,
            });
        }
        Ok(commands)
    }
}
impl Stream {
    /// # Errors
    /// Reject invalid graphs and full rings without changing any running effects.
    pub fn set_mix(&self, mix: &Mix) -> Result<(), &'static str> {
        if self.push_batch(&mix.compile(self.impulses)?) {
            Ok(())
        } else {
            Err("command ring full")
        }
    }
    #[must_use]
    pub fn monitor(&self, mode: Monitor) -> bool {
        self.push(Command::Monitor(mode))
    }
    pub fn meter(&self, index: u8) -> Meter {
        self.counters
            .meters
            .get(usize::from(index))
            .map_or_else(Meter::default, Reading::read)
    }
    #[must_use]
    pub fn frame(&self) -> u64 {
        self.counters.frame.load(Relaxed)
    }
    #[must_use]
    pub fn last_start(&self, voice: u8) -> u64 {
        self.counters
            .starts
            .get(usize::from(voice))
            .map_or(0, |v| v.load(Relaxed))
    }
    #[must_use]
    pub fn max_callback_us(&self) -> u64 {
        self.counters.max_us.load(Relaxed)
    }
    #[must_use]
    pub fn late_commands(&self) -> u64 {
        self.counters.late.load(Relaxed)
    }
}
