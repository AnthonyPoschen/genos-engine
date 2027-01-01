//! Fixed-step CPU weather. Positions are map [x, altitude above sea level, z] in metres.
mod airflow;
pub use airflow::Airflow;
mod column;
mod optics;
mod outflow;
pub use outflow::CloudOutflow;
mod runoff;
pub use runoff::*;
mod snapshot;
mod surface;
#[cfg(test)]
mod tests;
mod transport;

pub use column::*;
pub use optics::*;
pub use surface::*;
pub use transport::*;

fn grid_coordinate(index: usize) -> f64 {
    f64::from(i32::try_from(index).unwrap_or(i32::MAX))
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherGrid {
    origin_xz: [f64; 2],
    size: [usize; 2],
    spacing_m: f64,
    columns: Vec<Column>,
    outflow: outflow::Cache,
    normals: std::sync::Arc<[Climate]>,
    tick: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Climate {
    pub temperature_c: f64,
    pub humidity_g_kg: f64,
    pub wind_m_s: [f64; 2],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClimateSample {
    pub normal: Climate,
    pub sources: [(usize, f64); 4],
}

// Symmetric transitions conserve each low layer's vertical particle
// integral. Continue the first layer into cuttings below surveyed ground.
impl Column {
    /// Optical half-width about the 50 m layer boundary in metres.
    /// This is a reconstruction heuristic, independent of water transport.
    /// Stable inversions inhibit exchange. Shear and exposed ground widen
    /// the mixing zone. Dry air above the bank limits its reach.
    #[must_use]
    pub fn fog_half_width_m(&self) -> f64 {
        let [surface, fog, above, ..] = self.layers;
        let shear =
            |a: Air, b: Air| (a.wind_m_s[0] - b.wind_m_s[0]).hypot(a.wind_m_s[1] - b.wind_m_s[1]);
        let mixing = (shear(surface, fog) + shear(fog, above)) / 3.;
        let exposure = 1. - self.material.shelter;
        let stability = ((above.temperature_c - fog.temperature_c + 0.9) / 3.).clamp(0., 1.);
        let moisture = above.relative_humidity().clamp(0., 1.);
        let spread =
            ((0.25 + 0.55 * exposure + mixing) * (1. - stability) * (0.5 + 0.5 * moisture))
                .clamp(0., 1.);
        // Share quarter-metre knots with the GPU. Even at full spread
        // the lower knot cannot cross the 12 m shoulder of layer zero.
        10. + (112. * spread).round() * 0.25
    }

    fn fog_ramps(&self) -> [(f64, f64); 3] {
        let width = self.fog_half_width_m();
        [(8., 12.), (50. - width, 50. + width), (180., 220.)]
    }
}

fn fog_weights(column: &Column, height: f64) -> [f64; 3] {
    let [a, b, c] = column
        .fog_ramps()
        .map(|(lo, hi)| ((height - lo) / (hi - lo)).clamp(0., 1.));
    [1. - a, a - b, b - c]
}

// Piecewise linear optical reconstruction. Each basis has the same integral
// as its source layer (600 and 2200 m). The shoulders return the mass lost
// to the outer tapers. Keep in sync with weather_grid.glsl and shadow_top.
const CLOUD_KNOTS: [(f64, [f64; 2]); 8] = [
    (200., [0., 0.]),
    (300., [1.5, 0.]),
    (400., [1., 0.]),
    (720., [1., 0.]),
    (880., [0., 1.]),
    (2600., [0., 1.]),
    (2800., [0., 1.5]),
    (3000., [0., 0.]),
];

fn cloud_weights(height: f64) -> [f64; 2] {
    if !(200.0..3000.0).contains(&height) {
        return [0.; 2];
    }
    let i = CLOUD_KNOTS.partition_point(|&(edge, _)| edge <= height);
    let (lo, a) = CLOUD_KNOTS[i - 1];
    let (hi, b) = CLOUD_KNOTS[i];
    let t = (height - lo) / (hi - lo);
    std::array::from_fn(|j| a[j] + (b[j] - a[j]) * t)
}

// Compress the upper layer about its wet base or dry midpoint without moving the lower
// deck or dust. The reciprocal scale preserves the vertical optical depth.
const UPPER_MID_M: f64 = 1900.;

impl WeatherGrid {
    /// Reconstruct a narrower vertical extent where the surrounding air
    /// contains little cloud water. A separable tent over five cell centres
    /// limits the effect of a single saturated edge column. Clamp at the
    /// grid boundary, as in horizontal interpolation. Values above one
    /// stretch a convective cloud about its base after filling the taper.
    #[must_use]
    pub fn upper_cloud_scale(&self, index: usize) -> f64 {
        let Some(column) = self.columns.get(index) else {
            return 1.;
        };
        let upper = column.layers[4];
        if upper.liquid_g_kg + upper.ice_g_kg == 0. {
            return 1.;
        }
        let [w, h] = self.size;
        let x = index % w;
        let z = index / w;
        let weights = [1., 2., 3., 2., 1.];
        let mut fill = 0.;
        for (j, wz) in weights.into_iter().enumerate() {
            let row = (z + j).saturating_sub(2).min(h - 1) * w;
            for (i, wx) in weights.into_iter().enumerate() {
                let a = self.columns[row + (x + i).saturating_sub(2).min(w - 1)].layers[4];
                fill += wx * wz * ((a.liquid_g_kg + a.ice_g_kg) / 0.02).min(1.);
            }
        }
        let shallow = 0.25 + 0.75 * (fill / 81.);
        // First fill the missing thickness at the edge. Otherwise a
        // trace of convection would instantly replace a compact spline
        // with a full deck. Quantise only the extension past a full deck.
        let scale = shallow + (column.cloud_top_m() - 3000.) / 2280.;
        if scale > 1. {
            1. + ((scale - 1.) * 3648.).round() / 3648.
        } else {
            scale
        }
    }

    /// How strongly the upper deck should remain attached to the layer
    /// below it. At optical depth one over a kilometre the lower cloud
    /// anchors the join at 800 m. Dust alone cannot anchor a cloud.
    #[must_use]
    pub fn cloud_attachment(&self, index: usize) -> u8 {
        let Some(column) = self.columns.get(index) else {
            return 0;
        };
        let low = column.layers[3];
        let t = (1000. * (low.liquid_extinction() + low.ice_extinction())).min(1.);
        let weight = (255. * t * t * (3. - 2. * t)).round();
        u8::try_from(genos_math::floor_i32(weight)).unwrap_or_default()
    }

    fn upper_pivot(&self, index: usize, scale: f64) -> f64 {
        if scale > 1. {
            720.
        } else {
            UPPER_MID_M - 1100. * f64::from(self.cloud_attachment(index)) / 255.
        }
    }

    fn storm_fraction(&self, index: usize, scale: f64) -> f64 {
        if scale > 1. {
            return (scale - 2.).clamp(0., 1.);
        }
        let upper = self.columns[index].layers[4];
        let sigma = upper.liquid_extinction() + upper.ice_extinction();
        let dense = ((sigma - 0.012) / 0.018).clamp(0., 1.);
        // At a sparse edge, a flat deck exposes the outline of each
        // contributing cell. Round the profile from four ninths down
        // to two ninths occupied, preserving the integrated water path.
        let sparse = (3.5 - 6. * scale).clamp(0., 1.);
        dense.max(sparse) * (4. * (1. - scale)).min(1.)
    }

    // A growing tower can return to a full deck, but cannot use the
    // shallow profile whose attachment byte has a different meaning.
    fn limited_scale(scale: f64, limit: f64) -> f64 {
        if scale > 1. { scale.min(limit.max(1.)) } else { scale.min(limit) }
    }

    fn upper_edges(&self, index: usize, limit: f64) -> (bool, impl Iterator<Item = f64>) {
        let scale = Self::limited_scale(self.upper_cloud_scale(index), limit);
        let storm = scale != 1. && self.storm_fraction(index, scale) > 0.;
        let pivot = self.upper_pivot(index, scale);
        let edge = move |y| pivot + (y - pivot) * scale;
        let core = [800., 1350., 1900., 2450.]
            .into_iter()
            .filter_map(move |y| storm.then_some(edge(y)));
        let deck = CLOUD_KNOTS[3..].iter().filter_map(move |&(y, _)| {
            (scale != 1.).then_some(edge(y))
        });
        (storm, core.chain(deck))
    }

    /// Rows run along +x, followed by +z. The origin is the minimum corner.
    /// # Errors
    /// Rejects an invalid extent, incomplete rows or nonphysical initial stores.
    pub fn new(
        origin_xz: [f64; 2],
        size: [usize; 2],
        spacing_m: f64,
        columns: Vec<Column>,
    ) -> Result<Self, &'static str> {
        if size.contains(&0)
            || size.iter().any(|&n| i32::try_from(n).is_err())
            || size[0].checked_mul(size[1]) != Some(columns.len())
            || !spacing_m.is_finite()
            || spacing_m <= 0.
            || !origin_xz.into_iter().all(f64::is_finite)
        {
            return Err("invalid weather grid extent or column count");
        }
        Self::validate_columns(&columns)?;
        let normals = columns
            .iter()
            .map(|c| Climate {
                temperature_c: c.surface.temperature_c,
                humidity_g_kg: c.layers[0].humidity_g_kg,
                wind_m_s: c.layers[0].wind_m_s,
            })
            .collect();
        Ok(Self {
            origin_xz,
            size,
            spacing_m,
            columns,
            outflow: outflow::Cache::default(),
            normals,
            tick: 0,
        })
    }

    fn validate_columns(columns: &[Column]) -> Result<(), &'static str> {
        for c in columns {
            let s = c.surface;
            let valid = |v: f64| v.is_finite() && v >= 0.;
            if !c.material.valid()
                || !c.ground_m.is_finite()
                || !s.temperature_c.is_finite()
                || ![
                    c.anvil_mm,
                    s.pond_mm,
                    s.paving_mm[0],
                    s.paving_mm[1],
                    s.paving_ice_mm[0],
                    s.paving_ice_mm[1],
                    s.soil_mm,
                    s.snow_mm,
                    s.ice_mm,
                    s.intercepted_mm,
                    s.loose_dust_mg_m2,
                ]
                .into_iter()
                .all(valid)
                || c.layers.iter().any(|a| {
                    ![
                        a.humidity_g_kg,
                        a.liquid_g_kg,
                        a.ice_g_kg,
                        a.aerosol_per_m,
                        a.dust_mg_kg,
                    ]
                    .into_iter()
                    .all(valid)
                        || !a.wind_m_s.into_iter().all(f64::is_finite)
                        || !a.temperature_c.is_finite()
                        || !valid(a.mass_kg_m2)
                        || a.mass_kg_m2 <= 0.
                        || !valid(a.pressure_pa)
                        || a.pressure_pa <= 0.
                })
            {
                return Err("invalid initial weather column");
            }
        }
        Ok(())
    }

    /// Replace the current state while keeping the grid's climate and simulation time.
    ///
    /// # Errors
    /// Invalid columns or a changed column count leave the grid untouched.
    pub fn replace_columns(&mut self, columns: Vec<Column>) -> Result<(), &'static str> {
        if columns.len() != self.columns.len() {
            return Err("weather column count changed");
        }
        Self::validate_columns(&columns)?;
        self.columns = columns;
        self.outflow.0.take();
        Ok(())
    }

    /// Minimum map corner in meters, column counts along X and Z, and spacing in meters.
    #[must_use]
    pub fn layout(&self) -> ([f64; 2], [usize; 2], f64) {
        (self.origin_xz, self.size, self.spacing_m)
    }

    #[must_use]
    pub fn tick(&self) -> u64 {
        self.tick
    }

    #[must_use]
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    #[must_use]
    pub fn tick_seconds(&self) -> f64 {
        f64::from(self.step_seconds())
    }

    fn step_seconds(&self) -> u32 {
        if self.spacing_m <= 256. {
            1
        } else {
            10
        }
    }

    fn coordinate(&self, x: f64, z: f64) -> Option<([usize; 2], [f64; 2])> {
        let mut cell = [0; 2];
        let mut fraction = [0.; 2];
        for (i, v) in [x, z].into_iter().enumerate() {
            let u = (v - self.origin_xz[i]) / self.spacing_m;
            let floor = genos_math::floor_i32(u);
            cell[i] = usize::try_from(floor).ok()?;
            if !u.is_finite() || cell[i] >= self.size[i] {
                return None;
            }
            fraction[i] = u - f64::from(floor);
        }
        Some((cell, fraction))
    }

    #[must_use]
    pub fn climate_at(&self, x: f64, z: f64) -> Option<ClimateSample> {
        let (cell, fraction) = self.coordinate(x, z)?;
        let pair = |i: usize| {
            let signed = fraction[i] - 0.5;
            let neighbor = if signed < 0. {
                cell[i].saturating_sub(1)
            } else {
                (cell[i] + 1).min(self.size[i] - 1)
            };
            [(cell[i], 1. - signed.abs()), (neighbor, signed.abs())]
        };
        let mut normal = Climate::default();
        let sources = std::array::from_fn(|i| {
            let (col, wx) = pair(0)[i % 2];
            let (row, wz) = pair(1)[i / 2];
            let index = row * self.size[0] + col;
            let weight = wx * wz;
            let sample = self.normals[index];
            normal.temperature_c += weight * sample.temperature_c;
            normal.humidity_g_kg += weight * sample.humidity_g_kg;
            for axis in 0..2 {
                normal.wind_m_s[axis] += weight * sample.wind_m_s[axis];
            }
            (index, weight)
        });
        Some(ClimateSample { normal, sources })
    }

    fn index(&self, x: f64, z: f64) -> Option<usize> {
        let ([col, row], _) = self.coordinate(x, z)?;
        Some(row * self.size[0] + col)
    }

    /// Return the simulated column containing the position, including surface stores.
    #[must_use]
    pub fn column_at(&self, x: f64, z: f64, tick: u64) -> Option<&Column> {
        (tick == self.tick).then_some(())?;
        self.columns.get(self.index(x, z)?)
    }

    #[must_use]
    pub fn weather_at(&self, [x, y, z]: [f64; 3], tick: u64) -> Option<Air> {
        let ground = self.column_at(x, z, tick)?.ground_m;
        self.air_over_terrain([x, y, z], ground, tick)
    }

    /// A station at a specified height above the simulated column.
    #[must_use]
    pub fn air_above_ground(&self, [x, z]: [f64; 2], height: f64, tick: u64) -> Option<Air> {
        let ground = self.column_at(x, z, tick)?.ground_m;
        self.air_over_terrain([x, ground + height, z], ground, tick)
    }

    /// Use the detailed terrain for the local surface layer. Evaluate each
    /// neighbour's elevated cloud at the same absolute altitude before blending.
    #[must_use]
    pub fn air_over_terrain(&self, point: [f64; 3], ground: f64, tick: u64) -> Option<Air> {
        self.sample_air(point, ground, tick, false, std::iter::empty())
            .map(|s| s.0)
    }

    fn optical_sources<'a>(
        &self,
        x: f64,
        z: f64,
        masked: impl Iterator<Item = &'a Self> + Clone,
    ) -> Option<[(usize, f64); 4]> {
        let mut sources = self.climate_at(x, z)?.sources;
        if masked.clone().next().is_some() {
            // Remove covered centres and rescale the remaining weights.
            // Substituting the containing column would switch the entire
            // missing share discontinuously at each parent face.
            let mut total = 0.;
            for (index, weight) in &mut sources {
                if *weight == 0. {
                    continue;
                }
                let centre = |axis: usize, i: usize| -> Option<f64> {
                    Some(
                        self.origin_xz[axis]
                            + (f64::from(i32::try_from(i).ok()?) + 0.5) * self.spacing_m,
                    )
                };
                let cx = centre(0, *index % self.size[0])?;
                let cz = centre(1, *index / self.size[0])?;
                if masked.clone().any(|site| site.index(cx, cz).is_some()) {
                    *weight = 0.;
                }
                total += *weight;
            }
            if total <= 0. {
                return None;
            }
            for (_, weight) in &mut sources {
                *weight /= total;
            }
        }
        Some(sources)
    }

    // Taper the resolved upper deck toward its centre height where the
    // stencil crosses clear air. Keep the vertical integral unchanged.
    // Match tower_limit in weather_grid.glsl, including detached outflow.
    fn tower_limit(&self, sources: [(usize, f64); 4]) -> f64 {
        let fine = self.spacing_m <= 1024.;
        let mut thickness = 0.;
        let mut cover = 0.;
        let mut growth = 0.;
        for (i, weight) in sources {
            if weight > 0. {
                let column = &self.columns[i];
                let upper = column.layers[4];
                let sigma = upper.liquid_extinction() * (1. - self.cloud_outflow()[i].diverted)
                    + upper.ice_extinction();
                let occupied = weight * (sigma * if fine { 320. } else { 2000. }).min(1.);
                cover += occupied;
                if (fine && occupied > 0.) || column.cloud_top_m() > 3000. {
                    let scale = self.upper_cloud_scale(i);
                    growth += weight * (scale - 1.).max(0.);
                    thickness += occupied * (scale.clamp(1. / 3., 1.) - 1. / 3.);
                }
            }
        }
        // Convective columns already narrow above the base. Hand off
        // over the first 160 m of growth per occupied fraction. This
        // keeps a mature tower from contracting again at a thin margin.
        let rise = (growth * (2280. / 160.) / cover.max(1e-6)).min(1.);
        let taper = (1. - rise).powi(2) * (1. + 2. * rise);
        if fine {
            // Cap each contributing deck at the interpolated thickness.
            // Dry neighbours taper toward one third. An isolated puff
            // keeps its profile and the original horizontal shoulder.
            // A narrow strip has no complete 5x5 footprint. Preserve
            // its measured cross-section as it fades into clear air.
            let support = if self.size.iter().any(|&n| n < 5) {
                cover.max(1e-6)
            } else {
                1.
            };
            let height = (1. / 3. + thickness / support).min(1.);
            return height + (1. - taper) * (10240. / 2280. + 1. - height);
        }
        let limit = 1. + growth - 0.75 * (1. - cover) * taper;
        let t = ((self.spacing_m - 1024.) / 1024.).min(1.);
        let max = 1. + 10240. / 2280.;
        max + (limit - max) * t * t * (3. - 2. * t)
    }

    fn sample_air<'a>(
        &self,
        [x, y, z]: [f64; 3],
        ground: f64,
        tick: u64,
        optical: bool,
        masked: impl Iterator<Item = &'a Self> + Clone,
    ) -> Option<(Air, f64, [f64; 3])> {
        let height = y - ground;
        if !height.is_finite() || height < 0. {
            return None;
        }
        let column = self.column_at(x, z, tick)?;
        let layer = LAYER_EDGES_M.partition_point(|&edge| edge <= height) - 1;
        let mut air = if optical && layer == column.layers.len() {
            // Above this column only a higher neighbour can contribute.
            // Density cancels when converting back to optical depth.
            Air {
                aerosol_per_m: 0.,
                ..column.layers[4]
            }
        } else {
            *column.layers.get(layer)?
        };
        let density = air.density_kg_m3();
        let mut fog_per_m = 0.;
        let mut high = [0.; 3];
        if optical || layer >= 3 {
            air.liquid_g_kg = 0.;
            air.ice_g_kg = 0.;
            air.dust_mg_kg = 0.;
        }
        let sources = self.optical_sources(x, z, masked)?;
        let limit = if sources.iter().any(|&(i, w)| w > 0. && y >= self.columns[i].ground_m + 720.) {
            self.tower_limit(sources)
        } else {
            f64::INFINITY
        };
        // The two weights on each axis are the centre and its neighbour.
        // Multiply the linear tent by smoothstep(w)/w on sparse shoulders.
        let shoulder = if self.spacing_m <= 1024. {
            let f = self.coordinate(x, z)?.1.map(|u| (u - 0.5).abs());
            let [a, b, c, d] = [1. - f[0], f[0], 1. - f[1], f[1]].map(|w| w * (3. - 2. * w));
            [a * c, b * c, a * d, b * d]
        } else {
            [1.; 4]
        };
        for ((source_index, weight), horizontal) in sources.into_iter().zip(shoulder) {
            if weight == 0. {
                continue;
            }
            let source = &self.columns[source_index];
            let h = y - source.ground_m;
            if optical && h < 220. {
                for (a, vertical) in source.layers.iter().zip(fog_weights(source, h)) {
                    if vertical == 0. {
                        continue;
                    }
                    let scale = weight * vertical * a.density_kg_m3() / density;
                    air.liquid_g_kg += scale * a.liquid_g_kg;
                    air.ice_g_kg += scale * a.ice_g_kg;
                    air.dust_mg_kg += scale * a.dust_mg_kg;
                    fog_per_m += weight * vertical * (a.liquid_extinction() + a.ice_extinction());
                }
            }
            let spread = &self.cloud_outflow()[source_index];
            if (2700.0..11600.).contains(&y) {
                for ((centre, half, _), sigma) in outflow::BANDS.into_iter().zip(spread.extinction)
                {
                    let strength = (1. - (y - centre).abs() / half).max(0.);
                    high[0] +=
                        weight * strength * sigma * DROPLET_RADIUS_M / (1.5e-6 * density);
                }
            }
            let scale = if h >= CLOUD_KNOTS[3].0 && h < source.cloud_top_m() {
                self.upper_cloud_scale(source_index)
            } else {
                1.
            };
            let extent = Self::limited_scale(scale, limit);
            let base = cloud_weights(h);
            let upper = if extent == 1. {
                base[1]
            } else {
                // Towers grow about the base. A thin cloud above a wet
                // layer contracts toward the join. Dust stays in place.
                let pivot = self.upper_pivot(source_index, extent);
                let y = pivot + (h - pivot) / extent - UPPER_MID_M;
                let deck = cloud_weights(UPPER_MID_M + y)[1];
                // A cubic B-spline tapers cloud margins without changing
                // the integrated water path. Both bases integrate to 2200 m.
                let t = y.abs() / 1100.;
                let core = (16. / 3.) * ((1. - t).max(0.).powi(3) - 4. * (0.5 - t).max(0.).powi(3));
                // A deep tower retains a wet base. The triangular part
                // integrates to 590 m, leaving 1610 m for the crown.
                let core = if extent > 1. {
                    let foot = ((y + 1180.) / 160.).min(-y / 1020.).max(0.);
                    foot + core * (1610. / 2200.)
                } else {
                    core
                };
                let sparse = (3.5 - 6. * scale).clamp(0., 1.);
                let profile = deck + self.storm_fraction(source_index, extent) * (core - deck);
                profile * (1. + sparse * (horizontal - 1.)) / extent
            };
            for (offset, vertical) in [base[0], upper].into_iter().enumerate() {
                if vertical == 0. && base[offset] == 0. {
                    continue;
                }
                let sample = source.layers[3 + offset];
                let scale = weight * sample.density_kg_m3() / density;
                let retained = if offset == 1 {
                    1. - spread.diverted
                } else {
                    1.
                };
                let liquid = scale * vertical * sample.liquid_g_kg * retained;
                let ice = scale * vertical * sample.ice_g_kg;
                let dust = scale * base[offset] * sample.dust_mg_kg;
                if offset == 1 {
                    high[0] += liquid;
                    high[1] += ice;
                    high[2] += dust;
                } else {
                    air.liquid_g_kg += liquid;
                    air.ice_g_kg += ice;
                    air.dust_mg_kg += dust;
                }
            }
        }
        air.liquid_g_kg += high[0];
        air.ice_g_kg += high[1];
        air.dust_mg_kg += high[2];
        Some((air, fog_per_m, high))
    }
}

#[test]
fn replace_weather_preserves_clock_and_normals() -> Result<(), &'static str> {
    let original = Column::new(0., 20., 5., [0.; 2]);
    let mut grid = WeatherGrid::new([0.; 2], [1, 1], 256., vec![original])?;
    grid.tick = 17;
    let normal = grid.climate_at(1., 1.).ok_or("climate")?.normal;
    let snow = Column::new(0., -5., 1., [2.; 2]);
    grid.replace_columns(vec![snow])?;
    assert_eq!(grid.climate_at(1., 1.).ok_or("climate")?.normal, normal);
    let mut bad = snow;
    bad.layers[0].humidity_g_kg = -1.;
    assert!(grid.replace_columns(vec![bad]).is_err());
    assert!(grid.replace_columns(vec![]).is_err());
    assert_eq!(grid.column_at(1., 1., 17), Some(&snow));
    Ok(())
}
