//! Optical redistribution above the last resolved weather layer.
//! No additional water is added to the precipitation or snapshot stores.
use super::WeatherGrid;
use std::sync::{Arc, OnceLock};

/// (Centre altitude ASL, half thickness, maximum share of liquid path).
/// The triangular profiles integrate to their respective half thickness.
pub(super) const BANDS: [(f64, f64, f64); 4] = [
    (3900., 1200., 0.004),
    (5900., 1350., 0.006),
    (8100., 1500., 0.009),
    (10500., 1100., 0.032),
];

#[derive(Clone, Debug, Default)]
pub struct CloudOutflow {
    /// Visible attenuation at the centre of each band in inverse metres.
    pub extinction: [f64; 4],
    /// Fraction diverted from the liquid in the source tower.
    pub diverted: f64,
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
            if column.cloud_top_m() <= 3000. {
                continue;
            }
            let scale = self.upper_cloud_scale(index);
            if scale <= 1. {
                continue;
            }
            let top = column.ground_m + 720. + 2280. * scale;
            let air = column.layers[4];
            let [u, v] = air.wind_m_s;
            let speed = u.hypot(v);
            let x = index % width;
            let z = index / width;
            for (band, (centre, half, share)) in BANDS.into_iter().enumerate() {
                // Only cells that reach the spreading level contribute.
                let growth = ((top - centre - half * 0.5) / half).clamp(0., 1.);
                if growth == 0. || column.ground_m >= centre - half {
                    continue;
                }
                let anvil = band == 3;
                let radius = if anvil {
                    3350.
                } else {
                    [790., 990., 900.][band]
                };
                let drift = if anvil { 205. } else { [50., 165., 85.][band] };
                // A smooth, bounded crosswind offset breaks up the sides
                // without tying their shape to a camera or a random frame.
                let phase = (self.origin_xz[0] + x as f64 * self.spacing_m) * 0.002
                    + (self.origin_xz[1] + z as f64 * self.spacing_m) * 0.0013
                    + band as f64 * 4.;
                let offset = if anvil {
                    0.
                } else {
                    phase.sin() * radius * 1.05
                };
                let dx = u / speed.max(0.01);
                let dz = v / speed.max(0.01);
                let advance = (speed * drift).min(radius * if anvil { 0.5 } else { 1.35 });
                // Adjacent updrafts shed lobes at different levels. Keep the
                // cap connected and let the lower bands break into tufts.
                let release = if anvil {
                    1.
                } else {
                    (0.4 + 0.9 * (phase * 1.7).cos()).clamp(0., 1.)
                };
                if release == 0. {
                    continue;
                }
                let reach = ((radius * 3. + offset.abs()) / self.spacing_m)
                    .ceil()
                    .min(36.) as usize;
                let mut sum = 0.;
                samples.clear();
                for row in z.saturating_sub(reach)..=(z + reach).min(height - 1) {
                    for col in x.saturating_sub(reach)..=(x + reach).min(width - 1) {
                        let i = row * width + col;
                        if self.columns[i].ground_m >= centre - half {
                            continue;
                        }
                        let a = (col as f64 - x as f64) * self.spacing_m;
                        let b = (row as f64 - z as f64) * self.spacing_m;
                        let along = if speed < 0.01 { a } else { a * dx + b * dz };
                        let across = if speed < 0.01 { b } else { b * dx - a * dz };
                        let r = (along - advance) / (radius + 0.6 * advance);
                        let s = (across - offset) / radius;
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
                    let fraction = share * growth * release;
                    field[index].diverted += fraction;
                    let sigma = fraction * air.liquid_extinction() * 2200. / (half * sum);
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
