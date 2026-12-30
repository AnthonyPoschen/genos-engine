//! Incremental material loss at a single prepared cell.
use super::{Obstacles, PoisonError, Strike};

impl Obstacles {
    fn cell_start(&self, triangle: usize) -> Option<usize> {
        let i = self
            .pieces
            .partition_point(|(range, _)| range.end <= triangle);
        let (range, piece) = self.pieces.get(i)?;
        if !range.contains(&triangle)
            || !self
                .fracture
                .groups
                .contains_key(&(piece.structure.clone(), piece.piece.clone()))
        {
            return None;
        }
        Some(range.start)
    }

    /// Fraction of material removed from this cell, independent of panel fatigue.
    #[must_use]
    pub fn cell_wear(&self, triangle: usize) -> f32 {
        let Some(start) = self.cell_start(triangle) else {
            return 0.;
        };
        self.read_damage()
            .wear
            .get(&start)
            .copied()
            .unwrap_or_default()
    }

    /// Accumulate a normalized loss on the struck cell. At full wear, release
    /// only that cell and unsupported islands. Return None for unprepared faces.
    pub fn wear_cell(&self, triangle: usize, loss: f32, mut strike: Strike) -> Option<f32> {
        let start = self.cell_start(triangle)?;
        if !loss.is_finite()
            || loss <= 0.
            || !strike.energy_kj.is_finite()
            || strike.energy_kj <= 0.
            || !strike.resistance_kj.is_finite()
            || strike.resistance_kj <= 0.
            || strike.collapse_after == 0
        {
            return None;
        }
        let mut state = self.damage.write().unwrap_or_else(PoisonError::into_inner);
        if state.disabled(start) {
            return None;
        }
        let wear = state.wear.entry(start).or_default();
        *wear = (*wear + loss).min(1.);
        let fraction = *wear;
        drop(state);
        if fraction >= 1. {
            strike.load = None;
            self.resolve_fracture(triangle, strike, true, 0.)?;
        }
        Some(fraction)
    }
}
