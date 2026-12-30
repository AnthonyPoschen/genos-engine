use std::collections::{BTreeMap, VecDeque};

use super::{Action, Scope, MAX_ACTION_BYTES};
use crate::channel::Endpoint;
use crate::snapshot::{self, View};
use crate::{
    ConnectionId, InputFrame, NetId, NetPos, INPUT_WIRE_BYTES, MTU_BYTES, SNAPSHOT_HISTORY,
};

const BLOCK_SNAPSHOT: u8 = 1;
const BLOCK_INPUT: u8 = 2;
const MAX_PENDING_REQUESTS: usize = 256;

pub struct Client {
    endpoint: Endpoint,
    parts: BTreeMap<u32, Vec<Option<Vec<u8>>>>,
    views: VecDeque<(u32, View)>,
    actions: Vec<Action>,
    configuration: BTreeMap<(NetId, u16), Action>,
    refreshing: bool,
    resyncs: u64,
}

fn newer(tick: u32, previous: u32) -> bool {
    (1..0x8000_0000).contains(&tick.wrapping_sub(previous))
}

impl Client {
    #[must_use]
    pub fn new(connection: ConnectionId) -> Self {
        Self {
            endpoint: Endpoint::new(connection.0),
            parts: BTreeMap::new(),
            views: VecDeque::new(),
            actions: Vec::new(),
            configuration: BTreeMap::new(),
            refreshing: false,
            resyncs: 0,
        }
    }

    #[must_use]
    pub fn view(&self) -> Option<(u32, &View)> {
        self.views.back().map(|(tick, view)| (*tick, view))
    }

    #[must_use]
    pub fn resyncs(&self) -> u64 {
        self.resyncs
    }

    /// Latest reliable value while this generation is in the verified view.
    #[must_use]
    pub fn configuration(&self, actor: NetId, kind: u16) -> Option<&[u8]> {
        self.view()?.1.get(&actor)?;
        self.configuration
            .get(&(actor, kind))
            .map(|a| a.data.as_slice())
    }

    pub fn take_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }

    /// # Errors
    /// The request exceeds the payload limit or the send queue is full.
    pub fn queue_action(&mut self, now_us: u64, kind: u16, data: Vec<u8>) -> Result<(), String> {
        if data.len() > MAX_ACTION_BYTES {
            return Err("action exceeds payload limit".into());
        }
        if self.endpoint.unacked(now_us).0 >= MAX_PENDING_REQUESTS {
            return Err("action queue full".into());
        }
        let mut request = kind.to_le_bytes().to_vec();
        request.extend(data);
        self.endpoint.notice(now_us, request);
        Ok(())
    }

    pub fn send(&mut self, now_us: u64, input: Option<InputFrame>) -> Vec<u8> {
        let ack = self.view().filter(|_| !self.refreshing);
        let mut block = vec![BLOCK_INPUT, u8::from(ack.is_some())];
        if let Some((tick, _)) = ack {
            block.extend(tick.to_le_bytes());
        }
        if let Some(frame) = input {
            block.extend(frame.tick.to_le_bytes());
            block.extend(frame.sequence.to_le_bytes());
            frame.write(&mut block);
        }
        self.endpoint.build(now_us, &block)
    }

    /// # Errors
    /// The datagram belongs to another connection, is malformed or needs a missing baseline.
    pub fn receive(&mut self, now_us: u64, datagram: &[u8]) -> Result<(), String> {
        if datagram.len() > MTU_BYTES {
            return Err("datagram exceeds MTU".into());
        }
        let incoming = self.endpoint.receive(now_us, datagram)?;
        for notice in incoming.notices {
            let action = decode_action(&notice)?;
            if action.scope == Scope::Configuration {
                let key = (action.actor, action.kind);
                if self.configuration.get(&key) == Some(&action) {
                    continue;
                }
                self.configuration.insert(key, action.clone());
            }
            self.actions.push(action);
        }
        let mut payload = incoming.payload.as_slice();
        if let [super::BLOCK_TRANSIENT, count, tail @ ..] = payload {
            if usize::from(*count) > super::MAX_TRANSIENT {
                return Err("invalid transient count".into());
            }
            payload = tail;
            let snapshot_tick = read_word(&mut payload)?;
            let mut remaining = MAX_ACTION_BYTES;
            for _ in 0..*count {
                let size = usize::from(u16::from_le_bytes(read_bytes(&mut payload)?));
                let (record, rest) = payload
                    .split_at_checked(size)
                    .ok_or("short transient action")?;
                payload = rest;
                let action = decode_action(record)?;
                if action.scope != Scope::Owner || action.data.len() > remaining {
                    return Err("invalid transient action".into());
                }
                remaining -= action.data.len();
                if !incoming.duplicate
                    && self
                        .view()
                        .is_none_or(|(tick, _)| !newer(tick, snapshot_tick))
                {
                    self.actions.push(action);
                }
            }
        }
        if payload.is_empty() {
            return Ok(());
        }
        let Some((&[BLOCK_SNAPSHOT, a, b, c, d, part, count, lo, hi], body)) =
            payload.split_first_chunk::<9>()
        else {
            return Err("invalid snapshot header".into());
        };
        let tick = u32::from_le_bytes([a, b, c, d]);
        if part >= count
            || body.is_empty()
            || body.len() != usize::from(u16::from_le_bytes([lo, hi]))
        {
            return Err("invalid snapshot part".into());
        }
        if self.view().is_some_and(|(last, _)| !newer(tick, last)) {
            return Ok(());
        }
        if self.parts.len() >= SNAPSHOT_HISTORY && !self.parts.contains_key(&tick) {
            let oldest = self
                .parts
                .keys()
                .copied()
                .reduce(|x, y| if newer(x, y) { y } else { x });
            if let Some(old) = oldest {
                if !newer(tick, old) {
                    return Ok(());
                }
                self.parts.remove(&old);
            }
        }
        let slots = self
            .parts
            .entry(tick)
            .or_insert_with(|| vec![None; usize::from(count)]);
        if slots.len() != usize::from(count) {
            return Err("inconsistent snapshot part count".into());
        }
        slots[usize::from(part)] = Some(body.to_vec());
        if slots.iter().any(Option::is_none) {
            return Ok(());
        }
        let payload: Vec<u8> = slots.iter().flatten().flatten().copied().collect();
        self.parts.remove(&tick);
        if let Err(error) = self.apply(tick, &payload) {
            if !self.refreshing {
                self.resyncs += 1;
                self.refreshing = true;
            }
            return Err(error);
        }
        Ok(())
    }

    fn apply(&mut self, tick: u32, mut payload: &[u8]) -> Result<(), String> {
        let checksum = u64::from_le_bytes(read_bytes(&mut payload)?);
        let (encoded_tick, base) = snapshot::peek(payload)?;
        if self.refreshing && base.is_some() {
            return Ok(());
        }
        if encoded_tick != tick {
            return Err("snapshot ticks disagree".into());
        }
        let baseline = self
            .views
            .iter()
            .find(|(t, _)| Some(*t) == base)
            .map(|(_, v)| v);
        let decoded = snapshot::decode(payload, baseline)?;
        if snapshot::checksum(&decoded.view) != checksum {
            return Err("snapshot checksum mismatch".into());
        }
        self.refreshing = false;
        self.parts.retain(|t, _| newer(*t, tick));
        self.configuration
            .retain(|(actor, _), a| decoded.view.contains_key(actor) || newer(a.tick, tick));
        self.views.push_back((tick, decoded.view));
        if self.views.len() > SNAPSHOT_HISTORY {
            self.views.pop_front();
        }
        Ok(())
    }
}

fn read_bytes<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], String> {
    let (word, rest) = bytes.split_first_chunk::<N>().ok_or("truncated word")?;
    *bytes = rest;
    Ok(*word)
}

fn read_word(bytes: &mut &[u8]) -> Result<u32, String> {
    Ok(u32::from_le_bytes(read_bytes(bytes)?))
}

pub(super) fn decode_input(payload: &[u8]) -> Result<(Option<u32>, Option<InputFrame>), String> {
    let [BLOCK_INPUT, present, tail @ ..] = payload else {
        return Err("invalid input header".into());
    };
    let mut rest = tail;
    let ack = match present {
        0 => None,
        1 => Some(read_word(&mut rest)?),
        _ => return Err("invalid snapshot acknowledgement".into()),
    };
    if rest.is_empty() {
        return Ok((ack, None));
    }
    let tick = read_word(&mut rest)?;
    let sequence = read_word(&mut rest)?;
    if rest.len() != INPUT_WIRE_BYTES {
        return Err("invalid input length".into());
    }
    Ok((ack, Some(InputFrame::read(rest, tick, sequence)?)))
}

pub(super) fn decode_request(bytes: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let (kind, data) = bytes
        .split_first_chunk::<2>()
        .ok_or("missing action kind")?;
    if data.len() > MAX_ACTION_BYTES {
        return Err("action exceeds payload limit".into());
    }
    Ok((u16::from_le_bytes(*kind), data.to_vec()))
}

pub(crate) const MAX_ENCODED_ACTION: usize = 19 + 26 + MAX_ACTION_BYTES;

pub(crate) fn encode_action(action: &Action) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(MAX_ENCODED_ACTION - MAX_ACTION_BYTES + action.data.len());
    bytes.extend(action.actor.index.to_le_bytes());
    bytes.extend(action.actor.generation.to_le_bytes());
    bytes.extend(action.sequence.to_le_bytes());
    bytes.extend(action.tick.to_le_bytes());
    match action.scope {
        Scope::Global => bytes.push(0),
        Scope::Regional { center, radius_m } => {
            bytes.push(1);
            bytes.extend(center.x.to_le_bytes());
            bytes.extend(center.y.to_le_bytes());
            bytes.extend(center.z.to_le_bytes());
            bytes.extend(radius_m.to_le_bytes());
        }
        Scope::Object => bytes.push(2),
        Scope::Configuration => bytes.push(3),
        Scope::Owner => bytes.push(4),
    }
    bytes.extend(action.kind.to_le_bytes());
    bytes.extend_from_slice(&action.data);
    bytes
}

pub(crate) fn decode_action(mut bytes: &[u8]) -> Result<Action, String> {
    let actor = NetId {
        index: read_word(&mut bytes)?,
        generation: read_word(&mut bytes)?,
    };
    let sequence = read_word(&mut bytes)?;
    let tick = read_word(&mut bytes)?;
    let scope = match read_bytes(&mut bytes)? {
        [0] => Scope::Global,
        [1] => Scope::Regional {
            center: NetPos {
                x: i64::from_le_bytes(read_bytes(&mut bytes)?),
                y: i64::from_le_bytes(read_bytes(&mut bytes)?),
                z: i64::from_le_bytes(read_bytes(&mut bytes)?),
            },
            radius_m: u16::from_le_bytes(read_bytes(&mut bytes)?),
        },
        [2] => Scope::Object,
        [3] => Scope::Configuration,
        [4] => Scope::Owner,
        _ => return Err("invalid action scope".into()),
    };
    let (kind, data) = decode_request(bytes)?;
    Ok(Action {
        scope,
        tick,
        actor,
        sequence,
        kind,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::{Candidate, EncodeParams};

    #[test]
    fn only_complete_snapshots_advance_the_ack_across_wrap() {
        let mut client = Client::new(ConnectionId(7));
        let mut server = Endpoint::new(7);
        let mut baseline = None;
        for tick in [u32::MAX, 1, 2] {
            let params = EncodeParams {
                tick,
                baseline_tick: baseline.as_ref().map(|_| u32::MAX),
                budget_bytes: 1024,
                delta: true,
                clock: tick,
            };
            let mut body = crate::NetBody::default();
            body.pos.x = i64::from(tick % 3);
            let candidate = Candidate {
                id: NetId {
                    index: 1,
                    generation: 4,
                },
                body,
                written: tick,
                priority: 1.0,
                must: true,
            };
            let encoded = snapshot::encode(&params, baseline.as_ref(), &[candidate]);
            let mut packet = |part, bytes: &[u8]| {
                let mut block = vec![BLOCK_SNAPSHOT];
                block.extend(tick.to_le_bytes());
                block.extend([part, 2]);
                block.extend(u16::try_from(bytes.len()).unwrap().to_le_bytes());
                block.extend(bytes);
                server.build(0, &block)
            };
            let mut payload = snapshot::checksum(&encoded.view).to_le_bytes().to_vec();
            payload.extend(encoded.payload);
            let (first, second) = payload.split_at(5);
            let a = packet(0, first);
            let b = packet(1, second);
            let old = client.view().map(|(t, _)| t);
            client.receive(0, &b).unwrap();
            let heartbeat = server.receive(0, &client.send(0, None)).unwrap();
            assert_eq!(decode_input(&heartbeat.payload).unwrap(), (old, None));
            client.receive(0, &a).unwrap();
            assert_eq!(
                snapshot::checksum(client.view().unwrap().1),
                snapshot::checksum(&encoded.view)
            );
            let frame = InputFrame {
                tick: 13,
                sequence: 8,
                aim_tick: 11,
                buttons: 9,
                ..InputFrame::default()
            };
            let input = server.receive(0, &client.send(0, Some(frame))).unwrap();
            assert_eq!(
                decode_input(&input.payload).unwrap(),
                (Some(tick), Some(frame))
            );
            baseline.get_or_insert(encoded.view);
        }
    }

    #[test]
    fn a_failed_checksum_requests_a_full_snapshot_and_keeps_the_last_view() {
        let mut client = Client::new(ConnectionId(7));
        let mut server = Endpoint::new(7);
        for tick in [1u32, 2, 3] {
            let encoded = snapshot::encode(
                &EncodeParams {
                    tick,
                    baseline_tick: None,
                    budget_bytes: 1024,
                    delta: true,
                    clock: tick,
                },
                None,
                &[],
            );
            let checksum = snapshot::checksum(&encoded.view) ^ u64::from(tick == 2);
            let mut block = vec![BLOCK_SNAPSHOT];
            block.extend(tick.to_le_bytes());
            block.extend([0, 1]);
            block.extend(
                u16::try_from(8 + encoded.payload.len())
                    .unwrap()
                    .to_le_bytes(),
            );
            block.extend(checksum.to_le_bytes());
            block.extend(encoded.payload);
            let outcome = client.receive(0, &server.build(0, &block));
            assert_eq!(outcome.is_err(), tick == 2);
            assert_eq!(client.view().unwrap().0, if tick == 2 { 1 } else { tick });
            let heartbeat = server.receive(0, &client.send(0, None)).unwrap();
            assert_eq!(
                decode_input(&heartbeat.payload).unwrap().0,
                (tick != 2).then_some(tick)
            );
        }
        assert_eq!(client.resyncs(), 1);
    }

    #[test]
    fn reliable_actions_keep_scope_and_arrive_once() {
        let mut client = Client::new(ConnectionId(7));
        let mut server = Endpoint::new(7);
        let action = Action {
            actor: NetId {
                index: 17,
                generation: 9,
            },
            sequence: 11,
            tick: 12,
            kind: 4,
            scope: Scope::Regional {
                center: NetPos {
                    x: -5,
                    y: 12,
                    z: 90,
                },
                radius_m: 321,
            },
            data: vec![43; MAX_ACTION_BYTES],
        };
        server.notice(0, encode_action(&action));
        let packet = server.build(0, &[]);
        client.receive(1, &packet).unwrap();
        client.receive(2, &packet).unwrap();
        assert_eq!(client.take_actions(), vec![action]);
        assert!(client
            .queue_action(2, 3, vec![0; MAX_ACTION_BYTES + 1])
            .is_err());
        client.queue_action(2, 4, vec![5]).unwrap();
        let up = server.receive(3, &client.send(2, None)).unwrap();
        assert_eq!(decode_request(&up.notices[0]).unwrap(), (4, vec![5]));
        assert_eq!(server.unacked(3).0, 0);
    }
}
