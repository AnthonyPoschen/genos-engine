//! Authoritative game sessions over UDP or a local link.
use crate::NetId;
/// Maximum opaque application bytes per reliable event.
pub const MAX_ACTION_BYTES: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub scope: Scope,
    pub tick: u32,
    pub actor: NetId,
    pub sequence: u32,
    pub kind: u16,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// A one-time notice to all connected peers.
    Global,
    /// A one-time event only for the peer controlling the actor.
    Owner,
    /// Recipients within the radius at the next publication.
    Regional {
        center: crate::NetPos,
        radius_m: u16,
    },
    /// Recipients currently subscribed to the actor.
    Object,
    /// Retain the latest value per (actor, kind) for new subscribers.
    Configuration,
}
pub mod client;
pub mod interest;
pub mod physics;
pub mod transport;
use crate::channel::Endpoint;
use crate::replay::ReplayWriter;
use crate::snapshot::View;
use crate::{ConnectionId, InputFrame, NetBody, NetSettings, SIM_HZ};
use interest::SpatialFrame;
use physics::Physics;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Write;

const REFRESH_SECONDS: u32 = 5;
const MAX_PENDING: usize = 1024;
const MAX_TRANSIENT: usize = 16;
const BLOCK_TRANSIENT: u8 = 3;
// Six header bytes plus a length and an owner action header per record.
const _: () = assert!(
    6 + 21 * MAX_TRANSIENT + MAX_ACTION_BYTES + crate::channel::HEADER_BYTES < crate::MTU_BYTES
);
type Packets = Vec<(ConnectionId, Vec<Vec<u8>>)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub sender: ConnectionId,
    pub owner: NetId,
    pub received_tick: u32,
    pub kind: u16,
    pub data: Vec<u8>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Stats {
    pub snapshots: u64,
    pub full: u64,
    pub deferred: u64,
    pub bytes: u64,
    pub encoders: usize,
    pub disconnected: u64,
}

struct Peer {
    id: ConnectionId,
    owner: NetId,
    endpoint: Endpoint,
    ack: Option<u32>,
    sent: VecDeque<(u32, View)>,
    seen: BTreeMap<NetId, u32>,
    required: BTreeSet<NetId>,
    input: Option<InputFrame>,
    last_input: Option<u32>,
    requests: Vec<Request>,
    transient: Vec<Action>,
    configurations: BTreeMap<(NetId, u16), u32>,
}

impl Peer {
    fn receive(&mut self, tick: u32, now: u64, packet: &[u8]) -> Result<(), String> {
        if packet.len() > crate::MTU_BYTES {
            return Err("oversized packet".into());
        }
        let incoming = self.endpoint.receive(now, packet)?;
        let (ack, input) = client::decode_input(&incoming.payload)?;
        if !incoming.duplicate {
            match ack {
                Some(t)
                    if self.sent.iter().any(|(k, _)| *k == t)
                        && self.ack.is_none_or(|old| t.wrapping_sub(old) < 1 << 31) =>
                {
                    self.ack = Some(t);
                    while self.sent.front().is_some_and(|(old, _)| *old != t) {
                        self.sent.pop_front();
                    }
                }
                None => self.ack = None,
                _ => {}
            }
            if let Some(frame) = input {
                let delta = frame.tick.wrapping_sub(tick).cast_signed();
                if delta.unsigned_abs() <= SIM_HZ
                    && self.last_input.is_none_or(|prev| {
                        (1..1 << 31).contains(&frame.sequence.wrapping_sub(prev))
                    })
                {
                    self.last_input = Some(frame.sequence);
                    self.input = Some(frame);
                }
            }
        }
        for notice in incoming.notices {
            let (kind, data) = client::decode_request(&notice)?;
            if self.requests.len() >= MAX_PENDING {
                return Err("request backlog full".into());
            }
            self.requests.push(Request {
                sender: self.id,
                owner: self.owner,
                received_tick: tick,
                kind,
                data,
            });
        }
        Ok(())
    }
}

/// The game owns the meaning of input and actions. The server owns clocks,
/// delivery, physics integration and the ordered replay stream.
pub struct Server<W> {
    settings: NetSettings,
    world: BTreeMap<NetId, NetBody>,
    peers: Vec<Peer>,
    next_id: u16,
    tick: u32,
    elapsed_ticks: u64,
    sequence: u32,
    pending: Vec<Action>,
    events: Vec<Action>,
    configurations: BTreeMap<(NetId, u16), Action>,
    replay: ReplayWriter<W>,
    pub physics: Physics,
    pub stats: Stats,
}

impl<W: Write> Server<W> {
    /// # Errors
    /// Rejects invalid limits or a replay destination that cannot be opened.
    pub fn new(settings: NetSettings, writer: W) -> Result<Self, String> {
        NetSettings::parse(&settings.to_text())?;
        if settings.max_relevant > 4096 {
            return Err("max_relevant exceeds snapshot part capacity (4096)".into());
        }
        Ok(Self {
            settings,
            world: BTreeMap::new(),
            peers: Vec::new(),
            next_id: 0,
            tick: 0,
            elapsed_ticks: 0,
            sequence: 0,
            pending: Vec::new(),
            events: Vec::new(),
            configurations: BTreeMap::new(),
            replay: ReplayWriter::new(writer)?,
            physics: Physics::default(),
            stats: Stats::default(),
        })
    }

    #[must_use]
    pub fn now_us(&self) -> u64 {
        self.elapsed_ticks * 1_000_000 / u64::from(SIM_HZ)
    }
    #[must_use]
    pub const fn tick(&self) -> u32 {
        self.tick
    }
    #[must_use]
    pub fn has_capacity(&self) -> bool {
        self.next_id < u16::MAX
            && self.peers.len() < usize::try_from(self.settings.max_players).unwrap_or(0)
    }
    #[must_use]
    pub fn owner(&self, id: ConnectionId) -> Option<NetId> {
        self.peer_index(id).ok().map(|i| self.peers[i].owner)
    }
    /// Connected player bodies in connection order.
    pub fn owners(&self) -> impl Iterator<Item = NetId> + '_ {
        self.peers.iter().map(|p| p.owner)
    }

    /// Whether the next simulation step will emit a snapshot.
    #[must_use]
    pub fn snapshot_due(&self) -> bool {
        self.tick
            .wrapping_add(1)
            .is_multiple_of(self.settings.snapshot_every)
    }

    /// Offer a cosmetic action to one owner for the next snapshot. Never
    /// replay or retransmit it. The first 16 actions sharing a total of
    /// 512 application bytes fit. Excess actions expire without delivery.
    ///
    /// # Errors
    /// The owner has no connected peer or one action exceeds 512 bytes.
    pub fn publish_transient(
        &mut self,
        owner: NetId,
        kind: u16,
        data: Vec<u8>,
    ) -> Result<(), String> {
        if data.len() > MAX_ACTION_BYTES {
            return Err("transient action exceeds payload limit".into());
        }
        let peer = self
            .peers
            .iter_mut()
            .find(|p| p.owner == owner)
            .ok_or("unknown transient owner")?;
        let used: usize = peer.transient.iter().map(|a| a.data.len()).sum();
        if peer.transient.len() < MAX_TRANSIENT && used + data.len() <= MAX_ACTION_BYTES {
            self.sequence = self.sequence.wrapping_add(1);
            peer.transient.push(Action {
                actor: owner,
                scope: Scope::Owner,
                tick: self.tick.wrapping_add(1),
                sequence: self.sequence,
                kind,
                data,
            });
        }
        Ok(())
    }

    #[must_use]
    pub fn bodies(&self) -> &BTreeMap<NetId, NetBody> {
        &self.world
    }
    pub fn body_mut(&mut self, id: NetId) -> Option<&mut NetBody> {
        self.world.get_mut(&id)
    }

    /// # Errors
    /// A live entity already occupies this slot, or its identity is invalid.
    pub fn insert(&mut self, id: NetId, body: NetBody) -> Result<(), String> {
        if id.handle().is_none()
            || self
                .world
                .range(
                    NetId {
                        index: id.index,
                        generation: 0,
                    }..,
                )
                .next()
                .is_some_and(|(other, _)| other.index == id.index)
        {
            return Err(format!("invalid or occupied entity {id}"));
        }
        self.world.insert(id, body);
        Ok(())
    }

    pub fn remove(&mut self, id: NetId) -> bool {
        if self.world.remove(&id).is_none() {
            return false;
        }
        self.physics.unbind(id);
        for peer in &mut self.peers {
            peer.required.remove(&id);
        }
        self.peers.retain(|peer| peer.owner != id);
        self.configurations.retain(|(actor, _), _| *actor != id);
        true
    }

    /// Replace the application's required objects for this connection.
    /// The controlled body is always included.
    ///
    /// # Errors
    /// Unknown peer or entity, or the list exceeds the interest cap.
    pub fn set_required(&mut self, connection: ConnectionId, ids: &[NetId]) -> Result<(), String> {
        let peer = self.peer_index(connection)?;
        let mut required = BTreeSet::from([self.peers[peer].owner]);
        for id in ids {
            if !self.world.contains_key(id) {
                return Err(format!("missing required body {id}"));
            }
            required.insert(*id);
            if required.len() > usize::try_from(self.settings.max_relevant).unwrap_or(0) {
                return Err("too many required objects".into());
            }
        }
        self.peers[peer].required = required;
        Ok(())
    }

    fn peer_index(&self, id: ConnectionId) -> Result<usize, String> {
        self.peers
            .binary_search_by_key(&id, |p| p.id)
            .map_err(|_| "unknown connection".to_string())
    }

    /// # Errors
    /// No free slot, missing owner, or control already granted.
    pub fn connect(&mut self, owner: NetId) -> Result<ConnectionId, String> {
        if !self.has_capacity()
            || !self.world.contains_key(&owner)
            || self.peers.iter().any(|p| p.owner == owner)
        {
            return Err("capacity or owner unavailable".into());
        }
        self.next_id += 1;
        let id = ConnectionId(self.next_id);
        self.peers.push(Peer {
            id,
            owner,
            endpoint: Endpoint::new(id.0),
            ack: None,
            sent: VecDeque::new(),
            seen: BTreeMap::new(),
            required: BTreeSet::from([owner]),
            input: None,
            last_input: None,
            requests: Vec::new(),
            transient: Vec::new(),
            configurations: BTreeMap::new(),
        });
        Ok(id)
    }

    pub fn disconnect(&mut self, id: ConnectionId) -> Option<NetId> {
        let at = self.peer_index(id).ok()?;
        Some(self.peers.remove(at).owner)
    }

    /// # Errors
    /// Unknown connection, malformed packet or excessive request backlog.
    pub fn receive(&mut self, id: ConnectionId, packet: &[u8]) -> Result<(), String> {
        let now = self.now_us();
        let index = self.peer_index(id)?;
        self.peers[index].receive(self.tick, now, packet)
    }

    pub fn take_requests(&mut self) -> Vec<Request> {
        self.peers
            .iter_mut()
            .flat_map(|p| p.requests.drain(..))
            .collect()
    }

    pub fn take_inputs(&mut self) -> Vec<(ConnectionId, NetId, InputFrame)> {
        self.peers
            .iter_mut()
            .filter_map(|p| p.input.take().map(|v| (p.id, p.owner, v)))
            .collect()
    }

    /// Publish a game-approved event at the next tick. Configuration replaces
    /// the retained value for (actor, kind), including for future subscribers.
    ///
    /// # Errors
    /// The actor is missing, the payload is too large or the queue is full.
    pub fn publish(
        &mut self,
        actor: NetId,
        scope: Scope,
        kind: u16,
        data: Vec<u8>,
    ) -> Result<(), String> {
        if !self.world.contains_key(&actor)
            || data.len() > MAX_ACTION_BYTES
            || self.pending.len() >= MAX_PENDING
        {
            return Err("invalid event actor, size or backlog".into());
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.pending.push(Action {
            scope,
            tick: self.tick.wrapping_add(1),
            actor,
            sequence: self.sequence,
            kind,
            data,
        });
        Ok(())
    }

    /// # Errors
    /// A replay write, physics step or snapshot worker failed. Stop this session.
    pub fn step(&mut self) -> Result<Packets, String> {
        self.tick = self.tick.wrapping_add(1);
        self.elapsed_ticks += 1;
        self.physics.step(&mut self.world)?;
        self.replay.record(self.tick, &self.world, &self.pending)?;
        for action in self.pending.drain(..) {
            if action.scope == Scope::Configuration && self.world.contains_key(&action.actor) {
                self.configurations
                    .insert((action.actor, action.kind), action.clone());
            }
            self.events.push(action);
        }
        if self.tick.is_multiple_of(SIM_HZ) {
            self.flush()?;
        }
        if !self.tick.is_multiple_of(self.settings.snapshot_every) {
            return Ok(Vec::new());
        }
        let pass = Pass {
            tick: self.tick,
            now: self.now_us(),
            settings: &self.settings,
            world: &self.world,
            frame: SpatialFrame::new(self.tick, &self.world),
            events: &self.events,
            configurations: &self.configurations,
        };
        let out = pass.deliver(&mut self.peers, &mut self.stats)?;
        self.events.clear();
        self.peers
            .retain(|p| p.endpoint.unacked(0).0 <= MAX_PENDING);
        Ok(out)
    }

    /// # Errors
    /// The replay destination could not flush its buffer.
    pub fn flush(&mut self) -> Result<(), String> {
        self.replay.flush()
    }
}
mod delivery;
use delivery::Pass;
