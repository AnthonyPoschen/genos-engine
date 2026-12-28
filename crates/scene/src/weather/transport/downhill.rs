use super::{Forcing, WaterFlux, WeatherGrid};

impl WeatherGrid {
    pub(super) fn route_downhill(
        &mut self,
        i: usize,
        input: Forcing,
        covered: &[bool],
        external: bool,
        flux: &mut WaterFlux,
    ) -> Option<usize> {
        let s = &self.columns[i].surface;
        if (s.pond_mm <= 0. || input.pond_speed_m_s <= 0.)
            && (s.snow_mm <= 0. || input.snow_speed_m_s <= 0.)
        {
            return None;
        }
        let lowest = self.lowest_neighbour(i, covered);
        if !external && lowest == i {
            return None;
        }
        let scale = self.tick_seconds() / self.spacing_m;
        let fraction = |speed: f64| (speed.max(0.) * scale).min(1.);
        let s = &mut self.columns[i].surface;
        flux.pond_sent_mm = s.pond_mm * fraction(input.pond_speed_m_s);
        flux.snow_sent_mm = s.snow_mm * fraction(input.snow_speed_m_s);
        s.pond_mm -= flux.pond_sent_mm;
        s.snow_mm -= flux.snow_sent_mm;
        (!external).then_some(lowest)
    }

    pub(super) fn lowest_neighbour(&self, i: usize, covered: &[bool]) -> usize {
        let width = self.size[0];
        let x = i % width;
        let mut lowest = i;
        // Equal drops use a stable W, E, N, S tie break. Surface stores
        // never flow into a parent cell owned by a finer simulation.
        for j in [
            (x > 0).then(|| i - 1),
            (x + 1 < width).then_some(i + 1),
            i.checked_sub(width),
            (i + width < self.columns.len()).then_some(i + width),
        ]
        .into_iter()
        .flatten()
        {
            if covered.get(j) != Some(&true)
                && self.columns[j].ground_m < self.columns[lowest].ground_m
            {
                lowest = j;
            }
        }
        lowest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather::Column;

    #[test]
    fn water_stays_in_a_basin_next_to_a_refined_cell() -> Result<(), &'static str> {
        // The lower cell across the row break is not a neighbour.
        // The only adjacent low cell belongs to a finer grid.
        let mut cells = [4., 1., 0., 3., 2., 4.].map(|y| Column::new(y, 15., 1., [0.; 2]));
        cells[3].surface.pond_mm = 10.;
        let mut grid = WeatherGrid::new([0.; 2], [3, 2], 10., cells.to_vec())?;
        let mut mask = [false; 6];
        mask[4] = true;
        let flow = |_| Forcing {
            pond_speed_m_s: 10.,
            ..Default::default()
        };
        let report = grid.advance_open(flow, None, &mask, &[]);
        assert_eq!(report.fluxes[3].pond_sent_mm, 0.);
        assert_eq!(grid.columns[3].surface.pond_mm, 10.);
        grid.step_local(flow, None);
        assert_eq!(grid.columns[4].surface.pond_mm, 10.);
        Ok(())
    }

    #[test]
    fn slope_transfers_wait_a_tick_and_resume_without_losing_water() -> Result<(), &'static str> {
        let mut cells = [3., 2., 1., 2.].map(|y| Column::new(y, 0., 1., [0.; 2]));
        for c in &mut cells {
            for air in &mut c.layers {
                air.temperature_c = 0.;
            }
        }
        cells[0].surface.pond_mm = 10.;
        cells[0].surface.snow_mm = 8.;
        cells[3].surface.snow_mm = 2.;
        let mut grid = WeatherGrid::new([0.; 2], [4, 1], 10., cells.to_vec())?;
        let forcing = Forcing {
            pond_speed_m_s: 5.,
            snow_speed_m_s: 20.,
            ..Forcing::default()
        };
        let report = grid.step(forcing, None);
        assert_eq!(report.fluxes[0].pond_sent_mm, 5.);
        assert_eq!(report.fluxes[0].snow_sent_mm, 8.);
        assert_eq!(grid.columns[1].surface.pond_mm, 5.);
        assert_eq!(grid.columns[1].surface.snow_mm, 8.);
        assert_eq!(grid.columns[2].surface.snow_mm, 2.);
        let mut restored = WeatherGrid::restore(&grid.snapshot())?;
        for g in [&mut grid, &mut restored] {
            g.step(forcing, None);
            assert_eq!(g.columns[2].surface.snow_mm, 10.);
            assert_eq!(g.columns[2].surface.pond_mm, 2.5);
            assert_eq!(
                g.columns.iter().map(|c| c.surface.pond_mm).sum::<f64>(),
                10.
            );
        }
        assert_eq!(grid, restored);
        Ok(())
    }
}
