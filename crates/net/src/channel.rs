//! The datagram: header, acks, and reliable ordered notices.
//!
//! Header, 12 bytes: protocol version `u16`, connection `u16`, packet
//! sequence `u16`, acknowledged sequence `u16` (0 is "none yet"; sequences skip 0), and an ack bit field `u32` of
//! the 32 packets before it. Then a notice block (count `u8`; each notice is
//! id `u16`, length `u16`, bytes) and the unreliable payload (snapshot parts or
//! input frames). A notice is resent until a packet that carried it is acked.

use std::collections::VecDeque;

use crate::{MTU_BYTES, PROTOCOL_VERSION};

/// Header bytes of every datagram.
pub const HEADER_BYTES: usize = 12;

const SENT_KEEP: usize = 1024;

fn newer(a: u16, b: u16) -> bool {
    a != b && a.wrapping_sub(b) < 0x8000
}

#[derive(Clone, Debug)]
struct SentPacket {
    seq: u16,
    sent_us: u64,
    notices: Vec<u16>,
    acked: bool,
}

#[derive(Clone, Debug)]
struct OutNotice {
    id: u16,
    bytes: Vec<u8>,
    first_us: u64,
    last_sent_us: Option<u64>,
}

/// Counters of one endpoint.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChannelStats {
    /// Packets built.
    pub packets_sent: u64,
    /// Packets the peer acknowledged.
    pub packets_acked: u64,
    /// Packets received, duplicates included.
    pub packets_received: u64,
    /// Packets received twice.
    pub duplicates: u64,
    /// Notices sent again after the first send.
    pub notices_resent: u64,
    /// Notices delivered in order to this side.
    pub notices_delivered: u64,
    /// Smoothed round trip in milliseconds.
    pub rtt_ms: f64,
    /// Smoothed round-trip variation in milliseconds.
    pub jitter_ms: f64,
}

/// What one received datagram carried.
#[derive(Clone, Debug, Default)]
pub struct Incoming {
    /// The unreliable payload.
    pub payload: Vec<u8>,
    /// Notices that are now in order, each once.
    pub notices: Vec<Vec<u8>>,
    /// The packet was seen before.
    pub duplicate: bool,
}

/// One side of a connection.
#[derive(Clone, Debug)]
pub struct Endpoint {
    connection: u16,
    next_seq: u16,
    newest_in: Option<u16>,
    in_bits: u32,
    sent: VecDeque<SentPacket>,
    out: VecDeque<OutNotice>,
    next_notice: u16,
    in_next: u16,
    in_pending: Vec<(u16, Vec<u8>)>,
    rtt_seen: bool,
    stats: ChannelStats,
}

impl Endpoint {
    /// An endpoint for `connection`.
    #[must_use]
    pub const fn new(connection: u16) -> Self {
        Self {
            connection,
            next_seq: 1,
            newest_in: None,
            in_bits: 0,
            sent: VecDeque::new(),
            out: VecDeque::new(),
            next_notice: 0,
            in_next: 0,
            in_pending: Vec::new(),
            rtt_seen: false,
            stats: ChannelStats {
                packets_sent: 0,
                packets_acked: 0,
                packets_received: 0,
                duplicates: 0,
                notices_resent: 0,
                notices_delivered: 0,
                rtt_ms: 0.0,
                jitter_ms: 0.0,
            },
        }
    }

    /// Queue a reliable notice. It goes out with the next packets.
    pub fn notice(&mut self, now_us: u64, bytes: Vec<u8>) {
        self.out.push_back(OutNotice {
            id: self.next_notice,
            bytes,
            first_us: now_us,
            last_sent_us: None,
        });
        self.next_notice = self.next_notice.wrapping_add(1);
    }

    /// Notices not yet acknowledged, and the age of the oldest in ms.
    #[must_use]
    pub fn unacked(&self, now_us: u64) -> (usize, f64) {
        let oldest = self.out.front().map_or(0.0, |n| {
            let age = i64::try_from(now_us.saturating_sub(n.first_us)).unwrap_or(i64::MAX);
            crate::i64_to_f64(age) / 1000.0
        });
        (self.out.len(), oldest)
    }

    /// Counters.
    #[must_use]
    pub const fn stats(&self) -> ChannelStats {
        self.stats
    }

    fn resend_after_us(&self) -> u64 {
        let rtt = if self.rtt_seen {
            self.stats.rtt_ms * 1.25 + 2.0 * self.stats.jitter_ms
        } else {
            100.0
        };
        u64::try_from(crate::f64_to_i64(rtt.max(20.0) * 1000.0)).unwrap_or(100_000)
    }

    /// Build one datagram: header, the notices due, then `payload`.
    #[must_use]
    pub fn build(&mut self, now_us: u64, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_BYTES + 1 + payload.len());
        out.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
        out.extend_from_slice(&self.connection.to_le_bytes());
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        out.extend_from_slice(&seq.to_le_bytes());
        out.extend_from_slice(&self.newest_in.unwrap_or(0).to_le_bytes());
        let bits = if self.newest_in.is_some() {
            self.in_bits
        } else {
            0
        };
        out.extend_from_slice(&bits.to_le_bytes());
        let room = MTU_BYTES.saturating_sub(HEADER_BYTES + 1 + payload.len());
        let resend = self.resend_after_us();
        let mut carried = Vec::new();
        let mut block = Vec::new();
        for n in &mut self.out {
            let due = n
                .last_sent_us
                .is_none_or(|t| now_us.saturating_sub(t) >= resend);
            let size = 4 + n.bytes.len();
            if !due || block.len() + size > room || carried.len() == 255 {
                continue;
            }
            if n.last_sent_us.is_some() {
                self.stats.notices_resent += 1;
            }
            n.last_sent_us = Some(now_us);
            block.extend_from_slice(&n.id.to_le_bytes());
            let len = u16::try_from(n.bytes.len()).unwrap_or(u16::MAX);
            block.extend_from_slice(&len.to_le_bytes());
            block.extend_from_slice(&n.bytes);
            carried.push(n.id);
        }
        out.push(u8::try_from(carried.len()).unwrap_or(u8::MAX));
        out.extend_from_slice(&block);
        out.extend_from_slice(payload);
        self.sent.push_back(SentPacket {
            seq,
            sent_us: now_us,
            notices: carried,
            acked: false,
        });
        while self.sent.len() > SENT_KEEP {
            self.sent.pop_front();
        }
        self.stats.packets_sent += 1;
        out
    }

    fn note_rtt(&mut self, sample_ms: f64) {
        if self.rtt_seen {
            let diff = (sample_ms - self.stats.rtt_ms).abs();
            self.stats.jitter_ms += (diff - self.stats.jitter_ms) * 0.1;
            self.stats.rtt_ms += (sample_ms - self.stats.rtt_ms) * 0.1;
        } else {
            self.rtt_seen = true;
            self.stats.rtt_ms = sample_ms;
        }
    }

    fn apply_acks(&mut self, now_us: u64, ack: u16, bits: u32) {
        let mut acked_notices = Vec::new();
        let mut samples = Vec::new();
        for p in &mut self.sent {
            if p.acked {
                continue;
            }
            let back = ack.wrapping_sub(p.seq);
            let hit = back == 0 || (1..=32).contains(&back) && bits & (1 << (back - 1)) != 0;
            if hit {
                p.acked = true;
                self.stats.packets_acked += 1;
                acked_notices.extend_from_slice(&p.notices);
                let age = i64::try_from(now_us.saturating_sub(p.sent_us)).unwrap_or(0);
                samples.push(crate::i64_to_f64(age) / 1000.0);
            }
        }
        for s in samples {
            self.note_rtt(s);
        }
        if !acked_notices.is_empty() {
            self.out.retain(|n| !acked_notices.contains(&n.id));
        }
    }

    /// Read one datagram.
    ///
    /// # Errors
    ///
    /// A short datagram, another protocol version, or another connection.
    pub fn receive(&mut self, now_us: u64, bytes: &[u8]) -> Result<Incoming, String> {
        let head: &[u8; HEADER_BYTES] = bytes
            .get(..HEADER_BYTES)
            .and_then(|h| h.try_into().ok())
            .ok_or("datagram shorter than the header")?;
        let protocol = u16::from_le_bytes([head[0], head[1]]);
        if protocol != PROTOCOL_VERSION {
            return Err(format!(
                "protocol version {protocol}, expected {PROTOCOL_VERSION}"
            ));
        }
        let connection = u16::from_le_bytes([head[2], head[3]]);
        if connection != self.connection {
            return Err(format!(
                "datagram for connection {connection}, this is {}",
                self.connection
            ));
        }
        let seq = u16::from_le_bytes([head[4], head[5]]);
        let ack = u16::from_le_bytes([head[6], head[7]]);
        let bits = u32::from_le_bytes([head[8], head[9], head[10], head[11]]);
        self.stats.packets_received += 1;
        let duplicate = self.note_seq(seq);
        if duplicate {
            self.stats.duplicates += 1;
        }
        if ack != 0 {
            self.apply_acks(now_us, ack, bits);
        }
        let mut rest = bytes.get(HEADER_BYTES..).unwrap_or(&[]);
        let count = *rest.first().ok_or("datagram has no notice block")?;
        rest = rest.get(1..).unwrap_or(&[]);
        let mut notices = Vec::new();
        for _ in 0..count {
            let id = u16::from_le_bytes([
                *rest.first().ok_or("notice ended early")?,
                *rest.get(1).ok_or("notice ended early")?,
            ]);
            let len = usize::from(u16::from_le_bytes([
                *rest.get(2).ok_or("notice ended early")?,
                *rest.get(3).ok_or("notice ended early")?,
            ]));
            let body = rest.get(4..4 + len).ok_or("notice ended early")?.to_vec();
            rest = rest.get(4 + len..).unwrap_or(&[]);
            self.accept_notice(id, body, &mut notices);
        }
        Ok(Incoming {
            payload: rest.to_vec(),
            notices,
            duplicate,
        })
    }

    fn note_seq(&mut self, seq: u16) -> bool {
        let Some(newest) = self.newest_in else {
            self.newest_in = Some(seq);
            self.in_bits = 0;
            return false;
        };
        if seq == newest {
            return true;
        }
        if newer(seq, newest) {
            let shift = u32::from(seq.wrapping_sub(newest));
            self.in_bits = match shift {
                1..=31 => (self.in_bits << shift) | (1 << (shift - 1)),
                32 => 1 << 31,
                _ => 0,
            };
            self.newest_in = Some(seq);
            return false;
        }
        let back = newest.wrapping_sub(seq);
        if (1..=32).contains(&back) {
            let mask = 1u32 << (back - 1);
            let seen = self.in_bits & mask != 0;
            self.in_bits |= mask;
            return seen;
        }
        true
    }

    fn accept_notice(&mut self, id: u16, body: Vec<u8>, out: &mut Vec<Vec<u8>>) {
        if id != self.in_next && !newer(id, self.in_next) {
            return;
        }
        if self.in_pending.iter().any(|(p, _)| *p == id) {
            return;
        }
        self.in_pending.push((id, body));
        while let Some(at) = self.in_pending.iter().position(|(p, _)| *p == self.in_next) {
            let (_, bytes) = self.in_pending.swap_remove(at);
            out.push(bytes);
            self.stats.notices_delivered += 1;
            self.in_next = self.in_next.wrapping_add(1);
        }
    }
}
