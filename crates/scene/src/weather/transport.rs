mod downhill;
mod outlets;
mod pressure;

use super::{Air, Column, Forcing, WaterFlux, WeatherGrid};

#[derive(Debug, Default)]
pub struct Transport {
    pub incoming_mm: f64,
    pub outgoing_mm: f64,
    /// Surface water equivalents already counted in `incoming_mm` and `outgoing_mm`.
    pub incoming_surface_mm: f64,
    pub outgoing_surface_mm: f64,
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

#[derive(Clone, Copy)]
struct Face<'a> {
    column: &'a Column,
    parent: Option<usize>,
}
type Boundary<'a> = [Vec<[Option<Face<'a>>; 2]>; 2];

struct Exchange {
    anvil_mm: f64,
    parent: usize,
    layer: usize,
    source: Air,
    ground_m: f64,
    fraction: f64,
}

impl WeatherGrid {
    /// Sample one neighboring regional column per exterior face. Missing faces are sealed.
    /// The returned fluxes account for the exchange without mutating the parent grid.
    pub fn step_nested(
        &mut self,
        forcing: impl Fn(usize) -> Forcing,
        regional: &Self,
    ) -> Transport {
        self.advance(forcing, &self.faces(regional, None), &[], &[])
    }

    fn faces<'a>(&self, regional: &'a Self, inflow: Option<&'a Column>) -> Boundary<'a> {
        std::array::from_fn(|axis| {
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
                        let parent = regional.index(p[0], p[1]);
                        let column = parent.map(|i| &regional.columns[i]).or(inflow)?;
                        Some(Face { column, parent })
                    })
                })
                .collect()
        })
    }

    pub fn step(&mut self, forcing: Forcing, inflow: Option<&Column>) -> Transport {
        self.step_local(|_| forcing, inflow)
    }

    pub fn step_local(
        &mut self,
        forcing: impl Fn(usize) -> Forcing,
        inflow: Option<&Column>,
    ) -> Transport {
        self.advance_open(forcing, inflow, &[], &[])
    }

    fn advance_open(
        &mut self,
        forcing: impl Fn(usize) -> Forcing,
        inflow: Option<&Column>,
        covered: &[bool],
        outlets: &[bool],
    ) -> Transport {
        let face = inflow.map(|column| Face {
            column,
            parent: None,
        });
        let edges = std::array::from_fn(|axis| vec![[face; 2]; self.size[1 - axis]]);
        self.advance(forcing, &edges, covered, outlets)
    }

    fn substeps(&self, edges: &Boundary<'_>) -> i32 {
        let dt = self.tick_seconds();
        let max_speed = self
            .columns
            .iter()
            .chain(
                edges
                    .iter()
                    .flatten()
                    .flatten()
                    .filter_map(|c| c.map(|f| f.column)),
            )
            .flat_map(|c| &c.layers)
            .map(|a| a.wind_m_s[0].abs() + a.wind_m_s[1].abs())
            .fold(0., f64::max);
        let count = genos_math::floor_i32(2. * max_speed * dt / self.spacing_m).saturating_add(1);
        if max_speed > 0. { count } else { 0 }
    }

    fn advance(
        &mut self,
        forcing: impl Fn(usize) -> Forcing,
        edges: &Boundary<'_>,
        covered: &[bool],
        outlets: &[bool],
    ) -> Transport {
        let mut report = Transport::default();
        let dt = self.tick_seconds();
        let count = self.substeps(edges);
        if count > 0 {
            let mut next = self.columns.clone();
            for _ in 0..count {
                next.copy_from_slice(&self.columns);
                let scale = dt / (self.spacing_m * f64::from(count));
                self.transport(&mut next, scale, edges, &mut report, covered, |_| {});
                std::mem::swap(&mut next, &mut self.columns);
            }
        }
        self.pressure_wind(edges, covered);
        self.finish(forcing, report, covered, outlets)
    }
    fn finish(
        &mut self,
        forcing: impl Fn(usize) -> Forcing,
        mut report: Transport,
        covered: &[bool],
        outlets: &[bool],
    ) -> Transport {
        let dt = self.tick_seconds();
        report.fluxes.reserve(self.columns.len());
        let mut receipts = Vec::new();
        for i in 0..self.columns.len() {
            if covered.get(i) == Some(&true) {
                report.fluxes.push(WaterFlux::default());
                continue;
            }
            let input = forcing(i);
            let mut flux = self.columns[i].advance(dt, input);
            if let Some(target) =
                self.route_downhill(i, input, covered, outlets.get(i) == Some(&true), &mut flux)
            {
                receipts.push((target, flux.pond_sent_mm, flux.snow_sent_mm));
            }
            report.fluxes.push(flux);
        }
        // All donors finish first so new arrivals cannot move twice or
        // undergo phase change in the same tick based on iteration order.
        for (i, pond, snow) in receipts {
            self.columns[i].surface.pond_mm += pond;
            self.columns[i].surface.snow_mm += snow;
        }
        self.outflow.0.take();
        self.tick += 1;
        report
    }

    fn at_edge(&self, position: [usize; 2], axis: usize, positive: bool) -> bool {
        position[axis] == if positive { self.size[axis] - 1 } else { 0 }
    }

    fn transport(
        &self,
        next: &mut [Column],
        scale: f64,
        edges: &Boundary<'_>,
        report: &mut Transport,
        covered: &[bool],
        mut exchange: impl FnMut(Exchange),
    ) {
        let width = self.size[0];
        let masked = |i: usize| covered.get(i).copied().unwrap_or(false);
        let neighbor = |i, axis: usize, positive| {
            let offset = [1, width][axis];
            if positive { i + offset } else { i - offset }
        };
        for (i, column) in next.iter_mut().enumerate() {
            if masked(i) {
                continue;
            }
            let position = [i % width, i / width];
            for (k, air) in column.layers.iter_mut().enumerate() {
                let mut loss = 0.;
                for (axis, &v) in air.wind_m_s.iter().enumerate() {
                    let edge = self.at_edge(position, axis, v > 0.);
                    let open = if edge {
                        edges[axis][position[1 - axis]][usize::from(v > 0.)].is_some()
                    } else {
                        !masked(neighbor(i, axis, v > 0.))
                    };
                    if open {
                        loss += v.abs() * scale;
                    }
                }
                if k == 4 {
                    column.anvil_mm *= 1. - loss;
                }
                air.mass_kg_m2 *= 1. - loss;
            }
        }
        for (i, source) in self.columns.iter().enumerate() {
            if masked(i) {
                continue;
            }
            let position = [i % width, i / width];
            for (k, &air) in source.layers.iter().enumerate() {
                let anvil = if k == 4 { source.anvil_mm } else { 0. };
                for axis in 0..2 {
                    let neighbors = edges[axis][position[1 - axis]];
                    let wind = air.wind_m_s[axis];
                    let fraction = wind.abs() * scale;
                    if !self.at_edge(position, axis, wind > 0.) {
                        let j = neighbor(i, axis, wind > 0.);
                        if !masked(j) {
                            next[j].anvil_mm += anvil * fraction;
                            receive(
                                &mut next[j].layers[k],
                                air,
                                next[j].ground_m - source.ground_m,
                                fraction,
                            );
                        }
                    } else if let Some(face) = neighbors[usize::from(wind > 0.)] {
                        if let Some(parent) = face.parent {
                            exchange(Exchange {
                                parent,
                                layer: k,
                                source: air,
                                anvil_mm: anvil,
                                ground_m: source.ground_m,
                                fraction,
                            });
                        }
                        report.outgoing_mm += (air.water_mm() + anvil) * fraction;
                        report.outgoing_dust_mg_m2 += air.dust_mg_kg * air.mass_kg_m2 * fraction;
                    }
                    for (side, neighbor) in neighbors.into_iter().enumerate() {
                        if !self.at_edge(position, axis, side == 1) {
                            continue;
                        }
                        let Some(outside) = neighbor else {
                            continue;
                        };
                        let incoming = outside.column.layers[k];
                        let speed = incoming.wind_m_s[axis];
                        if speed != 0. && (speed < 0.) == (side == 1) {
                            let amount = speed.abs() * scale;
                            let cloud = if k == 4 { outside.column.anvil_mm } else { 0. };
                            next[i].anvil_mm += amount * cloud;
                            if let Some(parent) = outside.parent {
                                exchange(Exchange {
                                    parent,
                                    layer: k,
                                    source: incoming,
                                    anvil_mm: cloud,
                                    ground_m: outside.column.ground_m,
                                    fraction: -amount,
                                });
                            }
                            report.incoming_mm += (incoming.water_mm() + cloud) * amount;
                            report.incoming_dust_mg_m2 +=
                                incoming.dust_mg_kg * incoming.mass_kg_m2 * amount;
                            receive(
                                &mut next[i].layers[k],
                                incoming,
                                source.ground_m - outside.column.ground_m,
                                amount,
                            );
                        }
                    }
                }
            }
        }
    }
}

mod coupled;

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
