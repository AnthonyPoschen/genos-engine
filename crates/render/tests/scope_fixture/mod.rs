//! The scope lens's test scenes and measures (`docs/systems/scopes.md`).
//!
//! Shared by the picture gates (`tests/scope_picture.rs`) and the debug
//! binary's picture probes (`genos-scopes --picture`, which includes this file
//! by path). Pixels are the presented BGRA8 frame.

#![allow(clippy::many_single_char_names, reason = "pixel and basis math: x, y, a, b, r, u, f")]

use genos_render::scope::{self, LensOptic, LensPose, ReticleShape, ScopeKind, ScopeView};
use genos_render::{Bounds, DrawKind, Object, Surface, World, MAT_VIEWMODEL};
use genos_scene::{
    AmbientMode, Camera, DisplayTransform, ExposureMode, Floor, HdrSettings, LightingPreset,
    LightingSettings, OutputMode, Scene, ScopeSettings, Sky, Vec3,
};

pub const WIDTH: u32 = 640;
pub const HEIGHT: u32 = 480;
pub const BASE_TAN: f32 = 0.577_350_26;
pub const CHART_AT: f32 = 100.0;
/// The chart's turn about the line of sight (radians): 8 degrees.
const SLANT: f32 = 0.139_626_34;
/// The second chart, outside the lens: its place (x tangent) and half size (m).
pub const SIDE_TAN: f32 = 0.64;
const SIDE_HALF: f32 = 4.0;
/// The gap between the two bars on the axis (m); the outside pair is twice it.
pub const BAR_GAP: f32 = 3.0;
/// Only crossings this close to a chart's centre column (pixels) are its own.
pub const NEAR_CENTRE: f64 = 80.0;
/// The ACOG's eye relief (m).
pub const RELIEF: f32 = 0.038;

pub fn dark_world() -> World {
    let mut scene = Scene::from_lists(
        Floor { position: Vec3::new(0.0, -1000.0, 0.0), half_x: 0.01, half_z: 0.01, color: [0.0; 3] },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    scene.ceiling = None;
    scene.sky = Some(Sky { color: [0.0; 3] });
    let mut lighting = LightingSettings::preset(LightingPreset::High);
    lighting.cone.enabled = false;
    lighting.direct.enabled = true;
    lighting.direct.max_lights = 0;
    lighting.shadows.enabled = false;
    lighting.emissive = true;
    lighting.ambient.mode = AmbientMode::Hemisphere;
    lighting.ambient.color = [0.3, 0.3, 0.3];
    lighting.ambient.ground = [0.1, 0.1, 0.1];
    lighting.ambient.intensity = 1.0;
    scene.lighting = lighting;
    let mut hdr = HdrSettings::for_preset(LightingPreset::High);
    hdr.display = DisplayTransform::Agx;
    hdr.exposure_mode = ExposureMode::Fixed;
    hdr.ev100 = 0.0;
    hdr.bloom = false;
    hdr.output = OutputMode::Sdr;
    hdr.legacy_bytes = false;
    scene.hdr = hdr;
    let mut world = World::from_scene(scene);
    if let Some(floor) = world.objects.first_mut() {
        floor.hidden = true;
        floor.affects_light = false;
    }
    world
}

pub fn quad(centre: Vec3, right: Vec3, up: Vec3, half: [f32; 2]) -> Vec<[f32; 3]> {
    let c = |x: f32, y: f32| {
        let p = centre + right * x + up * y;
        [p.x, p.y, p.z]
    };
    let (a, b, cc, d) = (c(-half[0], -half[1]), c(half[0], -half[1]), c(half[0], half[1]), c(-half[0], half[1]));
    // Wound toward the eye.
    vec![a, b, cc, a, cc, d]
}

pub fn mesh(vertices: Vec<[f32; 3]>, color: [f32; 3], emission: [f32; 3], pose: [f32; 16], surface: Option<usize>) -> Object {
    Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds { center: [0.0; 3], half: [1.0e4; 3] },
        kind: DrawKind::Mesh {
            vertices: vertices.into(),
            normals: Default::default(),
            texcoords: Default::default(),
            color,
            colors: Default::default(),
            pose,
            emission,
            surface,
        },
    }
}

/// A box in the camera's frame (x right, y up, z forward), as triangles.
fn block(lo: [f32; 3], hi: [f32; 3]) -> Vec<[f32; 3]> {
    let p = |i: usize| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
    let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    let mut out = Vec::new();
    for f in faces {
        for t in [[f[0], f[1], f[2]], [f[0], f[2], f[3]]] {
            for i in t {
                out.push(p(i));
            }
        }
    }
    out
}

pub fn camera_frame_pose(camera: &Camera) -> [f32; 16] {
    let (r, u, f) = scope::basis(camera);
    let e = camera.position;
    [r.x, r.y, r.z, 0.0, u.x, u.y, u.z, 0.0, f.x, f.y, f.z, 0.0, e.x, e.y, e.z, 1.0]
}

/// The Trijicon TA31 as the `.weapon` has it.
pub fn acog() -> LensOptic {
    LensOptic {
        kind: ScopeKind::Magnified,
        magnification: 4.0,
        eye_relief: RELIEF,
        exit_pupil: 0.008,
        true_field_deg: 7.0,
        lens_half: [0.0155, 0.0155],
        cut: [-0.001, 1.0e6],
        reticle: ReticleShape::Chevron,
        reticle_moa: 9.0,
        reticle_color: [1.0, 0.15, 0.1],
        illumination: 1.0,
        etched: true,
        tint: [0.97, 0.99, 1.0],
        distortion: 0.04,
        parallax_free: CHART_AT,
    }
}

#[allow(dead_code, reason = "the reflex gate uses it; genos-scopes does not")]
pub fn reflex() -> LensOptic {
    LensOptic {
        kind: ScopeKind::Reflex,
        magnification: 1.0,
        eye_relief: 0.08,
        exit_pupil: 0.0,
        true_field_deg: 0.0,
        lens_half: [0.010, 0.0074],
        cut: [-0.004, 0.004],
        reticle: ReticleShape::Dot,
        reticle_moa: 3.0,
        reticle_color: [1.0, 0.0, 0.0],
        illumination: 1.0,
        etched: false,
        tint: [0.98, 0.96, 0.9],
        distortion: 0.0,
        parallax_free: 50.0,
    }
}

/// The settings a measure uses: the defaults with no dirt and no coating, so
/// the glass does not move a measured edge.
#[must_use]
pub fn measure_settings() -> ScopeSettings {
    ScopeSettings { dirt: 0.0, coating: 0.0, ..ScopeSettings::default() }
}

/// The ACOG with the eye `eye` metres (right, up, back) from its axis at the
/// eye relief, looking at the chart at 100 m.
#[must_use]
pub fn acog_view(eye: [f32; 3], settings: ScopeSettings) -> ScopeView {
    ScopeView {
        optic: acog(),
        pose: LensPose { lens: [-eye[0], -eye[1], RELIEF + eye[2]], aim: [-eye[0], -eye[1], CHART_AT] },
        base_tan: BASE_TAN,
        settings,
    }
}

/// The chart world at 100 m, with the optic's body (hidden; a viewmodel
/// block round the axis). `bars`: two bars on the axis, 3 m apart, and two
/// bars outside the lens (x tangent [`SIDE_TAN`]), 6 m apart (a gap between
/// centroids does not move when an edge blurs). Otherwise a lit 4 m chart on
/// the axis, turned 8 degrees (a slanted edge). Returns the world and the
/// body's index.
pub fn chart_world(camera: &Camera, bars: bool) -> (World, usize) {
    let mut world = dark_world();
    let (r, u, f) = scope::basis(camera);
    let centre = camera.position + f * CHART_AT;
    let lit = |world: &mut World, at: Vec3, right: Vec3, up: Vec3, half: [f32; 2]| {
        world.objects.push(mesh(quad(at, right, up, half), [1.0; 3], [2.0, 2.0, 2.0], genos_render::identity_pose(), None));
    };
    // Turned 8 degrees, so the rows sample the edges at every sub-pixel place.
    let (s, c) = SLANT.sin_cos();
    let (sr, su) = (r * c + u * s, u * c - r * s);
    if bars {
        let side = centre + r * (SIDE_TAN * CHART_AT);
        for (at, gap, half) in [(centre, BAR_GAP, [0.5, 2.0]), (side, 2.0 * BAR_GAP, [1.0, SIDE_HALF])] {
            for sign in [-0.5f32, 0.5] {
                lit(&mut world, at + sr * (sign * gap), sr, su, half);
            }
        }
    } else {
        lit(&mut world, centre, sr, su, [2.0, 2.0]);
    }
    world.surfaces.push(Surface {
        color: [0; 4],
        normal: [0; 4],
        cutoff: 0.0,
        two_sided: true,
        roughness: 0.8,
        metallic: 0.0,
        material_flags: MAT_VIEWMODEL,
        ..Default::default()
    });
    let surface = world.surfaces.len() - 1;
    // The optic's body: a block round the lens's axis, narrower than the
    // frame so the side chart shows past it.
    let mut body = mesh(block([-0.02, -0.02, RELIEF], [0.02, 0.02, 0.19]), [0.2, 0.2, 0.2], [0.0; 3], camera_frame_pose(camera), Some(surface));
    body.hidden = true;
    world.objects.push(body);
    let at = world.objects.len() - 1;
    (world, at)
}

/// A lit wall at 100 m that fills the field (for the scope shadow).
pub fn wall_world(camera: &Camera) -> World {
    let mut world = dark_world();
    let (r, u, f) = scope::basis(camera);
    world.objects.push(mesh(quad(camera.position + f * CHART_AT, r, u, [60.0, 60.0]), [1.0; 3], [0.6, 0.6, 0.6], genos_render::identity_pose(), None));
    world
}

pub fn set_pose(world: &mut World, at: usize, pose: [f32; 16]) {
    if let DrawKind::Mesh { pose: p, .. } = &mut world.objects[at].kind {
        *p = pose;
    }
}

/// Show the optic's body squeezed for `view` at `camera`.
pub fn show_body(world: &mut World, body: usize, camera: &Camera, view: &ScopeView) {
    world.objects[body].hidden = false;
    let pose = scope::viewmodel_pose(camera_frame_pose(camera), camera, view.squeeze(camera.view_tan));
    set_pose(world, body, pose);
}

/// Rec.709 luma of BGRA8 pixels, in display codes (as `PresentedFrame::luma`).
#[allow(dead_code, reason = "genos-scopes reads it; the gates use PresentedFrame::luma")]
#[must_use]
pub fn luma(pixels: &[u8]) -> Vec<f64> {
    pixels.as_chunks::<4>().0.iter().map(|p| 0.0722 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.2126 * f64::from(p[2])).collect()
}

/// A whole number as f64 (pixel counts and indices are far under 2^52).
#[must_use]
pub fn fx(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The whole pixel at or below a non-negative position.
#[must_use]
pub fn ix(v: f64) -> usize {
    if v.is_nan() || v < 0.0 {
        return 0;
    }
    let mut n = 0usize;
    let mut step = 1usize << 20;
    while step > 0 {
        if fx(n + step) <= v {
            n += step;
        }
        step >>= 1;
    }
    n
}

fn width() -> usize {
    usize::try_from(WIDTH).unwrap_or(0)
}

/// The column of x tangent `t` (un-zoomed frame).
#[must_use]
pub fn column_of(t: f32) -> f64 {
    let aspect = f64::from(WIDTH) / f64::from(HEIGHT);
    f64::midpoint(f64::from(t) / (f64::from(BASE_TAN) * aspect), 1.0) * f64::from(WIDTH)
}

/// The two places along row `y` (within [`NEAR_CENTRE`] of column `col`)
/// where the luma crosses half way between that span's darkest and brightest
/// value: a chart's left and right edges.
fn edges(l: &[f64], y: usize, col: f64) -> (f64, f64, f64, f64) {
    let w = width();
    let row = &l[y * w..(y + 1) * w];
    let from = ix((col - NEAR_CENTRE).max(0.0));
    let to = ix((col + NEAR_CENTRE).min(fx(w - 1)));
    let span = &row[from..=to];
    let lo = span.iter().copied().fold(f64::MAX, f64::min);
    let hi = span.iter().copied().fold(f64::MIN, f64::max);
    let half = f64::midpoint(lo, hi);
    let mut cross = Vec::new();
    for x in from..to {
        let (a, b) = (row[x] - half, row[x + 1] - half);
        if a.signum() != b.signum() && (a - b).abs() > 1e-9 {
            cross.push(fx(x) + a / (a - b) + 0.5);
        }
    }
    let left = cross.iter().copied().fold(f64::MAX, f64::min);
    let right = cross.iter().copied().fold(f64::MIN, f64::max);
    (left, right, lo, hi)
}

/// 10 to 90 percent rise of the left edge along row `y`, in pixels.
fn edge_width(l: &[f64], y: usize, left: f64, lo: f64, hi: f64) -> f64 {
    let w = width();
    let row = &l[y * w..(y + 1) * w];
    let at = |frac: f64| {
        let level = lo + frac * (hi - lo);
        let start = ix(left).saturating_sub(12);
        for x in start..start.saturating_add(24).min(w - 1) {
            let (a, b) = (row[x] - level, row[x + 1] - level);
            if a <= 0.0 && b > 0.0 {
                return fx(x) + a / (a - b) + 0.5;
            }
        }
        f64::NAN
    };
    at(0.9) - at(0.1)
}

/// The mean 10-90 percent rise (pixels) of the left edge of the chart near
/// column `col`, over the rows through the middle half of the chart.
#[must_use]
pub fn chart_edge(l: &[f64], col: f64) -> f64 {
    let h = usize::try_from(HEIGHT).unwrap_or(0);
    let mut rows = Vec::new();
    for y in 0..h {
        let (left, right, lo, hi) = edges(l, y, col);
        if left.is_finite() && right.is_finite() && right > left && hi - lo > 40.0 {
            rows.push((y, left, right, lo, hi));
        }
    }
    let n = rows.len();
    let keep = &rows[n / 4..n - n / 4];
    let rises: Vec<f64> = keep.iter().map(|r| edge_width(l, r.0, r.1, r.3, r.4)).filter(|v| v.is_finite()).collect();
    rises.iter().sum::<f64>() / fx(rises.len())
}

/// The gap (pixels) between the luma centroids of the two bars left and
/// right of column `col` (each within `span` pixels), a mean over the middle
/// half of the rows where both bars show.
#[must_use]
pub fn bar_gap(l: &[f64], col: f64, span: f64) -> f64 {
    let w = width();
    let h = usize::try_from(HEIGHT).unwrap_or(0);
    let (from, mid, to) = (ix((col - span).max(0.0)), ix(col), ix((col + span).min(fx(w - 1))));
    let centroid = |row: &[f64], a: usize, b: usize| {
        let lo = row[a..b].iter().copied().fold(f64::MAX, f64::min);
        let hi = row[a..b].iter().copied().fold(f64::MIN, f64::max);
        if hi - lo < 40.0 {
            return None;
        }
        let (mut sum, mut weight) = (0.0, 0.0);
        for (x, v) in row.iter().enumerate().take(b).skip(a) {
            let s = v - lo;
            sum += s * (fx(x) + 0.5);
            weight += s;
        }
        Some(sum / weight)
    };
    let gaps: Vec<f64> = (0..h)
        .filter_map(|y| {
            let row = &l[y * w..(y + 1) * w];
            Some(centroid(row, mid, to)? - centroid(row, from, mid)?)
        })
        .collect();
    let n = gaps.len();
    let keep = &gaps[n / 4..n - n / 4];
    keep.iter().sum::<f64>() / fx(keep.len())
}

/// The ACOG's exit-pupil model (`scope_lens.glsl` `scope_pupil`): the light
/// at apparent tangent `q` for an eye `eye` m off the axis and `dz` m past
/// the eye relief.
#[must_use]
pub fn pupil_model(eye: [f64; 2], dz: f64, q: [f64; 2]) -> f64 {
    let exit = 0.004;
    let pupil = 0.002;
    let at = [eye[0] + dz * q[0], eye[1] + dz * q[1]];
    ((exit + pupil - at[0].hypot(at[1])) / (2.0 * pupil)).clamp(0.0, 1.0)
}

/// Along row `y`, the first column (left to right, inside `from..to`) where
/// `lit` falls under `frac` of `reference`.
#[must_use]
pub fn falls_under(lit: &[f64], reference: &[f64], y: usize, from: usize, to: usize, frac: f64) -> Option<f64> {
    let w = width();
    (from..to).find(|&x| lit[y * w + x] < frac * reference[y * w + x]).map(|x| fx(x) + 0.5)
}

/// The row of y tangent `t`.
#[must_use]
pub fn row_of(t: f32) -> usize {
    ix((1.0 - f64::from(t) / f64::from(BASE_TAN)) * 0.5 * f64::from(HEIGHT))
}

/// The tangent of column `col` (pixel centre position).
#[must_use]
pub fn tan_of_column(col: f64) -> f64 {
    let aspect = f64::from(WIDTH) / f64::from(HEIGHT);
    (col / f64::from(WIDTH) * 2.0 - 1.0) * f64::from(BASE_TAN) * aspect
}

/// A binary PPM of BGRA8 pixels.
pub fn write_ppm(path: &std::path::Path, pixels: &[u8]) {
    let mut out = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
    for px in pixels.as_chunks::<4>().0 {
        out.extend_from_slice(&[px[2], px[1], px[0]]);
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, out);
}
