use crate::mesh_field::pack_rgb9e5;
use genos_math::Vec3;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Albedo {
    pub(crate) mean: [f32; 3],
    pub(crate) halves: [u32; 2],
}

impl Albedo {
    pub(crate) fn forks(
        vertices: &[[f32; 3]], colors: &[[f32; 3]], head: usize, tail: usize,
    ) -> [[u32; 2]; 2] {
        let end = vertices.len() - tail;
        [
            Self::from_faces(&vertices[..end], &colors[..end.min(colors.len())]).halves,
            Self::from_faces(&vertices[head..], &colors[head.min(colors.len())..]).halves,
        ]
    }

    pub(crate) fn from_faces(vertices: &[[f32; 3]], colors: &[[f32; 3]]) -> Self {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for vertex in vertices {
            for axis in 0..3 {
                lo[axis] = lo[axis].min(vertex[axis]);
                hi[axis] = hi[axis].max(vertex[axis]);
            }
        }
        let extent = (0..3).map(|i| hi[i] - lo[i]).fold(0., f32::max);
        let split = lo[1] + extent * 0.5;
        let mut sums = [[0_f64; 3]; 2];
        let mut weights = [0_f64; 2];
        for (face, rgb) in vertices.as_chunks::<3>().0.iter().zip(colors.as_chunks::<3>().0) {
            let [a, b, c] = face.map(|[x, y, z]| Vec3::new(x, y, z));
            let area = f64::from((b - a).cross(c - a).length());
            for (point, tint) in face.iter().zip(rgb) {
                let layer = usize::from(point[1] >= split);
                weights[layer] += area;
                for (sum, &channel) in sums[layer].iter_mut().zip(tint) {
                    *sum += area * f64::from(channel);
                }
            }
        }
        let total = weights[0] + weights[1];
        let mean = if total > 0. {
            std::array::from_fn(|i| genos_math::f32_from_f64((sums[0][i] + sums[1][i]) / total))
        } else {
            colors.first().copied().unwrap_or([1.; 3])
        };
        let halves = std::array::from_fn(|i| {
            pack_rgb9e5(if weights[i] > 0. {
                sums[i].map(|sum| genos_math::f32_from_f64(sum / weights[i]))
            } else {
                mean
            })
        });
        Self { mean, halves }
    }
}
