//! Wind response to layer convergence and divergence. Air remains in the
//! conservative transport pass, including water, heat and dust.
use super::{Air, Boundary, WeatherGrid};

fn gradient(left: Air, right: Air) -> f64 {
    // The resting layer mass is proportional to hydrostatic pressure.
    // Compare fractional anomalies so terrain alone cannot create wind.
    let a = left.mass_kg_m2 / left.pressure_pa;
    let b = right.mass_kg_m2 / right.pressure_pa;
    let ratio = (a - b) / (a + b);
    ratio.signum() * (ratio.abs() - 0.025).max(0.)
}

impl WeatherGrid {
    pub(super) fn pressure_wind(&mut self, edges: &Boundary<'_>, covered: &[bool]) {
        // A reduced wave speed lets the wind evolve on the weather clock.
        // Limit the pressure Courant number on unusually short cells.
        let dt_dx = self.tick_seconds() / self.spacing_m;
        let speed = 32_f64.min(0.125 / dt_dx);
        let impulse = speed * speed * dt_dx;
        let [width, height] = self.size;
        // Stage impulses so all faces use the same wind sample.
        let mut changes = vec![[[0.; 2]; 5]; self.columns.len()];
        for i in 0..self.columns.len() {
            if covered.get(i) == Some(&true) {
                continue;
            }
            let pos = [i % width, i / width];
            for axis in 0..2 {
                let stride = [1, width][axis];
                let size = [width, height][axis];
                let faces = edges[axis][pos[1 - axis]];
                // A regional neighbour advances once per ten fine steps. Do
                // not apply ten full impulses against the same outer wind.
                let coarse = (pos[axis] == 0 && faces[0].is_some_and(|face| face.parent.is_some()))
                    || (pos[axis] + 1 == size
                        && faces[1].is_some_and(|face| face.parent.is_some()));
                let cap = if coarse { 0.025 } else { 0.25 };
                for k in 0..self.columns[i].layers.len() {
                    let a = self.columns[i].layers[k];
                    let left = if pos[axis] > 0 {
                        self.columns[i - stride].layers[k]
                    } else {
                        faces[0].map_or(a, |f| f.column.layers[k])
                    };
                    let right = if pos[axis] + 1 < size {
                        self.columns[i + stride].layers[k]
                    } else {
                        faces[1].map_or(a, |f| f.column.layers[k])
                    };
                    changes[i][k][axis] = (impulse * (gradient(left, a) + gradient(a, right))
                        + 0.5
                            * speed
                            * dt_dx
                            * (left.wind_m_s[axis] + right.wind_m_s[axis] - 2. * a.wind_m_s[axis]))
                        .clamp(-cap, cap);
                }
            }
        }
        for (column, delta) in self.columns.iter_mut().zip(changes) {
            for (air, [x, z]) in column.layers.iter_mut().zip(delta) {
                air.wind_m_s[0] += x;
                air.wind_m_s[1] += z;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::weather::WeatherGrid;
    use crate::weather::{Column, Forcing};

    #[test]
    fn crossing_winds_leave_air_for_the_next_forecast() -> Result<(), &'static str> {
        for (spacing, sign) in [(2560., -1.), (2560., 1.), (256., -1.), (256., 1.)] {
            let mut cells = Vec::new();
            for i in 0..16 {
                let v = if i < 8 { sign * 5. } else { -sign * 5. };
                cells.push(Column::new(0., 20., 5., [v, 0.]));
            }
            let mass = cells[0].layers[0].mass_kg_m2;
            let water = cells[0].water_mm() * 16.;
            let mut grid = WeatherGrid::new([0.; 2], [16, 1], spacing, cells)?;
            for step in 0..720 {
                grid.step(Forcing::default(), None);
                let mut total = 0.;
                for c in grid.columns() {
                    let ratio = c.layers[0].mass_kg_m2 / mass;
                    assert!(
                        (0.5..=2.).contains(&ratio),
                        "spacing={spacing} wind={sign} step={step} ratio={ratio}"
                    );
                    total += c.layers[0].mass_kg_m2;
                }
                assert!((total - 16. * mass).abs() < 1e-8);
                assert!(
                    (grid.columns().iter().map(Column::water_mm).sum::<f64>() - water).abs() < 1e-8
                );
            }
        }
        Ok(())
    }
}
