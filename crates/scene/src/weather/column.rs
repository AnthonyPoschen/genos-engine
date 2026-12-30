use super::SurfaceMaterial;
pub const LAYER_EDGES_M: [f64; 6] = [0., 10., 50., 200., 800., 3000.];
pub const DROPLET_RADIUS_M: f64 = 10e-6;
pub const ICE_RADIUS_M: f64 = 30e-6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Air {
    pub temperature_c: f64,
    pub humidity_g_kg: f64,
    pub pressure_pa: f64,
    pub wind_m_s: [f64; 2],
    pub liquid_g_kg: f64,
    pub ice_g_kg: f64,
    pub aerosol_per_m: f64,
    pub dust_mg_kg: f64,
    pub mass_kg_m2: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Surface {
    pub temperature_c: f64,
    pub soil_mm: f64,
    /// All free surface water, including the initial wet film.
    pub pond_mm: f64,
    /// Response of exposed pavement without and with drains. These
    /// alternative material depths do not add water to the cell budget.
    pub paving_mm: [f64; 2],
    /// Frozen water equivalent for each pavement response.
    pub paving_ice_mm: [f64; 2],
    pub snow_mm: f64,
    pub ice_mm: f64,
    pub intercepted_mm: f64,
    pub loose_dust_mg_m2: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Column {
    /// Suspended water equivalent above the resolved layers. Advected
    /// with the upper wind, independently of precipitation below.
    pub anvil_mm: f64,
    pub ground_m: f64,
    pub surface: Surface,
    pub material: SurfaceMaterial,
    pub layers: [Air; LAYER_EDGES_M.len() - 1],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CloudExchange {
    /// Air changes per hour across the top of the resolved atmosphere.
    pub turnover_per_h: f64,
    /// Temperature of the incoming air at the top layer centre.
    pub temperature_c: f64,
    /// Incoming specific humidity relative to saturation at the incoming temperature.
    pub saturation_fraction: f64,
    /// Water equivalent of incoming condensate if the entire top layer were replaced.
    pub condensate_mm: f64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Forcing {
    pub cloud: CloudExchange,
    /// Suspended water supplied by upper air independently of convective uplift.
    pub high_cloud_target_mm: f64,
    pub absorbed_w_m2: f64,
    pub cooling_c_h: f64,
    pub evaporation_mm_h: f64,
    pub mixing_per_h: f64,
    pub fallout_per_h: f64,
    pub runoff_mm_h: f64,
    /// Grid-only downhill speeds for ponded water and snow water equivalent.
    pub pond_speed_m_s: f64,
    pub snow_speed_m_s: f64,
    pub rain_mm_h: f64,
    pub seasonal_target_c: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WaterFlux {
    pub rain_mm: f64,
    pub snowfall_mm: f64,
    pub evaporation_mm: f64,
    pub runoff_mm: f64,
    /// Internal transfers to a lower neighbour, excluded from exported runoff.
    pub pond_sent_mm: f64,
    pub snow_sent_mm: f64,
    pub external_mm: f64,
    pub cloud_in_mm: f64,
    pub cloud_out_mm: f64,
    pub intercepted_mm: f64,
    pub infiltrated_mm: f64,
    pub frozen_mm: f64,
    pub melted_mm: f64,
    pub emitted_mg_m2: f64,
    pub deposited_mg_m2: f64,
}

#[must_use]
pub fn saturation_g_kg(temperature_c: f64, pressure_pa: f64) -> f64 {
    let t = temperature_c.clamp(-90., 80.);
    let vapor = (611.2 * (17.67 * t / (243.5 + t)).exp()).min(pressure_pa);
    622. * vapor / (pressure_pa - 0.378 * vapor)
}

impl Air {
    /// Suspended liquid retained before rain starts, in grams per kilogram.
    pub const SUSPENDED_G_KG: f64 = 0.06;

    /// Bulk approximation for coalescence. Dilute droplets remain optically
    /// active and available for evaporation. Only excess water falls as rain.
    #[must_use]
    pub fn rain_water_g_kg(self) -> f64 {
        (self.liquid_g_kg - Self::SUSPENDED_G_KG).max(0.)
    }

    #[must_use]
    pub fn dew_point_c(self) -> Option<f64> {
        if self.humidity_g_kg <= 0. {
            return None;
        }
        let vapor = self.humidity_g_kg * self.pressure_pa / (622. + 0.378 * self.humidity_g_kg);
        let log = (vapor / 611.2).ln();
        Some(243.5 * log / (17.67 - log))
    }

    #[must_use]
    pub fn relative_humidity(self) -> f64 {
        let q = saturation_g_kg(self.temperature_c, self.pressure_pa);
        self.humidity_g_kg * (622. + 0.378 * q) / (q * (622. + 0.378 * self.humidity_g_kg))
    }

    #[must_use]
    pub fn density_kg_m3(self) -> f64 {
        self.pressure_pa
            / (287.05 * (273.15 + self.temperature_c) * (1. + 0.00061 * self.humidity_g_kg))
    }

    #[must_use]
    pub fn water_mm(self) -> f64 {
        (self.humidity_g_kg + self.liquid_g_kg + self.ice_g_kg) * self.mass_kg_m2 / 1000.
    }

    pub(super) fn blend(&mut self, other: Self, fraction: f64) {
        let mix = |a: &mut f64, b: f64| *a += (b - *a) * fraction;
        mix(&mut self.temperature_c, other.temperature_c);
        mix(&mut self.humidity_g_kg, other.humidity_g_kg);
        mix(&mut self.liquid_g_kg, other.liquid_g_kg);
        mix(&mut self.ice_g_kg, other.ice_g_kg);
        mix(&mut self.aerosol_per_m, other.aerosol_per_m);
        mix(&mut self.dust_mg_kg, other.dust_mg_kg);
        for axis in 0..2 {
            mix(&mut self.wind_m_s[axis], other.wind_m_s[axis]);
        }
    }

    fn equilibrate(&mut self) {
        let total = self.humidity_g_kg + self.liquid_g_kg + self.ice_g_kg;
        let latent = if self.temperature_c < 0. { 2.82 } else { 2.49 };
        let temperature = |vapor| self.temperature_c + latent * (self.humidity_g_kg - vapor);
        let mut high = total;
        if total > saturation_g_kg(temperature(total), self.pressure_pa) {
            let mut low = 0.;
            for _ in 0..36 {
                let mid = f64::midpoint(low, high);
                if mid > saturation_g_kg(temperature(mid), self.pressure_pa) {
                    high = mid;
                } else {
                    low = mid;
                }
            }
        }
        self.temperature_c = temperature(high);
        self.humidity_g_kg = high;
        (self.liquid_g_kg, self.ice_g_kg) = if self.temperature_c < 0. {
            (0., total - high)
        } else {
            (total - high, 0.)
        };
    }
}

impl Column {
    /// Maximum optical top above terrain before edge taper. Extrapolate unresolved convection from
    /// warm, saturated, precipitating air with a cooling profile. This is
    /// a rendering and sightline approximation, not another water store.
    /// Quantise growth in 0.625 m steps to match the packed GPU profile.
    #[must_use]
    pub fn cloud_top_m(&self) -> f64 {
        let air = self.layers[4];
        // Reserve deep profiles for substantial rain. Light showers
        // still feed the shallow cloud and its precipitation.
        let rain = (air.rain_water_g_kg() - 0.4).max(0.);
        if rain == 0. || air.temperature_c <= 0. {
            return LAYER_EDGES_M[5];
        }
        let warmth = (air.temperature_c / 15.).min(1.);
        let cooling = ((self.layers[0].temperature_c - air.temperature_c - 6.) / 6.).clamp(0., 1.);
        let moisture = ((air.relative_humidity() - 0.8) * 5.).clamp(0., 1.);
        let growth = (rain / 1.6).min(1.) * moisture * warmth * cooling;
        let room = (13240. - self.ground_m - LAYER_EDGES_M[5]).clamp(0., 10240.);
        LAYER_EDGES_M[5] + 0.625 * (growth * room / 0.625).round()
    }

    #[must_use]
    pub fn new(ground_m: f64, temperature_c: f64, humidity_g_kg: f64, wind_m_s: [f64; 2]) -> Self {
        let layers = std::array::from_fn(|i| {
            let height = f64::midpoint(LAYER_EDGES_M[i], LAYER_EDGES_M[i + 1]);
            let pressure_pa = 101_325. * (-(ground_m + height) / 8400.).exp();
            Air {
                temperature_c: temperature_c - 0.0065 * height,
                humidity_g_kg: humidity_g_kg * (-height / 2000.).exp(),
                pressure_pa,
                wind_m_s,
                liquid_g_kg: 0.,
                ice_g_kg: 0.,
                aerosol_per_m: 0.,
                dust_mg_kg: 0.,
                mass_kg_m2: pressure_pa * (LAYER_EDGES_M[i + 1] - LAYER_EDGES_M[i])
                    / (8400. * 9.81),
            }
        });
        Self {
            ground_m,
            anvil_mm: 0.,
            material: SurfaceMaterial::default(),
            surface: Surface {
                temperature_c,
                ..Surface::default()
            },
            layers,
        }
    }

    #[must_use]
    pub fn water_mm(&self) -> f64 {
        self.anvil_mm
            + self.surface.soil_mm
            + self.surface.pond_mm
            + self.surface.snow_mm
            + self.surface.ice_mm
            + self.surface.intercepted_mm
            + self.layers.iter().copied().map(Air::water_mm).sum::<f64>()
    }

    pub fn advance(&mut self, dt_s: f64, forcing: Forcing) -> WaterFlux {
        let hours = dt_s.max(0.) / 3600.;
        let mut flux = WaterFlux {
            external_mm: forcing.rain_mm_h.max(0.) * hours,
            ..WaterFlux::default()
        };
        let surface = &mut self.surface;
        surface.receive(flux.external_mm, 0., self.material, &mut flux);
        let bottom = &mut self.layers[0];
        let deficit = (saturation_g_kg(bottom.temperature_c, bottom.pressure_pa)
            - bottom.humidity_g_kg)
            .max(0.);
        flux.evaporation_mm = (forcing.evaporation_mm_h.max(0.) * hours)
            .min(surface.pond_mm + surface.soil_mm + surface.intercepted_mm)
            .min(deficit * bottom.mass_kg_m2 / 1000.);
        let canopy_loss = surface.intercepted_mm.min(flux.evaporation_mm);
        surface.intercepted_mm -= canopy_loss;
        let ground_loss = flux.evaporation_mm - canopy_loss;
        let pond_loss = surface.pond_mm.min(ground_loss);
        surface.pond_mm -= pond_loss;
        surface.soil_mm = (surface.soil_mm - (ground_loss - pond_loss)).max(0.);
        bottom.humidity_g_kg += flux.evaporation_mm * 1000. / bottom.mass_kg_m2;
        let exchange = (surface.temperature_c - bottom.temperature_c) * (1. - (-hours * 4.).exp());
        bottom.temperature_c += exchange;
        surface.temperature_c += (forcing.absorbed_w_m2 * hours * 3600.
            - 2.5e6 * flux.evaporation_mm
            - 1005. * bottom.mass_kg_m2 * exchange)
            / self.material.heat_capacity_j_m2_k;
        for i in 1..self.layers.len() {
            let (a, b) = (self.layers[i - 1], self.layers[i]);
            let fraction = (1. - (-forcing.mixing_per_h.max(0.) * hours).exp())
                / (a.mass_kg_m2 + b.mass_kg_m2);
            self.layers[i - 1].blend(b, fraction * b.mass_kg_m2);
            self.layers[i].blend(a, fraction * a.mass_kg_m2);
        }
        // Exchange equal masses of air with the unresolved cloud above the grid.
        // The ordinary phase and fallout calculations handle the incoming water.
        let cloud = forcing.cloud;
        if cloud.turnover_per_h > 0. && hours > 0. {
            let air = &mut self.layers[self.layers.len() - 1];
            let share = -(-cloud.turnover_per_h * hours).exp_m1();
            air.temperature_c += share * (cloud.temperature_c - air.temperature_c);
            let vapor = cloud.saturation_fraction.clamp(0., 1.)
                * saturation_g_kg(cloud.temperature_c, air.pressure_pa);
            let condensate = cloud.condensate_mm.max(0.);
            flux.cloud_out_mm = share * air.water_mm();
            flux.cloud_in_mm = share * (vapor * air.mass_kg_m2 / 1000. + condensate);
            air.humidity_g_kg += share * (vapor - air.humidity_g_kg);
            air.liquid_g_kg *= 1. - share;
            air.ice_g_kg *= 1. - share;
            air.liquid_g_kg += share * condensate * 1000. / air.mass_kg_m2;
        }
        let fallout = 1. - (-forcing.fallout_per_h.max(0.) * hours).exp();
        for air in &mut self.layers {
            air.temperature_c -= forcing.cooling_c_h * hours;
            if let Some(target) = forcing.seasonal_target_c {
                air.temperature_c += (target - air.temperature_c) * (1. - (-hours / 24.).exp());
            }
            air.equilibrate();
            let rain = air.rain_water_g_kg() * fallout;
            flux.rain_mm += rain * air.mass_kg_m2 / 1000.;
            flux.snowfall_mm += air.ice_g_kg * fallout * air.mass_kg_m2 / 1000.;
            air.liquid_g_kg -= rain;
            air.ice_g_kg *= 1. - fallout;
        }
        surface.receive(flux.rain_mm, flux.snowfall_mm, self.material, &mut flux);
        let (snowmelt, phase_budget) =
            surface.phase_change(self.material.heat_capacity_j_m2_k, &mut flux);
        if surface.temperature_c >= 0. {
            // Only part of the pore network is in contact with a shallow
            // film. Saturate the intake rate once the film covers the cell.
            let contact = (surface.pond_mm / Surface::FILM_MM).min(1.);
            flux.infiltrated_mm = surface
                .pond_mm
                .min(self.material.infiltration_mm_h * hours * contact)
                .min((self.material.soil_capacity_mm - surface.soil_mm).max(0.));
            surface.pond_mm -= flux.infiltrated_mm;
            surface.soil_mm += flux.infiltrated_mm;
        }
        // A thin film drains slowly. Deeper water approaches the site's
        // rated drainage. The actual outflow can never exceed the store.
        let drainage = (surface.pond_mm / 2.).min(1.);
        let runoff = surface.pond_mm.min(forcing.runoff_mm_h.max(0.) * hours * drainage);
        surface.pond_mm -= runoff;
        flux.runoff_mm += runoff;
        // Compare equal rain on hard surfaces within the same land cell.
        // No infiltration. Flow into drains increases with the available
        // head. Limit long-lived excess to the local overflow depth.
        let rain = flux.external_mm + flux.rain_mm;
        let drying = (forcing.evaporation_mm_h.max(0.) * hours)
            .min(deficit * self.layers[0].mass_kg_m2 / 1000.);
        for (i, multiplier) in [0.15, 0.75].into_iter().enumerate() {
            let depth = &mut surface.paving_mm[i];
            let ice = &mut surface.paving_ice_mm[i];
            // Apply the same energy after melting the shared snow cover.
            // Only liquid can evaporate or drain. These hypothetical surfaces
            // never feed heat or water back into the column.
            let liquid = (*depth + rain - drying).max(0.) + snowmelt;
            let thaw = phase_budget.clamp(-liquid, *ice);
            *ice -= thaw;
            let available = liquid + thaw;
            let out = forcing.runoff_mm_h.max(0.) * multiplier * hours
                * (available / 2.).min(1.);
            *depth = (available - out).clamp(0., 12.);
        }
        self.update_dust(hours, &mut flux);
        self.update_anvil(hours * 3600., forcing.high_cloud_target_mm, &mut flux);
        flux
    }
}
