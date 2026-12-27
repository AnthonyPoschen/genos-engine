//! Keep the distant mesh's regular samples for cell overlays and map picking.
//! Collision and vehicle queries continue to require a resident detail tile.
use super::{cell_at, Grid, Ground, CELL_M};
use genos_math::Vec3;

pub(super) struct Survey {
    step: u16,
    heights: Box<[f32]>,
}

impl Survey {
    pub(super) fn sample(grid: &Grid, step: u16) -> Self {
        let vertices = || (0..=CELL_M).step_by(usize::from(step));
        let heights = vertices()
            .flat_map(|z| vertices().map(move |x| grid.height(x, z)))
            .collect();
        Self { step, heights }
    }

    fn elevation(&self, x: f32, z: f32) -> f32 {
        let count = CELL_M / self.step;
        let axis = |p: f32| {
            let f = p / f32::from(self.step);
            let index = u16::try_from(genos_math::floor_i32(f64::from(f)))
                .unwrap_or_default()
                .min(count - 1);
            (usize::from(index), (f - f32::from(index)).clamp(0., 1.))
        };
        let (col, u) = axis(x);
        let (row, v) = axis(z);
        let stride = usize::from(count) + 1;
        let i = row * stride + col;
        let samples = &self.heights;
        let (ne, sw) = (samples[i + 1], samples[i + stride]);
        if u + v <= 1. {
            samples[i] + u * (ne - samples[i]) + v * (sw - samples[i])
        } else {
            let se = samples[i + stride + 1];
            se + (1. - v) * (ne - se) + (1. - u) * (sw - se)
        }
    }
}

impl Ground {
    pub(crate) fn survey_height(&self, p: Vec3, sea: Option<f64>) -> Option<f32> {
        let ground = self.sample_map(p)?;
        // Look down onto the ocean or survey the seabed from below.
        Some(
            sea.map(genos_math::f32_from_f64)
                .filter(|&h| p.y >= h)
                .map_or(ground, |h| ground.max(h)),
        )
    }

    fn sample_map(&self, p: Vec3) -> Option<f32> {
        if let Some(y) = self.height([p.x, p.y, p.z]) {
            return Some(y);
        }
        let cell = cell_at([p.x, p.z], self.spacing_m);
        let [x, z] = genos_terrain::cell_origin_m(cell, self.spacing_m);
        self.sources.iter().enumerate().rev().find_map(|(i, s)| {
            if !s.spec.active_y.contains(&p.y) {
                return None;
            }
            let grid = self.survey.get(&(i, cell))?;
            Some(
                s.spec.offset_y
                    + grid.elevation((p.x - x) / self.spacing_m, (p.z - z) / self.spacing_m),
            )
        })
    }
}

#[test]
fn sample_the_same_diagonal_as_the_distant_triangles() {
    let grid = Survey {
        step: 256,
        heights: Box::new([0., 100., 200., 0.]),
    };
    assert_eq!(grid.elevation(128., 128.), 150.);
    assert_eq!(grid.elevation(192., 192.), 75.);
    assert_eq!(grid.elevation(256., 256.), 0.);
}
