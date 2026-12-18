use super::{
    client::encode_action, interest::SpatialFrame, Action, Packets, Peer, Scope, Stats,
    MAX_PENDING, REFRESH_SECONDS,
};
use crate::{snapshot, NetBody, NetId, NetSettings, SIM_HZ, SNAPSHOT_HISTORY};
use std::{collections::BTreeMap, thread};

pub(super) struct Pass<'a> {
    pub tick: u32,
    pub now: u64,
    pub settings: &'a NetSettings,
    pub world: &'a BTreeMap<NetId, NetBody>,
    pub frame: SpatialFrame<'a>,
    pub events: &'a [Action],
    pub configurations: &'a BTreeMap<(NetId, u16), Action>,
}

impl Pass<'_> {
    fn batch(&self, peers: &mut [Peer]) -> Result<(Packets, Stats), String> {
        let mut packets = Vec::with_capacity(peers.len());
        let mut stats = Stats::default();
        for peer in peers {
            let every = self.settings.snapshot_every;
            let period = SIM_HZ * REFRESH_SECONDS / every;
            let refresh = (self.tick / every) % period == u32::from(peer.id.0) % period;
            let baseline = peer
                .ack
                .filter(|_| !refresh)
                .and_then(|ack| peer.sent.iter().find(|(t, _)| *t == ack))
                .map(|(t, v)| (*t, v));
            let encoded = self
                .frame
                .encode(
                    peer.owner,
                    self.settings,
                    baseline,
                    &mut peer.seen,
                    &peer.required,
                )
                .ok_or("missing view body")?;
            let origin = self.world[&peer.owner].pos;
            peer.configurations
                .retain(|(id, _), _| peer.seen.contains_key(id));
            for action in self.events {
                let send = match action.scope {
                    Scope::Global => true,
                    Scope::Regional { center, radius_m } => {
                        origin.distance_mm(center) <= f64::from(radius_m) * 1000.
                    }
                    Scope::Object => peer.seen.contains_key(&action.actor),
                    Scope::Configuration => {
                        peer.seen.contains_key(&action.actor)
                            && self.world.contains_key(&action.actor)
                    }
                };
                if send {
                    if action.scope == Scope::Configuration {
                        peer.configurations
                            .insert((action.actor, action.kind), action.sequence);
                    }
                    peer.endpoint.notice(self.now, encode_action(action));
                }
            }
            for (&key, action) in self.configurations {
                if peer.seen.contains_key(&key.0)
                    && (refresh || peer.configurations.get(&key) != Some(&action.sequence))
                {
                    if !self
                        .events
                        .iter()
                        .any(|event| event.sequence == action.sequence)
                    {
                        peer.endpoint.notice(self.now, encode_action(action));
                    }
                    peer.configurations.insert(key, action.sequence);
                }
            }
            if peer.endpoint.unacked(self.now).0 > MAX_PENDING {
                stats.disconnected += 1;
                continue;
            }
            let mut payload = Vec::with_capacity(8 + encoded.payload.len());
            payload.extend(snapshot::checksum(&encoded.view).to_le_bytes());
            payload.extend(encoded.payload);
            if payload.len() > crate::session::PART_BYTES * usize::from(u8::MAX) {
                return Err("snapshot exceeds fragment limit".into());
            }
            stats.full += u64::from(baseline.is_none() || !self.settings.delta);
            stats.snapshots += 1;
            stats.deferred += u64::from(encoded.stats.deferred);
            peer.sent.push_back((self.tick, encoded.view));
            while peer.sent.len() > SNAPSHOT_HISTORY {
                peer.sent.pop_front();
            }
            let (mut parts, _) =
                crate::session::split(&mut peer.endpoint, self.now, self.tick, &payload);
            if peer.endpoint.unacked(self.now).0 > 0 {
                let extra = peer.endpoint.build(self.now, &[]);
                if extra.len() > crate::channel::HEADER_BYTES + 1 {
                    parts.push(extra);
                }
            }
            stats.bytes += parts
                .iter()
                .map(|d| u64::try_from(d.len()).unwrap_or(0))
                .sum::<u64>();
            packets.push((peer.id, parts));
        }
        Ok((packets, stats))
    }

    pub fn deliver(&self, peers: &mut [Peer], stats: &mut Stats) -> Result<Packets, String> {
        let mut out = Vec::with_capacity(peers.len());
        let threads = thread::available_parallelism()
            .map_or(1, usize::from)
            .min((peers.len() / 16).max(1));
        let mut batches = peers.chunks_mut(peers.len().div_ceil(threads).max(1));
        stats.encoders = batches.len();
        let mut merge = |(packets, counts): (Packets, Stats)| {
            out.extend(packets);
            stats.snapshots += counts.snapshots;
            stats.full += counts.full;
            stats.bytes += counts.bytes;
            stats.deferred += counts.deferred;
            stats.disconnected += counts.disconnected;
        };
        thread::scope(|scope| {
            let first = batches.next().unwrap_or_default();
            let handles = batches
                .enumerate()
                .map(|(i, batch)| {
                    thread::Builder::new()
                        .name(format!("genos-send-{i}"))
                        .spawn_scoped(scope, move || self.batch(batch))
                        .map_err(|e| e.to_string())
                })
                .collect::<Result<Vec<_>, _>>()?;
            merge(self.batch(first)?);
            for handle in handles {
                merge(handle.join().map_err(|_| "delivery worker panic")??);
            }
            Ok::<(), String>(())
        })?;
        Ok(out)
    }
}
