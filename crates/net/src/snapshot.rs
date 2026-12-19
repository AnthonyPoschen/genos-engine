//! The snapshot codec: the replicated bodies one connection needs for one
//! tick, delta-encoded against a snapshot the client acknowledged.
//!
//! Payload bits: tick `u32`, a baseline bit and baseline tick `u32`, the
//! record count, then records in `NetId` order. A record is the index step
//! from the previous record, a 2-bit op, and the body:
//!
//! - **update** (op 0): a 4-bit change mask (position, rotation, velocity,
//!   state), then per changed part the per-axis deltas (1 bit when an axis did
//!   not change; otherwise a 5-bit length and the zigzag bits).
//! - **full** (op 1): generation `u32`, the position full form (112 bits),
//!   rotation (2 + 48 bits), velocity (3 x 32), and state (32).
//! - **despawn** (op 2): generation `u32`.
//!
//! The ECS write tick decides which bodies may have changed: a body whose last
//! write is older than the value the client holds is skipped without a compare.

use std::collections::BTreeMap;

use crate::bits::{BitReader, BitWriter};
use crate::{NetBody, NetId, NetPos, NetVel, QuatQ};

/// One body in a connection's view, and the ECS clock its value was read at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewEntry {
    /// The value the client holds.
    pub body: NetBody,
    /// Server ECS clock when that value was current. Clients store 0.
    pub clock: u32,
}

/// What one connection holds after a snapshot.
pub type View = BTreeMap<NetId, ViewEntry>;

/// One body the server may send.
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    /// Its id.
    pub id: NetId,
    /// Its current snapped value.
    pub body: NetBody,
    /// The ECS tick of its last write.
    pub written: u32,
    /// Send order under the byte budget; higher first.
    pub priority: f64,
    /// Always written (the owned body).
    pub must: bool,
}

/// Snapshot parameters.
#[derive(Clone, Copy, Debug)]
pub struct EncodeParams {
    /// The server tick.
    pub tick: u32,
    /// The baseline snapshot tick, when the client acknowledged one.
    pub baseline_tick: Option<u32>,
    /// Payload byte budget. 0 is no budget. Spawns, despawns and `must`
    /// records are written even past it.
    pub budget_bytes: usize,
    /// Delta against the baseline. `false` writes every record in full.
    pub delta: bool,
    /// The ECS clock now.
    pub clock: u32,
}

/// Counters of one encode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EncodeStats {
    /// Records written.
    pub records: u32,
    /// Records in the full form (spawns, no baseline, a delta too long).
    pub full_form: u32,
    /// Despawn records.
    pub despawns: u32,
    /// Changed bodies left for a later snapshot by the budget.
    pub deferred: u32,
    /// Bodies the ECS write tick skipped without a compare.
    pub clean_skipped: u32,
    /// Payload bits.
    pub bits: u32,
}

/// The result of one encode.
#[derive(Clone, Debug)]
pub struct Encoded {
    /// Payload bytes.
    pub payload: Vec<u8>,
    /// What the client holds once it decodes this payload.
    pub view: View,
    /// Ids written this snapshot (not deferred, not despawned).
    pub written: Vec<NetId>,
    /// Counters.
    pub stats: EncodeStats,
}

const OP_UPDATE: u64 = 0;
const OP_FULL: u64 = 1;
const OP_DESPAWN: u64 = 2;

fn changed_since(written: u32, clock: u32) -> bool {
    written.wrapping_sub(clock) < 0x8000_0000
}

fn write_full(w: &mut BitWriter, id: NetId, b: &NetBody) -> bool {
    w.write(u64::from(id.generation), 32);
    if !b.pos.write_full(w) {
        return false;
    }
    w.write(u64::from(b.rot.largest), 2);
    for v in b.rot.rest {
        w.signed(i64::from(v), 16);
    }
    for v in [b.vel.x, b.vel.y, b.vel.z] {
        w.signed(i64::from(v), 32);
    }
    w.write(u64::from(b.state), 32);
    true
}

fn read_full(r: &mut BitReader<'_>, index: u32) -> Result<(NetId, NetBody), String> {
    let generation = u32::try_from(r.read(32)?).map_err(|e| e.to_string())?;
    let pos = NetPos::read_full(r)?;
    let largest = u8::try_from(r.read(2)?).map_err(|e| e.to_string())?;
    let mut rest = [0i16; 3];
    for slot in &mut rest {
        *slot = i16::try_from(r.signed(16)?).map_err(|e| e.to_string())?;
    }
    let mut vel = [0i32; 3];
    for slot in &mut vel {
        *slot = i32::try_from(r.signed(32)?).map_err(|e| e.to_string())?;
    }
    let state = u32::try_from(r.read(32)?).map_err(|e| e.to_string())?;
    Ok((
        NetId { index, generation },
        NetBody {
            pos,
            rot: QuatQ { largest, rest },
            vel: NetVel {
                x: vel[0],
                y: vel[1],
                z: vel[2],
            },
            state,
        },
    ))
}

/// Write an update record body. `false` when a delta is too long.
fn write_update(w: &mut BitWriter, base: &NetBody, b: &NetBody) -> bool {
    let pos = base.pos != b.pos;
    let rot = base.rot != b.rot;
    let vel = base.vel != b.vel;
    let state = base.state != b.state;
    w.bit(pos);
    w.bit(rot);
    w.bit(vel);
    w.bit(state);
    let mut ok = true;
    if pos {
        for (n, o) in [
            (b.pos.x, base.pos.x),
            (b.pos.y, base.pos.y),
            (b.pos.z, base.pos.z),
        ] {
            ok &= n.checked_sub(o).is_some_and(|d| w.delta(d));
        }
    }
    if rot {
        let same = b.rot.largest == base.rot.largest;
        w.bit(!same);
        if same {
            for (n, o) in b.rot.rest.iter().zip(base.rot.rest) {
                ok &= w.delta(i64::from(*n) - i64::from(o));
            }
        } else {
            w.write(u64::from(b.rot.largest), 2);
            for v in b.rot.rest {
                w.signed(i64::from(v), 16);
            }
        }
    }
    if vel {
        for (n, o) in [
            (b.vel.x, base.vel.x),
            (b.vel.y, base.vel.y),
            (b.vel.z, base.vel.z),
        ] {
            ok &= w.delta(i64::from(n) - i64::from(o));
        }
    }
    if state {
        ok &= w.delta(i64::from(b.state) - i64::from(base.state));
    }
    ok
}

fn read_update(r: &mut BitReader<'_>, base: &NetBody) -> Result<NetBody, String> {
    let mut b = *base;
    let (pos, rot, vel, state) = (r.bit()?, r.bit()?, r.bit()?, r.bit()?);
    if pos {
        b.pos.x += r.delta()?;
        b.pos.y += r.delta()?;
        b.pos.z += r.delta()?;
    }
    if rot {
        if r.bit()? {
            b.rot.largest = u8::try_from(r.read(2)?).map_err(|e| e.to_string())?;
            for slot in &mut b.rot.rest {
                *slot = i16::try_from(r.signed(16)?).map_err(|e| e.to_string())?;
            }
        } else {
            for slot in &mut b.rot.rest {
                *slot = i16::try_from(i64::from(*slot) + r.delta()?).map_err(|e| e.to_string())?;
            }
        }
    }
    if vel {
        for slot in [&mut b.vel.x, &mut b.vel.y, &mut b.vel.z] {
            *slot = i32::try_from(i64::from(*slot) + r.delta()?).map_err(|e| e.to_string())?;
        }
    }
    if state {
        b.state = u32::try_from(i64::from(b.state) + r.delta()?).map_err(|e| e.to_string())?;
    }
    Ok(b)
}

struct Record {
    id: NetId,
    op: u64,
    bits: BitWriter,
    must: bool,
    priority: f64,
    entry: Option<ViewEntry>,
}

/// Index-step allowance per record when the budget is checked, in bits.
const INDEX_ALLOWANCE_BITS: usize = 18;

fn classify(
    clock: u32,
    base: &View,
    current: &[Candidate],
    view: &mut View,
    stats: &mut EncodeStats,
) -> Vec<Record> {
    let mut records: Vec<Record> = Vec::with_capacity(current.len());
    for c in current {
        let fresh = ViewEntry {
            body: c.body,
            clock,
        };
        match base.get(&c.id) {
            Some(old) if !changed_since(c.written, old.clock) => {
                stats.clean_skipped += 1;
            }
            Some(old) if old.body == c.body => {
                view.insert(c.id, fresh);
            }
            Some(old) => {
                let mut bits = BitWriter::new();
                let mut op = OP_UPDATE;
                if !write_update(&mut bits, &old.body, &c.body) {
                    bits = BitWriter::new();
                    op = OP_FULL;
                    let _ = write_full(&mut bits, c.id, &c.body);
                }
                records.push(Record {
                    id: c.id,
                    op,
                    bits,
                    must: c.must,
                    priority: c.priority,
                    entry: Some(fresh),
                });
            }
            None => {
                let mut bits = BitWriter::new();
                let _ = write_full(&mut bits, c.id, &c.body);
                records.push(Record {
                    id: c.id,
                    op: OP_FULL,
                    bits,
                    must: true,
                    priority: c.priority,
                    entry: Some(fresh),
                });
            }
        }
    }
    let mut alive = current.iter().map(|c| c.id).peekable();
    for id in base.keys() {
        while alive.peek().is_some_and(|candidate| candidate < id) {
            alive.next();
        }
        if alive.peek() == Some(id) {
            continue;
        }
        let mut bits = BitWriter::new();
        bits.write(u64::from(id.generation), 32);
        records.push(Record {
            id: *id,
            op: OP_DESPAWN,
            bits,
            must: true,
            priority: 0.0,
            entry: None,
        });
    }
    records
}

/// Header bits: tick, the baseline bit and tick, and a count allowance.
const HEADER_BITS: usize = 32 + 1 + 32 + 5 + 32;

/// Choose records under the budget: required records first, then by priority.
fn choose(budget_bytes: usize, records: &[Record], stats: &mut EncodeStats) -> Vec<bool> {
    if budget_bytes == 0 || records.iter().all(|r| r.must) {
        return vec![true; records.len()];
    }
    let mut order: Vec<usize> = (0..records.len()).collect();
    order.sort_unstable_by(|&a, &b| {
        let (ra, rb) = (&records[a], &records[b]);
        rb.must
            .cmp(&ra.must)
            .then(rb.priority.total_cmp(&ra.priority))
            .then(ra.id.cmp(&rb.id))
    });
    let budget_bits = budget_bytes.saturating_mul(8);
    let mut used = HEADER_BITS;
    let mut keep = vec![false; records.len()];
    for i in order {
        let r = &records[i];
        let cost = r.bits.len_bits() + 2 + INDEX_ALLOWANCE_BITS;
        if r.must || used + cost <= budget_bits {
            used += cost;
            keep[i] = true;
        } else {
            stats.deferred += 1;
        }
    }
    keep
}

/// Encode one snapshot of `current` (sorted by id) against `baseline`.
#[must_use]
pub fn encode(params: &EncodeParams, baseline: Option<&View>, current: &[Candidate]) -> Encoded {
    let empty = View::new();
    let (base, baseline_tick) = match (params.delta, baseline, params.baseline_tick) {
        (true, Some(view), Some(tick)) => (view, Some(tick)),
        _ => (&empty, None),
    };
    let mut stats = EncodeStats::default();
    let mut view = base.clone();
    let records = classify(params.clock, base, current, &mut view, &mut stats);
    let keep = choose(params.budget_bytes, &records, &mut stats);
    let mut chosen: Vec<&Record> = records
        .iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .map(|(r, _)| r)
        .collect();
    chosen.sort_by_key(|r| r.id);
    let mut w = BitWriter::new();
    w.write(u64::from(params.tick), 32);
    w.bit(baseline_tick.is_some());
    w.write(u64::from(baseline_tick.unwrap_or(0)), 32);
    let _ = w.uvar(u64::try_from(chosen.len()).unwrap_or(0));
    let mut prev = 0u32;
    let mut written = Vec::new();
    for r in chosen {
        let _ = w.uvar(u64::from(r.id.index - prev));
        prev = r.id.index;
        w.write(r.op, 2);
        w.append(&r.bits);
        stats.records += 1;
        if r.op == OP_FULL {
            stats.full_form += 1;
        }
        match r.entry {
            None => {
                stats.despawns += 1;
                view.remove(&r.id);
            }
            Some(entry) => {
                view.insert(r.id, entry);
                written.push(r.id);
            }
        }
    }
    stats.bits = u32::try_from(w.len_bits()).unwrap_or(u32::MAX);
    Encoded {
        payload: w.finish(),
        view,
        written,
        stats,
    }
}

/// A decoded snapshot.
#[derive(Clone, Debug)]
pub struct Decoded {
    /// The server tick.
    pub tick: u32,
    /// The baseline it was encoded against.
    pub baseline_tick: Option<u32>,
    /// What the client holds now.
    pub view: View,
    /// Ids written in this snapshot.
    pub written: Vec<NetId>,
}

/// Read the tick and the baseline tick of a payload.
///
/// # Errors
///
/// The payload is shorter than its header.
pub fn peek(payload: &[u8]) -> Result<(u32, Option<u32>), String> {
    let mut r = BitReader::new(payload);
    let tick = u32::try_from(r.read(32)?).map_err(|e| e.to_string())?;
    let has = r.bit()?;
    let base = u32::try_from(r.read(32)?).map_err(|e| e.to_string())?;
    Ok((tick, has.then_some(base)))
}

/// Decode a payload against `baseline` (the view at its baseline tick).
///
/// # Errors
///
/// A missing baseline, a record for a body the baseline does not hold, or
/// bits that end early.
pub fn decode(payload: &[u8], baseline: Option<&View>) -> Result<Decoded, String> {
    let mut r = BitReader::new(payload);
    let tick = u32::try_from(r.read(32)?).map_err(|e| e.to_string())?;
    let has = r.bit()?;
    let base_tick = u32::try_from(r.read(32)?).map_err(|e| e.to_string())?;
    let baseline_tick = has.then_some(base_tick);
    let mut view = match (baseline_tick, baseline) {
        (Some(_), Some(v)) => v.clone(),
        (Some(t), None) => return Err(format!("snapshot {tick} needs baseline {t}")),
        (None, _) => View::new(),
    };
    let count = r.uvar()?;
    let mut index = 0u32;
    let mut written = Vec::new();
    for _ in 0..count {
        let step = u32::try_from(r.uvar()?).map_err(|e| e.to_string())?;
        index = index.checked_add(step).ok_or("index overflow")?;
        match r.read(2)? {
            OP_UPDATE => {
                let (id, old) = view
                    .range(
                        NetId {
                            index,
                            generation: 0,
                        }..=NetId {
                            index,
                            generation: u32::MAX,
                        },
                    )
                    .next()
                    .map(|(k, v)| (*k, *v))
                    .ok_or_else(|| format!("update for index {index} with no baseline body"))?;
                let body = read_update(&mut r, &old.body)?;
                view.insert(id, ViewEntry { body, clock: 0 });
                written.push(id);
            }
            OP_FULL => {
                let (id, body) = read_full(&mut r, index)?;
                view.insert(id, ViewEntry { body, clock: 0 });
                written.push(id);
            }
            OP_DESPAWN => {
                let generation = u32::try_from(r.read(32)?).map_err(|e| e.to_string())?;
                view.remove(&NetId { index, generation });
            }
            op => return Err(format!("unknown record op {op}")),
        }
    }
    Ok(Decoded {
        tick,
        baseline_tick,
        view,
        written,
    })
}

/// FNV-1a over every id and body in `view`, in id order. Clocks are left out.
#[must_use]
pub fn checksum(view: &View) -> u64 {
    use genos_ecs::Component;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    let mut bytes = Vec::new();
    for (id, entry) in view {
        eat(&id.index.to_le_bytes());
        eat(&id.generation.to_le_bytes());
        bytes.clear();
        entry.body.encode(&mut bytes);
        eat(&bytes);
    }
    h
}
