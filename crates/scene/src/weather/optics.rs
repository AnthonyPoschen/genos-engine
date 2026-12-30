use super::{Air, WeatherGrid, DROPLET_RADIUS_M, ICE_RADIUS_M, LAYER_EDGES_M};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Band {
    Visible,
    WavelengthNm(f64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    /// Zero for the regional grid, otherwise one plus the site index.
    pub grid: usize,
    pub column: usize,
    pub start_m: f64,
    pub end_m: f64,
    pub aerosol_depth: f64,
    pub dust_depth: f64,
    pub liquid_depth: f64,
    pub ice_depth: f64,
    /// Portion of liquid and ice depth from the lowest three source layers.
    pub fog_depth: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Optics {
    pub transmission: f64,
    pub depth: f64,
    pub segments: Vec<Segment>,
}

impl Optics {
    /// Shared diagnostics for the editor and the command-line probe.
    /// Cloud and fog partition liquid plus ice. Never add both breakdowns.
    #[must_use]
    pub fn segments_json(&self) -> genos_json::Value {
        use genos_json::{array, float, int, object};
        array(
            self.segments
                .iter()
                .map(|s| {
                    object([
                        ("grid", int(i64::try_from(s.grid).unwrap_or(i64::MAX))),
                        ("column", int(i64::try_from(s.column).unwrap_or(i64::MAX))),
                        ("start_m", float(s.start_m)),
                        ("end_m", float(s.end_m)),
                        ("aerosol_depth", float(s.aerosol_depth)),
                        ("dust_depth", float(s.dust_depth)),
                        ("liquid_depth", float(s.liquid_depth)),
                        ("ice_depth", float(s.ice_depth)),
                        ("fog_depth", float(s.fog_depth)),
                        (
                            "cloud_depth",
                            float((s.liquid_depth + s.ice_depth - s.fog_depth).max(0.)),
                        ),
                    ])
                })
                .collect(),
        )
    }
}

impl Air {
    #[must_use]
    pub fn droplet_count_m3(self) -> f64 {
        self.liquid_g_kg * self.density_kg_m3() * 1e-6
            / (4. / 3. * std::f64::consts::PI * DROPLET_RADIUS_M.powi(3))
    }

    #[must_use]
    pub fn visible_extinction_per_m(self) -> f64 {
        self.aerosol_per_m + self.dust_per_m() + self.liquid_extinction() + self.ice_extinction()
    }

    #[must_use]
    pub fn dust_per_m(self) -> f64 {
        self.dust_mg_kg * self.density_kg_m3() * super::DUST_EXTINCTION_M2_MG
    }

    pub(super) fn liquid_extinction(self) -> f64 {
        1.5e-6 * self.liquid_g_kg * self.density_kg_m3() / DROPLET_RADIUS_M
    }

    pub(super) fn ice_extinction(self) -> f64 {
        1.5e-3 * self.ice_g_kg * self.density_kg_m3() / (917. * ICE_RADIUS_M)
    }
}

impl WeatherGrid {
    /// Visible extinction above detailed terrain, including clouds from higher
    /// neighbours that extend past the local meteorological ceiling.
    #[must_use]
    pub fn visible_extinction_at(&self, point: [f64; 3], ground: f64, tick: u64) -> Option<f64> {
        self.sample_air(point, ground, tick, true, std::iter::empty())
            .map(|s| s.0.visible_extinction_per_m())
    }

    /// Point query for sightlines with detailed terrain. As in `optics_with_sites`,
    /// covered regional columns cannot contribute across a local grid edge.
    #[must_use]
    pub fn visible_extinction_with_sites<'a>(
        &self,
        point: [f64; 3],
        ground: f64,
        tick: u64,
        sites: impl Iterator<Item = &'a Self> + Clone,
    ) -> Option<f64> {
        if self.tick != tick || self.index(point[0], point[2]).is_none() {
            return None;
        }
        let mut local = None;
        for site in sites.clone() {
            if site.elapsed_seconds() != self.elapsed_seconds() {
                return None;
            }
            if site.index(point[0], point[2]).is_some() {
                if local.is_some() {
                    return None;
                }
                local = Some(site);
            }
        }
        if let Some(site) = local {
            return self
                .site_air(site, point, ground, sites)
                .map(|s| s.0.visible_extinction_per_m());
        }
        self.sample_air(point, ground, tick, true, sites)
            .map(|s| s.0.visible_extinction_per_m())
    }

    fn edge_fraction(&self, site: &Self, xz: [f64; 2]) -> f64 {
        // Use half the difference between the two centre-to-face
        // distances. Leave the fine interior intact at small ratios.
        let width = (self.spacing_m - site.spacing_m) * 0.25;
        if width <= 0. {
            return 1.;
        }
        let mut edge = width;
        for (axis, pos) in xz.into_iter().enumerate() {
            let offset = pos - site.origin_xz[axis];
            edge = edge
                .min(offset)
                .min(super::grid_coordinate(site.size[axis]) * site.spacing_m - offset);
        }
        (edge / width).clamp(0., 1.)
    }

    // The outer half of a parent cell still has unmasked regional
    // neighbours. Match their upper cloud at the edge, retaining local
    // fog, low cloud and aerosols. Blend extinction in physical units.
    fn site_air<'a>(
        &self,
        site: &Self,
        point: [f64; 3],
        ground: f64,
        sites: impl Iterator<Item = &'a Self> + Clone,
    ) -> Option<(Air, f64)> {
        let (mut air, fog, high) =
            site.sample_air(point, ground, site.tick, true, std::iter::empty())?;
        let t = self.edge_fraction(site, [point[0], point[2]]);
        if t < 1. {
            if let Some((parent, _, remote)) =
                self.sample_air(point, ground, self.tick, true, sites)
            {
                let w = (1. - t).powi(2) * (1. + 2. * t);
                let ratio = parent.density_kg_m3() / air.density_kg_m3();
                air.liquid_g_kg += w * (remote[0] * ratio - high[0]);
                air.ice_g_kg += w * (remote[1] * ratio - high[1]);
                air.dust_mg_kg += w * (remote[2] * ratio - high[2]);
            }
        }
        Some((air, fog))
    }

    #[must_use]
    pub fn optics_between(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        tick: u64,
        band: Band,
    ) -> Option<Optics> {
        for [x, y, z] in [start, end] {
            if !y.is_finite() || y < self.column_at(x, z, tick)?.ground_m {
                return None;
            }
        }
        self.integrate(start, end, Some(band), &[], false)
    }

    /// Integrate the air in the renderer's disjoint, aligned site grids.
    /// Sites replace the parent over their footprints. The caller supplies
    /// the visible endpoint. Extend the lowest layer below mean terrain in
    /// cuttings just as the renderer does. This does not test geometry.
    #[must_use]
    pub fn optics_with_sites(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        tick: u64,
        band: Band,
        sites: &[&Self],
    ) -> Option<Optics> {
        if !self.synchronized(tick, sites) {
            return None;
        }
        for [x, y, z] in [start, end] {
            self.index(x, z)?;
            if !y.is_finite() {
                return None;
            }
        }
        self.integrate(start, end, Some(band), sites, true)
    }

    fn elapsed_seconds(&self) -> u128 {
        u128::from(self.tick) * u128::from(self.step_seconds())
    }

    fn synchronized(&self, tick: u64, sites: &[&Self]) -> bool {
        tick == self.tick
            && sites
                .iter()
                .all(|g| g.elapsed_seconds() == self.elapsed_seconds())
    }

    /// Trace from a receiver toward the sun until the ray leaves the weather
    /// field. This is the unfiltered particle shadow. The sky model accounts
    /// for clear air separately. Terrain and structures do not participate.
    /// Returns None below the horizon or without a synchronized receiver.
    #[must_use]
    pub fn solar_path(
        &self,
        start: [f64; 3],
        toward: [f64; 3],
        tick: u64,
        sites: &[&Self],
    ) -> Option<Optics> {
        if !self.synchronized(tick, sites)
            || !start[1].is_finite()
            || !toward.iter().all(|v| v.is_finite())
            || toward[1] <= 0.
        {
            return None;
        }
        self.index(start[0], start[2])?;
        let ceiling = std::iter::once(self)
            .chain(sites.iter().copied())
            .flat_map(|grid| grid.columns.iter().zip(grid.cloud_outflow()))
            .map(|(column, spread)| {
                let mut top = column.ground_m + column.cloud_top_m();
                for ((centre, half, _), sigma) in
                    super::outflow::BANDS.into_iter().zip(spread.extinction)
                {
                    if sigma > 0. {
                        top = top.max(centre + half);
                    }
                }
                top
            })
            .fold(start[1], f64::max);
        let mut limit = (ceiling - start[1]) / toward[1];
        let mut edges = [0.; 3];
        for (axis, i) in [0, 2].into_iter().enumerate() {
            if toward[i] == 0. {
                continue;
            }
            let mut edge = self.origin_xz[axis];
            if toward[i] > 0. {
                edge += self.spacing_m * f64::from(u32::try_from(self.size[axis]).ok()?);
            }
            edges[i] = edge;
            limit = limit.min((edge - start[i]) / toward[i]);
        }
        // The positive edge is exclusive. Clip there but only sample the
        // interior quadrature points, including when the ray exits sideways.
        let mut end = std::array::from_fn(|i| start[i] + limit * toward[i]);
        // Reconstructing a clipped endpoint can round past the map and
        // create an extra integration interval entirely outside the grid.
        for i in [0, 2] {
            if toward[i] > 0. {
                end[i] = end[i].min(edges[i]);
            } else if toward[i] < 0. {
                end[i] = end[i].max(edges[i]);
            }
        }
        if !end.iter().all(|v| v.is_finite()) {
            return None;
        }
        self.integrate(start, end, None, sites, true)
    }

    fn integrate(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        band: Option<Band>,
        sites: &[&Self],
        extend: bool,
    ) -> Option<Optics> {
        let aerosol_scale = match band {
            None => 0.,
            Some(Band::Visible) => 1.,
            Some(Band::WavelengthNm(nm)) if nm.is_finite() && nm > 0. => (550. / nm).powf(1.3),
            Some(Band::WavelengthNm(_)) => return None,
        };
        let delta: [f64; 3] = std::array::from_fn(|i| end[i] - start[i]);
        let point = |t: f64| -> [f64; 3] { std::array::from_fn(|i| start[i] + t * delta[i]) };
        let length = delta[0].hypot(delta[1]).hypot(delta[2]);
        let mut cuts = vec![0., 1.];
        for grid in std::iter::once(self).chain(sites.iter().copied()) {
            // Avoid cutting the ray on grid lines extended from remote sites.
            if (0..2).any(|axis| {
                let x = start[axis * 2];
                let y = end[axis * 2];
                x.max(y) < grid.origin_xz[axis]
                    || x.min(y)
                        >= grid.origin_xz[axis]
                            + grid.spacing_m
                                * f64::from(i32::try_from(grid.size[axis]).unwrap_or(i32::MAX))
            }) {
                continue;
            }
            for (axis, i) in [0, 2].into_iter().enumerate() {
                if delta[i] == 0. {
                    continue;
                }
                // Interpolation stencils change at centres, local parcels at faces.
                for edge in 0..=i32::try_from(grid.size[axis]).ok()?.checked_mul(2)? {
                    let t = (grid.origin_xz[axis] + 0.5 * f64::from(edge) * grid.spacing_m
                        - start[i])
                        / delta[i];
                    if t > 0. && t < 1. {
                        cuts.push(t);
                    }
                }
            }
        }
        cuts.sort_unstable_by(f64::total_cmp);
        cuts.dedup();
        let mut segments = Vec::new();
        let mut depth = 0.;
        for span in cuts.windows(2) {
            let [x, _, z] = point(f64::midpoint(span[0], span[1]));
            let mut active = self;
            let mut id = 0;
            for (index, site) in sites.iter().enumerate() {
                if site.index(x, z).is_some() {
                    if id != 0 {
                        return None;
                    }
                    active = *site;
                    id = index + 1;
                }
            }
            let column = active.index(x, z)?;
            let mut layers = span.to_vec();
            let transition = id != 0 && self.edge_fraction(active, [x, z]) < 1.;
            let mut storm = transition;
            let mut compact = false;
            let ground = active.columns[column].ground_m;
            // A nearly horizontal ray can graze the sloping crown for
            // only a few metres. Layer heights alone give no cuts at all
            // on a level ray. Refine sloping regional crowns and shallow margins.
            let grids = std::iter::once(active).chain(transition.then_some(self));
            let lateral = delta[0].hypot(delta[2]) * (span[1] - span[0]);
            if lateral > 0. {
                let high = point(span[0])[1].max(point(span[1])[1]);
                let low = point(span[0])[1].min(point(span[1])[1]);
                for grid in grids.clone() {
                    let sources = grid.climate_at(x, z)?.sources;
                    let fine = grid.spacing_m <= 1024.;
                    let mut margin = false;
                    let mut tower = false;
                    let mut min_scale = 1_f64;
                    let mut max_scale = 0_f64;
                    for (i, w) in sources {
                        let c = &grid.columns[i];
                        if w == 0. || high <= c.ground_m + 720. {
                            continue;
                        }
                        tower |= !fine && c.cloud_top_m() > 3000.;
                        let upper = c.layers[4];
                        if low < c.ground_m + 3000. && upper.liquid_g_kg + upper.ice_g_kg > 0. {
                            margin = true;
                            if fine {
                                let scale = grid.upper_cloud_scale(i).clamp(1. / 3., 1.);
                                compact |= scale < 7. / 12.;
                                min_scale = min_scale.min(scale);
                                max_scale = max_scale.max(scale);
                            }
                        }
                    }
                    // Refine where a bank thins into clear air or a shorter neighbour.
                    let slope = if fine {
                        min_scale < max_scale
                            || (max_scale > 1. / 3. && grid.tower_limit(sources) < max_scale)
                    } else {
                        margin && grid.tower_limit(sources) < 1.
                    };
                    if tower || slope {
                        storm = true;
                        // Bound work even for a very large user grid.
                        let spacing = if fine { 16. } else { 32. };
                        let pieces = genos_math::floor_i32((lateral / spacing).ceil().min(128.));
                        for i in 1..pieces {
                            layers.push(
                                span[0] + (span[1] - span[0]) * f64::from(i) / f64::from(pieces),
                            );
                        }
                        break;
                    }
                }
            }
            if delta[1] != 0. {
                let mut cut = |y: f64| {
                    let t = (y - start[1]) / delta[1];
                    if t > span[0] && t < span[1] {
                        layers.push(t);
                    }
                };
                for edge in LAYER_EDGES_M {
                    cut(ground + edge);
                }
                // A parent anvil can contribute above an otherwise
                // clear patch. Split at its profile knots as well.
                for (index, grid) in grids.enumerate() {
                    let masked = if id == 0 || index > 0 { sites } else { &[] };
                    let masked = masked.iter().copied();
                    let Some(sources) = grid.optical_sources(x, z, masked) else {
                        continue;
                    };
                    let limit = grid.tower_limit(sources);
                    for (index, w) in sources {
                        if w == 0. {
                            continue;
                        }
                        for (lo, hi) in grid.columns[index].fog_ramps() {
                            cut(grid.columns[index].ground_m + lo);
                            cut(grid.columns[index].ground_m + hi);
                        }
                        for ((centre, half, _), sigma) in super::outflow::BANDS
                            .into_iter()
                            .zip(grid.cloud_outflow()[index].extinction)
                        {
                            if sigma > 0. {
                                cut(centre - half);
                                cut(centre);
                                cut(centre + half);
                            }
                        }
                        let (has_core, edges) = grid.upper_edges(index, limit);
                        storm |= has_core;
                        for edge in edges {
                            cut(grid.columns[index].ground_m + edge);
                        }
                        for (edge, _) in super::CLOUD_KNOTS {
                            cut(grid.columns[index].ground_m + edge);
                        }
                    }
                }
            }
            layers.sort_unstable_by(f64::total_cmp);
            layers.dedup();
            for slice in layers.windows(2) {
                // Bilinear weights times altitude ramps are cubic. A storm
                // core raises the degree to five. Use three Gauss points
                // also for the non-polynomial, height-varying crown.
                let mid = f64::midpoint(slice[0], slice[1]);
                let half = 0.5 * (slice[1] - slice[0]);
                const LINEAR: [(f64, f64); 2] =
                    [(-0.577_350_269_189_625_7, 1.), (0.577_350_269_189_625_7, 1.)];
                const CUBIC: [(f64, f64); 3] = [
                    (-0.774_596_669_241_483_4, 5. / 9.),
                    (0., 8. / 9.),
                    (0.774_596_669_241_483_4, 5. / 9.),
                ];
                // The product of three cubic profiles has degree nine.
                const COMPACT: [(f64, f64); 5] = [
                    (-0.906_179_845_938_664, 0.236_926_885_056_189_1),
                    (-0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
                    (0., 128. / 225.),
                    (0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
                    (0.906_179_845_938_664, 0.236_926_885_056_189_1),
                ];
                let samples = if compact {
                    &COMPACT[..]
                } else if storm {
                    &CUBIC[..]
                } else {
                    &LINEAR[..]
                };
                let mut segment = Segment {
                    grid: id,
                    column,
                    start_m: slice[0] * length,
                    end_m: slice[1] * length,
                    aerosol_depth: 0.,
                    dust_depth: 0.,
                    liquid_depth: 0.,
                    ice_depth: 0.,
                    fog_depth: 0.,
                };
                for &(offset, weight) in samples {
                    let p = point(mid + half * offset);
                    let floor = if extend { ground.min(p[1]) } else { ground };
                    let (air, fog_per_m) = if id == 0 {
                        let (air, fog, _) =
                            self.sample_air(p, floor, self.tick, true, sites.iter().copied())?;
                        (air, fog)
                    } else {
                        self.site_air(active, p, floor, sites.iter().copied())?
                    };
                    let distance = half * length * weight;
                    segment.aerosol_depth += distance * air.aerosol_per_m * aerosol_scale;
                    segment.dust_depth += distance * air.dust_per_m();
                    segment.liquid_depth += distance * air.liquid_extinction();
                    segment.ice_depth += distance * air.ice_extinction();
                    segment.fog_depth += distance * fog_per_m;
                }
                depth += segment.aerosol_depth
                    + segment.dust_depth
                    + segment.liquid_depth
                    + segment.ice_depth;
                segments.push(segment);
            }
        }
        Some(Optics {
            transmission: genos_math::transmittance(depth),
            depth,
            segments,
        })
    }
}
