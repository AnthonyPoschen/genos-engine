//! Core networking: one server is the only writer of replicated state, and
//! clients predict their owned body and interpolate the rest.
//!
//! The plan is `docs/systems/core-networking/plan.md`. The system record is
//! `docs/systems/networking.md`. The socket is `std::net::UdpSocket`
//! (ADR 0007). No networking crate is used.
//!
//! - [`TickClock`]: the fixed 60 Hz tick on real frame `dt`.
//! - [`NetId`], [`InputFrame`], [`NetPos`], [`NetBody`]: the replicated words.
//! - [`bits`]: the bit packer, zigzag and length-prefixed deltas.
//! - [`snapshot`]: the delta codec against the acknowledged baseline.
//! - [`link`]: the seeded lossy link in memory, and the UDP edge.
//! - [`channel`]: datagram header, acks, reliable ordered notices.
//! - [`predict`] and [`interp`]: owned-body replay and remote interpolation.
//! - [`session`]: one server and N clients in one process.

#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

pub mod bits;
pub mod body;
pub mod channel;
mod ids;
pub mod interp;
pub mod link;
mod netpos;
pub mod predict;
pub mod replay;
pub mod server;
pub mod session;
mod settings;
pub mod snapshot;
mod tick;

pub use ids::{ConnectionId, InputFrame, NetId, INPUT_WIRE_BYTES};
pub use netpos::{f64_to_i64, i64_to_f64, NetBody, NetPos, NetVel, QuatQ, CELL_SHIFT, GRID_PER_M};
pub use settings::NetSettings;
pub use tick::TickClock;

/// Simulation ticks per second. A change alters every replay hash, so this
/// is a constant and not a setting.
pub const SIM_HZ: u32 = 60;
/// Default ticks between snapshots: 2 is 30 Hz.
pub const SNAPSHOT_EVERY: u32 = 2;
/// Default interpolation delay in ticks: 6 is 100 ms, three snapshots.
pub const INTERP_TICKS: u32 = 6;
/// Owned-body prediction ring length in ticks.
pub const PREDICT_HISTORY: usize = 128;
/// Snapshots the server keeps per connection as baselines (1.07 s at 30 Hz).
pub const SNAPSHOT_HISTORY: usize = 32;
/// Hit-volume rewind limit in ticks.
pub const REWIND_TICKS: u32 = 16;
/// Largest datagram in bytes: the IPv6 minimum MTU less headers.
pub const MTU_BYTES: usize = 1200;
/// IPv4 and UDP header bytes. Bandwidth figures add this to each datagram.
pub const UDP_IP_OVERHEAD: usize = 28;
/// Datagram protocol version. A peer with another version is refused.
pub const PROTOCOL_VERSION: u16 = 1;
/// Default player cap for a dedicated server.
pub const MAX_PLAYERS_DEDICATED: u32 = 128;
/// Default player cap for a listen server.
pub const MAX_PLAYERS_LISTEN: u32 = 32;
