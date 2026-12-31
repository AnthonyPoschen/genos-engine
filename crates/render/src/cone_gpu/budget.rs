// Work on private ranges only. A completed frame tells us how much of
// the next frame can go to preparation, independently of debug profiling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sweep {
    Edges,
    Links,
    Direct,
}

#[derive(Default)]
struct LandscapeCursor {
    edges_done: bool,
    pairs: u32,
    direct_done: bool,
    group: u32,
}

struct SurfaceBatch {
    groups: std::ops::Range<u32>,
    pairs: u32,
}

impl LandscapeCursor {
    fn kind(&self) -> Option<Sweep> {
        if !self.edges_done {
            Some(Sweep::Edges)
        } else if self.pairs < LANDSCAPE_PAIRS {
            Some(Sweep::Links)
        } else if !self.direct_done {
            Some(Sweep::Direct)
        } else {
            None
        }
    }

    // One step covers two local pairs and one distant pair. Preserve
    // the directions, count or order in which a surface receives light.
    fn take(&mut self, total: u32, limit: u32) -> SurfaceBatch {
        let end = total.min(self.group + limit);
        let batch = SurfaceBatch { groups: self.group..end, pairs: self.pairs };
        self.group = end;
        if end == total {
            self.group = 0;
            match self.kind() {
                Some(Sweep::Edges) => self.edges_done = true,
                Some(Sweep::Links) => self.pairs += 2,
                Some(Sweep::Direct) => self.direct_done = true,
                None => {}
            }
        }
        batch
    }
}

#[derive(Clone, Copy, Debug)]
enum RelightStep {
    Sun,
    Direct,
    Exchange,
}

struct LandscapeBudget {
    pending: [bool; 2],
    work: [Option<(Sweep, u32)>; 2],
    resident: [Option<(RelightStep, u32, u32)>; 2],
    base_ms: f64,
    ms_per_group: [f64; 3],
    relight_ms: [f64; 3],
}

impl Default for LandscapeBudget {
    fn default() -> Self {
        Self {
            pending: [false; 2],
            work: [None; 2],
            resident: [None; 2],
            base_ms: 16.,
            ms_per_group: [0.006, 0.003, 0.018],
            relight_ms: [0.003, 0.018, 0.0002],
        }
    }
}

impl LandscapeBudget {
    fn spare_ms(&self) -> f64 {
        // On fast frames, spending all the slack up to 18.5 ms can nearly
        // double frame time. Limit the target to 35% of observed base cost.
        // Even an overloaded device must eventually finish the replacement.
        (18.5 - self.base_ms).min(self.base_ms * 0.35).clamp(0.6, 3.)
    }

    fn allowance(&self, kind: Sweep) -> u32 {
        let groups = self.spare_ms() / self.ms_per_group[kind as usize];
        let maximum = match kind {
            Sweep::Direct => 128.,
            Sweep::Links => 1152.,
            Sweep::Edges => 2048.,
        };
        u32::try_from(genos_math::floor_i32(groups.clamp(32., maximum))).unwrap_or(32)
    }

    fn observe(&mut self, frame: f64, work: Option<(Sweep, u32, f64)>) {
        let mut base = frame;
        if let Some((kind, groups, elapsed)) = work {
            base -= elapsed;
            Self::record(&mut self.ms_per_group[kind as usize], groups, elapsed);
        }
        self.base_ms += (base - self.base_ms) * if base > self.base_ms { 0.5 } else { 0.15 };
    }

    fn record(cost: &mut f64, groups: u32, elapsed: f64) {
        // A tiny tail dispatch includes fixed setup and barrier costs.
        if groups >= 16 {
            let sample = elapsed / f64::from(groups);
            *cost += (sample - *cost) * if sample > *cost { 0.5 } else { 0.2 };
        }
    }
}

impl Gpu {
    fn landscape_times<const N: usize>(&self, slot: usize, start: u32) -> Option<[u64; N]> {
        let mut raw = [0u64; N];
        let first = u32::try_from(slot).ok()? * CONE_STAMPS + start;
        let count = u32::try_from(N).ok()?;
        let got = unsafe {
            (self.fns.get_query_results)(
                self.device, self.cone.time_pool, first, count,
                std::mem::size_of_val(&raw), raw.as_mut_ptr().cast::<c_void>(), 8, 0x1,
            )
        };
        (got == 0).then_some(raw)
    }

    fn landscape_ms(&self, start: u64, end: u64) -> Option<f64> {
        let ticks = u32::try_from(tick_delta(start, end, self.timestamp_bits)).ok()?;
        Some(f64::from(ticks) * f64::from(self.timestamp_period) * 1.0e-6)
    }

    // Only called after this slot's fence. Never wait on the other flight.
    fn collect_landscape_cost(&mut self, slot: usize) {
        let resident = self.cone.budget.resident[slot].take();
        if !std::mem::take(&mut self.cone.budget.pending[slot]) {
            return;
        }
        let Ok(duration) = self.read_span(slot) else { return };
        let frame = duration.as_secs_f64() * 1000.;
        let mut resident_ms = 0.;
        if let Some((direct, groups, exchanges)) = resident {
            if let Some([a, b, c]) = self.landscape_times(slot, RELIGHT_START) {
                for (kind, count, time) in [
                    (direct, groups, self.landscape_ms(a, b)),
                    (RelightStep::Exchange, exchanges, self.landscape_ms(b, c)),
                ] {
                    let Some(ms) = time else { continue };
                    if count == 0 || ms <= 0. || ms > frame { continue; }
                    LandscapeBudget::record(&mut self.cone.budget.relight_ms[kind as usize], count, ms);
                    resident_ms += ms;
                    if self.gpu_times.as_ref().is_some_and(|t| t.print && t.every == 1) {
                        eprintln!("RELIGHT_MS step={kind:?} groups={count} elapsed={ms:.3} frame={frame:.3} budget={:.3}", self.cone.budget.spare_ms());
                    }
                }
            }
        }
        let work = self.cone.budget.work[slot].and_then(|(kind, groups)| {
            let [a, b] = self.landscape_times(slot, 0)?;
            let ms = self.landscape_ms(a, b)? - resident_ms;
            (ms > 0. && ms <= frame).then_some((kind, groups, ms))
        });
        self.cone.budget.observe(frame - resident_ms, work);
        if let Some((kind, groups, ms)) = work {
            if self.gpu_times.as_ref().is_some_and(|t| t.print && t.every == 1) {
                eprintln!("LANDSCAPE_MS step={kind:?} groups={groups} elapsed={ms:.3} frame={frame:.3} next_groups={}", self.cone.budget.allowance(kind));
            }
        }
    }
}

#[cfg(test)]
mod budget_tests {
    use super::{LandscapeBudget, LandscapeCursor, Sweep, LANDSCAPE_PAIRS};

    #[test]
    fn varying_headroom_visits_every_surface_once_per_sweep() {
        let mut cursor = LandscapeCursor::default();
        let mut actual = Vec::new();
        for limit in [3, 14, 1, 8].into_iter().cycle().take(1000) {
            let Some(kind) = cursor.kind() else { break };
            let batch = cursor.take(37, limit);
            assert!(batch.groups.len() <= limit as usize);
            actual.extend(batch.groups.map(|group| (kind, batch.pairs, group)));
        }
        let steps = std::iter::once((Sweep::Edges, 0))
            .chain((0..LANDSCAPE_PAIRS).step_by(2).map(|p| (Sweep::Links, p)))
            .chain([(Sweep::Direct, LANDSCAPE_PAIRS)]);
        assert!(actual.into_iter().eq(steps.flat_map(|(kind, p)| (0..37).map(move |g| (kind, p, g)))));
        assert!(cursor.kind().is_none());
    }

    #[test]
    fn fast_frames_spend_less_than_half_of_their_time_on_known_link_work() {
        let mut budget = LandscapeBudget::default();
        for _ in 0..40 {
            budget.observe(8., Some((Sweep::Links, 200, 2.)));
        }
        // A 6 ms frame with 0.01 ms per group should spend less than 3 ms.
        assert!((1..300).contains(&budget.allowance(Sweep::Links)));
    }

    #[test]
    fn shared_batches_still_inform_the_next_allowance() {
        let mut budget = LandscapeBudget::default();
        let start = budget.allowance(Sweep::Links);
        budget.observe(17., Some((Sweep::Links, 16, 1.)));
        assert!(budget.allowance(Sweep::Links) < start);
    }

    #[test]
    fn a_busy_frame_reduces_work_without_stopping_progress() {
        let mut budget = LandscapeBudget::default();
        let start = budget.allowance(Sweep::Links);
        budget.observe(26., Some((Sweep::Links, 500, 5.)));
        let reduced = budget.allowance(Sweep::Links);
        assert!(reduced > 0 && reduced < start);
        for _ in 0..20 {
            budget.observe(11., None);
        }
        assert!(budget.allowance(Sweep::Links) > reduced);
    }
}
