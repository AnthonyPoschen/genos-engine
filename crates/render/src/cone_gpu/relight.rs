#[derive(Default)]
struct ResidentRelight {
    group: u32,
    stage: usize,
    pending: bool,
    points: Option<u64>,
}

struct RelightBatch {
    groups: std::ops::Range<u32>,
    stages: &'static [u32],
}

impl ResidentRelight {
    fn active(&self) -> bool {
        self.group != 0 || self.stage != 0 || self.pending
    }

    fn request(&mut self, changed: bool, geometry_changed: bool, points: u64) {
        if self.group == 0 {
            self.points = Some(points);
            self.pending = true;
        } else if geometry_changed || self.points != Some(points) {
            self.points = None;
            self.pending = true;
        } else {
            self.pending |= changed;
        }
    }

    fn take(&mut self, total: u32, direct_ms: f64, exchange_ms: f64, budget: f64) -> RelightBatch {
        let first = self.group;
        if first == 0 {
            self.pending = false;
        }
        // Even under sustained overload, finish the direct sweep in at most 16 draws.
        let limit = u32::try_from(genos_math::floor_i32(
            (budget / direct_ms).min(f64::from(total)),
        ))
        .unwrap_or(0)
        .max(total.div_ceil(16));
        self.group = total.min(first + limit);
        let groups = first..self.group;
        let begin = self.stage.max(1);
        let mut end = begin;
        let mut left = budget - f64::from(groups.end - first) * direct_ms;
        if self.group == total {
            let cost = f64::from(total) * exchange_ms;
            while end < LANDSCAPE_STAGES.len()
                && (left >= cost || (groups.is_empty() && end == begin))
            {
                left -= cost;
                end += 1;
            }
            self.stage = end;
            if end == LANDSCAPE_STAGES.len() {
                self.group = 0;
                self.stage = 0;
            }
        }
        RelightBatch {
            groups,
            stages: &LANDSCAPE_STAGES[begin..end],
        }
    }
}

impl Gpu {
    fn relight_landscape(&mut self, mut pass: [u32; 12], reuse: bool) {
        let slot = self.flight;
        let field = &self.cone.dispatch;
        let regions = || {
            std::iter::once(field.surfaces).chain(field.distant.regions.iter().map(|r| r.samples))
        };
        let total = regions().map(|n| n.div_ceil(64)).sum::<u32>();
        let budget = &self.cone.budget;
        let kind = if reuse { RelightStep::Sun } else { RelightStep::Direct };
        let share = if budget.work[slot].is_some() {
            0.5
        } else {
            1.0
        };
        let batch = self.cone.resident_relight.take(
            total,
            budget.relight_ms[kind as usize],
            budget.relight_ms[RelightStep::Exchange as usize],
            share * budget.spare_ms(),
        );
        self.cone_stamp(RELIGHT_START);
        let mut base = 0;
        for (level, n) in (0..).zip(regions()) {
            let stop = base + n.div_ceil(64);
            let first = batch.groups.start.max(base);
            let last = batch.groups.end.min(stop);
            if first < last {
                pass[5] = level;
                pass[3] = (first - base) * 64;
                self.dispatch_landscape(
                    pass,
                    (last - first) * 64,
                    if reuse { LANDSCAPE_SUN_ONLY } else { 1 },
                );
            }
            base = stop;
        }
        if !batch.groups.is_empty() {
            self.memory_barrier(0x800, 0x800, 0x40, 0x20 | 0x40);
        }
        self.cone_stamp(RELIGHT_START + 1);
        pass[3] = 0;
        for &stage in batch.stages {
            self.solve_landscape_stage(pass, stage, (0..).zip(regions()).filter(|&(_, n)| n != 0));
        }
        self.cone_stamp(RELIGHT_START + 2);
        let passes = u32::try_from(batch.stages.len()).unwrap_or(0);
        self.cone.budget.resident[slot] =
            Some((kind, batch.groups.end - batch.groups.start, total * passes));
    }
}

#[cfg(test)]
mod relight_tests {
    use super::{ResidentRelight, LANDSCAPE_STAGES};

    #[test]
    fn continuous_changes_finish_a_sweep_and_coalesce_the_backlog() {
        let mut work = ResidentRelight::default();
        let mut visits = Vec::new();
        let mut stages = Vec::new();
        let mut commits = 0;
        for frame in 0..50 {
            let changed = frame < 25;
            if !changed && !work.active() {
                break;
            }
            work.request(changed, false, 1);
            let batch = work.take(1025, 0.1, 0.02, 0.6);
            visits.extend(batch.groups);
            stages.extend_from_slice(batch.stages);
            if stages.last() == Some(&11) {
                assert!(visits.drain(..).eq(0..1025));
                assert_eq!(stages, LANDSCAPE_STAGES[1..]);
                stages.clear();
                commits += 1;
            }
        }
        assert_eq!(commits, 2);
        assert!(!work.active());
    }

    #[test]
    fn moving_a_blocker_mid_sweep_revisits_the_earlier_receivers() {
        let mut work = ResidentRelight::default();
        work.request(true, false, 1);
        assert_eq!(work.take(100, 0.01, 0.0001, 0.6).groups, 0..60);
        work.request(false, true, 1);
        assert_eq!(work.take(100, 0.01, 0.0001, 0.6).groups, 60..100);
        assert!(work.active());
        work.request(false, false, 1);
        let last = work.take(100, 0.01, 0.0001, 3.);
        assert_eq!(last.groups, 0..100);
        assert_eq!(last.stages.last(), Some(&11));
        assert!(!work.active());
    }

    #[test]
    fn extra_gpu_time_reduces_delay_without_changing_receiver_coverage() {
        for total in [1, 63, 64, 65, 513, 65532] {
            let mut work = ResidentRelight::default();
            let mut visits = Vec::new();
            let mut stages = Vec::new();
            for (frame, ms) in [0.6, 3.0].into_iter().cycle().take(25).enumerate() {
                let batch = work.take(total, 0.01, 0.0001, ms);
                if total == 513 && frame == 1 {
                    assert_eq!(batch.groups.len(), 300);
                }
                visits.extend(batch.groups);
                stages.extend_from_slice(batch.stages);
                if !work.active() {
                    break;
                }
            }
            assert!(visits.into_iter().eq(0..total));
            assert_eq!(stages, LANDSCAPE_STAGES[1..]);
        }
    }
}
