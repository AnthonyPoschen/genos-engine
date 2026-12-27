//! Sparse rows of brush centres. One entry per ordered stroke, including erasures.
//! The pitch in metres is an upper bound on the radius in that level.
use super::Stroke;
use genos_math::floor_i32;
use std::collections::BTreeMap;

const PITCH: [f32; 5] = [16., 128., 1024., 8192., 32768.];
type Rows = BTreeMap<i32, BTreeMap<i32, Vec<usize>>>;

#[derive(Clone, Debug, Default)]
pub(super) struct Paint {
    levels: [Rows; PITCH.len()],
}

impl Paint {
    pub(super) fn insert(&mut self, id: usize, stroke: Stroke) {
        let level = PITCH.partition_point(|&pitch| pitch < stroke.radius);
        let [x, z] = stroke
            .center
            .map(|v| floor_i32(f64::from(v / PITCH[level])));
        self.levels[level]
            .entry(z)
            .or_default()
            .entry(x)
            .or_default()
            .push(id);
    }

    /// The caller clips candidates against the circular footprints. A centre
    /// outside the patch can still reach it, even across the origin.
    pub(super) fn candidates(
        &self,
        lo: [f32; 2],
        hi: [f32; 2],
    ) -> impl Iterator<Item = usize> + '_ {
        self.levels
            .iter()
            .zip(PITCH)
            .flat_map(move |(rows, pitch)| {
                let [left, top] = lo.map(|v| floor_i32(f64::from((v - pitch) / pitch)));
                let [right, bottom] = hi.map(|v| floor_i32(f64::from((v + pitch) / pitch)));
                rows.range(top..=bottom).flat_map(move |(_, row)| {
                    row.range(left..=right)
                        .flat_map(|(_, cells)| cells.iter().copied())
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_strokes_do_not_enlarge_the_patch_candidate_list() {
        let mut paint = Paint::default();
        let brush = Stroke {
            center: [-5., 0.],
            radius: 5.,
            density: 120,
            width: 0.01,
            length: [0.1, 0.2],
            seed: 42,
        };
        paint.insert(0, brush);
        paint.insert(
            1,
            Stroke {
                center: [130., 0.],
                radius: 130.,
                density: 0,
                ..brush
            },
        );
        for i in 2..10_002_u16 {
            let x = f32::from(i) + 10_000.;
            paint.insert(
                usize::from(i),
                Stroke {
                    center: [x, -x],
                    ..brush
                },
            );
        }
        let mut found: Vec<_> = paint.candidates([0., 0.], [1., 1.]).collect();
        found.sort_unstable();
        assert_eq!(found, [0, 1]);
    }
}
