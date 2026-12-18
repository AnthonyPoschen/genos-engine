use super::{split, ServerConn, ServerStats};
use crate::snapshot::{self, Candidate, EncodeParams, EncodeStats};
use crate::{NetBody, NetId, NetSettings, SNAPSHOT_HISTORY};
use std::thread;

pub(super) struct Frame<'a> {
    pub tick: u32,
    pub clock: u32,
    pub now_us: u64,
    pub settings: &'a NetSettings,
    pub bodies: &'a [(NetId, NetBody, u32)],
}

struct Delivery {
    datagrams: Vec<Vec<u8>>,
    wire: usize,
    payload: usize,
    stats: EncodeStats,
}

impl Frame<'_> {
    fn encode(&self, conn: &mut ServerConn, candidates: &mut Vec<Candidate>) -> Delivery {
        let Self {
            tick,
            clock,
            now_us,
            ..
        } = *self;
        let owned = NetId::from(conn.player);
        let eye = self
            .bodies
            .binary_search_by_key(&owned, |entry| entry.0)
            .map_or([0.0; 3], |i| self.bodies[i].1.pos.to_f64());
        candidates.clear();
        candidates.extend(self.bodies.iter().map(|(id, b, written)| {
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
        }));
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
                conn.stats.baseline_age_sum += u64::from(tick.wrapping_sub(*t) / snapshot_every);
            }
            None => conn.stats.full_snapshots += 1,
        }
        let encoded = snapshot::encode(&params, baseline.map(|(_, v)| v), candidates);
        for id in &encoded.written {
            if let Some(p) = conn.priority.get_mut(id) {
                *p = 0.0;
            }
        }
        let s = encoded.stats;
        conn.sent.push_back((tick, encoded.view));
        while conn.sent.len() > SNAPSHOT_HISTORY {
            conn.sent.pop_front();
        }
        let (datagrams, wire) = split(&mut conn.endpoint, now_us, tick, &encoded.payload);
        let wire_u64 = u64::try_from(wire).unwrap_or(0);
        conn.stats.bytes_down += wire_u64;
        conn.stats.snapshots += 1;
        conn.stats.datagrams_down += u64::try_from(datagrams.len()).unwrap_or(0);
        Delivery {
            datagrams,
            wire,
            payload: encoded.payload.len(),
            stats: s,
        }
    }

    fn batch(&self, connections: &mut [ServerConn]) -> Vec<Delivery> {
        let mut candidates = Vec::with_capacity(self.bodies.len());
        connections
            .iter_mut()
            .map(|conn| self.encode(conn, &mut candidates))
            .collect()
    }

    pub fn send(
        &self,
        connections: &mut [ServerConn],
        stats: &mut ServerStats,
        threads: usize,
    ) -> Result<Vec<Vec<Vec<u8>>>, String> {
        if connections.is_empty() {
            return Ok(Vec::new());
        }
        let width = connections.len().div_ceil(threads);
        let mut out = Vec::with_capacity(connections.len());
        let mut batches = connections.chunks_mut(width);
        stats.encode_threads = batches.len();
        thread::scope(|scope| {
            let first = batches.next().unwrap_or_default();
            let handles = batches
                .enumerate()
                .map(|(index, batch)| {
                    thread::Builder::new()
                        .name(format!("genos-snapshot-{index}"))
                        .spawn_scoped(scope, move || self.batch(batch))
                        .map_err(|err| format!("snapshot worker: {err}"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            stats.record(self.batch(first), &mut out);
            for handle in handles {
                stats.record(
                    handle.join().map_err(|_| "snapshot worker panicked")?,
                    &mut out,
                );
            }
            Ok(out)
        })
    }
}

impl ServerStats {
    fn record(&mut self, batch: Vec<Delivery>, out: &mut Vec<Vec<Vec<u8>>>) {
        for Delivery {
            datagrams,
            wire,
            payload,
            stats: s,
        } in batch
        {
            self.full_form_records += u64::from(s.full_form);
            self.records_deferred += u64::from(s.deferred);
            self.clean_skipped += u64::from(s.clean_skipped);
            self.records.push(s.records);
            if s.records > 0 {
                self.bits_per_record
                    .push(f64::from(s.bits) / f64::from(s.records));
            }
            self.snapshot_payload
                .push(u32::try_from(payload).unwrap_or(u32::MAX));
            self.snapshot_wire
                .push(u32::try_from(wire).unwrap_or(u32::MAX));
            out.push(datagrams);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::session::{Session, SessionConfig};

    #[test]
    fn uneven_batches_preserve_every_connections_datagrams() -> Result<(), String> {
        let mut config = SessionConfig {
            clients: 17,
            objects: 32,
            ..SessionConfig::default()
        };
        config.settings.snapshot_bytes = 280;
        config.settings.link_loss_pct = 10.0;
        let mut serial = Session::new(config.clone())?;
        let mut parallel = Session::new(config)?;
        serial.server.encode_threads = 1;
        parallel.server.encode_threads = 4;
        for _ in 0..5 {
            serial.run_ticks(9)?;
            parallel.run_ticks(9)?;
            let now = serial.now_us();
            assert_eq!(
                serial.server.snapshots(now)?,
                parallel.server.snapshots(now)?
            );
            assert_eq!(parallel.server.stats.encode_threads, 4);
        }
        assert!(parallel.server.stats.records_deferred > 0);
        Ok(())
    }
}
