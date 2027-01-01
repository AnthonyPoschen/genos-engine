//! Local rainfall routing. Only terrain participates, never object tops.
//! A 20-cell halo keeps every upstream contributor to the visible 72 m
//! interior stable when the camera crosses a 64 m cache boundary.
use super::{material_cache, BoneDualQuat, World};
use genos_math::{f32_from_f64, floor_i32};
const SIZE: usize = 96;
const PITCH: f32 = 4.;
const HOPS: usize = 20;
const FLAG: u32 = 1 << 30;

fn route(height: &[f32], size: usize) -> Vec<f32> {
    let n = height.len();
    let mut paths = Vec::with_capacity(4 * n);
    let mut wet = vec![0.; n];
    for (i, &h) in height.iter().enumerate() {
        if !h.is_finite() {
            continue;
        }
        let (x, z) = (i % size, i / size);
        let mut slope = 0_f32;
        let mut rise = 0.;
        let mut sum = 0.;
        let first = paths.len();
        for row in z.saturating_sub(1)..=(z + 1).min(size - 1) {
            for col in x.saturating_sub(1)..=(x + 1).min(size - 1) {
                let j = row * size + col;
                if !height[j].is_finite() {
                    continue;
                }
                let drop = (h - height[j]) / PITCH
                    * if x != col && z != row {
                        std::f32::consts::FRAC_1_SQRT_2
                    } else {
                        1.
                    };
                rise -= drop;
                if drop > 0. {
                    slope = slope.max(drop);
                    sum += drop;
                    paths.push((i, j, drop));
                }
            }
        }
        // Steep convex faces drain quickly. Concave banks retain moisture.
        wet[i] = (0.18 + rise * 0.24 - 0.54 * slope).clamp(0.03, 0.55);
        for (_, _, w) in &mut paths[first..] {
            *w /= sum;
        }
    }
    let mut water = vec![1_f32; n];
    let mut next = vec![0_f32; n];
    let mut received = vec![0_f32; n];
    for _ in 0..HOPS {
        next.fill(0.);
        for &(from, to, w) in &paths {
            next[to] += water[from] * w * 0.91;
        }
        for (v, &q) in received.iter_mut().zip(&next) {
            *v += q;
        }
        std::mem::swap(&mut water, &mut next);
    }
    for (v, q) in wet.iter_mut().zip(received) {
        *v = (*v + 0.74 * q / (q + 9.)).min(1.);
    }
    wet
}

impl World {
    /// Refresh the near-field soil response after a terrain edit or camera move.
    pub fn update_runoff(
        &mut self,
        eye: [f32; 3],
        changed: bool,
        height: impl Fn(f32, f32) -> Option<f32>,
    ) {
        let cover = &mut self.grass_cover;
        if cover.nodes.is_empty() {
            return;
        }
        let center = [eye[0], eye[2]].map(|v| floor_i32(f64::from(v / 64. + 0.5)));
        if !changed && cover.catchment == Some(center) {
            return;
        }
        let [x, z] = center.map(|v| f32_from_f64(f64::from(v) * 64.) - 192.);
        let coord = |i: usize| f32::from(u16::try_from(i).unwrap_or_default()) * PITCH;
        let samples: Vec<_> = (0..SIZE * SIZE)
            .map(|i| height(x + coord(i % SIZE), z + coord(i / SIZE)).unwrap_or(f32::NAN))
            .collect();
        let wet = route(&samples, SIZE);
        let mut nodes = cover.nodes.to_vec();
        if cover.catchment.is_some() {
            nodes.truncate(nodes.len() - material_cache::RECORDS - 1 - SIZE * SIZE / 32);
        }
        nodes[0].dual[0] = f32::from_bits(nodes[0].dual[0].to_bits() | FLAG);
        nodes.push(BoneDualQuat {
            real: [x, z, PITCH, 96.],
            dual: [0.; 4],
        });
        for tile in wet.chunks_exact(32) {
            let word = |i: usize| {
                f32::from_le_bytes(std::array::from_fn(|j| {
                    u8::try_from(floor_i32(f64::from(tile[i * 4 + j]) * 255. + 0.5))
                        .unwrap_or_default()
                }))
            };
            nodes.push(BoneDualQuat {
                real: std::array::from_fn(word),
                dual: std::array::from_fn(|i| word(4 + i)),
            });
        }
        material_cache::append(&mut nodes, [x + 64., z + 64.]);
        cover.nodes = nodes.into();
        cover.catchment = Some(center);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_the_window_preserves_the_shared_walking_area() {
        let field = |offset: i16| {
            let heights: Vec<_> = (0..96_i16 * 96)
                .map(|i| {
                    let x = i % 96 + offset;
                    let z = i / 96;
                    f32::from((x - 52).abs() * 3 - z + (x * z) % 7)
                })
                .collect();
            route(&heights, SIZE)
        };
        let left = field(0);
        let right = field(16);
        for z in 30..=66 {
            for x in 38..=74 {
                let i = z * SIZE + x;
                assert!((left[i] - right[i - 16]).abs() < 0.00001);
            }
        }
    }

    #[test]
    fn a_swale_collects_water_and_a_ridge_diverts_it() {
        let grid: Vec<_> = (0..21_i16 * 21)
            .map(|i| f32::from((i % 21 - 10).abs() * 2 + (i / 21 - 10).abs()))
            .collect();
        let wet = route(&grid, 21);
        assert!(wet[220] > 0.9);
        assert!(wet[115] > wet[111] + 0.18);
        let ridge = route(&grid.iter().map(|h| -h).collect::<Vec<_>>(), 21);
        assert!(ridge[220] < 0.15);
        assert!(route(&[0.; 81], 9).iter().all(|v| *v < 0.2));
    }
}
