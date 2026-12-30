//! Tileable 3D cloud detail. Each byte is one density sample, X fastest.
//! The caller chooses the physical wavelength and advects the tile.
use std::sync::OnceLock;

const SIDE: usize = 64;
const CELLS: usize = 4;
const PITCH: usize = SIDE / CELLS;

pub(super) fn volume() -> &'static [u8] {
    static TILE: OnceLock<Vec<u8>> = OnceLock::new();
    TILE.get_or_init(generate)
}

fn index(x: usize, y: usize, z: usize) -> usize {
    x % SIDE + SIDE * (y % SIDE + SIDE * (z % SIDE))
}

fn generate() -> Vec<u8> {
    // Compute one octave, then double the frequency by sampling its
    // periodic extension. Offset and rotate each octave to avoid alignment.
    let mut base = vec![0.; SIDE.pow(3)];
    let mut seed = 0x8c71_f2ad_u32;
    let features = std::array::from_fn(|_| {
        std::array::from_fn(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            0.12 + 0.76 * f32::from(seed.to_le_bytes()[3]) / 255.
        })
    });
    for z in 0..SIDE {
        for y in 0..SIDE {
            for x in 0..SIDE {
                base[index(x, y, z)] = sample(&features, [x, y, z]);
            }
        }
    }
    let mut tile = Vec::with_capacity(base.len());
    for z in 0..SIDE {
        for y in 0..SIDE {
            for x in 0..SIDE {
                let n = base[index(x, y, z)]
                    + 0.45 * base[index(2 * z + 7, 2 * x + 17, 2 * y + 29)]
                    + 0.20 * base[index(4 * y + 23, 4 * z + 3, 4 * x + 13)];
                tile.push(super::rounded_byte(128. + 180. * n));
            }
        }
    }
    tile
}

fn sample(features: &[[f32; 3]; CELLS.pow(3)], point: [usize; 3]) -> f32 {
    let [x, y, z] = point.map(|p| p / PITCH + CELLS);
    let [u, v, w] = point.map(|p| (p % PITCH) as f32 / PITCH as f32);
    let feature = |i: usize, j: usize, k: usize| {
        features[i % CELLS + CELLS * (j % CELLS + CELLS * (k % CELLS))]
    };
    // Worley F1. Wrap feature identities while keeping distances local.
    let mut nearest = 3_f32;
    for k in 0..3 {
        for j in 0..3 {
            for i in 0..3 {
                let [a, b, c] = feature(x + i - 1, y + j - 1, z + k - 1);
                let dx = u + 1. - i as f32 - a;
                let dy = v + 1. - j as f32 - b;
                let dz = w + 1. - k as f32 - c;
                nearest = nearest.min(dx * dx + dy * dy + dz * dz);
            }
        }
    }
    // Interpolate lattice gradient dot products with Perlin's quintic fade.
    let weights = [u, v, w].map(|t| {
        let f = t * t * t * (t * (6. * t - 15.) + 10.);
        [1. - f, f]
    });
    let mut perlin = 0.;
    for (k, wz) in weights[2].into_iter().enumerate() {
        for (j, wy) in weights[1].into_iter().enumerate() {
            for (i, wx) in weights[0].into_iter().enumerate() {
                let [a, b, c] =
                    feature(x + i, y + j, z + k).map(|t| if t < 0.5 { -1. } else { 1. });
                perlin +=
                    wx * wy * wz * (a * (u - i as f32) + b * (v - j as f32) + c * (w - k as f32));
            }
        }
    }
    0.48 * perlin + 0.95 * (0.51 - nearest.sqrt())
}

#[test]
fn cloud_tile_repeats_without_visible_seams() {
    let bytes = volume();
    assert_eq!(bytes, generate());
    let count = bytes.len() as f64;
    let mean = bytes.iter().map(|&b| f64::from(b)).sum::<f64>() / count;
    let deviation = (bytes
        .iter()
        .map(|&b| (f64::from(b) - mean).powi(2))
        .sum::<f64>()
        / count)
        .sqrt();
    eprintln!("cloud noise mean={mean:.2} deviation={deviation:.2}");
    assert!((122.0..134.0).contains(&mean));
    assert!((40.0..50.0).contains(&deviation));
    // Across each wrap, a one-voxel step should have the same scale as
    // an ordinary step inside the tile. A clamped edge also fails.
    for stride in [1, SIDE, SIDE * SIDE] {
        let mut seam = 0_u64;
        let mut inside = 0_u64;
        for (i, &b) in bytes.iter().enumerate() {
            if (i / stride) % SIDE == SIDE - 1 {
                seam += u64::from(b.abs_diff(bytes[i - (SIDE - 1) * stride]));
            } else {
                inside += u64::from(b.abs_diff(bytes[i + stride]));
            }
        }
        let ratio = seam as f64 * (SIDE - 1) as f64 / inside as f64;
        eprintln!("stride={stride} seam/interior={ratio:.3}");
        assert!((0.7..1.3).contains(&ratio));
    }
}
