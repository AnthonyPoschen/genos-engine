use std::collections::{BTreeMap, BTreeSet};

use crate::snapshot::{self, Candidate, EncodeParams, Encoded, View};
use crate::{NetBody, NetId, NetPos, NetSettings};

/// Build once after a simulation step. All recipients borrow the same bodies.
pub struct SpatialFrame<'a> {
    tick: u32,
    world: &'a BTreeMap<NetId, NetBody>,
    cells: BTreeMap<[i64; 2], Vec<NetId>>,
}

pub(crate) fn priority(age: u32, distance_m: f64) -> f64 {
    f64::from(age.max(1)) / (50. + distance_m)
}

impl<'a> SpatialFrame<'a> {
    #[must_use]
    pub fn new(tick: u32, world: &'a BTreeMap<NetId, NetBody>) -> Self {
        let mut cells = BTreeMap::<_, Vec<_>>::new();
        for (&id, body) in world {
            cells.entry(body.pos.cell()).or_default().push(id);
        }
        Self { tick, world, cells }
    }

    #[must_use]
    pub fn for_controller(
        &self,
        owner: NetId,
        settings: &NetSettings,
        baseline: Option<(u32, &View)>,
    ) -> Option<Encoded> {
        self.encode(
            owner,
            settings,
            baseline,
            &mut BTreeMap::new(),
            &BTreeSet::from([owner]),
        )
    }

    pub(super) fn encode(
        &self,
        owner: NetId,
        settings: &NetSettings,
        baseline: Option<(u32, &View)>,
        seen: &mut BTreeMap<NetId, u32>,
        required: &BTreeSet<NetId>,
    ) -> Option<Encoded> {
        let origin = self.world.get(&owner)?.pos;
        let radius = settings.interest_radius_m;
        if !radius.is_finite() || radius < 0. {
            return None;
        }
        let [x, _, z] = origin.to_f64();
        let [left, top] = NetPos::snap([x - radius, 0., z - radius]).cell();
        let [right, bottom] = NetPos::snap([x + radius, 0., z + radius]).cell();
        for (&[_, row], ids) in self.cells.range([left, top]..=[right, bottom]) {
            if !(top..=bottom).contains(&row) {
                continue;
            }
            for &id in ids {
                if self.world[&id].pos.distance_mm(origin) <= radius * 1000. {
                    seen.insert(id, self.tick);
                }
            }
        }
        for &id in required {
            seen.insert(id, self.tick);
        }
        seen.retain(|id, t| {
            self.tick.wrapping_sub(*t) <= settings.relevancy_hold_ticks
                && self.world.contains_key(id)
        });
        let mut candidates = Vec::with_capacity(seen.len());
        for &id in seen.keys() {
            let body = self.world[&id];
            let age = baseline
                .and_then(|(_, v)| v.get(&id))
                .map_or(1, |entry| self.tick.wrapping_sub(entry.clock));
            candidates.push(Candidate {
                id,
                body,
                written: self.tick,
                must: required.contains(&id),
                priority: priority(age, body.pos.distance_mm(origin) / 1000.),
            });
        }
        let cap = usize::try_from(settings.max_relevant).ok()?.max(1);
        if candidates.len() > cap {
            candidates.select_nth_unstable_by(cap, |a, b| {
                b.must
                    .cmp(&a.must)
                    .then_with(|| {
                        a.body
                            .pos
                            .distance_mm(origin)
                            .total_cmp(&b.body.pos.distance_mm(origin))
                    })
                    .then(a.id.cmp(&b.id))
            });
            candidates.truncate(cap);
            candidates.sort_unstable_by_key(|c| c.id);
            seen.retain(|id, _| candidates.binary_search_by_key(id, |c| c.id).is_ok());
        }
        let params = EncodeParams {
            tick: self.tick,
            clock: self.tick,
            baseline_tick: baseline.map(|(t, _)| t),
            budget_bytes: usize::try_from(settings.snapshot_bytes).unwrap_or(0),
            delta: settings.delta,
        };
        Some(snapshot::encode(
            &params,
            baseline.map(|(_, v)| v),
            &candidates,
        ))
    }
}
