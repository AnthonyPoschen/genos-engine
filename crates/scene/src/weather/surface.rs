use super::{Column, Surface, WaterFlux, WeatherGrid, LAYER_EDGES_M};

pub const FUSION_J_PER_MM_M2: f64 = 334_000.;
pub const DUST_EXTINCTION_M2_MG: f64 = 0.0006;
pub const DUST_SETTLING_M_S: f64 = 0.003;
pub const DUST_WASHOUT_PER_MM: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceMaterial {
    pub soil_capacity_mm: f64,
    pub infiltration_mm_h: f64,
    pub shelter: f64,
    pub interception_mm: f64,
    pub erodible: f64,
    pub wind_threshold_m_s: f64,
    pub heat_capacity_j_m2_k: f64,
}

impl Default for SurfaceMaterial {
    fn default() -> Self {
        Self {
            soil_capacity_mm: 0.,
            infiltration_mm_h: 0.,
            shelter: 0.,
            interception_mm: 0.,
            erodible: 0.,
            wind_threshold_m_s: 6.,
            heat_capacity_j_m2_k: 200_000.,
        }
    }
}

impl SurfaceMaterial {
    pub(super) fn valid(self) -> bool {
        (0.0..=1.).contains(&self.shelter)
            && (0.0..=1.).contains(&self.erodible)
            && self.heat_capacity_j_m2_k > 0.
            && [
                self.soil_capacity_mm,
                self.infiltration_mm_h,
                self.interception_mm,
                self.wind_threshold_m_s,
                self.heat_capacity_j_m2_k,
            ]
            .into_iter()
            .all(|v| v.is_finite() && v >= 0.)
    }
}

impl Surface {
    /// Depth needed for continuous wetting before depressions start to fill.
    pub const FILM_MM: f64 = 0.2;

    #[must_use]
    pub fn standing_mm(self) -> f64 {
        (self.pond_mm - Self::FILM_MM).max(0.)
    }

    pub(super) fn receive(
        &mut self,
        rain: f64,
        snow: f64,
        material: SurfaceMaterial,
        flux: &mut WaterFlux,
    ) {
        let blocked = rain * material.shelter;
        let retained = blocked.min((material.interception_mm - self.intercepted_mm).max(0.));
        self.intercepted_mm += retained;
        flux.intercepted_mm += retained;
        flux.runoff_mm += blocked - retained + snow * material.shelter;
        self.pond_mm += rain - blocked;
        self.snow_mm += snow * (1. - material.shelter);
    }

    /// Return snowmelt and the signed melt budget left after snow, in mm.
    pub(super) fn phase_change(&mut self, capacity: f64, flux: &mut WaterFlux) -> (f64, f64) {
        let melt_budget = self.temperature_c * capacity / FUSION_J_PER_MM_M2;
        let snow_loss = self.snow_mm.min(melt_budget.max(0.));
        if melt_budget < 0. {
            flux.frozen_mm = self.pond_mm.min(-melt_budget);
            self.ice_mm += flux.frozen_mm;
            self.pond_mm -= flux.frozen_mm;
        } else {
            let ice_loss = self.ice_mm.min(melt_budget - snow_loss);
            self.snow_mm -= snow_loss;
            self.ice_mm -= ice_loss;
            flux.melted_mm = snow_loss + ice_loss;
            self.pond_mm += flux.melted_mm;
        }
        self.temperature_c += (flux.frozen_mm - flux.melted_mm) * FUSION_J_PER_MM_M2 / capacity;
        (snow_loss, melt_budget - snow_loss)
    }
}

impl Column {
    #[must_use]
    pub fn dust_mg_m2(&self) -> f64 {
        self.surface.loose_dust_mg_m2
            + self
                .layers
                .iter()
                .map(|a| a.mass_kg_m2 * a.dust_mg_kg)
                .sum::<f64>()
    }

    pub(super) fn update_dust(&mut self, hours: f64, flux: &mut WaterFlux) {
        let rain = flux.rain_mm + flux.external_mm;
        let s = &mut self.surface;
        let m = self.material;
        if s.loose_dust_mg_m2 > 0.
            && m.erodible > 0.
            && s.pond_mm + s.ice_mm + s.snow_mm + rain <= 0.
        {
            let air = &mut self.layers[0];
            let wind = air.wind_m_s[0].hypot(air.wind_m_s[1]) * (1. - m.shelter);
            let dryness = (1. - s.soil_mm / (0.3 * m.soil_capacity_mm).max(0.01)).max(0.);
            let excess = (wind - m.wind_threshold_m_s).max(0.);
            flux.emitted_mg_m2 =
                (hours * dryness * m.erodible * excess.powi(2)).min(s.loose_dust_mg_m2);
            s.loose_dust_mg_m2 -= flux.emitted_mg_m2;
            air.dust_mg_kg += flux.emitted_mg_m2 / air.mass_kg_m2;
        }
        for (i, air) in self.layers.iter_mut().enumerate() {
            if air.dust_mg_kg <= 0. {
                continue;
            }
            let settling =
                DUST_SETTLING_M_S * hours * 3600. / (LAYER_EDGES_M[i + 1] - LAYER_EDGES_M[i]);
            let lost = air.dust_mg_kg * (1. - (-settling - DUST_WASHOUT_PER_MM * rain).exp());
            air.dust_mg_kg -= lost;
            flux.deposited_mg_m2 += lost * air.mass_kg_m2;
        }
        s.loose_dust_mg_m2 += flux.deposited_mg_m2;
    }
}

impl WeatherGrid {
    #[must_use]
    pub fn surface_at(&self, x: f64, z: f64, tick: u64) -> Option<(Surface, SurfaceMaterial)> {
        if tick != self.tick {
            return None;
        }
        let c = &self.columns[self.index(x, z)?];
        Some((c.surface, c.material))
    }
}
