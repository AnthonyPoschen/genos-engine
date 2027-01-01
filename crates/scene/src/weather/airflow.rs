//! Smooth aerodynamic inputs. Solver layers remain conservative cell averages.
use super::{Column, WeatherGrid, LAYER_EDGES_M};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Airflow {
    pub wind_m_s: [f64; 2],
    pub density_kg_m3: f64,
}

impl Column {
    fn airflow(&self, altitude: f64) -> Airflow {
        let centre = |i: usize| f64::midpoint(LAYER_EDGES_M[i], LAYER_EDGES_M[i + 1]);
        let height = altitude - self.ground_m;
        let last = self.layers.len() - 1;
        let upper = (1..=last).find(|&i| height <= centre(i)).unwrap_or(last);
        let lower = upper - 1;
        let fraction = ((height - centre(lower)) / (centre(upper) - centre(lower))).clamp(0., 1.);
        let mix = |a: f64, b: f64| a + fraction * (b - a);
        let a = self.layers[lower];
        let b = self.layers[upper];
        // Above the last centre hold its temperature, humidity and wind.
        // Continue the exponential pressure profile used by Column::new.
        let extra = (height - centre(last)).max(0.);
        Airflow {
            wind_m_s: std::array::from_fn(|i| mix(a.wind_m_s[i], b.wind_m_s[i])),
            density_kg_m3: mix(a.density_kg_m3(), b.density_kg_m3()) * (-extra / 8400.).exp(),
        }
    }
}

impl WeatherGrid {
    /// Sample aerodynamic forces at a map position, including above the cloud grid.
    /// The caller checks collision. Below a column's first centre use surface air.
    #[must_use]
    pub fn airflow_at(&self, [x, altitude, z]: [f64; 3], tick: u64) -> Option<Airflow> {
        if tick != self.tick || !altitude.is_finite() {
            return None;
        }
        let mut flow = Airflow {
            wind_m_s: [0.; 2],
            density_kg_m3: 0.,
        };
        for (index, weight) in self.climate_at(x, z)?.sources {
            if weight > 0. {
                let sample = self.columns[index].airflow(altitude);
                flow.density_kg_m3 += weight * sample.density_kg_m3;
                for axis in 0..2 {
                    flow.wind_m_s[axis] += weight * sample.wind_m_s[axis];
                }
            }
        }
        Some(flow)
    }
}

#[test]
fn airflow_is_continuous_across_ridges_layers_and_cloud_ceiling() -> Result<(), String> {
    let mut sea = Column::new(0., 20., 5., [-10., 4.]);
    sea.layers[4].wind_m_s = [10., 4.];
    let hill = Column::new(1000., 13.5, 3., [4., 8.]);
    let grid = WeatherGrid::new([-100., 0.], [2, 1], 100., vec![sea, hill])?;
    let read = |x, y| grid.airflow_at([x, y, 50.], 0).ok_or("missing air");
    let middle = read(0., 1200.)?;
    assert_eq!(middle.wind_m_s, [2., 6.]);
    assert!(
        (middle.density_kg_m3
            - f64::midpoint(read(-50., 1200.)?.density_kg_m3, read(50., 1200.)?.density_kg_m3))
            .abs()
            < 1e-12
    );
    for edge in LAYER_EDGES_M.into_iter().chain([1900., 4000.]) {
        let a = read(-0.001, edge - 0.001)?;
        let b = read(0.001, edge + 0.001)?;
        assert!((a.density_kg_m3 - b.density_kg_m3).abs() < 1e-5);
        assert!((a.wind_m_s[0] - b.wind_m_s[0]).abs() < 0.001);
    }
    let above = read(-50., 5000.)?;
    assert!(above.density_kg_m3 < read(-50., 3000.)?.density_kg_m3);
    assert_eq!(above.wind_m_s, [10., 4.]);
    assert!(grid.airflow_at([0., 5., 0.], 1).is_none());
    assert!(read(100., 0.).is_err());
    assert!(read(0., f64::NAN).is_err());
    Ok(())
}
