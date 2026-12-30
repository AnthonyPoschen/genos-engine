//! Incremental material loss at a single prepared cell.
use super::super::Hit;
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

    /// Find the closest chip within the predicted cut on this side of the panel.
    /// Use the radius of a circle with the same area as the directly broken cells.
    #[must_use]
    pub fn nearest_fracture_chip(&self, triangle: usize, strike: Strike) -> Option<Hit> {
        let state = self.read_damage();
        if state.chips.is_empty() || state.disabled(triangle) {
            return None;
        }
        let piece = self.piece(triangle)?;
        let group = self
            .fracture
            .groups
            .get(&(piece.structure.clone(), piece.piece.clone()))?;
        let cells = &self.fracture.cells;
        let id = *group
            .iter()
            .find(|&&i| cells[i].triangles.contains(&triangle))?;
        let cut = self.fracture.break_cells(id, &strike, &state.detached);
        let mut area = 0.;
        let mut nearest = None;
        let mut best = f32::INFINITY;
        for i in cut {
            let cell = &cells[i];
            area += cell.volume / (2. * cell.hull.radius(strike.normal));
            let Some(&chip) = state.chips.get(&cell.triangles.start) else {
                continue;
            };
            let delta = chip.point - strike.point;
            let distance = delta.length_squared();
            if distance < best
                && chip.normal.dot(strike.normal) > 0.99
                && delta.dot(strike.normal).abs() < 0.005
                && !state.disabled(cell.triangles.start)
            {
                best = distance;
                nearest = Some(chip);
            }
        }
        nearest.filter(|_| best <= area / std::f32::consts::PI)
    }

    /// Keep the first contact as a chip for subsequent fracture queries.
    pub fn wear_chip(&self, triangle: usize, loss: f32, strike: Strike) -> Option<f32> {
        self.apply_wear(triangle, loss, strike, true)
    }

    /// Accumulate a normalized loss on the struck cell. At full wear, release
    /// only that cell and unsupported islands. Return None for unprepared faces.
    pub fn wear_cell(&self, triangle: usize, loss: f32, strike: Strike) -> Option<f32> {
        self.apply_wear(triangle, loss, strike, false)
    }

    fn apply_wear(
        &self,
        triangle: usize,
        loss: f32,
        mut strike: Strike,
        chip: bool,
    ) -> Option<f32> {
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
        if chip {
            state.chips.entry(start).or_insert(Hit {
                triangle: Some(triangle),
                point: strike.point,
                normal: strike.normal,
                time: 0.,
            });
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
