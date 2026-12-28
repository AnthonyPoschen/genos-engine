//! Fixed-step CPU weather. Positions are map [x, altitude above sea level, z] in metres.
mod column;
mod optics;
mod snapshot;
mod surface;
#[cfg(test)]
mod tests;
mod transport;

pub use column::*;
pub use optics::*;
pub use surface::*;
pub use transport::*;

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherGrid {
    origin_xz: [f64; 2],
    size: [usize; 2],
    spacing_m: f64,
    columns: Vec<Column>,
    normals: Vec<Climate>,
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

impl WeatherGrid {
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
        for c in &columns {
            let s = c.surface;
            let valid = |v: f64| v.is_finite() && v >= 0.;
            if !c.material.valid()
                || !c.ground_m.is_finite()
                || !s.temperature_c.is_finite()
                || ![
                    s.pond_mm,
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
            normals,
            tick: 0,
        })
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
        self.sample_air(point, ground, tick, false, &[])
    }

    fn sample_air(
        &self,
        [x, y, z]: [f64; 3],
        ground: f64,
        tick: u64,
        optical: bool,
        masked: &[&Self],
    ) -> Option<Air> {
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
        if layer >= 3 {
            air.liquid_g_kg = 0.;
            air.ice_g_kg = 0.;
            air.dust_mg_kg = 0.;
        }
        for (index, weight) in self.climate_at(x, z)?.sources {
            if weight == 0. {
                continue;
            }
            let source = if masked.is_empty() {
                &self.columns[index]
            } else {
                let centre = |axis: usize, i: usize| -> Option<f64> {
                    Some(
                        self.origin_xz[axis]
                            + (f64::from(i32::try_from(i).ok()?) + 0.5) * self.spacing_m,
                    )
                };
                let cx = centre(0, index % self.size[0])?;
                let cz = centre(1, index / self.size[0])?;
                if masked.iter().any(|site| site.index(cx, cz).is_some()) {
                    column
                } else {
                    &self.columns[index]
                }
            };
            for (offset, vertical) in cloud_weights(y - source.ground_m).into_iter().enumerate() {
                if vertical == 0. {
                    continue;
                }
                let sample = source.layers[3 + offset];
                let scale = vertical * weight * sample.density_kg_m3() / density;
                air.liquid_g_kg += scale * sample.liquid_g_kg;
                air.ice_g_kg += scale * sample.ice_g_kg;
                air.dust_mg_kg += scale * sample.dust_mg_kg;
            }
        }
        Some(air)
    }
}
