//! One server and N clients in one process, joined by seeded lossy links.
//!
//! The debug binary (`debug/networking`) and the tests drive this. Time is
//! virtual: tick `n` happens at `n x 1e6 / 60` microseconds, so a session with
//! the same configuration gives the same bits on every run.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use genos_ecs::{SceneHandle, World};

use crate::body;
use crate::channel::Endpoint;
use crate::interp;
use crate::link::{LinkConfig, MemLink, Rng};
use crate::predict::Prediction;
use crate::snapshot::{self, Candidate, EncodeParams, View};
use crate::{
    InputFrame, NetBody, NetId, NetPos, NetSettings, NetVel, QuatQ, TickClock, INPUT_WIRE_BYTES,
    MTU_BYTES, SIM_HZ, SNAPSHOT_HISTORY, UDP_IP_OVERHEAD,
};

const BLOCK_SNAPSHOT: u8 = 1;
const BLOCK_INPUT: u8 = 2;
const NOTICE_OWNER: u8 = 1;
/// Snapshot part bytes per datagram, leaving room for the header and notices.
const PART_BYTES: usize = MTU_BYTES - 12 - 1 - 64 - 9;
const WORLD_HISTORY: usize = 64;

/// What a session runs.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionConfig {
    /// Networking knobs; the `link_*` keys set every link.
    pub settings: NetSettings,
    /// Clients; each owns one walking body.
    pub clients: u32,
    /// Server-driven bodies that move every tick.
    pub objects: u32,
    /// Bodies that never move.
    pub still: u32,
    /// Seed of the bot inputs and the object paths.
    pub seed: u64,
    /// Radius of the area the bodies start in, in metres.
    pub area_m: f64,
    /// World offset of the area centre, in metres (tests far-from-origin bits).
    pub origin_m: [f64; 3],
    /// Restore and replay on a misprediction. Only the knock-out check
    /// turns it off.
    pub replay: bool,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            settings: NetSettings::default(),
            clients: 4,
            objects: 8,
            still: 8,
            seed: 7,
            area_m: 100.0,
            origin_m: [0.0, 0.0, 0.0],
            replay: true,
        }
    }
}

/// Server-side counters of one connection.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ConnStats {
    /// Bytes sent down, with IP and UDP headers.
    pub bytes_down: u64,
    /// Bytes received up, with IP and UDP headers.
    pub bytes_up: u64,
    /// Snapshots sent.
    pub snapshots: u64,
    /// Datagrams sent down.
    pub datagrams_down: u64,
    /// Input ticks the server simulated with a repeated input.
    pub input_missing: u64,
    /// Inputs that arrived after their tick ran.
    pub input_late: u64,
    /// Snapshots sent with no baseline.
    pub full_snapshots: u64,
    /// Sum of baseline ages in snapshots.
    pub baseline_age_sum: u64,
}

struct ServerConn {
    endpoint: Endpoint,
    player: SceneHandle,
    inputs: BTreeMap<u32, InputFrame>,
    last_input: InputFrame,
    missing_ticks: BTreeSet<u32>,
    sent: VecDeque<(u32, View)>,
    acked: Option<u32>,
    priority: BTreeMap<NetId, f64>,
    stats: ConnStats,
}

#[derive(Clone, Copy, Debug)]
struct Path {
    centre: [f64; 3],
    radius: f64,
    rate: f64,
    phase: f64,
}

impl Path {
    fn body(&self, tick: u32) -> NetBody {
        let t = f64::from(tick) / f64::from(SIM_HZ);
        let a = self.phase + self.rate * t;
        let (s, c) = a.sin_cos();
        let pos = [
            self.centre[0] + self.radius * c,
            self.centre[1],
            self.centre[2] + self.radius * s,
        ];
        let speed = self.radius * self.rate;
        NetBody {
            pos: NetPos::snap(pos),
            rot: QuatQ::from_yaw(-a),
            vel: NetVel::snap([-speed * s, 0.0, speed * c]),
            state: 0,
        }
    }
}

/// Split a snapshot payload into datagrams. Returns them and the wire bytes.
fn split(endpoint: &mut Endpoint, now_us: u64, tick: u32, payload: &[u8]) -> (Vec<Vec<u8>>, usize) {
    let parts: Vec<&[u8]> = payload.chunks(PART_BYTES).collect();
    let count = u8::try_from(parts.len()).unwrap_or(u8::MAX);
    let mut datagrams = Vec::new();
    let mut wire = 0usize;
    for (i, part) in parts.iter().enumerate() {
        let mut block = vec![BLOCK_SNAPSHOT];
        block.extend_from_slice(&tick.to_le_bytes());
        block.push(u8::try_from(i).unwrap_or(u8::MAX));
        block.push(count);
        let len = u16::try_from(part.len()).unwrap_or(u16::MAX);
        block.extend_from_slice(&len.to_le_bytes());
        block.extend_from_slice(part);
        let d = endpoint.build(now_us, &block);
        wire += d.len() + UDP_IP_OVERHEAD;
        datagrams.push(d);
    }
    (datagrams, wire)
}

/// Server-wide counters.
#[derive(Clone, Debug, Default)]
pub struct ServerStats {
    /// Wall time of each tick, in ms (simulation plus snapshot encode).
    pub tick_ms: Vec<f64>,
    /// Payload bytes of each snapshot.
    pub snapshot_payload: Vec<u32>,
    /// Wire bytes of each snapshot (payload, headers, IP and UDP).
    pub snapshot_wire: Vec<u32>,
    /// Records per snapshot.
    pub records: Vec<u32>,
    /// Payload bits per record, one value per snapshot with records.
    pub bits_per_record: Vec<f64>,
    /// Records in the full form.
    pub full_form_records: u64,
    /// Records deferred by the byte budget.
    pub records_deferred: u64,
    /// Bodies the ECS write tick skipped without a compare.
    pub clean_skipped: u64,
}

/// The authority: the only writer of replicated state.
pub struct Server {
    world: World,
    tick: u32,
    conns: Vec<ServerConn>,
    objects: Vec<(SceneHandle, Path)>,
    history: VecDeque<(u32, View)>,
    settings: NetSettings,
    /// Counters.
    pub stats: ServerStats,
}

fn spread(rng: &mut Rng, area: f64, origin: [f64; 3]) -> [f64; 3] {
    let a = rng.next_f64() * std::f64::consts::TAU;
    let r = rng.next_f64().sqrt() * area;
    [origin[0] + r * a.cos(), origin[1], origin[2] + r * a.sin()]
}

impl Server {
    fn new(config: &SessionConfig) -> Result<Self, String> {
        let mut world = World::new();
        world.register::<NetBody>().map_err(|e| format!("{e:?}"))?;
        let mut rng = Rng::new(config.seed ^ 0x5eed_0f0b_1ec7);
        let mut conns = Vec::new();
        for c in 0..config.clients {
            let start = NetBody {
                pos: NetPos::snap(spread(&mut rng, config.area_m, config.origin_m)),
                ..NetBody::default()
            };
            let player = world.spawn_with(start).map_err(|e| format!("{e:?}"))?;
            let mut endpoint = Endpoint::new(u16::try_from(c).map_err(|e| e.to_string())?);
            let id = NetId::from(player);
            let mut owner = vec![NOTICE_OWNER];
            owner.extend_from_slice(&id.index.to_le_bytes());
            owner.extend_from_slice(&id.generation.to_le_bytes());
            endpoint.notice(0, owner);
            conns.push(ServerConn {
                endpoint,
                player,
                inputs: BTreeMap::new(),
                last_input: InputFrame::default(),
                missing_ticks: BTreeSet::new(),
                sent: VecDeque::new(),
                acked: None,
                priority: BTreeMap::new(),
                stats: ConnStats::default(),
            });
        }
        let mut objects = Vec::new();
        for _ in 0..config.objects {
            let path = Path {
                centre: spread(&mut rng, config.area_m, config.origin_m),
                radius: 4.0 + rng.next_f64() * 12.0,
                rate: 0.3 + rng.next_f64() * 0.5,
                phase: rng.next_f64() * std::f64::consts::TAU,
            };
            let h = world
                .spawn_with(path.body(0))
                .map_err(|e| format!("{e:?}"))?;
            objects.push((h, path));
        }
        for _ in 0..config.still {
            let body = NetBody {
                pos: NetPos::snap(spread(&mut rng, config.area_m, config.origin_m)),
                ..NetBody::default()
            };
            world.spawn_with(body).map_err(|e| format!("{e:?}"))?;
        }
        Ok(Self {
            world,
            tick: 0,
            conns,
            objects,
            history: VecDeque::new(),
            settings: config.settings.clone(),
            stats: ServerStats::default(),
        })
    }

    /// The server tick.
    #[must_use]
    pub const fn tick(&self) -> u32 {
        self.tick
    }

    /// The server's value of `id` now.
    #[must_use]
    pub fn body(&self, id: NetId) -> Option<NetBody> {
        self.world.get::<NetBody>(id.handle()?).copied()
    }

    /// Every replicated body now, by id.
    #[must_use]
    pub fn bodies(&self) -> Vec<(NetId, NetBody)> {
        let mut out = Vec::new();
        self.world
            .for_each::<NetBody>(|h, b| out.push((NetId::from(h), *b)));
        out.sort_by_key(|(id, _)| *id);
        out
    }

    /// The world at snapshot `tick`, while it is in the history.
    #[must_use]
    pub fn world_at(&self, tick: u32) -> Option<&View> {
        self.history
            .iter()
            .find(|(t, _)| *t == tick)
            .map(|(_, v)| v)
    }

    /// What the server believes connection `c` holds at snapshot `tick`.
    #[must_use]
    pub fn sent_view(&self, c: usize, tick: u32) -> Option<&View> {
        self.conns
            .get(c)?
            .sent
            .iter()
            .find(|(t, _)| *t == tick)
            .map(|(_, v)| v)
    }

    /// Counters of connection `c`.
    #[must_use]
    pub fn conn_stats(&self, c: usize) -> Option<ConnStats> {
        self.conns.get(c).map(|s| s.stats)
    }

    /// Notices not yet acknowledged on connection `c`, and the oldest age.
    #[must_use]
    pub fn notices_unacked(&self, c: usize, now_us: u64) -> (usize, f64) {
        self.conns
            .get(c)
            .map_or((0, 0.0), |s| s.endpoint.unacked(now_us))
    }

    /// Round trip of connection `c` as the server measures it.
    #[must_use]
    pub fn rtt_ms(&self, c: usize) -> f64 {
        self.conns.get(c).map_or(0.0, |s| s.endpoint.stats().rtt_ms)
    }

    fn receive(&mut self, c: usize, now_us: u64, bytes: &[u8]) {
        let Some(conn) = self.conns.get_mut(c) else {
            return;
        };
        conn.stats.bytes_up += u64::try_from(bytes.len() + UDP_IP_OVERHEAD).unwrap_or(0);
        let Ok(incoming) = conn.endpoint.receive(now_us, bytes) else {
            return;
        };
        let p = incoming.payload;
        if p.first() != Some(&BLOCK_INPUT) || p.len() < 10 {
            return;
        }
        let word = |at: usize| -> u32 {
            let b = [
                p.get(at).copied().unwrap_or(0),
                p.get(at + 1).copied().unwrap_or(0),
                p.get(at + 2).copied().unwrap_or(0),
                p.get(at + 3).copied().unwrap_or(0),
            ];
            u32::from_le_bytes(b)
        };
        let ack = word(1);
        if ack != u32::MAX && conn.acked.is_none_or(|a| ack.wrapping_sub(a) < 0x8000_0000) {
            conn.acked = Some(ack);
        }
        let newest = word(5);
        let count = usize::from(p.get(9).copied().unwrap_or(0));
        for i in 0..count {
            let at = 10 + i * INPUT_WIRE_BYTES;
            let Some(bytes) = p.get(at..at + INPUT_WIRE_BYTES) else {
                break;
            };
            let back = u32::try_from(i).unwrap_or(0);
            let tick = newest.wrapping_sub(back);
            let Ok(frame) = InputFrame::read(bytes, tick, tick) else {
                break;
            };
            if tick.wrapping_sub(self.tick) < 0x8000_0000 && tick != self.tick {
                conn.inputs.entry(tick).or_insert(frame);
            } else if conn.missing_ticks.remove(&tick) {
                conn.stats.input_late += 1;
            }
        }
    }

    fn step(&mut self) -> Result<(), String> {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        for conn in &mut self.conns {
            let input = if let Some(i) = conn.inputs.remove(&tick) {
                i
            } else {
                conn.stats.input_missing += 1;
                conn.missing_ticks.insert(tick);
                InputFrame {
                    tick,
                    ..conn.last_input
                }
            };
            conn.inputs
                .retain(|t, _| t.wrapping_sub(tick) < 0x8000_0000);
            while conn.missing_ticks.len() > 256 {
                conn.missing_ticks.pop_first();
            }
            conn.last_input = input;
            let old = *self
                .world
                .get::<NetBody>(conn.player)
                .ok_or("player body missing")?;
            let new = body::step(&old, &input);
            if new != old {
                *self
                    .world
                    .get_mut::<NetBody>(conn.player)
                    .map_err(|e| format!("{e:?}"))? = new;
            }
        }
        for (h, path) in &self.objects {
            let new = path.body(tick);
            let old = *self.world.get::<NetBody>(*h).ok_or("object body missing")?;
            if new != old {
                *self
                    .world
                    .get_mut::<NetBody>(*h)
                    .map_err(|e| format!("{e:?}"))? = new;
            }
        }
        Ok(())
    }

    /// Encode one snapshot per connection. Returns the datagrams per connection.
    fn snapshots(&mut self, now_us: u64) -> Vec<Vec<Vec<u8>>> {
        let tick = self.tick;
        let clock = self.world.clock();
        let mut all: Vec<(NetId, NetBody, u32)> = Vec::new();
        let world = &self.world;
        world.for_each::<NetBody>(|h, b| {
            all.push((NetId::from(h), *b, world.tick_of::<NetBody>(h).unwrap_or(0)));
        });
        all.sort_by_key(|(id, _, _)| *id);
        let world_view: View = all
            .iter()
            .map(|(id, b, _)| (*id, snapshot::ViewEntry { body: *b, clock }))
            .collect();
        self.history.push_back((tick, world_view));
        while self.history.len() > WORLD_HISTORY {
            self.history.pop_front();
        }
        let mut out = Vec::with_capacity(self.conns.len());
        for conn in &mut self.conns {
            let owned = NetId::from(conn.player);
            let eye = self
                .world
                .get::<NetBody>(conn.player)
                .map_or([0.0; 3], |b| b.pos.to_f64());
            let candidates: Vec<Candidate> = all
                .iter()
                .map(|(id, b, written)| {
                    let p = b.pos.to_f64();
                    let d = ((p[0] - eye[0]).powi(2) + (p[2] - eye[2]).powi(2)).sqrt();
                    let gain = 1.0 / (1.0 + d / 50.0);
                    let prio = conn.priority.entry(*id).or_insert(0.0);
                    *prio += gain;
                    Candidate {
                        id: *id,
                        body: *b,
                        written: *written,
                        priority: *prio,
                        must: *id == owned,
                    }
                })
                .collect();
            let baseline = conn
                .acked
                .and_then(|a| conn.sent.iter().find(|(t, _)| *t == a));
            let params = EncodeParams {
                tick,
                baseline_tick: baseline.map(|(t, _)| *t),
                budget_bytes: usize::try_from(self.settings.snapshot_bytes).unwrap_or(0),
                delta: self.settings.delta,
                clock,
            };
            let snapshot_every = self.settings.snapshot_every.max(1);
            match baseline {
                Some((t, _)) => {
                    conn.stats.baseline_age_sum +=
                        u64::from(tick.wrapping_sub(*t) / snapshot_every);
                }
                None => conn.stats.full_snapshots += 1,
            }
            let encoded = snapshot::encode(&params, baseline.map(|(_, v)| v), &candidates);
            for id in &encoded.written {
                if let Some(p) = conn.priority.get_mut(id) {
                    *p = 0.0;
                }
            }
            let s = encoded.stats;
            self.stats.full_form_records += u64::from(s.full_form);
            self.stats.records_deferred += u64::from(s.deferred);
            self.stats.clean_skipped += u64::from(s.clean_skipped);
            self.stats.records.push(s.records);
            if s.records > 0 {
                self.stats
                    .bits_per_record
                    .push(f64::from(s.bits) / f64::from(s.records));
            }
            conn.sent.push_back((tick, encoded.view));
            while conn.sent.len() > SNAPSHOT_HISTORY {
                conn.sent.pop_front();
            }
            let (datagrams, wire) = split(&mut conn.endpoint, now_us, tick, &encoded.payload);
            let wire_u64 = u64::try_from(wire).unwrap_or(0);
            conn.stats.bytes_down += wire_u64;
            conn.stats.snapshots += 1;
            conn.stats.datagrams_down += u64::try_from(datagrams.len()).unwrap_or(0);
            self.stats
                .snapshot_payload
                .push(u32::try_from(encoded.payload.len()).unwrap_or(u32::MAX));
            self.stats
                .snapshot_wire
                .push(u32::try_from(wire).unwrap_or(u32::MAX));
            out.push(datagrams);
        }
        out
    }
}

/// Client-side counters.
#[derive(Clone, Debug, Default)]
pub struct ClientStats {
    /// Prediction error at each reconcile, in mm (0 when the bits matched).
    pub prediction_error_mm: Vec<f64>,
    /// Reconciles whose bits did not match: restores.
    pub rollbacks: u64,
    /// Ticks replayed after restores.
    pub replayed_ticks: u64,
    /// Reconciles with bits that matched.
    pub matched: u64,
    /// Snapshots decoded.
    pub snapshots: u64,
    /// Snapshots dropped: a part lost, a baseline missing, or too old.
    pub snapshots_dropped: u64,
    /// Written records whose body differs from the server's at that tick.
    pub position_bit_mismatches: u64,
    /// Snapshots whose view checksum differs from the server's belief.
    pub checksum_mismatches: u64,
    /// Remote samples that held the last snapshot (no later one yet).
    pub interp_held: u64,
    /// Remote samples taken.
    pub interp_samples: u64,
    /// Sum of (server tick - render tick) over samples.
    pub render_delay_sum: f64,
    /// Bytes sent up, with IP and UDP headers.
    pub bytes_up: u64,
    /// Ticks run twice in one frame to catch up, or skipped to fall back.
    pub lead_adjust: u64,
}

/// A predicting, interpolating client.
pub struct Client {
    index: u16,
    endpoint: Endpoint,
    owned: Option<NetId>,
    views: VecDeque<(u32, View)>,
    parts: BTreeMap<u32, Vec<Option<Vec<u8>>>>,
    newest: Option<u32>,
    since_newest: u32,
    prediction: Option<Prediction>,
    tick: u32,
    recent: VecDeque<InputFrame>,
    seed: u64,
    replay: bool,
    decoded: Vec<(u32, Vec<NetId>)>,
    /// Counters.
    pub stats: ClientStats,
}

/// The bot's input at `tick`: run in a direction that turns every 1.5 s.
#[must_use]
pub fn bot_input(seed: u64, client: u16, tick: u32) -> InputFrame {
    let segment = u64::from(tick / 90);
    let mut rng = Rng::new(seed ^ (u64::from(client) << 32) ^ segment.wrapping_mul(0x9e37));
    let yaw = i16::from_ne_bytes(
        u16::try_from(rng.next_u64() >> 48)
            .unwrap_or(0)
            .to_ne_bytes(),
    );
    let walk = !rng.next_u64().is_multiple_of(4);
    InputFrame {
        tick,
        sequence: tick,
        move_x: 0,
        move_z: if walk { 127 } else { 0 },
        yaw,
        pitch: 0,
        buttons: u16::try_from(rng.next_u64() % 4).unwrap_or(0),
        aim_tick: tick,
    }
}

impl Client {
    fn new(index: u16, seed: u64, replay: bool) -> Self {
        Self {
            index,
            endpoint: Endpoint::new(index),
            owned: None,
            views: VecDeque::new(),
            parts: BTreeMap::new(),
            newest: None,
            since_newest: 0,
            prediction: None,
            tick: 0,
            recent: VecDeque::new(),
            seed,
            replay,
            decoded: Vec::new(),
            stats: ClientStats::default(),
        }
    }

    /// The owned body's id, once the server has said it.
    #[must_use]
    pub const fn owned(&self) -> Option<NetId> {
        self.owned
    }

    /// The newest snapshot tick decoded.
    #[must_use]
    pub const fn newest(&self) -> Option<u32> {
        self.newest
    }

    /// The client's command tick (ahead of the server).
    #[must_use]
    pub const fn tick(&self) -> u32 {
        self.tick
    }

    /// The predicted owned body now.
    #[must_use]
    pub fn predicted(&self) -> Option<NetBody> {
        self.prediction.as_ref().map(Prediction::body)
    }

    /// The predicted owned body at `tick`.
    #[must_use]
    pub fn predicted_at(&self, tick: u32) -> Option<NetBody> {
        self.prediction.as_ref().and_then(|p| p.at(tick))
    }

    /// The client's view at snapshot `tick`.
    #[must_use]
    pub fn view_at(&self, tick: u32) -> Option<&View> {
        self.views.iter().find(|(t, _)| *t == tick).map(|(_, v)| v)
    }

    /// The newest view.
    #[must_use]
    pub fn newest_view(&self) -> Option<&View> {
        self.views.back().map(|(_, v)| v)
    }

    /// Round trip as the client measures it.
    #[must_use]
    pub fn rtt_ms(&self) -> f64 {
        self.endpoint.stats().rtt_ms
    }

    /// Round-trip variation as the client measures it.
    #[must_use]
    pub fn jitter_ms(&self) -> f64 {
        self.endpoint.stats().jitter_ms
    }

    /// The render tick for remote bodies now.
    #[must_use]
    pub fn render_tick(&self, interp_ticks: u32) -> Option<f64> {
        let newest = self.newest?;
        Some(interp::render_tick(
            newest.wrapping_add(self.since_newest),
            0.0,
            interp_ticks,
        ))
    }

    /// Sample a remote body at the render tick.
    #[must_use]
    pub fn sample(&self, id: NetId, interp_ticks: u32) -> Option<interp::Sample> {
        interp::sample(&self.views, id, self.render_tick(interp_ticks)?)
    }

    fn receive(&mut self, now_us: u64, bytes: &[u8], lead: u32) {
        let Ok(incoming) = self.endpoint.receive(now_us, bytes) else {
            return;
        };
        for n in incoming.notices {
            if n.first() == Some(&NOTICE_OWNER) && n.len() >= 9 {
                let w = |a: usize| {
                    u32::from_le_bytes([
                        n.get(a).copied().unwrap_or(0),
                        n.get(a + 1).copied().unwrap_or(0),
                        n.get(a + 2).copied().unwrap_or(0),
                        n.get(a + 3).copied().unwrap_or(0),
                    ])
                };
                self.owned = Some(NetId {
                    index: w(1),
                    generation: w(5),
                });
            }
        }
        let p = incoming.payload;
        if p.first() != Some(&BLOCK_SNAPSHOT) || p.len() < 9 {
            return;
        }
        let tick = u32::from_le_bytes([
            p.get(1).copied().unwrap_or(0),
            p.get(2).copied().unwrap_or(0),
            p.get(3).copied().unwrap_or(0),
            p.get(4).copied().unwrap_or(0),
        ]);
        let part = usize::from(p.get(5).copied().unwrap_or(0));
        let count = usize::from(p.get(6).copied().unwrap_or(0));
        let len = usize::from(u16::from_le_bytes([
            p.get(7).copied().unwrap_or(0),
            p.get(8).copied().unwrap_or(0),
        ]));
        let Some(body) = p.get(9..9 + len) else {
            return;
        };
        if self
            .newest
            .is_some_and(|n| tick.wrapping_sub(n) >= 0x8000_0000 || tick == n)
        {
            return;
        }
        let slots = self.parts.entry(tick).or_insert_with(|| vec![None; count]);
        if let Some(slot) = slots.get_mut(part) {
            *slot = Some(body.to_vec());
        }
        if slots.iter().any(Option::is_none) {
            return;
        }
        let payload: Vec<u8> = slots.iter().flatten().flatten().copied().collect();
        self.parts
            .retain(|t, _| t.wrapping_sub(tick) < 0x8000_0000 && *t != tick);
        self.apply(&payload, lead);
    }

    fn apply(&mut self, payload: &[u8], lead: u32) {
        let Ok((tick, base)) = snapshot::peek(payload) else {
            self.stats.snapshots_dropped += 1;
            return;
        };
        let baseline = base.and_then(|b| self.view_at(b));
        let Ok(decoded) = snapshot::decode(payload, baseline) else {
            self.stats.snapshots_dropped += 1;
            return;
        };
        self.stats.snapshots += 1;
        self.newest = Some(tick);
        self.since_newest = 0;
        let owned_body = self
            .owned
            .and_then(|id| decoded.view.get(&id).map(|e| e.body));
        self.decoded.push((tick, decoded.written));
        self.views.push_back((tick, decoded.view));
        while self.views.len() > SNAPSHOT_HISTORY {
            self.views.pop_front();
        }
        let Some(server) = owned_body else {
            return;
        };
        match self.prediction.as_mut() {
            None => {
                let mut p = Prediction::new(tick, server);
                p.set_replay(self.replay);
                // Fill the ticks up to the lead with idle input, as the server will.
                for t in 1..=lead {
                    let input = InputFrame {
                        tick: tick.wrapping_add(t),
                        sequence: tick.wrapping_add(t),
                        ..InputFrame::default()
                    };
                    p.step(input);
                    self.recent.push_back(input);
                }
                self.tick = tick.wrapping_add(lead);
                self.prediction = Some(p);
            }
            Some(p) => {
                let r = p.reconcile(tick, server);
                if !r.missing {
                    self.stats.prediction_error_mm.push(r.error_mm);
                    if r.matched {
                        self.stats.matched += 1;
                    } else {
                        self.stats.rollbacks += 1;
                        self.stats.replayed_ticks += u64::from(r.replayed);
                    }
                }
            }
        }
    }

    /// Ticks the command tick runs ahead of the newest snapshot (plus the
    /// ticks since it arrived): the snapshot's age on the way down, the
    /// input's trip up, twice the jitter, one packet interval (so one lost
    /// packet's inputs still arrive in time in the next one), and one tick.
    fn lead_ticks(&self, snapshot_every: u32) -> u32 {
        let s = self.endpoint.stats();
        let ms = s.rtt_ms + 2.0 * s.jitter_ms;
        let ticks = crate::f64_to_i64((ms * f64::from(SIM_HZ) / 1000.0).ceil());
        u32::try_from(ticks.max(0)).unwrap_or(0) + snapshot_every + 1
    }

    fn run_ticks(&mut self, snapshot_every: u32) {
        let Some(newest) = self.newest else {
            return;
        };
        self.since_newest += 1;
        if self.prediction.is_none() {
            return;
        }
        let target = newest
            .wrapping_add(self.since_newest)
            .wrapping_add(self.lead_ticks(snapshot_every));
        let gap = i64::from(target) - i64::from(self.tick);
        let runs = if gap > 3 {
            self.stats.lead_adjust += 1;
            2
        } else if gap < -3 {
            self.stats.lead_adjust += 1;
            0
        } else {
            1
        };
        for _ in 0..runs {
            self.tick = self.tick.wrapping_add(1);
            let input = bot_input(self.seed, self.index, self.tick);
            if let Some(p) = self.prediction.as_mut() {
                p.step(input);
            }
            self.recent.push_back(input);
        }
        while self.recent.len() > 16 {
            self.recent.pop_front();
        }
    }

    fn packet(&mut self, now_us: u64, redundancy: u32) -> Vec<u8> {
        let mut block = vec![BLOCK_INPUT];
        block.extend_from_slice(&self.newest.unwrap_or(u32::MAX).to_le_bytes());
        let newest_input = self.recent.back().map_or(0, |i| i.tick);
        block.extend_from_slice(&newest_input.to_le_bytes());
        let take = usize::try_from(redundancy).unwrap_or(4);
        let frames: Vec<&InputFrame> = self.recent.iter().rev().take(take).collect();
        block.push(u8::try_from(frames.len()).unwrap_or(0));
        for f in frames {
            f.write(&mut block);
        }
        let d = self.endpoint.build(now_us, &block);
        self.stats.bytes_up += u64::try_from(d.len() + UDP_IP_OVERHEAD).unwrap_or(0);
        d
    }
}

/// One server and N clients in one process.
pub struct Session {
    config: SessionConfig,
    server: Server,
    clients: Vec<Client>,
    down: Vec<MemLink>,
    up: Vec<MemLink>,
    clock: TickClock,
    ticks: u32,
}

fn link_for(settings: &NetSettings, salt: u64) -> LinkConfig {
    LinkConfig {
        latency_ms: settings.link_latency_ms,
        jitter_ms: settings.link_jitter_ms,
        loss_pct: settings.link_loss_pct,
        seed: settings
            .link_seed
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .wrapping_add(salt),
    }
}

impl Session {
    /// Build the server, the clients, and two links per client.
    ///
    /// # Errors
    ///
    /// More than 65 536 clients, or the ECS refuses a body.
    pub fn new(config: SessionConfig) -> Result<Self, String> {
        let server = Server::new(&config)?;
        let mut clients = Vec::new();
        let mut down = Vec::new();
        let mut up = Vec::new();
        for c in 0..config.clients {
            let index = u16::try_from(c).map_err(|e| e.to_string())?;
            clients.push(Client::new(index, config.seed, config.replay));
            down.push(MemLink::new(link_for(&config.settings, u64::from(c) * 2)));
            up.push(MemLink::new(link_for(
                &config.settings,
                u64::from(c) * 2 + 1,
            )));
        }
        Ok(Self {
            config,
            server,
            clients,
            down,
            up,
            clock: TickClock::new(8),
            ticks: 0,
        })
    }

    /// The configuration.
    #[must_use]
    pub const fn config(&self) -> &SessionConfig {
        &self.config
    }

    /// The server.
    #[must_use]
    pub const fn server(&self) -> &Server {
        &self.server
    }

    /// The clients.
    #[must_use]
    pub fn clients(&self) -> &[Client] {
        &self.clients
    }

    /// The uplink of client `c` (client to server).
    pub fn uplink(&mut self, c: usize) -> Option<&mut MemLink> {
        self.up.get_mut(c)
    }

    /// The downlink of client `c` (server to client).
    pub fn downlink(&mut self, c: usize) -> Option<&mut MemLink> {
        self.down.get_mut(c)
    }

    /// Link counters of client `c`: down, then up.
    #[must_use]
    pub fn link_stats(&self, c: usize) -> Option<(crate::link::LinkStats, crate::link::LinkStats)> {
        Some((self.down.get(c)?.stats(), self.up.get(c)?.stats()))
    }

    /// Virtual time now, in microseconds.
    #[must_use]
    pub fn now_us(&self) -> u64 {
        u64::from(self.ticks) * 1_000_000 / u64::from(SIM_HZ)
    }

    /// Ticks run.
    #[must_use]
    pub const fn ticks(&self) -> u32 {
        self.ticks
    }

    /// Seconds of virtual time run.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        f64::from(self.ticks) / f64::from(SIM_HZ)
    }

    /// Ticks the frame clock dropped because a frame was too long.
    #[must_use]
    pub const fn ticks_behind(&self) -> u64 {
        self.clock.ticks_behind()
    }

    /// Run one frame of real time `dt`: every tick it holds.
    ///
    /// # Errors
    ///
    /// The server lost a body.
    pub fn frame(&mut self, dt: Duration) -> Result<u32, String> {
        let n = self.clock.advance(dt);
        for _ in 0..n {
            self.tick_once()?;
        }
        Ok(n)
    }

    /// Run `n` ticks.
    ///
    /// # Errors
    ///
    /// The server lost a body.
    pub fn run_ticks(&mut self, n: u32) -> Result<(), String> {
        for _ in 0..n {
            self.tick_once()?;
        }
        Ok(())
    }

    fn tick_once(&mut self) -> Result<(), String> {
        self.ticks += 1;
        let now = self.now_us();
        let every = self.config.settings.snapshot_every.max(1);
        let started = Instant::now();
        for (c, link) in self.up.iter_mut().enumerate() {
            for d in link.receive(now) {
                self.server.receive(c, now, &d);
            }
        }
        self.server.step()?;
        if self.server.tick.is_multiple_of(every) {
            let out = self.server.snapshots(now);
            for (c, datagrams) in out.into_iter().enumerate() {
                if let Some(link) = self.down.get_mut(c) {
                    for d in datagrams {
                        link.send(now, d);
                    }
                }
            }
        }
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        self.server.stats.tick_ms.push(ms);
        let interp_ticks = self.config.settings.interp_ticks;
        for (c, client) in self.clients.iter_mut().enumerate() {
            let lead = client.lead_ticks(every);
            if let Some(link) = self.down.get_mut(c) {
                for d in link.receive(now) {
                    client.receive(now, &d, lead);
                }
            }
            for (tick, written) in std::mem::take(&mut client.decoded) {
                Self::check(&self.server, c, client, tick, &written);
            }
            client.run_ticks(every);
            if self.ticks.is_multiple_of(every) {
                let d = client.packet(now, self.config.settings.input_redundancy);
                if let Some(link) = self.up.get_mut(c) {
                    link.send(now, d);
                }
            }
            Self::sample_remotes(&self.server, client, interp_ticks);
        }
        Ok(())
    }

    fn check(server: &Server, c: usize, client: &mut Client, tick: u32, written: &[NetId]) {
        let Some(view) = client.view_at(tick) else {
            return;
        };
        let mut mismatches = 0;
        if let Some(truth) = server.world_at(tick) {
            for id in written {
                let theirs = truth.get(id).map(|e| e.body);
                if view.get(id).map(|e| e.body) != theirs {
                    mismatches += 1;
                }
            }
        }
        let checksum_bad = server
            .sent_view(c, tick)
            .is_some_and(|sent| snapshot::checksum(sent) != snapshot::checksum(view));
        client.stats.position_bit_mismatches += mismatches;
        if checksum_bad {
            client.stats.checksum_mismatches += 1;
        }
    }

    fn sample_remotes(server: &Server, client: &mut Client, interp_ticks: u32) {
        let Some(t) = client.render_tick(interp_ticks) else {
            return;
        };
        let Some(view) = client.newest_view() else {
            return;
        };
        let owned = client.owned;
        let ids: Vec<NetId> = view
            .keys()
            .filter(|id| Some(**id) != owned)
            .take(16)
            .copied()
            .collect();
        let mut held = 0;
        let mut taken = 0u32;
        for id in ids {
            if let Some(s) = interp::sample(&client.views, id, t) {
                taken += 1;
                if s.held {
                    held += 1;
                }
            }
        }
        client.stats.interp_samples += u64::from(taken);
        client.stats.interp_held += held;
        client.stats.render_delay_sum += (f64::from(server.tick) - t) * f64::from(taken);
    }

    /// FNV-1a of every server body now.
    #[must_use]
    pub fn server_checksum(&self) -> u64 {
        let view: View = self
            .server
            .bodies()
            .into_iter()
            .map(|(id, body)| (id, snapshot::ViewEntry { body, clock: 0 }))
            .collect();
        snapshot::checksum(&view)
    }
}
