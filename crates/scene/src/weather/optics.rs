use super::{Air, WeatherGrid, DROPLET_RADIUS_M, ICE_RADIUS_M, LAYER_EDGES_M};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Band {
    Visible,
    WavelengthNm(f64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub column: usize,
    pub start_m: f64,
    pub end_m: f64,
    pub aerosol_depth: f64,
    pub dust_depth: f64,
    pub liquid_depth: f64,
    pub ice_depth: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Optics {
    pub transmission: f64,
    pub depth: f64,
    pub segments: Vec<Segment>,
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

    fn liquid_extinction(self) -> f64 {
        1.5e-6 * self.liquid_g_kg * self.density_kg_m3() / DROPLET_RADIUS_M
    }

    fn ice_extinction(self) -> f64 {
        1.5e-3 * self.ice_g_kg * self.density_kg_m3() / (917. * ICE_RADIUS_M)
    }
}

impl WeatherGrid {
    /// Visible extinction above detailed terrain, including clouds from higher
    /// neighbours that extend past the local meteorological ceiling.
    #[must_use]
    pub fn visible_extinction_at(&self, point: [f64; 3], ground: f64, tick: u64) -> Option<f64> {
        self.sample_air(point, ground, tick, true)
            .map(Air::visible_extinction_per_m)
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
        let aerosol_scale = match band {
            Band::Visible => 1.,
            Band::WavelengthNm(nm) if nm.is_finite() && nm > 0. => (550. / nm).powf(1.3),
            Band::WavelengthNm(_) => return None,
        };
        let delta: [f64; 3] = std::array::from_fn(|i| end[i] - start[i]);
        let point = |t: f64| -> [f64; 3] { std::array::from_fn(|i| start[i] + t * delta[i]) };
        let length = delta[0].hypot(delta[1]).hypot(delta[2]);
        let mut cuts = vec![0., 1.];
        for (axis, i) in [0, 2].into_iter().enumerate() {
            if delta[i] == 0. {
                continue;
            }
            // Interpolation stencils change at centres, local parcels at faces.
            for edge in 1..i32::try_from(self.size[axis]).ok()?.checked_mul(2)? {
                let t = (self.origin_xz[axis] + 0.5 * f64::from(edge) * self.spacing_m - start[i])
                    / delta[i];
                if t > 0. && t < 1. {
                    cuts.push(t);
                }
            }
        }
        cuts.sort_unstable_by(f64::total_cmp);
        cuts.dedup();
        let mut segments = Vec::new();
        let mut depth = 0.;
        for span in cuts.windows(2) {
            let [x, _, z] = point(f64::midpoint(span[0], span[1]));
            let column = self.index(x, z)?;
            let mut layers = span.to_vec();
            let ground = self.columns[column].ground_m;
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
                for (index, w) in self.climate_at(x, z)?.sources {
                    if w == 0. {
                        continue;
                    }
                    for (edge, _) in super::CLOUD_KNOTS {
                        cut(self.columns[index].ground_m + edge);
                    }
                }
                layers.sort_unstable_by(f64::total_cmp);
                layers.dedup();
            }
            for slice in layers.windows(2) {
                // Along a line, bilinear weights times a linear altitude ramp
                // are cubic. Two Gauss points integrate each piece exactly.
                let mid = f64::midpoint(slice[0], slice[1]);
                let half = 0.5 * (slice[1] - slice[0]);
                let offset = half * 0.577_350_269_189_625_7;
                let mut segment = Segment {
                    column,
                    start_m: slice[0] * length,
                    end_m: slice[1] * length,
                    aerosol_depth: 0.,
                    dust_depth: 0.,
                    liquid_depth: 0.,
                    ice_depth: 0.,
                };
                for t in [mid - offset, mid + offset] {
                    let air = self.sample_air(point(t), ground, tick, true)?;
                    let distance = half * length;
                    segment.aerosol_depth += distance * air.aerosol_per_m * aerosol_scale;
                    segment.dust_depth += distance * air.dust_per_m();
                    segment.liquid_depth += distance * air.liquid_extinction();
                    segment.ice_depth += distance * air.ice_extinction();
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
