use super::{Air, Column, Forcing, WaterFlux, WeatherGrid};

#[derive(Debug, Default)]
pub struct Transport {
    pub incoming_mm: f64,
    pub outgoing_mm: f64,
    pub outgoing_dust_mg_m2: f64,
    pub incoming_dust_mg_m2: f64,
    pub fluxes: Vec<WaterFlux>,
}

fn receive(target: &mut Air, mut source: Air, dz_m: f64, fraction: f64) {
    source.temperature_c -= 0.0098 * dz_m;
    let incoming = source.mass_kg_m2 * fraction;
    target.mass_kg_m2 += incoming;
    target.blend(source, incoming / target.mass_kg_m2);
}

type Boundary<'a> = [Vec<[Option<&'a Column>; 2]>; 2];

impl WeatherGrid {
    /// Sample one neighboring regional column per exterior face. Missing faces are sealed.
    /// The returned fluxes account for the exchange without mutating the parent grid.
    pub fn step_nested(
        &mut self,
        forcing: impl Fn(usize) -> Forcing,
        regional: &Self,
    ) -> Transport {
        let edges = std::array::from_fn(|axis| {
            (0..self.size[1 - axis])
                .map(|along| {
                    std::array::from_fn(|side| {
                        let mut p = self.origin_xz;
                        let offset = if side == 0 {
                            -0.5
                        } else {
                            f64::from(u32::try_from(self.size[axis]).ok()?) + 0.5
                        };
                        p[axis] += offset * self.spacing_m;
                        p[1 - axis] +=
                            (f64::from(u32::try_from(along).ok()?) + 0.5) * self.spacing_m;
                        regional.columns.get(regional.index(p[0], p[1])?)
                    })
                })
                .collect()
        });
        self.advance(forcing, &edges)
    }

    pub fn step(&mut self, forcing: Forcing, inflow: Option<&Column>) -> Transport {
        self.step_local(|_| forcing, inflow)
    }

    pub fn step_local(
        &mut self,
        forcing: impl Fn(usize) -> Forcing,
        inflow: Option<&Column>,
    ) -> Transport {
        let edges = std::array::from_fn(|axis| vec![[inflow; 2]; self.size[1 - axis]]);
        self.advance(forcing, &edges)
    }

    fn advance(&mut self, forcing: impl Fn(usize) -> Forcing, edges: &Boundary<'_>) -> Transport {
        let mut report = Transport::default();
        let dt = self.tick_seconds();
        let max_speed = self
            .columns
            .iter()
            .chain(edges.iter().flatten().flatten().filter_map(|c| *c))
            .flat_map(|c| &c.layers)
            .map(|a| a.wind_m_s[0].abs() + a.wind_m_s[1].abs())
            .fold(0., f64::max);
        let count = genos_math::floor_i32(2. * max_speed * dt / self.spacing_m).saturating_add(1);
        if max_speed > 0. {
            let mut next = self.columns.clone();
            for _ in 0..count {
                next.copy_from_slice(&self.columns);
                let scale = dt / (self.spacing_m * f64::from(count));
                self.transport(&mut next, scale, edges, &mut report);
                std::mem::swap(&mut next, &mut self.columns);
            }
        }
        report.fluxes = self
            .columns
            .iter_mut()
            .enumerate()
            .map(|(i, c)| c.advance(dt, forcing(i)))
            .collect();
        self.tick += 1;
        report
    }

    fn transport(
        &self,
        next: &mut [Column],
        scale: f64,
        edges: &Boundary<'_>,
        report: &mut Transport,
    ) {
        let width = self.size[0];
        for (i, column) in next.iter_mut().enumerate() {
            let position = [i % width, i / width];
            for air in &mut column.layers {
                let mut loss = 0.;
                for (axis, &v) in air.wind_m_s.iter().enumerate() {
                    let edge = if v > 0. {
                        position[axis] + 1 == self.size[axis]
                    } else {
                        position[axis] == 0
                    };
                    if !edge || edges[axis][position[1 - axis]][usize::from(v > 0.)].is_some() {
                        loss += v.abs() * scale;
                    }
                }
                air.mass_kg_m2 *= 1. - loss;
            }
        }
        for (i, source) in self.columns.iter().enumerate() {
            let position = [i % width, i / width];
            for (k, &air) in source.layers.iter().enumerate() {
                for axis in 0..2 {
                    let offset = [1, width][axis];
                    let at_edge = |positive: bool| {
                        if positive {
                            position[axis] + 1 == self.size[axis]
                        } else {
                            position[axis] == 0
                        }
                    };
                    let neighbors = edges[axis][position[1 - axis]];
                    let wind = air.wind_m_s[axis];
                    let fraction = wind.abs() * scale;
                    if !at_edge(wind > 0.) {
                        let j = if wind > 0. { i + offset } else { i - offset };

                        receive(
                            &mut next[j].layers[k],
                            air,
                            next[j].ground_m - source.ground_m,
                            fraction,
                        );
                    } else if neighbors[usize::from(wind > 0.)].is_some() {
                        report.outgoing_mm += air.water_mm() * fraction;
                        report.outgoing_dust_mg_m2 += air.dust_mg_kg * air.mass_kg_m2 * fraction;
                    }
                    for (side, neighbor) in neighbors.into_iter().enumerate() {
                        if !at_edge(side == 1) {
                            continue;
                        }
                        let Some(outside) = neighbor else {
                            continue;
                        };
                        let incoming = outside.layers[k];
                        let speed = incoming.wind_m_s[axis];
                        if speed != 0. && (speed < 0.) == (side == 1) {
                            let amount = speed.abs() * scale;
                            report.incoming_mm += incoming.water_mm() * amount;
                            report.incoming_dust_mg_m2 +=
                                incoming.dust_mg_kg * incoming.mass_kg_m2 * amount;
                            receive(
                                &mut next[i].layers[k],
                                incoming,
                                source.ground_m - outside.ground_m,
                                amount,
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_faces_use_their_own_upwind_column() -> Result<(), &'static str> {
        let calm = Column::new(0., 20., 0., [0., 0.]);
        let west = Column::new(0., 20., 5., [4., 0.]);
        let east = Column::new(0., 20., 2., [-4., 0.]);
        let parent = WeatherGrid::new([-512., 0.], [3, 1], 512., vec![west, calm, east])?;
        let mut child = WeatherGrid::new([0.; 2], [2, 1], 256., vec![calm; 2])?;
        let report = child.step_nested(|_| Forcing::default(), &parent);
        let incoming = (west.water_mm() + east.water_mm()) * 4. / 256.;
        assert!((report.incoming_mm - incoming).abs() < 1e-9);
        for (column, outside) in child.columns().iter().zip([west, east]) {
            assert!((column.water_mm() - outside.water_mm() * 4. / 256.).abs() < 1e-9);
        }
        Ok(())
    }
}
