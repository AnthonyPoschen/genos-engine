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
    fn notices(&self, peer: &mut Peer, refresh: bool) {
        const PER_SNAPSHOT: usize = 64;
        const WINDOW: usize = 128;
        peer.configurations
            .retain(|(id, _), _| peer.seen.contains_key(id));
        // Never restart a slow catch-up at the first ID on a periodic refresh.
        if refresh
            && self
                .configurations
                .keys()
                .all(|key| !peer.seen.contains_key(&key.0) || peer.configurations.contains_key(key))
        {
            peer.configurations.clear();
        }

        // Keep space for transient notices. A skipped key is still dirty next snapshot.
        let mut remaining = WINDOW
            .saturating_sub(peer.endpoint.unacked(self.now).0)
            .min(PER_SNAPSHOT);
        let origin = self.world[&peer.owner].pos;
        for action in self.events {
            let send = match action.scope {
                Scope::Global => true,
                Scope::Owner => peer.owner == action.actor,
                Scope::Regional { center, radius_m } => {
                    origin.distance_mm(center) <= f64::from(radius_m) * 1000.
                }
                Scope::Object => peer.seen.contains_key(&action.actor),
                Scope::Configuration => {
                    // Preserve publication order for live updates. Route bursts through
                    // the retained values below so an owner's kit cannot be crowded out.
                    if remaining == 0
                        || self.events.len() > PER_SNAPSHOT
                        || !peer.seen.contains_key(&action.actor)
                        || !self.world.contains_key(&action.actor)
                    {
                        continue;
                    }
                    remaining -= 1;
                    peer.configurations
                        .insert((action.actor, action.kind), action.sequence);
                    true
                }
            };
            if send {
                peer.endpoint.notice(self.now, encode_action(action));
            }
        }
        remaining = remaining.min(WINDOW.saturating_sub(peer.endpoint.unacked(self.now).0));
        let owner = peer.owner;
        let own = self.configurations.range((owner, 0)..=(owner, u16::MAX));
        let others = self.configurations.iter().filter(|(key, _)| key.0 != owner);
        for (&key, action) in own.chain(others) {
            if remaining == 0 {
                break;
            }
            if peer.seen.contains_key(&key.0)
                && peer.configurations.get(&key) != Some(&action.sequence)
            {
                peer.endpoint.notice(self.now, encode_action(action));
                peer.configurations.insert(key, action.sequence);
                remaining -= 1;
            }
        }
    }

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
            let full = baseline.is_none() || !self.settings.delta;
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
            self.notices(peer, refresh);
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
            stats.full += u64::from(full);
            stats.snapshots += 1;
            stats.deferred += u64::from(encoded.stats.deferred);
            peer.sent.push_back((self.tick, encoded.view));
            while peer.sent.len() > SNAPSHOT_HISTORY {
                peer.sent.pop_front();
            }
            let mut prefix = Vec::new();
            if !peer.transient.is_empty() {
                prefix.push(super::BLOCK_TRANSIENT);
                prefix.push(
                    u8::try_from(peer.transient.len())
                        .map_err(|_| "transient count exceeds limit")?,
                );
                prefix.extend(self.tick.to_le_bytes());
                for action in peer.transient.drain(..) {
                    let bytes = encode_action(&action);
                    prefix.extend(
                        u16::try_from(bytes.len())
                            .map_err(|_| "transient exceeds length field")?
                            .to_le_bytes(),
                    );
                    prefix.extend(bytes);
                }
            }
            let (mut parts, _) =
                crate::session::split(&mut peer.endpoint, self.now, self.tick, &payload, &prefix);
            if peer.endpoint.unacked(self.now).0 > 0 {
                for _ in 0..4 {
                    let extra = peer.endpoint.build(self.now, &[]);
                    if extra.len() <= crate::channel::HEADER_BYTES + 1 {
                        break;
                    }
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
