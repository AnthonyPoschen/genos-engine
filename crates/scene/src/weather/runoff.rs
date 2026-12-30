//! Resolve metre-scale depressions from the column's accumulated water.
//! This redistributes the visual sample only, leaving the coarse budget intact.
use super::Surface;

#[derive(Clone, Copy, Debug, Default)]
pub struct Catchment {
    pub height_m: f32,
    pub water_mm: f32,
    pub sealed: bool,
}

#[derive(Clone, Debug)]
pub struct RunoffPatch {
    pub origin: [f32; 2],
    pub cells: Vec<Option<Catchment>>,
}

impl RunoffPatch {
    pub const SIDE: usize = 80;

    /// One metre centres. The outer eight rows are a halo for the eight
    /// simultaneous flow steps. Missing terrain never receives water.
    #[must_use]
    pub fn resolve(
        origin: [f32; 2],
        mut sample: impl FnMut(f32, f32) -> Option<Catchment>,
    ) -> Self {
        const N: usize = RunoffPatch::SIDE;
        let offset = |i: usize| f32::from(u16::try_from(i).unwrap_or_default());
        let mut cells: Vec<_> = (0..N * N)
            .map(|i| {
                sample(
                    origin[0] + offset(i % N) + 0.5,
                    origin[1] + offset(i / N) + 0.5,
                )
            })
            .collect();
        let mut delta = vec![0.; N * N];
        for _ in 0..8 {
            delta.fill(0.);
            for (i, cell) in cells.iter().enumerate() {
                let Some(c) = cell else { continue };
                let free = c.water_mm - genos_math::f32_from_f64(Surface::FILM_MM);
                if free <= 0. || !(N..N * (N - 1)).contains(&i) || i % N == 0 || i % N == N - 1 {
                    continue;
                }
                // Move a fraction of the hydraulic head difference. Limit
                // flux per edge so four donors cannot overflow a flat basin
                // and exchange the same water back and forth forever.
                let mut drops = [0.; 4];
                let adjacent = [i - 1, i + 1, i - N, i + N];
                for (drop, j) in drops.iter_mut().zip(adjacent) {
                    if let Some(other) = cells[j] {
                        let head =
                            (c.height_m - other.height_m) * 1000. + c.water_mm - other.water_mm;
                        *drop = head.max(0.) * 0.125;
                    }
                }
                let factor = (free / drops.iter().sum::<f32>().max(0.00001)).min(1.);
                for (drop, j) in drops.into_iter().zip(adjacent) {
                    delta[i] -= factor * drop;
                    delta[j] += factor * drop;
                }
            }
            for (cell, change) in cells.iter_mut().zip(&delta) {
                if let Some(c) = cell {
                    c.water_mm += change;
                }
            }
        }
        Self { origin, cells }
    }
}

#[test]
fn steeper_grades_feed_the_actual_hollow_faster() {
    let sample = |grade: f32| {
        let patch = RunoffPatch::resolve([0.; 2], |x, z| {
            let distance = (x - 40.5).abs();
            (distance <= 5. && z == 40.5).then_some(Catchment {
                height_m: grade * distance,
                water_mm: 3.,
                sealed: true,
            })
        });
        let depth = |x: usize| patch.cells[40 * RunoffPatch::SIDE + x].unwrap().water_mm;
        let total: f32 = patch.cells.iter().flatten().map(|c| c.water_mm).sum();
        assert!((total - 33.).abs() < 0.001);
        assert!(depth(45) >= 0.1999);
        (depth(40), depth(45))
    };
    let flat = sample(0.);
    let slight = sample(0.001);
    let steep = sample(0.04);
    assert_eq!(flat, (3., 3.));
    assert!(flat.0 < slight.0 && slight.0 < steep.0);
    assert!(flat.1 > slight.1 && slight.1 > steep.1);
}

#[test]
fn recentering_keeps_the_same_water_in_a_road_hollow() {
    let depth = |origin: [i16; 2]| {
        let patch = RunoffPatch::resolve(origin.map(f32::from), |x, z| {
            let distance = (x - 40.5).hypot(z - 40.5);
            Some(Catchment {
                height_m: 0.005 * distance,
                water_mm: 1.,
                sealed: true,
            })
        });
        let [x, z] = origin.map(|v| usize::try_from(40 - v).unwrap_or_default());
        patch.cells[z * RunoffPatch::SIDE + x].unwrap().water_mm
    };
    let centre = depth([0, 0]);
    assert!(centre > 1.);
    assert_eq!(centre, depth([16, -16]));
}
