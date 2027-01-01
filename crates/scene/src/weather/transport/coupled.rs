use super::outlets::Outlets;
use super::{Column, Forcing, Transport, WeatherGrid, receive};

impl WeatherGrid {
    /// Advance the regional grid once, including all aligned, disjoint fine sites.
    /// The fine solver owns both sides of its perimeter. Reports use each grid's
    /// native column area, including site transfers in the fine reports only.
    ///
    /// # Errors
    /// Rejects misaligned, touching, overlapping or asynchronous sites before any updates.
    pub fn step_refined(
        &mut self,
        forcing: impl Fn(usize) -> Forcing,
        inflow: Option<&Column>,
        sites: &mut [&mut Self],
        fine: impl Fn(usize, usize) -> Forcing,
        mut observe: impl FnMut(usize, Transport),
    ) -> Result<Transport, &'static str> {
        if sites.is_empty() {
            return Ok(self.step_local(forcing, inflow));
        }
        let mut covered = vec![false; self.columns.len()];
        let mut regions = Vec::new();
        for site in sites.iter() {
            let ratio = self.spacing_m / site.spacing_m;
            if ratio <= 1.
                || !ratio.is_finite()
                || ratio.fract() != 0.
                || self.tick_seconds() < 10.
                || site.tick_seconds() > 1.
                || self.tick.checked_mul(10) != Some(site.tick)
            {
                return Err("invalid nested weather spacing or tick");
            }
            let mut bounds = [0..0, 0..0];
            for (axis, range) in bounds.iter_mut().enumerate() {
                let start = (site.origin_xz[axis] - self.origin_xz[axis]) / self.spacing_m;
                let end = start
                    + f64::from(u32::try_from(site.size[axis]).map_err(|_| "site size")?) / ratio;
                let index = |x: f64| {
                    if x.fract() != 0. {
                        return Err("partial regional weather cell");
                    }
                    usize::try_from(genos_math::floor_i32(x)).map_err(|_| "negative site offset")
                };
                *range = index(start)?..index(end)?;
                if range.start >= range.end || range.end > self.size[axis] {
                    return Err("site outside region");
                }
            }
            let [xs, zs] = &bounds;
            for z in zs.start.saturating_sub(1)..self.size[1].min(zs.end + 1) {
                for x in xs.start.saturating_sub(1)..self.size[0].min(xs.end + 1) {
                    let cell = &mut covered[z * self.size[0] + x];
                    if *cell {
                        return Err("merge touching weather sites");
                    }
                    *cell = xs.contains(&x) && zs.contains(&z);
                }
            }
            regions.push(bounds);
        }
        let (exits, links) = Outlets::connect(self, sites, &covered);
        let report = self.advance_open(forcing, inflow, &covered, &exits);
        for _ in 0..10 {
            for (id, site) in sites.iter_mut().enumerate() {
                let link = &links[id];
                let mut step = site.coupled_tick(self, inflow, |i| fine(id, i), &link.exits);
                link.exchange(self, site, &report, &mut step);
                observe(id, step);
            }
        }
        for (site, [xs, zs]) in sites.iter().zip(regions) {
            let n = site.size[0] / xs.len();
            for (row, z) in zs.enumerate() {
                for (col, x) in xs.clone().enumerate() {
                    let target = &mut self.columns[z * self.size[0] + x];
                    let start = n * (row * site.size[0] + col);
                    site.restrict(target, start, n, self.spacing_m);
                }
            }
        }
        Ok(report)
    }

    fn coupled_tick(
        &mut self,
        parent: &mut Self,
        inflow: Option<&Column>,
        forcing: impl Fn(usize) -> Forcing,
        exits: &[bool],
    ) -> Transport {
        let mut report = Transport::default();
        let count = self.substeps(&self.faces(parent, inflow));
        if count > 0 {
            let area = (self.spacing_m / parent.spacing_m).powi(2);
            let mut next = self.columns.clone();
            let mut transfers = Vec::new();
            for _ in 0..count {
                next.copy_from_slice(&self.columns);
                let edges = self.faces(parent, inflow);
                self.transport(
                    &mut next,
                    1. / (self.spacing_m * f64::from(count)),
                    &edges,
                    &mut report,
                    &[],
                    |t| transfers.push(t),
                );
                std::mem::swap(&mut next, &mut self.columns);
                // Debit all faces from their original donor before blending receipts.
                for t in transfers.iter().filter(|t| t.fraction < 0.) {
                    parent.columns[t.parent].anvil_mm += area * t.fraction * t.anvil_mm;
                    parent.columns[t.parent].layers[t.layer].mass_kg_m2 +=
                        area * t.fraction * t.source.mass_kg_m2;
                }
                for t in transfers.drain(..).filter(|t| t.fraction > 0.) {
                    let c = &mut parent.columns[t.parent];
                    c.anvil_mm += area * t.fraction * t.anvil_mm;
                    receive(
                        &mut c.layers[t.layer],
                        t.source,
                        c.ground_m - t.ground_m,
                        area * t.fraction,
                    );
                }
            }
        }
        self.pressure_wind(&self.faces(parent, inflow), &[]);
        self.finish(forcing, report, &[], exits)
    }

    fn restrict(&self, target: &mut Column, start: usize, n: usize, parent_spacing: f64) {
        let weight = (self.spacing_m / parent_spacing).powi(2);
        for a in &mut target.layers {
            a.mass_kg_m2 = 0.;
        }
        target.anvil_mm = 0.;
        target.surface = super::super::Surface::default();
        let s = &mut target.surface;
        for j in 0..n {
            let row = start + j * self.size[0];
            for c in &self.columns[row..row + n] {
                for (a, b) in target.layers.iter_mut().zip(c.layers) {
                    receive(a, b, target.ground_m - c.ground_m, weight);
                }
                target.anvil_mm += weight * c.anvil_mm;
                s.temperature_c += weight * c.surface.temperature_c;
                s.pond_mm += weight * c.surface.pond_mm;
                for (sum, value) in s.paving_mm.iter_mut().zip(c.surface.paving_mm) {
                    *sum += weight * value;
                }
                for (sum, value) in s.paving_ice_mm.iter_mut().zip(c.surface.paving_ice_mm) {
                    *sum += weight * value;
                }
                s.soil_mm += weight * c.surface.soil_mm;
                s.snow_mm += weight * c.surface.snow_mm;
                s.ice_mm += weight * c.surface.ice_mm;
                s.intercepted_mm += weight * c.surface.intercepted_mm;
                s.loose_dust_mg_m2 += weight * c.surface.loose_dust_mg_m2;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advance(parent: &mut WeatherGrid, fine: &mut WeatherGrid) -> Result<(), &'static str> {
        parent.step_refined(
            |_| Forcing::default(),
            None,
            &mut [fine],
            |_, _| Forcing::default(),
            |_, _| {},
        )?;
        Ok(())
    }

    #[test]
    fn detached_anvil_crosses_a_site_without_duplicating_water() -> Result<(), &'static str> {
        let dry = Column::new(0., 20., 0., [10., 0.]);
        let mut wet = dry;
        wet.anvil_mm = 0.5;
        let mut region = WeatherGrid::new([-512., 0.], [3, 1], 512., vec![wet, wet, dry])?;
        let mut site = WeatherGrid::new([0.; 2], [2, 2], 256., vec![dry; 4])?;
        let mut loss = 0.;
        for _ in 0..8 {
            let report = region.step_refined(
                |_| Forcing::default(),
                None,
                &mut [&mut site],
                |_, _| Forcing::default(),
                |_, step| {
                    for flux in step.fluxes {
                        loss += flux.cloud_out_mm / 4.;
                    }
                },
            )?;
            for flux in report.fluxes {
                loss += flux.cloud_out_mm;
            }
            let mean = site.columns().iter().map(|c| c.anvil_mm).sum::<f64>() / 4.;
            assert!((region.columns()[1].anvil_mm - mean).abs() < 1e-10);
            let remaining = region.columns().iter().map(|c| c.anvil_mm).sum::<f64>();
            assert!((remaining + loss - wet.anvil_mm).abs() < 1e-10);
        }
        assert!(region.columns()[2].anvil_mm > 0. && loss > 0.);
        let mut replay = WeatherGrid::restore(&region.snapshot())?;
        let mut patch = WeatherGrid::restore(&site.snapshot())?;
        advance(&mut region, &mut site)?;
        advance(&mut replay, &mut patch)?;
        assert_eq!(replay.state_digest(), region.state_digest());
        assert_eq!(patch.state_digest(), site.state_digest());
        Ok(())
    }

    #[test]
    fn a_front_enters_and_leaves_a_site_without_losing_water() -> Result<(), &'static str> {
        let wet = Column::new(0., 20., 3., [10., 0.]);
        let dry = Column::new(0., 20., 0., [10., 0.]);
        // A duplicate wet column under the site must never supply inflow.
        let mut region = WeatherGrid::new([-512., 0.], [3, 1], 512., vec![wet, wet, dry])?;
        let mut site = WeatherGrid::new([0.; 2], [2, 2], 256., vec![dry; 4])?;
        let water = wet.water_mm();
        for _ in 0..10 {
            advance(&mut region, &mut site)?;
            let [upwind, middle, east] = region.columns() else {
                unreachable!()
            };
            let average = site.columns().iter().map(Column::water_mm).sum::<f64>() / 4.;
            assert!((middle.water_mm() - average).abs() < 1e-9);
            assert!((upwind.water_mm() + average + east.water_mm() - water).abs() < 1e-9);
            assert!(average > 0. && east.water_mm() > 0.);
            for k in 0..wet.layers.len() {
                let mass = region
                    .columns()
                    .iter()
                    .map(|c| c.layers[k].mass_kg_m2)
                    .sum::<f64>();
                assert!((mass - 3. * wet.layers[k].mass_kg_m2).abs() < 1e-8);
            }
        }
        assert!(region.columns()[2].water_mm() > water * 0.4);
        let mut replay = WeatherGrid::restore(&region.snapshot())?;
        let mut patch = WeatherGrid::restore(&site.snapshot())?;
        advance(&mut region, &mut site)?;
        advance(&mut replay, &mut patch)?;
        assert_eq!(replay.state_digest(), region.state_digest());
        assert_eq!(patch.state_digest(), site.state_digest());
        Ok(())
    }

    #[test]
    fn uniform_sea_breeze_crosses_both_axes_without_a_humidity_seam() -> Result<(), &'static str> {
        let marine = Column::new(0., 20., 2., [-6., 8.]);
        let mut parent = WeatherGrid::new([-2560.; 2], [3, 3], 2560., vec![marine; 9])?;
        let mut patch = WeatherGrid::new([0.; 2], [10, 10], 256., vec![marine; 100])?;
        parent.step_refined(
            |_| Forcing::default(),
            Some(&marine),
            &mut [&mut patch],
            |_, _| Forcing::default(),
            |_, _| {},
        )?;
        for c in parent.columns().iter().chain(patch.columns()) {
            let a = c.layers[0];
            assert!((a.humidity_g_kg - marine.layers[0].humidity_g_kg).abs() < 1e-10);
            assert!((a.wind_m_s[0] + 6.).hypot(a.wind_m_s[1] - 8.) < 1e-10);
            assert!((a.mass_kg_m2 / marine.layers[0].mass_kg_m2 - 1.).abs() < 0.01);
        }
        Ok(())
    }

    #[test]
    fn reject_partial_parent_coverage_before_advancing() -> Result<(), &'static str> {
        let air = Column::new(0., 20., 3., [10., 0.]);
        let mut region = WeatherGrid::new([0.; 2], [2, 1], 512., vec![air; 2])?;
        let mut site = WeatherGrid::new([128., 0.], [2, 2], 256., vec![air; 4])?;
        assert!(advance(&mut region, &mut site).is_err());
        assert_eq!((region.tick(), site.tick()), (0, 0));
        Ok(())
    }
}

#[cfg(test)]
mod surface_tests {
    use super::*;

    fn cell(height: f64, mm: f64) -> Column {
        let mut c = Column::new(height, 0., 1., [0.; 2]);
        for layer in &mut c.layers {
            layer.temperature_c = 0.;
        }
        c.surface.pond_mm = mm;
        c.surface.snow_mm = 2. * mm;
        c
    }

    #[test]
    fn two_sites_share_one_donor_by_face_width() -> Result<(), &'static str> {
        let mut parent = WeatherGrid::new(
            [0.; 2],
            [1, 3],
            512.,
            vec![cell(0., 0.), cell(8., 12.), cell(0., 0.)],
        )?;
        let mut north = WeatherGrid::new([0.; 2], [2, 2], 256., vec![cell(0., 0.); 4])?;
        let mut south = WeatherGrid::new([0., 1024.], [4, 4], 128., vec![cell(0., 0.); 16])?;
        let flow = |_| Forcing {
            pond_speed_m_s: 100.,
            snow_speed_m_s: 100.,
            ..Forcing::default()
        };
        let mut counts = [0; 2];
        parent.step_refined(
            flow,
            None,
            &mut [&mut north, &mut south],
            |_, _| flow(0),
            |id, t| {
                counts[id] += 1;
                let area = [0.25, 0.0625][id];
                assert!((t.incoming_surface_mm * area - 1.8).abs() < 1e-9);
                assert_eq!(t.outgoing_surface_mm, 0.);
            },
        )?;
        assert_eq!(counts, [10, 10]);
        for (c, expected) in parent.columns().iter().zip([6., 0., 6.]) {
            assert!((c.surface.pond_mm - expected).abs() < 1e-9);
            assert!((c.surface.snow_mm - 2. * expected).abs() < 1e-9);
        }
        Ok(())
    }

    #[test]
    fn surface_flow_crosses_both_sides_of_a_site_in_native_units() -> Result<(), &'static str> {
        // A covered duplicate is deliberately lower and wetter than the site.
        let mut region = WeatherGrid::new(
            [-512., 0.],
            [3, 1],
            512.,
            vec![cell(3., 10.), cell(-10., 99.), cell(0., 0.)],
        )?;
        let mut site = WeatherGrid::new(
            [0.; 2],
            [2, 2],
            256.,
            vec![cell(1., 0.), cell(2., 3.), cell(1., 0.), cell(2., 3.)],
        )?;
        let mut received = 0.;
        let mut exported = 0.;
        let speed = |v| Forcing {
            pond_speed_m_s: v,
            snow_speed_m_s: v,
            ..Forcing::default()
        };
        let report = region.step_refined(
            |_| speed(25.6),
            None,
            &mut [&mut site],
            |_, _| speed(256.),
            |_, t| {
                received += t.incoming_mm;
                exported += t.outgoing_mm;
            },
        )?;
        // 5 mm of pond and 10 mm of snow across a parent area of four child cells.
        assert!((received - 60.).abs() < 1e-9);
        assert!((exported - 18.).abs() < 1e-9);
        assert_eq!(report.incoming_mm + report.outgoing_mm, 0.);
        assert_eq!(report.fluxes[0].pond_sent_mm, 5.);
        for (c, mm) in region.columns().iter().zip([5., 5., 1.5]) {
            assert!((c.surface.pond_mm - mm).abs() < 1e-9);
            assert!((c.surface.snow_mm - 2. * mm).abs() < 1e-9);
        }
        for (c, mm) in site.columns().iter().zip([10., 0., 10., 0.]) {
            assert!((c.surface.pond_mm - mm).abs() < 1e-9);
        }
        Ok(())
    }
}
