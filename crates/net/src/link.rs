//! Links: a seeded lossy link in memory, and the UDP edge.
//!
//! The memory link delays, jitters, and drops datagrams from a seeded
//! sequence, so the same seed drops the same packets. The UDP edge is
//! `std::net::UdpSocket` (ADR 0007).

use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};

/// Latency, jitter, and loss of one direction of a link.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkConfig {
    /// One-way latency in milliseconds.
    pub latency_ms: f64,
    /// Uniform jitter in milliseconds, plus or minus.
    pub jitter_ms: f64,
    /// Loss in percent.
    pub loss_pct: f64,
    /// Seed of the loss and jitter sequence.
    pub seed: u64,
}

impl LinkConfig {
    /// A perfect link: no delay, no loss.
    pub const PERFECT: Self = Self {
        latency_ms: 0.0,
        jitter_ms: 0.0,
        loss_pct: 0.0,
        seed: 1,
    };
}

/// `SplitMix64`: small, seeded, and the same on every platform.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    /// A sequence from `seed`.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in `[0, 1)`.
    pub fn next_f64(&mut self) -> f64 {
        let top = u32::try_from(self.next_u64() >> 32).unwrap_or(0);
        f64::from(top) / 4_294_967_296.0
    }

    /// The state, so a session snapshot can store it.
    #[must_use]
    pub const fn state(&self) -> u64 {
        self.0
    }
}

/// Counters of one link direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkStats {
    /// Datagrams given to the link.
    pub sent: u64,
    /// Datagrams the link dropped.
    pub dropped: u64,
    /// Datagrams delivered.
    pub delivered: u64,
    /// Payload bytes given to the link, without IP and UDP headers.
    pub bytes: u64,
}

#[derive(Clone, Debug)]
struct InFlight {
    due_us: u64,
    order: u64,
    bytes: Vec<u8>,
}

/// One direction of a lossy link, in memory.
#[derive(Clone, Debug)]
pub struct MemLink {
    config: LinkConfig,
    rng: Rng,
    flight: Vec<InFlight>,
    order: u64,
    forced_drops: u32,
    stats: LinkStats,
}

fn us_from_ms(ms: f64) -> u64 {
    u64::try_from(crate::f64_to_i64((ms * 1000.0).round()).max(0)).unwrap_or(0)
}

impl MemLink {
    /// A link with `config`.
    #[must_use]
    pub const fn new(config: LinkConfig) -> Self {
        Self {
            config,
            rng: Rng::new(config.seed),
            flight: Vec::new(),
            order: 0,
            forced_drops: 0,
            stats: LinkStats {
                sent: 0,
                dropped: 0,
                delivered: 0,
                bytes: 0,
            },
        }
    }

    /// Drop the next `n` datagrams whatever the seed says. A test uses it.
    pub fn drop_next(&mut self, n: u32) {
        self.forced_drops = n;
    }

    /// Send one datagram at time `now_us`. Returns `false` when it was dropped.
    pub fn send(&mut self, now_us: u64, bytes: Vec<u8>) -> bool {
        self.stats.sent += 1;
        self.stats.bytes += u64::try_from(bytes.len()).unwrap_or(0);
        let loss_roll = self.rng.next_f64();
        let jitter_roll = self.rng.next_f64();
        if self.forced_drops > 0 {
            self.forced_drops -= 1;
            self.stats.dropped += 1;
            return false;
        }
        if loss_roll * 100.0 < self.config.loss_pct {
            self.stats.dropped += 1;
            return false;
        }
        let delay_ms =
            (self.config.latency_ms + self.config.jitter_ms * (2.0 * jitter_roll - 1.0)).max(0.0);
        self.flight.push(InFlight {
            due_us: now_us + us_from_ms(delay_ms),
            order: self.order,
            bytes,
        });
        self.order += 1;
        true
    }

    /// Datagrams due at or before `now_us`, in arrival order.
    pub fn receive(&mut self, now_us: u64) -> Vec<Vec<u8>> {
        let mut due: Vec<InFlight> = Vec::new();
        let mut keep = Vec::with_capacity(self.flight.len());
        for f in self.flight.drain(..) {
            if f.due_us <= now_us {
                due.push(f);
            } else {
                keep.push(f);
            }
        }
        self.flight = keep;
        due.sort_by_key(|f| (f.due_us, f.order));
        self.stats.delivered += u64::try_from(due.len()).unwrap_or(0);
        due.into_iter().map(|f| f.bytes).collect()
    }

    /// Counters so far.
    #[must_use]
    pub const fn stats(&self) -> LinkStats {
        self.stats
    }

    /// The configuration.
    #[must_use]
    pub const fn config(&self) -> LinkConfig {
        self.config
    }

    /// The seeded sequence state.
    #[must_use]
    pub const fn rng_state(&self) -> u64 {
        self.rng.state()
    }
}

/// The UDP edge: a non-blocking `std::net::UdpSocket`.
#[derive(Debug)]
pub struct UdpEdge {
    socket: UdpSocket,
}

impl UdpEdge {
    /// Bind `addr` (port 0 picks a free port) and make the socket non-blocking.
    ///
    /// # Errors
    ///
    /// The bind or the mode change fails.
    pub fn bind(addr: SocketAddr) -> Result<Self, String> {
        let socket = UdpSocket::bind(addr).map_err(|e| format!("bind {addr}: {e}"))?;
        socket
            .set_nonblocking(true)
            .map_err(|e| format!("nonblocking: {e}"))?;
        Ok(Self { socket })
    }

    /// The bound address.
    ///
    /// # Errors
    ///
    /// The socket has no local address.
    pub fn local_addr(&self) -> Result<SocketAddr, String> {
        self.socket.local_addr().map_err(|e| e.to_string())
    }

    /// Send one datagram of at most `MTU_BYTES`.
    ///
    /// # Errors
    ///
    /// The datagram is too large or the send fails.
    pub fn send(&self, to: SocketAddr, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() > crate::MTU_BYTES {
            return Err(format!("datagram of {} bytes is over the MTU", bytes.len()));
        }
        self.socket
            .send_to(bytes, to)
            .map(|_| ())
            .map_err(|e| format!("send to {to}: {e}"))
    }

    /// Every datagram waiting now, with its sender.
    ///
    /// # Errors
    ///
    /// A receive fails with an error other than "would block".
    pub fn receive(&self) -> Result<Vec<(SocketAddr, Vec<u8>)>, String> {
        self.receive_limit(usize::MAX)
    }

    /// Drain at most `limit` datagrams so a busy socket cannot starve a tick.
    ///
    /// # Errors
    /// A receive fails with an error other than "would block".
    pub fn receive_limit(&self, limit: usize) -> Result<Vec<(SocketAddr, Vec<u8>)>, String> {
        let mut out = Vec::new();
        let mut buf = [0u8; crate::MTU_BYTES + 1];
        for _ in 0..limit {
            match self.socket.recv_from(&mut buf) {
                Ok((n, _)) if n > crate::MTU_BYTES => {}
                Ok((n, from)) => out.push((from, buf.get(..n).unwrap_or(&[]).to_vec())),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(out),
                Err(e) => return Err(format!("receive: {e}")),
            }
        }
        Ok(out)
    }
}
