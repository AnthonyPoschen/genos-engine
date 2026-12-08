//! A deterministic CPU picture of the mesh with the selection highlighted:
//! front, side and top orthographic views side by side, written as PNG.
//! No GPU, so the same mesh always gives the same bytes.

use std::collections::BTreeSet;

use crate::vec3::{newell, unit, V3};
use crate::Mesh;

/// Pixels per view, square.
pub const VIEW: usize = 256;

const GREY: [u8; 3] = [170, 170, 176];
const PICK: [u8; 3] = [255, 140, 20];
const BACK: [u8; 3] = [32, 34, 40];

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// One view: which axes are right and up, and which way the camera looks.
struct View {
    right: usize,
    up: usize,
    depth: usize,
    /// +1 when the camera sits on the positive side of `depth`.
    toward: f64,
    flip_right: bool,
}

const VIEWS: [View; 3] = [
    View {
        right: 0,
        up: 1,
        depth: 2,
        toward: 1.0,
        flip_right: false,
    },
    View {
        right: 2,
        up: 1,
        depth: 0,
        toward: 1.0,
        flip_right: true,
    },
    View {
        right: 0,
        up: 2,
        depth: 1,
        toward: 1.0,
        flip_right: false,
    },
];

/// The three views as an RGB image `3 * VIEW` wide and `VIEW` high.
#[must_use]
pub fn render(
    mesh: &Mesh,
    highlight_faces: &BTreeSet<u64>,
    highlight_vertices: &BTreeSet<u64>,
) -> Vec<u8> {
    let width = VIEW * 3;
    let mut rgb = vec![0u8; width * VIEW * 3];
    for px in rgb.chunks_mut(3) {
        px.copy_from_slice(&BACK);
    }
    let points: Vec<V3> = mesh.model.vertices.values().copied().collect();
    if points.is_empty() {
        return rgb;
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in &points {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    let span = (0..3).map(|k| max[k] - min[k]).fold(1e-9, f64::max) * 1.1;
    let mid = [
        f64::midpoint(min[0], max[0]),
        f64::midpoint(min[1], max[1]),
        f64::midpoint(min[2], max[2]),
    ];
    let size = count(VIEW);
    for (slot, view) in VIEWS.iter().enumerate() {
        let mut depth = vec![f64::NEG_INFINITY; VIEW * VIEW];
        let to_screen = |p: V3| -> [f64; 3] {
            let r =
                (p[view.right] - mid[view.right]) / span * if view.flip_right { -1.0 } else { 1.0 };
            let u = (p[view.up] - mid[view.up]) / span;
            [
                (r + 0.5) * size,
                (0.5 - u) * size,
                (p[view.depth] - mid[view.depth]) * view.toward,
            ]
        };
        for (id, corners) in &mesh.model.faces {
            let pts: Vec<V3> = corners
                .iter()
                .filter_map(|c| mesh.model.vertices.get(c).copied())
                .collect();
            if pts.len() < 3 {
                continue;
            }
            let n = unit(newell(&pts)).unwrap_or([0.0; 3]);
            let shade = 0.35 + 0.65 * (n[view.depth] * view.toward).abs();
            let base = if highlight_faces.contains(id) {
                PICK
            } else {
                GREY
            };
            let colour = base.map(|c| channel(f64::from(c) * shade));
            let screen: Vec<[f64; 3]> = pts.iter().map(|p| to_screen(*p)).collect();
            for k in 1..screen.len() - 1 {
                fill(
                    &mut rgb,
                    &mut depth,
                    slot,
                    [screen[0], screen[k], screen[k + 1]],
                    colour,
                );
            }
        }
        // X-ray: selected faces show through whatever hides them, at half strength.
        let mut seen = vec![false; VIEW * VIEW];
        for id in highlight_faces {
            let Some(corners) = mesh.model.faces.get(id) else {
                continue;
            };
            let screen: Vec<[f64; 3]> = corners
                .iter()
                .filter_map(|c| mesh.model.vertices.get(c))
                .map(|p| to_screen(*p))
                .collect();
            for k in 1..screen.len().saturating_sub(1) {
                tint(
                    &mut rgb,
                    &mut seen,
                    slot,
                    [screen[0], screen[k], screen[k + 1]],
                );
            }
        }
        for corners in mesh.model.faces.values() {
            let screen: Vec<[f64; 3]> = corners
                .iter()
                .filter_map(|c| mesh.model.vertices.get(c))
                .map(|p| to_screen(*p))
                .collect();
            for (k, a) in screen.iter().enumerate() {
                line(&mut rgb, slot, *a, screen[(k + 1) % screen.len()]);
            }
        }
        for v in highlight_vertices {
            if let Some(p) = mesh.model.vertices.get(v) {
                let s = to_screen(*p);
                dot(&mut rgb, slot, s, PICK);
            }
        }
    }
    rgb
}

fn channel(v: f64) -> u8 {
    let v = v.round().clamp(0.0, 255.0);
    (0u8..=255).find(|&c| f64::from(c) >= v).unwrap_or(255)
}

fn pixel_range(lo: f64, hi: f64) -> std::ops::Range<usize> {
    let start = (0..VIEW).find(|&i| count(i) + 0.5 >= lo).unwrap_or(VIEW);
    let end = (0..VIEW).find(|&i| count(i) + 0.5 > hi).unwrap_or(VIEW);
    start..end
}

fn fill(rgb: &mut [u8], depth: &mut [f64], slot: usize, t: [[f64; 3]; 3], colour: [u8; 3]) {
    let xs = t.map(|p| p[0]);
    let ys = t.map(|p| p[1]);
    let area =
        (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]);
    if area.abs() < 1e-12 {
        return;
    }
    for y in pixel_range(
        ys.iter().copied().fold(f64::INFINITY, f64::min),
        ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    ) {
        for x in pixel_range(
            xs.iter().copied().fold(f64::INFINITY, f64::min),
            xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        ) {
            let (px, py) = (count(x) + 0.5, count(y) + 0.5);
            let w0 = ((t[1][0] - px) * (t[2][1] - py) - (t[2][0] - px) * (t[1][1] - py)) / area;
            let w1 = ((t[2][0] - px) * (t[0][1] - py) - (t[0][0] - px) * (t[2][1] - py)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let z = w0 * t[0][2] + w1 * t[1][2] + w2 * t[2][2];
            let d = &mut depth[y * VIEW + x];
            if z > *d {
                *d = z;
                let at = (y * VIEW * 3 + slot * VIEW + x) * 3;
                rgb[at..at + 3].copy_from_slice(&colour);
            }
        }
    }
}

fn tint(rgb: &mut [u8], seen: &mut [bool], slot: usize, t: [[f64; 3]; 3]) {
    let area =
        (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]);
    if area.abs() < 1e-12 {
        return;
    }
    let lo = |k: usize| t.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
    let hi = |k: usize| t.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max);
    for y in pixel_range(lo(1), hi(1)) {
        for x in pixel_range(lo(0), hi(0)) {
            let (px, py) = (count(x) + 0.5, count(y) + 0.5);
            let w0 = ((t[1][0] - px) * (t[2][1] - py) - (t[2][0] - px) * (t[1][1] - py)) / area;
            let w1 = ((t[2][0] - px) * (t[0][1] - py) - (t[0][0] - px) * (t[2][1] - py)) / area;
            if w0 < 0.0 || w1 < 0.0 || 1.0 - w0 - w1 < 0.0 || seen[y * VIEW + x] {
                continue;
            }
            seen[y * VIEW + x] = true;
            let at = (y * VIEW * 3 + slot * VIEW + x) * 3;
            for (c, p) in rgb[at..at + 3].iter_mut().zip(PICK) {
                *c = channel(f64::midpoint(f64::from(*c), f64::from(p)));
            }
        }
    }
}

fn line(rgb: &mut [u8], slot: usize, from: [f64; 3], to: [f64; 3]) {
    let steps = ((to[0] - from[0]).abs().max((to[1] - from[1]).abs()) * 2.0)
        .ceil()
        .clamp(1.0, 4096.0);
    let n = (1..=4096).take_while(|&i| f64::from(i) <= steps).count();
    for i in 0..=n {
        let along = count(i) / count(n.max(1));
        let (x, y) = (
            from[0] + (to[0] - from[0]) * along,
            from[1] + (to[1] - from[1]) * along,
        );
        let (Some(px), Some(py)) = (
            pixel_range(x - 0.5, x + 0.5).next(),
            pixel_range(y - 0.5, y + 0.5).next(),
        ) else {
            continue;
        };
        if px < VIEW && py < VIEW {
            let at = (py * VIEW * 3 + slot * VIEW + px) * 3;
            for c in &mut rgb[at..at + 3] {
                *c = channel(f64::from(*c) * 0.55);
            }
        }
    }
}

fn dot(rgb: &mut [u8], slot: usize, s: [f64; 3], colour: [u8; 3]) {
    for y in pixel_range(s[1] - 1.5, s[1] + 1.5) {
        for x in pixel_range(s[0] - 1.5, s[0] + 1.5) {
            let at = (y * VIEW * 3 + slot * VIEW + x) * 3;
            rgb[at..at + 3].copy_from_slice(&colour);
        }
    }
}

/// Encode RGB pixels as a PNG with stored (uncompressed) deflate blocks.
#[must_use]
pub fn png(rgb: &[u8], width: usize, height: usize) -> Vec<u8> {
    encode(rgb, width, height, 3)
}

/// Encode RGBA pixels as a PNG with stored (uncompressed) deflate blocks.
#[must_use]
pub fn png_rgba(rgba: &[u8], width: usize, height: usize) -> Vec<u8> {
    encode(rgba, width, height, 4)
}

fn encode(pixels: &[u8], width: usize, height: usize, channels: usize) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width * channels + 1) * height);
    for row in pixels.chunks(width * channels).take(height) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = u16::try_from(block.len()).unwrap_or(u16::MAX);
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    z.extend_from_slice(&adler(&raw).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut header = Vec::new();
    header.extend_from_slice(&u32::try_from(width).unwrap_or(0).to_be_bytes());
    header.extend_from_slice(&u32::try_from(height).unwrap_or(0).to_be_bytes());
    header.extend_from_slice(&[8, if channels == 4 { 6 } else { 2 }, 0, 0, 0]);
    chunk(&mut out, *b"IHDR", &header);
    chunk(&mut out, *b"IDAT", &z);
    chunk(&mut out, *b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap_or(0).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc(&body).to_be_bytes());
}

fn crc(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

fn adler(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &d in data {
        a = (a + u32::from(d)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// The selection picture as PNG bytes.
#[must_use]
pub fn selection_png(mesh: &Mesh) -> Vec<u8> {
    let verts = if mesh.selection.faces.is_empty() {
        mesh.selection.vertices.clone()
    } else {
        BTreeSet::new()
    };
    let rgb = render(mesh, &mesh.selection.faces, &verts);
    png(&rgb, VIEW * 3, VIEW)
}
