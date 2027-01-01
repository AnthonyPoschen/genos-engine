//! Render each brush model once. The palette reuses the resulting horizontal
//! colour runs without adding preview geometry to the world.
use genos_render::{ScreenRect, foliage::PlantMesh};
use std::collections::HashMap;

const SIDE: u16 = 48;

#[derive(Default)]
pub(super) struct Gallery {
    dir: std::path::PathBuf,
    cache: HashMap<String, Vec<ScreenRect>>,
}

impl Gallery {
    pub(super) fn new(dir: &std::path::Path) -> Self {
        Self { dir: dir.to_owned(), ..Self::default() }
    }
    pub(super) fn draw(
        &mut self,
        out: &mut Vec<ScreenRect>,
        id: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        if !self.cache.contains_key(id) {
            let picture = match model(&self.dir, id) {
                Ok(mesh) => thumbnail(mesh),
                Err(e) => {
                    eprintln!("Flora thumbnail {id}: {e}");
                    genos_ui::small_text("Missing", 0., 19., [1., 0.6, 0.35])
                        .0
                        .into_iter()
                        .map(|p| ScreenRect {
                            x: p.x,
                            y: p.y,
                            w: p.w,
                            h: p.h,
                            color: p.color,
                        })
                        .collect()
                }
            };
            self.cache.insert(id.to_owned(), picture);
        }
        let size = w.min(h);
        let scale = size / f32::from(SIDE);
        out.extend(self.cache[id].iter().map(|r| {
            let left = x + (w - size) * 0.5 + r.x * scale;
            let top = y + (h - size) * 0.5 + r.y * scale;
            ScreenRect {
                x: left.round(),
                y: top.round(),
                w: (left + r.w * scale).round() - left.round(),
                h: (top + r.h * scale).round() - top.round(),
                color: r.color,
            }
        }));
    }
}

fn model(dir: &std::path::Path, id: &str) -> Result<PlantMesh, String> {
    if id.starts_with("grass:") {
        return genos_render::foliage::bundle_preview(id).ok_or_else(|| "unknown grass form".into());
    }
    genos_scene_program::brush_mesh(dir, id)
}

fn thumbnail(mut mesh: PlantMesh) -> Vec<ScreenRect> {
    let mut lo = [f32::INFINITY; 2];
    let mut hi = [f32::NEG_INFINITY; 2];
    for v in &mut mesh.vertices {
        let [x, y, z] = *v;
        let depth = x * 0.6 + z * 0.8;
        *v = [
            x * 0.8 - z * 0.6,
            depth * 0.48 - y * 0.88,
            depth * 0.88 + y * 0.48,
        ];
        for i in 0..2 {
            lo[i] = lo[i].min(v[i]);
            hi[i] = hi[i].max(v[i]);
        }
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    if !span.is_finite() || span <= 0. {
        return vec![];
    }
    // Thin blades need more coverage samples than broad leaves. Resolve
    // the nearest occupied sample so narrow silhouettes remain legible.
    let rate = if mesh.vertices.len() < 5000 { 12 } else { 2 };
    let samples = SIDE * rate;
    let scale = f32::from(samples - 2 * rate) / span;
    for v in &mut mesh.vertices {
        for i in 0..2 {
            v[i] = (v[i] - f32::midpoint(lo[i], hi[i])) * scale + f32::from(samples) * 0.5;
        }
    }

    let mut pixels = vec![(f32::NEG_INFINITY, [0.; 3]); usize::from(SIDE).pow(2)];
    for (i, verts) in mesh.vertices.chunks_exact(3).enumerate() {
        let (a, b, c) = (verts[0], verts[1], verts[2]);
        let edge = |v: [f32; 3], u: [f32; 3], x: f32, y: f32| {
            (u[0] - v[0]) * (y - v[1]) - (u[1] - v[1]) * (x - v[0])
        };
        let area = edge(a, b, c[0], c[1]);
        if area.abs() < 1e-7 {
            continue;
        }
        let limit = |v: f32| {
            u16::try_from(genos_math::floor_i32(f64::from(v)))
                .unwrap_or(0)
                .min(samples - 1)
        };
        let range = |j: usize| limit(a[j].min(b[j]).min(c[j]))..=limit(a[j].max(b[j]).max(c[j]));
        let [nx, ny, nz] = mesh.normals[i * 3];
        let light = 0.60 + 0.66 * (-nx * 0.38 + ny * 0.8 + nz * 0.46).abs();
        let rgb = std::array::from_fn(|k| {
            let channel =
                (mesh.colors[i * 3][k] + mesh.colors[i * 3 + 1][k] + mesh.colors[i * 3 + 2][k])
                    / 3.;
            ((channel * light).clamp(0., 1.).sqrt() * 16.).round() / 16.
        });
        for row in range(1) {
            for col in range(0) {
                let (x, y) = (f32::from(col) + 0.5, f32::from(row) + 0.5);
                let u = edge(b, c, x, y) / area;
                let v = edge(c, a, x, y) / area;
                let w = 1. - u - v;
                if u.min(v).min(w) < 0. {
                    continue;
                }
                let z = a[2] * u + b[2] * v + c[2] * w;
                let pixel = &mut pixels[usize::from(row / rate * SIDE + col / rate)];
                if z > pixel.0 {
                    *pixel = (z, rgb);
                }
            }
        }
    }
    let mut result = Vec::new();
    for row in 0..SIDE {
        let mut x = 0;
        while x < SIDE {
            let sample = |col| pixels[usize::from(row * SIDE + col)];
            let (z, color) = sample(x);
            let left = x;
            x += 1;
            if !z.is_finite() {
                continue;
            }
            while x < SIDE && sample(x).0.is_finite() && sample(x).1 == color {
                x += 1;
            }
            result.push(ScreenRect {
                x: f32::from(left),
                y: f32::from(row),
                w: f32::from(x - left),
                h: 1.,
                color,
            });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grass_thumbnails_fit_the_card_and_distinguish_variants() {
        let mut gallery = Gallery::default();
        let mut picture = |id| {
            let mut rectangles = Vec::new();
            gallery.draw(&mut rectangles, id, 12., 16., 96., 64.);
            assert!(
                rectangles
                    .iter()
                    .all(|r| r.x >= 12. && r.y >= 16. && r.x + r.w <= 108. && r.y + r.h <= 80.)
            );
            assert!(rectangles.iter().any(|r| r.color[1] > r.color[0]));
            rectangles
        };
        let first = picture("grass:0");
        assert_ne!(first, picture("grass:1"));
        assert_ne!(first, picture("grass:dense:0"));
        assert_eq!(first, picture("grass:0"));
    }
}
