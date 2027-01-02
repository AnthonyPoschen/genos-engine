//! Orthographic foliage views in object space. The renderer lights the visible samples.

use super::pack_unorm4x8;
use genos_math::{floor_i32, Vec3};
use std::f32::consts::FRAC_PI_8;

const WIDTH: usize = 32;
const VIEWS: u16 = 114;
pub(crate) const VIEW_WORDS: u16 = 2 * (16 * 16 + 8 * 8 + 4 * 4);

/// One species allocation in the index pool.
pub(crate) fn word_count() -> u32 {
    u32::from(VIEWS) * u32::from(VIEW_WORDS)
}

#[derive(Clone, Copy)]
struct Sample {
    color: Vec3,
    normal: Vec3,
    depth: f32,
    hits: f32,
}

const EMPTY: Sample = Sample {
    color: Vec3::ZERO,
    normal: Vec3::ZERO,
    depth: 0.,
    hits: 0.,
};

fn vector([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3::new(x, y, z)
}

fn axes(view: u16) -> [Vec3; 3] {
    let (right, toward) = match view {
        112 => (Vec3::X, -Vec3::Y),
        113 => (Vec3::X, Vec3::Y),
        _ => {
            let (sy, cy) = (f32::from(view % 16) * FRAC_PI_8).sin_cos();
            let (se, ce) = ((f32::from(view / 16) - 3.) * FRAC_PI_8).sin_cos();
            (Vec3::new(cy, 0., -sy), Vec3::new(sy * ce, se, cy * ce))
        }
    };
    [right, toward.cross(right), toward]
}

fn span(a: f32, b: f32, c: f32) -> std::ops::Range<u16> {
    let start = (a.min(b).min(c) - 0.5).ceil().max(0.);
    let end = (a.max(b).max(c) + 0.5).floor().min(32.);
    if start >= end {
        return 0..0;
    }
    let index = |x| u16::try_from(floor_i32(f64::from(x))).unwrap_or_default();
    index(start)..index(end)
}

struct Triangle {
    position: [Vec3; 3],
    normal: [Vec3; 3],
    color: [Vec3; 3],
}

impl Triangle {
    fn draw(&self, [right, up, toward]: [Vec3; 3], samples: &mut [Sample]) {
        let [origin, second, third] = self.position.map(|p| {
            Vec3::new(
                16. + 32. * p.dot(right),
                16. + 32. * p.dot(up),
                0.5 + p.dot(toward),
            )
        });
        let columns = span(origin.x, second.x, third.x);
        if columns.is_empty() {
            return;
        }
        let rows = span(origin.y, second.y, third.y);
        let edge = second - origin;
        let other = third - origin;
        let area = edge.x * other.y - edge.y * other.x;
        if rows.is_empty() || area.abs() < 1e-8 {
            return;
        }
        let inverse = area.recip();
        for row in rows {
            let dy = f32::from(row) + 0.5 - origin.y;
            for column in columns.clone() {
                let dx = f32::from(column) + 0.5 - origin.x;
                let u = (dx * other.y - dy * other.x) * inverse;
                let v = (dy * edge.x - dx * edge.y) * inverse;
                if u < 0. || v < 0. || u + v > 1. {
                    continue;
                }
                let depth = origin.z + u * edge.z + v * other.z;
                let target = &mut samples[usize::from(row) * WIDTH + usize::from(column)];
                if target.hits > 0. && depth <= target.depth {
                    continue;
                }
                let interpolate = |[a, b, c]: [Vec3; 3]| a * (1. - u - v) + b * u + c * v;
                let normal = interpolate(self.normal).normalize();
                *target = Sample {
                    color: interpolate(self.color),
                    normal: if normal.dot(toward) < 0. {
                        -normal
                    } else {
                        normal
                    },
                    depth,
                    hits: 1.,
                };
            }
        }
    }
}

// Keep sums in the working tile. Partial texels then contribute only their
// covered samples to coarser mips, without intermediate 8-bit rounding.
fn write_mips(samples: &mut [Sample], words: &mut Vec<u32>) {
    for (size, area) in [(16, 4.), (8, 16.), (4, 64.)] {
        let stride = 2 * size;
        for y in 0..size {
            for x in 0..size {
                let start = 2 * (y * stride + x);
                let mut sum = EMPTY;
                for i in [start, start + 1, start + stride, start + stride + 1] {
                    let child = samples[i];
                    sum.color += child.color;
                    sum.normal += child.normal;
                    sum.depth += child.depth;
                    sum.hits += child.hits;
                }
                samples[y * size + x] = sum;
                if sum.hits == 0. {
                    words.extend([0, 0]);
                    continue;
                }
                let rgb = sum.color / sum.hits;
                let n = sum.normal.normalize() * 0.5;
                words.push(pack_unorm4x8([rgb.x, rgb.y, rgb.z, sum.hits / area]));
                words.push(pack_unorm4x8([
                    n.x + 0.5,
                    n.y + 0.5,
                    n.z + 0.5,
                    sum.depth / sum.hits,
                ]));
            }
        }
    }
}

/// Elevation-major, 16 yaw steps per ring, then bottom and top. Each view
/// holds 16², 8² and 4² row-major tiles with two words per texel.
pub(crate) fn bake(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    colors: &[[f32; 3]],
    center: [f32; 3],
    extent: f32,
) -> Vec<u32> {
    let capacity = usize::from(VIEWS) * usize::from(VIEW_WORDS);
    if extent <= 0. || positions.is_empty() {
        return vec![0; capacity];
    }
    let scale = (3_f32.sqrt() * extent).recip();
    let center = vector(center);
    let triangles: Vec<_> = positions
        .as_chunks::<3>()
        .0
        .iter()
        .enumerate()
        .map(|(i, face)| {
            let position = face.map(|p| (vector(p) - center) * scale);
            let [a, b, c] = position;
            let fallback = (b - a).cross(c - a).normalize();
            let indices = [3 * i, 3 * i + 1, 3 * i + 2];
            let normal = indices.map(|j| normals.get(j).copied().map_or(fallback, vector));
            let color =
                indices.map(|j| vector(colors.get(j).copied().unwrap_or([0.25, 0.45, 0.15])));
            Triangle {
                position,
                normal,
                color,
            }
        })
        .collect();
    let mut samples = vec![EMPTY; WIDTH * WIDTH];
    let mut words = Vec::with_capacity(capacity);
    for view in 0..VIEWS {
        samples.fill(EMPTY);
        let frame = axes(view);
        for face in &triangles {
            face.draw(frame, &mut samples);
        }
        write_mips(&mut samples, &mut words);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::bake;

    fn texel(words: &[u32], view: usize, index: usize) -> [[u8; 4]; 2] {
        let start = 2 * (336 * view + index);
        [words[start].to_le_bytes(), words[start + 1].to_le_bytes()]
    }

    #[test]
    fn opposite_views_select_the_nearest_leaf_and_orient_its_normal() {
        let leaf = |z| [[-0.5, -0.5, z], [0.5, -0.5, z], [0., 0.5, z]];
        let mut positions = leaf(0.25).to_vec();
        positions.extend(leaf(-0.125));
        let mut colors = [[1., 0., 0.]; 6];
        colors[3..].fill([0., 0.5, 0.]);
        let atlas = bake(&positions, &[[0., 0., -1.]; 6], &colors, [0.; 3], 1.);
        assert_eq!(atlas.len(), 114 * 336 * 2);
        let center = 8 * 16 + 8;
        assert_eq!(
            texel(&atlas, 48, center),
            [[255, 0, 0, 255], [128, 128, 255, 164]]
        );
        assert_eq!(
            texel(&atlas, 56, center),
            [[0, 128, 0, 255], [128, 128, 0, 146]]
        );
        assert_eq!(texel(&atlas, 52, center), [[0; 4]; 2]);
    }

    #[test]
    fn one_covered_sample_keeps_its_color_and_depth_in_every_mip() {
        let leaf = [[0., 0., 0.], [0.08, 0., 0.], [0., 0.08, 0.]];
        let atlas = bake(
            &leaf,
            &[[0., 0., 1.]; 3],
            &[[0.2, 0.4, 0.8]; 3],
            [0.; 3],
            1.,
        );
        for (index, coverage) in [(136, 64), (256 + 36, 16), (320 + 10, 4)] {
            assert_eq!(
                texel(&atlas, 48, index),
                [[51, 102, 204, coverage], [128, 128, 255, 128]]
            );
        }
    }

    #[test]
    fn poles_see_opposite_sides_of_a_horizontal_leaf() {
        let leaf = [[-0.5, 0., -0.5], [0.5, 0., -0.5], [0., 0., 0.5]];
        let atlas = bake(&leaf, &[[0., 1., 0.]; 3], &[[1.; 3]; 3], [0.; 3], 1.);
        assert_eq!(texel(&atlas, 112, 136)[1], [128, 0, 128, 128]);
        assert_eq!(texel(&atlas, 113, 136)[1], [128, 255, 128, 128]);
    }
}
