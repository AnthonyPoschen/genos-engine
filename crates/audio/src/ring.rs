//! One preallocated single-producer command ring.
//!
//! The frame thread or its propagation worker pushes. The device thread pops. A full ring drops the newest
//! command. Head and tail are atomics. The quantum does not lock and does not allocate.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use genos_math::Vec3;

use crate::bus::{Bus, BusGain};

/// Commands the frame thread may enqueue. Every variant is `Copy`.
#[derive(Clone, Copy, Debug)]
pub enum Command {
    /// Publish immediately after Play in the same batch.
    Route {
        voice: u8,
        group: u8,
        event: u64,
        layer: u8,
        effects: crate::dsp::Effects,
        pitch: f32,
    },
    /// Absolute device frame. Zero starts immediately.
    Spatial {
        voice: u8,
        start_frame: u64,
        headphones: bool,
        transmission_hz: f32,
    },
    /// Send to a shared stereo return.
    Reverb {
        voice: u8,
        impulse: u8,
        gain: f32,
    },
    #[doc(hidden)]
    Configure(crate::dsp::Update),
    Monitor(crate::dsp::Monitor),
    /// Start `voice` on `clip`. `voice` is an index into the 32-voice pool.
    ///
    /// `Bus::for_positional` is the default bus: World when `positional` is
    /// set, Music otherwise. UI is set explicitly.
    Play {
        voice: u8,
        clip: u16,
        bus: Bus,
        positional: bool,
        looping: bool,
        gain: f32,
        position: Vec3,
        velocity: Vec3,
    },
    /// Start a resident World voice with its first frame of paths.
    PlayPropagated {
        voice: u8,
        clip: u16,
        looping: bool,
        gain: f32,
        paths: crate::Paths,
    },
    SetPaths {
        voice: u8,
        paths: crate::Paths,
    },
    Stop {
        voice: u8,
    },
    SetPose {
        voice: u8,
        position: Vec3,
        velocity: Vec3,
    },
    SetTransmission {
        voice: u8,
        gain: f32,
    },
    /// Replace one bus amplitude. Master is not a bus.
    SetBusGain {
        bus: Bus,
        gain: BusGain,
    },
}

pub(crate) const CAPACITY: usize = 256;

/// 256 slots, allocated once.
pub struct CommandRing {
    slots: Box<[UnsafeCell<Command>]>,
    head: AtomicUsize,
    tail: AtomicUsize,
    dropped: AtomicU64,
}

// SAFETY: one producer writes a slot before releasing `tail`. One consumer
// reads that slot only after acquiring `tail`, and does not reuse it until
// `head` has moved past it.
unsafe impl Send for CommandRing {}
// SAFETY: same single-producer single-consumer rule as `Send`.
unsafe impl Sync for CommandRing {}

impl CommandRing {
    pub(crate) fn new() -> Self {
        let mut slots = Vec::with_capacity(CAPACITY);
        for _ in 0..CAPACITY {
            slots.push(UnsafeCell::new(Command::Stop { voice: 0 }));
        }
        Self {
            slots: slots.into_boxed_slice(),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            dropped: AtomicU64::new(0),
        }
    }

    /// Push `command`. Returns false when the ring is full; the command is dropped.
    pub fn push(&self, command: &Command) -> bool {
        self.push_batch(std::slice::from_ref(command))
    }

    pub(crate) fn push_batch(&self, commands: &[Command]) -> bool {
        if self.try_publish(commands) {
            return true;
        }
        self.dropped.fetch_add(
            u64::try_from(commands.len()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
        false
    }

    pub(crate) fn try_publish(&self, commands: &[Command]) -> bool {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        if commands.len() > CAPACITY.saturating_sub(tail.wrapping_sub(head)) {
            return false;
        }
        for (offset, command) in commands.iter().enumerate() {
            let index = tail.wrapping_add(offset) % CAPACITY;
            // SAFETY: the single producer owns these free slots until it releases the new tail.
            unsafe {
                *self.slots[index].get() = *command;
            }
        }
        self.tail
            .store(tail.wrapping_add(commands.len()), Ordering::Release);
        true
    }

    pub(crate) fn ready(&self) -> usize {
        let head = self.head.load(Ordering::Relaxed);
        self.tail.load(Ordering::Acquire).wrapping_sub(head)
    }

    pub(crate) fn pop(&self) -> Option<Command> {
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        let index = head % CAPACITY;
        // SAFETY: the producer released `tail` after writing this slot, and
        // will not write it again until `head` moves past it.
        let command = unsafe { *self.slots[index].get() };
        self.head.store(head.wrapping_add(1), Ordering::Release);
        Some(command)
    }

    pub(crate) fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}
