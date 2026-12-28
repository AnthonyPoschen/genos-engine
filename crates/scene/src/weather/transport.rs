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

impl WeatherGrid {
    pub fn step(&mut self, forcing: Forcing, inflow: Option<&Column>) -> Transport {
        self.step_local(|_| forcing, inflow)
    }

    pub fn step_local(
        &mut self,
        forcing: impl Fn(usize) -> Forcing,
        inflow: Option<&Column>,
    ) -> Transport {
        let mut report = Transport::default();
        let dt = self.tick_seconds();
        let max_speed = self
            .columns
            .iter()
            .chain(inflow)
            .flat_map(|c| &c.layers)
            .map(|a| a.wind_m_s[0].abs() + a.wind_m_s[1].abs())
            .fold(0., f64::max);
        let count = genos_math::floor_i32(2. * max_speed * dt / self.spacing_m).saturating_add(1);
        if max_speed > 0. {
            let mut next = self.columns.clone();
            for _ in 0..count {
                next.copy_from_slice(&self.columns);
                let scale = dt / (self.spacing_m * f64::from(count));
                self.transport(&mut next, scale, inflow, &mut report);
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
        inflow: Option<&Column>,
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
                    if !edge || inflow.is_some() {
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
                    } else if inflow.is_some() {
                        report.outgoing_mm += air.water_mm() * fraction;
                        report.outgoing_dust_mg_m2 += air.dust_mg_kg * air.mass_kg_m2 * fraction;
                    }
                    if let Some(ocean) = inflow {
                        let incoming = ocean.layers[k];
                        let speed = incoming.wind_m_s[axis];
                        if speed != 0. && at_edge(speed < 0.) {
                            let amount = speed.abs() * scale;
                            report.incoming_mm += incoming.water_mm() * amount;
                            report.incoming_dust_mg_m2 +=
                                incoming.dust_mg_kg * incoming.mass_kg_m2 * amount;
                            receive(
                                &mut next[i].layers[k],
                                incoming,
                                source.ground_m - ocean.ground_m,
                                amount,
                            );
                        }
                    }
                }
            }
        }
    }
}
