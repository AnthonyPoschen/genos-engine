#![expect(
    clippy::doc_markdown,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]

//! Game audio. The mix is stereo PCM. The operating system only receives that mix.
//!
//! Linux submits through ALSA. Windows submits through WASAPI. macOS submits
//! through CoreAudio. No third-party crate owns the device.
//!
//! Doppler, balance, distance, and wall transmission are numbers the mix applies.
//! Many positional paths share one GPU pass on the renderer device. That pass
//! reads the resident scene and does not present a swapchain image.

mod bus;
mod device;
pub mod voice;
mod disk;
mod engine;
pub mod dsp;
pub mod allocation;
pub mod acoustics;
pub mod environment;
mod game;
pub use game::{
    start_audio, AudioBucket, AudioError, AudioTick, GameAudio, PlaybackState, VoiceHandle, Volume,
};
mod mix;
mod modulation;
mod path;
pub mod output;
mod poly;
pub mod propagation;
pub use propagation::{
    AcousticScene, Arrival, Face, Medium, Paths, Propagation, Route, Surface, WATER_SPEED,
};
mod reverb;
mod ring;
mod space;
mod spatial;
pub use spatial::{start_spatial, SpatialFrame, SpatialStats, SpatialStream};

pub use bus::{Bus, BusGain, BusGains};
#[cfg(target_os = "linux")]
pub use device::AlsaDevice;
#[cfg(target_os = "macos")]
pub use device::CoreAudioDevice;
#[cfg(target_os = "windows")]
pub use device::WasapiDevice;
pub use engine::{start_disk, start_with, start_with_impulses, AudioStats, Stream};
pub use genos_math::Vec3;
pub use mix::{
    allocating_mix_entries, mix, mix_bus_into, mix_buses, mix_into, mix_into_buses, quantize_into,
    Barrier, Listener, Source,
};
pub use path::{calling_thread, DevicePath, FakeCapture, FakeDevice, NullDevice, OpenedDevice};
pub use reverb::{apply_reverb, zone_index, Quality, Reverb, Zone};
pub use ring::Command;
pub use space::SPEED_OF_SOUND;
