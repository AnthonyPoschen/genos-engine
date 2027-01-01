//! Optical redistribution and suspended water above the resolved layers.
use super::{grid_coordinate, Column, DROPLET_RADIUS_M, WaterFlux, WeatherGrid};
use std::sync::{Arc, OnceLock};

/// (Centre altitude ASL, half thickness, maximum share of liquid path).
/// The triangular profiles integrate to their respective half thickness.
pub(super) const BANDS: [(f64, f64, f64); 4] = [
    (3900., 1200., 0.024),
    (5900., 1350., 0.042),
    (8100., 1500., 0.068),
    (10500., 1100., 0.023),
];

// A millimetre of water is one kg per square metre. Match the droplet
// cross section used by Air::liquid_extinction, integrated over depth.
const PATH_PER_MM: f64 = 1.5e-3 / DROPLET_RADIUS_M;

fn growth(top: f64, centre: f64, half: f64) -> f64 {
    ((top - centre - half * 0.5) / half).clamp(0., 1.)
}

impl Column {
    pub(super) fn update_anvil(&mut self, seconds: f64, background_mm: f64, flux: &mut WaterFlux) {
        if seconds <= 0. {
            return;
        }
        let background = if self.ground_m < BANDS[3].0 - BANDS[3].1 {
            background_mm.max(0.)
        } else {
            0.
        };
        if background == 0. && self.anvil_mm == 0. && self.layers[4].rain_water_g_kg() <= 0.4 {
            return;
        }
        let (centre, half, share) = BANDS[3];
        let height = self.cloud_top_m();
        let top = self.ground_m + height;
        let upper = &mut self.layers[4];
        let liquid = upper.liquid_g_kg * upper.mass_kg_m2 / 1000.;
        let target = if height > 3000. && self.ground_m < centre - half {
            share * growth(top, centre, half) * liquid
        } else {
            0.
        };
        if target > self.anvil_mm {
            // Transfer condensate from a sustained updraft over 90 s.
            let lifted = (target - self.anvil_mm) * -(-seconds / 90.).exp_m1();
            upper.liquid_g_kg -= lifted * 1000. / upper.mass_kg_m2;
            self.anvil_mm += lifted;
        } else {
            // Relax toward the incoming high cloud only where it exceeds
            // local outflow. Strong convection still supplies its own water.
            let target = target.max(background);
            if target > self.anvil_mm {
                let gain = (target - self.anvil_mm) * -(-seconds / 240.).exp_m1();
                self.anvil_mm += gain;
                flux.cloud_in_mm += gain;
                return;
            }
            // Dry upper air entrains the detached condensate. Account for
            // this boundary loss without raining it through the warm deck.
            let loss = (self.anvil_mm - target) * -(-seconds / 240.).exp_m1();
            self.anvil_mm -= loss;
            flux.cloud_out_mm += loss;
            if background == 0. && self.anvil_mm < 1e-5 {
                flux.cloud_out_mm += self.anvil_mm;
                self.anvil_mm = 0.;
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct CloudOutflow {
    /// Visible attenuation at the centre of each band in inverse metres.
    pub extinction: [f64; 4],
    /// Fraction diverted from the liquid in the source tower.
    pub diverted: f64,
}

impl CloudOutflow {
    /// Lowest and highest occupied altitudes in metres above sea level.
    #[must_use]
    pub fn altitude_bounds(&self) -> Option<(f64, f64)> {
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for ((centre, half, _), sigma) in BANDS.into_iter().zip(self.extinction) {
            if sigma > 0. {
                low = low.min(centre - half);
                high = high.max(centre + half);
            }
        }
        (low < high).then_some((low, high))
    }
}

// Derived solely from this grid's columns. Reading optics must not change
// equality, snapshot identity, or the weather transport cost of unseen sites.
#[derive(Clone, Debug, Default)]
pub(super) struct Cache(pub OnceLock<Arc<[CloudOutflow]>>);

impl PartialEq for Cache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl WeatherGrid {
    #[must_use]
    pub fn cloud_outflow(&self) -> &[CloudOutflow] {
        self.outflow.0.get_or_init(|| self.spread_clouds().into())
    }

    fn spread_clouds(&self) -> Vec<CloudOutflow> {
        let mut field = vec![CloudOutflow::default(); self.columns.len()];
        let [width, height] = self.size;
        let mut samples = Vec::new();
        for (index, column) in self.columns.iter().enumerate() {
            if column.anvil_mm == 0. && column.cloud_top_m() <= 3000. {
                continue;
            }
            let scale = self.upper_cloud_scale(index);
            if column.anvil_mm == 0. && scale <= 1. {
                continue;
            }
            let top = column.ground_m + 720. + 2280. * scale;
            let air = column.layers[4];
            let [u, v] = air.wind_m_s;
            let speed = u.hypot(v);
            let x = index % width;
            let z = index / width;
            for (band, (centre, half, share)) in BANDS.into_iter().enumerate() {
                let anvil = band == 3;
                let stored = if anvil {
                    column.anvil_mm * PATH_PER_MM
                } else {
                    0.
                };
                let growth = if scale > 1. {
                    growth(top, centre, half)
                } else {
                    0.
                };
                if (growth == 0. && stored == 0.) || column.ground_m >= centre - half {
                    continue;
                }
                let radius = if anvil {
                    3000.
                } else {
                    [1250., 1400., 1450.][band]
                };
                // A lobe narrower than one cell becomes an opaque shelf at a
                // fixed altitude. Keep its liquid in the sloping core until
                // the grid resolves the radius with two samples. Stored
                // anvil water must always spread, even on coarse grids.
                let resolved = if anvil {
                    1.
                } else {
                    (radius / self.spacing_m - 1.).clamp(0., 1.)
                };
                if resolved == 0. {
                    continue;
                }
                let drift = if anvil { 340. } else { [64., 132., 245.][band] };
                // A smooth, bounded crosswind offset breaks up the sides
                // without tying their shape to a camera or a random frame.
                let phase = (self.origin_xz[0] + grid_coordinate(x) * self.spacing_m) * 0.002
                    + (self.origin_xz[1] + grid_coordinate(z) * self.spacing_m) * 0.0013
                    + grid_coordinate(band) * 4.;
                let offset = if anvil {
                    0.
                } else {
                    phase.sin() * radius * 0.62
                };
                let dx = u / speed.max(0.01);
                let dz = v / speed.max(0.01);
                let advance = (speed * drift).min(radius * if anvil { 0.72 } else { 0.65 });
                // Adjacent updrafts shed lobes at different levels. Keep the
                // cap connected and let the lower bands break into tufts.
                let release = if anvil {
                    1.
                } else {
                    resolved * (0.6 + 0.4 * (phase * 1.7).cos())
                };
                // Strong wind stretches the high outflow along the shear.
                // In still air there is no preferred horizontal axis.
                let shear = if anvil { advance / radius } else { 0. };
                let length = radius + (0.6 + shear) * advance;
                let breadth = radius / (1. + 1.65 * shear);
                let reach = ((length + advance + offset.abs() + 0.3 * radius) / self.spacing_m)
                    .ceil()
                    .min(36.);
                let reach = usize::try_from(genos_math::floor_i32(reach)).unwrap_or_default();
                let mut sum = 0.;
                samples.clear();
                for row in z.saturating_sub(reach)..=(z + reach).min(height - 1) {
                    for col in x.saturating_sub(reach)..=(x + reach).min(width - 1) {
                        let i = row * width + col;
                        if self.columns[i].ground_m >= centre - half {
                            continue;
                        }
                        let a = (grid_coordinate(col) - grid_coordinate(x)) * self.spacing_m;
                        let b = (grid_coordinate(row) - grid_coordinate(z)) * self.spacing_m;
                        let along = if speed < 0.01 { a } else { a * dx + b * dz };
                        let across = if speed < 0.01 { b } else { b * dx - a * dz };
                        let extent = if anvil && along < advance {
                            radius + 0.6 * advance
                        } else {
                            length
                        };
                        let r = (along - advance) / extent;
                        let s = (across - offset) / breadth;
                        // Perturb the rim in metres so fine grids sample the same
                        // lobes. Normalisation below preserves the liquid path.
                        let rim = (along * 0.004 + across * 0.002 + phase).sin()
                            * (across * 0.005 - phase).cos();
                        let w = 1. - r * r - s * s + rim * if anvil { 0.14 } else { 0.45 };
                        if w > 0. {
                            samples.push((i, w * w));
                            sum += w * w;
                        }
                    }
                }
                if sum > 0. {
                    // The store supplies the anvil first. Only borrow any
                    // shortfall from the current tower's optical path.
                    let path = air.liquid_extinction() * 2200.;
                    let borrowed = (share * growth * release * path - stored).max(0.);
                    if path > 0. {
                        field[index].diverted += borrowed / path;
                    }
                    let sigma = (borrowed + stored) / (half * sum);
                    for &(i, w) in &samples {
                        field[i].extinction[band] += sigma * w;
                    }
                }
            }
        }
        field
    }
}

#[test]
fn a_mature_tower_spreads_downwind_without_an_extra_water_source() -> Result<(), &'static str> {
    use super::{Column, saturation_g_kg};
    let clear = Column::new(0., 30., 10., [8., 0.]);
    let mut cells = vec![clear; 35 * 35];
    let source = 17 * 35 + 17;
    let upper = &mut cells[source].layers[4];
    upper.liquid_g_kg = 3.;
    upper.humidity_g_kg = saturation_g_kg(upper.temperature_c, upper.pressure_pa);
    let expected = upper.visible_extinction_per_m() * 2200.;
    let mut grid = WeatherGrid::new([-8750.; 2], [35, 35], 500., cells)?;
    let snapshot = grid.snapshot();
    let mut total = 0.;
    for i in 0..35 * 35 {
        let x = f64::from(i % 35 - 17) * 500.;
        let z = f64::from(i / 35 - 17) * 500.;
        let path = grid
            .solar_path([x, 0., z], [0., 1., 0.], 0, &[])
            .ok_or("missing solar path")?;
        total += path.depth;
    }
    assert!((total - expected).abs() < 1e-6, "{total} vs {expected}");
    let sigma = |x, y| grid.visible_extinction_at([x, y, 0.], 0., 0).unwrap();
    assert!(sigma(3500., 10500.) > 0.0001);
    // At 8 m/s the anvil extends well beyond the shoulder downwind,
    // with a narrow crosswind span and a short upwind lip.
    assert!(sigma(5500., 10500.) > 0.);
    assert_eq!(
        grid.visible_extinction_at([0., 10500., 2500.], 0., 0),
        Some(0.)
    );
    assert_eq!(sigma(-3500., 10500.), 0.);
    assert_eq!(sigma(3500., 8000.), 0.);
    assert_eq!(sigma(3500., 11601.), 0.);
    assert_eq!(snapshot, grid.snapshot());
    grid.replace_columns(vec![clear; 35 * 35])?;
    assert_eq!(
        grid.visible_extinction_at([3500., 10500., 0.], 0., 0),
        Some(0.)
    );
    Ok(())
}

#[test]
fn detached_cloud_moves_with_the_upper_wind_and_balances_water() -> Result<(), &'static str> {
    use super::Forcing;
    let mut core = Column::new(0., 30., 10., [0.; 2]);
    let upper = &mut core.layers[4];
    upper.liquid_g_kg = 3.;
    upper.humidity_g_kg = super::saturation_g_kg(upper.temperature_c, upper.pressure_pa);
    let before = core.water_mm();
    core.advance(90., Forcing::default());
    assert!(core.anvil_mm > 0.05);
    assert!((before - core.water_mm()).abs() < 1e-9);

    // Isolate the reservoir in air with no source of rain. Only the top
    // layer moves. The replacement water leaves with the unresolved air.
    let mut dry = Column::new(0., 24., 0., [0.; 2]);
    dry.layers[4].wind_m_s = [10., 0.];
    let mut cells = vec![dry; 41];
    cells[10].anvil_mm = core.anvil_mm;
    let mut grid = WeatherGrid::new([0.; 2], [41, 1], 512., cells)?;
    let mut loss = 0.;
    for _ in 0..24 {
        let report = grid.step(Forcing::default(), None);
        for flux in report.fluxes {
            assert_eq!(flux.rain_mm + flux.snowfall_mm, 0.);
            loss += flux.cloud_out_mm;
        }
    }
    let remaining: f64 = grid.columns().iter().map(|c| c.anvil_mm).sum();
    assert!((remaining + loss - core.anvil_mm).abs() < 1e-10);
    assert!((remaining / core.anvil_mm - (-1_f64).exp()).abs() < 0.01);
    let centroid = grid
        .columns()
        .iter()
        .enumerate()
        .map(|(i, c)| (grid_coordinate(i) - 10.) * 512. * c.anvil_mm)
        .sum::<f64>()
        / remaining;
    assert!((centroid - 2400.).abs() < 50., "travel {centroid} m");
    let snapshot = grid.snapshot();
    assert_eq!(&snapshot[..8], b"GWTHR004");
    let mut replay = WeatherGrid::restore(&snapshot)?;
    assert_eq!(
        grid.cloud_outflow()[15].extinction,
        replay.cloud_outflow()[15].extinction
    );
    assert!(grid.cloud_outflow()[15].extinction[3] > 0.);
    for _ in 0..240 {
        replay.step(Forcing::default(), None);
    }
    assert!(replay.columns().iter().all(|c| c.anvil_mm == 0.));
    Ok(())
}

#[test]
fn upper_air_supplies_cloud_without_rain_or_a_tower() {
    use super::Forcing;
    let mut c = Column::new(0., 24., 0., [0.; 2]);
    let before = c.water_mm();
    let f = Forcing {
        high_cloud_target_mm: 0.002,
        ..Forcing::default()
    };
    let flux = c.advance(240., f);
    let expected = 0.002 * (1. - (-1_f64).exp());
    assert!((c.anvil_mm - expected).abs() < 1e-12);
    assert!((c.water_mm() - before - flux.cloud_in_mm).abs() < 1e-10);
    assert_eq!(flux.rain_mm + flux.snowfall_mm, 0.);
    let dry = c.advance(240., Forcing::default());
    assert!((c.anvil_mm + dry.cloud_out_mm - expected).abs() < 1e-12);
    assert!(dry.cloud_out_mm > 0.);
}

#[test]
fn regional_flight_clears_the_shoulder_but_still_sees_the_anvil() -> Result<(), &'static str> {
    let clear = Column::new(0., 30., 10., [8., 0.]);
    let mut columns = vec![clear; 49];
    let air = &mut columns[24].layers[4];
    air.liquid_g_kg = 3.;
    air.humidity_g_kg = super::saturation_g_kg(air.temperature_c, air.pressure_pa);
    let grid = WeatherGrid::new([-8960.; 2], [7, 7], 2560., columns)?;
    // Here the sloping crown is below 5 km. A fixed 5.9 km shelf
    // would still obscure the view across the narrow end of the cell.
    let flight = |height| {
        grid.optics_between(
            [2100., height, -250.],
            [2100., height, 250.],
            0,
            super::Band::Visible,
        )
        .map(|ray| ray.transmission)
        .ok_or("flight")
    };
    assert!(flight(5900.)? > 0.999, "{}", flight(5900.)?);
    assert!(flight(10500.)? < 0.99);
    Ok(())
}
