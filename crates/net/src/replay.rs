//! A replay starts with a versioned header. Each length-prefixed frame holds
//! a snapshot against the previous frame, ordered actions and an FNV-1a
//! checksum. All integers outside the snapshot use little-endian byte order.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};

use crate::server::client::{decode_action, encode_action, MAX_ENCODED_ACTION};
use crate::server::{Action, MAX_ACTION_BYTES};
use crate::snapshot::{self, Candidate, EncodeParams, View};
use crate::{NetBody, NetId};

const HEADER: &[u8; 8] = b"GENOSRP\x01";
const MAX_BODIES: usize = 65_535;
const MAX_SNAPSHOT_BYTES: usize = 8 * 1024 * 1024;
const MAX_FRAME_BYTES: usize = 4 + MAX_SNAPSHOT_BYTES + 2 + 65_535 * (2 + MAX_ENCODED_ACTION);

/// One authoritative world after the server applied this tick's actions.
#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub tick: u32,
    pub world: BTreeMap<NetId, NetBody>,
    pub actions: Vec<Action>,
}

fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, byte| {
        (h ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn validate_world<'a>(
    world: impl ExactSizeIterator<Item = (&'a NetId, &'a NetBody)>,
) -> Result<(), String> {
    if world.len() > MAX_BODIES {
        return Err("too many replay bodies".into());
    }
    let mut previous = None;
    for (id, body) in world {
        let [x, z] = body.pos.cell();
        if previous == Some(id.index)
            || id.generation == 0
            || body.rot.largest > 3
            || i16::try_from(x).is_err()
            || i16::try_from(z).is_err()
            || i32::try_from(body.pos.y).is_err()
        {
            return Err(format!("invalid replay body {id}"));
        }
        previous = Some(id.index);
    }
    Ok(())
}

/// Records an ordered stream with one baseline in memory.
pub struct ReplayWriter<W> {
    writer: W,
    previous: Option<u32>,
    baseline: View,
}

impl<W: Write> ReplayWriter<W> {
    /// # Errors
    /// Returns an error if the destination rejects the header.
    pub fn new(mut writer: W) -> Result<Self, String> {
        writer.write_all(HEADER).map_err(|e| e.to_string())?;
        Ok(Self {
            writer,
            previous: None,
            baseline: View::new(),
        })
    }

    /// # Errors
    /// Rejects invalid bodies, oversized frames and actions from other ticks.
    /// Discard the stream after an I/O error because a frame can be incomplete.
    pub fn record(
        &mut self,
        tick: u32,
        world: &BTreeMap<NetId, NetBody>,
        actions: &[Action],
    ) -> Result<(), String> {
        validate_world(world.iter())?;
        let count = u16::try_from(actions.len()).map_err(|_| "too many replay actions")?;
        let candidates: Vec<_> = world
            .iter()
            .map(|(&id, &body)| Candidate {
                id,
                body,
                written: 0,
                priority: 0.0,
                must: true,
            })
            .collect();
        let params = EncodeParams {
            tick,
            baseline_tick: self.previous,
            budget_bytes: 0,
            delta: true,
            clock: 0,
        };
        let encoded = snapshot::encode(&params, Some(&self.baseline), &candidates);
        let len = encoded.payload.len();
        if len > MAX_SNAPSHOT_BYTES {
            return Err("replay snapshot too large".into());
        }
        let mut bytes = Vec::with_capacity(
            6 + len + actions.len() * (2 + MAX_ENCODED_ACTION - MAX_ACTION_BYTES),
        );
        bytes.extend(u32::try_from(len).map_err(|e| e.to_string())?.to_le_bytes());
        bytes.extend(encoded.payload);
        bytes.extend(count.to_le_bytes());
        for action in actions {
            if action.tick != tick
                || action.actor.generation == 0
                || action.data.len() > MAX_ACTION_BYTES
            {
                return Err(format!("invalid replay action at tick {tick}"));
            }
            let data = encode_action(action);
            let size = u16::try_from(data.len()).map_err(|e| e.to_string())?;
            bytes.extend(size.to_le_bytes());
            bytes.extend(data);
        }
        let size = u32::try_from(bytes.len()).map_err(|e| e.to_string())?;
        self.writer
            .write_all(&size.to_le_bytes())
            .and_then(|()| self.writer.write_all(&bytes))
            .and_then(|()| self.writer.write_all(&checksum(&bytes).to_le_bytes()))
            .map_err(|e| format!("write replay tick {tick}: {e}"))?;
        self.previous = Some(tick);
        self.baseline = encoded.view;
        Ok(())
    }

    /// # Errors
    /// Returns the destination's flush error.
    pub fn flush(&mut self) -> Result<(), String> {
        self.writer.flush().map_err(|e| e.to_string())
    }
}

fn read<const N: usize>(reader: &mut impl Read) -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    reader
        .read_exact(&mut bytes)
        .map_err(|e| format!("read replay: {e}"))?;
    Ok(bytes)
}

fn read_action(bytes: &mut &[u8], tick: u32) -> Result<Action, String> {
    let len = usize::from(u16::from_le_bytes(read(bytes)?));
    if len > MAX_ENCODED_ACTION {
        return Err(format!("oversized replay action at tick {tick}"));
    }
    let action = decode_action(bytes.split_off(..len).ok_or("short replay action")?)?;
    if action.tick != tick || action.actor.generation == 0 {
        return Err(format!("invalid replay action at tick {tick}"));
    }
    Ok(action)
}

/// Reads one complete frame at a time. Stop at the first error.
pub struct ReplayReader<R> {
    reader: BufReader<R>,
    previous: Option<u32>,
    baseline: View,
}

impl<R: Read> ReplayReader<R> {
    /// # Errors
    /// Rejects a short header or an unknown replay version.
    pub fn new(reader: R) -> Result<Self, String> {
        let mut reader = BufReader::new(reader);
        if &read(&mut reader)? != HEADER {
            return Err("unknown replay format or version".into());
        }
        Ok(Self {
            reader,
            previous: None,
            baseline: View::new(),
        })
    }

    /// Returns `None` only at a frame boundary.
    ///
    /// # Errors
    /// Reports I/O failures, incomplete frames, corruption and missing baselines.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, String> {
        if self
            .reader
            .fill_buf()
            .map_err(|e| e.to_string())?
            .is_empty()
        {
            return Ok(None);
        }
        let len = usize::try_from(u32::from_le_bytes(read(&mut self.reader)?))
            .map_err(|e| e.to_string())?;
        if len > MAX_FRAME_BYTES {
            return Err("replay frame too large".into());
        }
        let mut payload = vec![0; len];
        self.reader
            .read_exact(&mut payload)
            .map_err(|e| format!("read replay frame: {e}"))?;
        if u64::from_le_bytes(read(&mut self.reader)?) != checksum(&payload) {
            return Err("replay checksum mismatch".into());
        }
        let mut bytes = payload.as_slice();
        let snapshot_len =
            usize::try_from(u32::from_le_bytes(read(&mut bytes)?)).map_err(|e| e.to_string())?;
        if snapshot_len > MAX_SNAPSHOT_BYTES {
            return Err("replay snapshot too large".into());
        }
        let snapshot = bytes
            .split_off(..snapshot_len)
            .ok_or("short replay snapshot")?;
        let decoded = snapshot::decode(snapshot, Some(&self.baseline))?;
        let tick = decoded.tick;
        if decoded.baseline_tick != self.previous {
            return Err(format!("wrong replay baseline at tick {tick}"));
        }
        validate_world(decoded.view.iter().map(|(id, entry)| (id, &entry.body)))?;
        let count = u16::from_le_bytes(read(&mut bytes)?);
        let actions = (0..count)
            .map(|_| read_action(&mut bytes, tick))
            .collect::<Result<_, _>>()?;
        if !bytes.is_empty() {
            return Err(format!("trailing bytes at replay tick {tick}"));
        }
        let world = decoded
            .view
            .iter()
            .map(|(&id, entry)| (id, entry.body))
            .collect();
        self.previous = Some(tick);
        self.baseline = decoded.view;
        Ok(Some(Frame {
            tick,
            world,
            actions,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::Scope;
    use crate::NetPos;

    const PLAYER: NetId = NetId {
        index: 3,
        generation: 1,
    };

    fn action(sequence: u32) -> Action {
        Action {
            actor: PLAYER,
            sequence,
            tick: 42,
            kind: 8,
            scope: Scope::Regional {
                center: NetPos {
                    x: -11,
                    y: 3,
                    z: 22,
                },
                radius_m: 200,
            },
            data: vec![0xff; MAX_ACTION_BYTES],
        }
    }

    #[test]
    fn playback_preserves_motion_slot_reuse_and_action_order() -> Result<(), String> {
        let mut bytes = Vec::new();
        let mut writer = ReplayWriter::new(&mut bytes)?;
        let start = BTreeMap::from([(PLAYER, NetBody::default())]);
        let mut moved = start.clone();
        moved.get_mut(&PLAYER).unwrap().pos.x = -1234;
        let replacement = BTreeMap::from([(
            NetId {
                generation: 2,
                ..PLAYER
            },
            NetBody::default(),
        )]);
        let actions = vec![action(9), action(7), action(9)];
        writer.record(41, &start, &[])?;
        writer.record(42, &moved, &actions)?;
        writer.record(43, &replacement, &[])?;
        writer.record(44, &BTreeMap::new(), &[])?;
        writer.flush()?;

        let mut reader = ReplayReader::new(bytes.as_slice())?;
        for (tick, world, actions) in [
            (41, start, vec![]),
            (42, moved, actions),
            (43, replacement, vec![]),
            (44, BTreeMap::new(), vec![]),
        ] {
            assert_eq!(
                reader.next_frame()?,
                Some(Frame {
                    tick,
                    world,
                    actions
                })
            );
        }
        assert_eq!(reader.next_frame()?, None);
        Ok(())
    }

    #[test]
    fn unchanged_world_uses_a_delta_and_a_missing_baseline_stops_playback() -> Result<(), String> {
        let world = BTreeMap::from([(PLAYER, NetBody::default())]);
        let record = |ticks: &[u32]| -> Result<Vec<u8>, String> {
            let mut bytes = Vec::new();
            let mut writer = ReplayWriter::new(&mut bytes)?;
            for &tick in ticks {
                writer.record(tick, &world, &[])?;
            }
            Ok(bytes)
        };
        let mut damaged = record(&[1])?;
        let two = record(&[1, 2])?;
        assert!(two.len() - damaged.len() < damaged.len() - HEADER.len());
        damaged.extend_from_slice(&record(&[1, 2, 3])?[two.len()..]);
        let mut reader = ReplayReader::new(damaged.as_slice())?;
        assert_eq!(reader.next_frame()?.unwrap().tick, 1);
        assert!(reader.next_frame().is_err());
        Ok(())
    }

    #[test]
    fn invalid_action_leaves_the_stream_ready_for_a_corrected_frame() -> Result<(), String> {
        let mut bytes = Vec::new();
        let mut writer = ReplayWriter::new(&mut bytes)?;
        let world = BTreeMap::new();
        assert!(writer.record(41, &world, &[action(1)]).is_err());
        let mut oversized = action(2);
        oversized.data.push(0);
        assert!(writer.record(42, &world, &[oversized]).is_err());
        writer.record(42, &world, &[action(3)])?;
        let mut reader = ReplayReader::new(bytes.as_slice())?;
        assert_eq!(reader.next_frame()?.unwrap().actions, [action(3)]);
        assert_eq!(reader.next_frame()?, None);
        Ok(())
    }

    #[test]
    fn rejects_unknown_versions_corrupt_payloads_and_every_partial_frame() -> Result<(), String> {
        let mut bytes = Vec::new();
        let mut writer = ReplayWriter::new(&mut bytes)?;
        writer.record(42, &BTreeMap::new(), &[action(1)])?;
        for end in 0..HEADER.len() {
            assert!(ReplayReader::new(&bytes[..end]).is_err());
        }
        for end in HEADER.len() + 1..bytes.len() {
            assert!(
                ReplayReader::new(&bytes[..end])?.next_frame().is_err(),
                "cut at {end}"
            );
        }
        let mut invalid = bytes.clone();
        invalid[HEADER.len() - 1] ^= 1;
        assert!(ReplayReader::new(invalid.as_slice()).is_err());
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        assert!(ReplayReader::new(bytes.as_slice())?.next_frame().is_err());
        Ok(())
    }
}
