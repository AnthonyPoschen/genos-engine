//! The mesh viewer's filled picture: a forward pass over the document's faces,
//! lit by a fixed studio rig and a metallic-roughness material. A face's base
//! colour is the document's texture through its UVs when it has one, else its
//! part's colour, else the material's.
//!
//! This is the viewer's own pass, on the CPU, into a small image the panel
//! shows. It is not the game's renderer (see
//! `docs/systems/editor/mesh-viewer-shading.md`). Every number is a plain `f32`
//! and the image is quantised to a few levels, so a run of one colour is one
//! rectangle.

use genos_gizmo::{Picture, Pixel};
use genos_scene::MeshSnapshot;
use genos_ui::{Paint, Rect};

use super::viewer::ViewChannel;
use super::Vec3;

/// Panel pixels per image pixel.
pub(super) const TEXEL: f32 = 3.0;
/// The most triangles one pass fills.
const TRIANGLE_BUDGET: usize = 120_000;
/// Levels per channel the image keeps.
const LEVELS: f32 = 47.0;
const BACKGROUND: [f32; 3] = [0.10, 0.10, 0.11];
const PI: f32 = std::f32::consts::PI;

/// The surface the preview draws every face with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewMaterial {
    /// Linear base colour.
    pub base: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
}

impl Default for PreviewMaterial {
    fn default() -> Self {
        Self { base: [0.72, 0.74, 0.78], metallic: 0.0, roughness: 0.6 }
    }
}

/// The finished picture, as quantised colours row by row.
pub(super) struct Image {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<[f32; 3]>,
    pub depth: Vec<f32>,
    /// Pixels a face covers. The tests read this; the view uses the image itself.
    #[cfg_attr(not(test), expect(dead_code, reason = "the tests check how many pixels a face covers"))]
    pub covered: usize,
}

/// A small count as a float.
pub(super) fn float(count: usize) -> f32 {
    f32::from(u16::try_from(count).unwrap_or(u16::MAX))
}

/// Image pixels that span `panel` panel pixels, at least one and at most 800.
/// The cap used to be 400, which is short of a 1280-wide window at [`TEXEL`] 3
/// and left the fill sitting to the left of the bones.
pub(super) fn cells(panel: f32) -> usize {
    cell(panel / TEXEL, 800).max(1)
}

/// The pixel a coordinate falls in, kept inside `0..size`.
fn cell(value: f32, size: usize) -> usize {
    let value = if value.is_finite() { value } else { 0.0 };
    (0..size).rev().find(|at| float(*at) <= value).unwrap_or(0)
}

/// Whether two colours are the same bits: the image keeps quantised values, so equal ones are identical.
fn same(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

fn mul(a: [f32; 3], b: f32) -> [f32; 3] {
    [a[0] * b, a[1] * b, a[2] * b]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// One directional light, as the direction toward it and its colour.
struct Light {
    toward: Vec3,
    colour: [f32; 3],
}

/// The studio rig, turning with the camera: a key high on the left, a cool
/// fill on the right and a rim from behind.
fn rig(picture: &Picture) -> [Light; 3] {
    let toward = |right: f32, up: f32, back: f32| (picture.right * right + picture.up * up - picture.forward * back).normalize();
    [
        Light { toward: toward(-0.5, 0.7, 0.6), colour: [3.0, 2.9, 2.7] },
        Light { toward: toward(0.8, 0.1, 0.6), colour: [0.55, 0.62, 0.8] },
        Light { toward: toward(0.2, 0.5, -0.8), colour: [1.1, 1.15, 1.3] },
    ]
}

/// The metallic-roughness response to one light: diffuse plus GGX.
fn respond(normal: Vec3, view: Vec3, light: &Light, material: &PreviewMaterial) -> [f32; 3] {
    let n_dot_l = normal.dot(light.toward);
    if n_dot_l <= 0.0 {
        return [0.0; 3];
    }
    let half = (view + light.toward).normalize();
    let n_dot_v = normal.dot(view).max(1.0e-3);
    let n_dot_h = normal.dot(half).max(0.0);
    let v_dot_h = view.dot(half).max(0.0);
    let alpha = (material.roughness * material.roughness).max(0.003);
    let a2 = alpha * alpha;
    let denom = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    let ndf = a2 / (PI * denom * denom).max(1.0e-6);
    let visibility = 0.5 / (n_dot_l * (n_dot_v * n_dot_v * (1.0 - a2) + a2).sqrt() + n_dot_v * (n_dot_l * n_dot_l * (1.0 - a2) + a2).sqrt()).max(1.0e-6);
    let schlick = (1.0 - v_dot_h).powi(5);
    let diffuse_share = 1.0 - material.metallic;
    let mut out = [0.0; 3];
    for channel in 0..3 {
        let f0 = 0.04 * diffuse_share + material.base[channel] * material.metallic;
        let fresnel = f0 + (1.0 - f0) * schlick;
        let diffuse = material.base[channel] * diffuse_share * (1.0 - fresnel) / PI;
        out[channel] = (diffuse + ndf * visibility * fresnel) * n_dot_l * light.colour[channel];
    }
    out
}

/// What the face reflects of the studio: a sky and ground gradient with a soft
/// box overhead. Roughness pulls it toward its average, so a rough face reflects a blur.
fn reflection(normal: Vec3, view: Vec3, up: Vec3, material: &PreviewMaterial) -> [f32; 3] {
    let n_dot_v = normal.dot(view).max(0.0);
    let mirrored = normal * (2.0 * n_dot_v) - view;
    let height = mirrored.dot(up);
    let sharp = 1.0 - material.roughness;
    let gradient = (0.5 + 0.5 * height).clamp(0.0, 1.0);
    let sky = [0.55, 0.65, 0.85];
    let ground = [0.10, 0.09, 0.08];
    let mut env = add(mul(sky, gradient), mul(ground, 1.0 - gradient));
    let softbox = ((height - 0.6) * 5.0).clamp(0.0, 1.0) * sharp * sharp;
    env = add(env, [2.0 * softbox, 2.0 * softbox, 1.9 * softbox]);
    let schlick = (1.0 - n_dot_v).powi(5) * sharp;
    let mut out = [0.0; 3];
    for channel in 0..3 {
        let f0 = 0.04 * (1.0 - material.metallic) + material.base[channel] * material.metallic;
        out[channel] = env[channel] * (f0 + (1.0 - f0) * schlick) * (0.4 + 0.6 * sharp);
    }
    out
}

/// Colour of a point on a face with `normal`, seen from `view`.
fn shade(normal: Vec3, view: Vec3, rig: &[Light; 3], up: Vec3, material: &PreviewMaterial, back: bool) -> [f32; 3] {
    let sky = 0.5 + 0.5 * normal.dot(up);
    let ambient = add(mul([0.30, 0.34, 0.42], sky), mul([0.13, 0.12, 0.11], 1.0 - sky));
    let share = 1.0 - material.metallic;
    let mut out = [ambient[0] * material.base[0] * share, ambient[1] * material.base[1] * share, ambient[2] * material.base[2] * share];
    for light in rig {
        out = add(out, respond(normal, view, light, material));
    }
    out = add(out, reflection(normal, view, up, material));
    if back {
        out = mul(out, 0.35);
    }
    out.map(|value| {
        let mapped = (value * (2.51 * value + 0.03)) / (value * (2.43 * value + 0.59) + 0.14);
        let mapped = mapped.clamp(0.0, 1.0);
        let encoded = if mapped <= 0.003_130_8 { mapped * 12.92 } else { 1.055 * mapped.powf(1.0 / 2.4) - 0.055 };
        (encoded * LEVELS).round() / LEVELS
    })
}

fn encode_srgb_quantised(linear: [f32; 3]) -> [f32; 3] {
    linear.map(|v| {
        let clamped = v.clamp(0.0, 1.0);
        let encoded = if clamped <= 0.003_130_8 { clamped * 12.92 } else { 1.055 * clamped.powf(1.0 / 2.4) - 0.055 };
        (encoded * LEVELS).round() / LEVELS
    })
}

fn quantise_display(rgb: [f32; 3]) -> [f32; 3] {
    rgb.map(|v| (v.clamp(0.0, 1.0) * LEVELS).round() / LEVELS)
}

/// Fill the document's faces into an image of `size` pixels, seen through `picture`.
#[cfg_attr(not(test), expect(dead_code, reason = "tests call the default lit entry point directly"))]
pub(super) fn render(snapshot: &MeshSnapshot, picture: &Picture, size: [usize; 2], material: &PreviewMaterial) -> Image {
    render_channel(snapshot, picture, size, material, ViewChannel::Lit)
}

/// Fill the document's faces for the requested inspection `channel`.
pub(super) fn render_channel(
    snapshot: &MeshSnapshot,
    picture: &Picture,
    size: [usize; 2],
    material: &PreviewMaterial,
    channel: ViewChannel,
) -> Image {
    let [width, height] = size;
    let mut rgb = vec![BACKGROUND; width * height];
    let mut depth = vec![f32::INFINITY; width * height];
    let rig = rig(picture);
    let mut covered = 0;
    let mut triangles = 0;
    let corners = |face: &[u32]| -> Option<Vec<(Vec3, Pixel)>> {
        face.iter()
            .map(|corner| {
                let at = usize::try_from(*corner).ok()?;
                let p = snapshot.positions.get(at)?;
                let world = Vec3::new(p[0], p[1], p[2]);
                Some((world, picture.project(world)?))
            })
            .collect()
    };
    for (index, face) in snapshot.faces.iter().enumerate() {
        let Some(points) = corners(face) else { continue };
        let face_uvs = snapshot.face_uvs.get(index).filter(|uvs| uvs.len() == face.len());
        // A held mesh's faces read its own maps.
        let maps = snapshot.maps(snapshot.map_set_of(index));
        let face_material = PreviewMaterial { base: snapshot.face_colors.get(index).copied().flatten().unwrap_or(material.base), ..*material };
        for pair in 1..points.len().saturating_sub(1) {
            triangles += 1;
            if triangles > TRIANGLE_BUDGET {
                return Image { width, height, rgb, depth, covered };
            }
            let tri = [points[0], points[pair], points[pair + 1]];
            let tri_uvs = face_uvs.map(|uvs| [uvs[0], uvs[pair], uvs[pair + 1]]);
            let normal = (tri[1].0 - tri[0].0).cross(tri[2].0 - tri[0].0);
            if normal.length_squared() <= 1.0e-18 {
                continue;
            }
            let normal = normal.normalize();
            let [a, b, c] = [tri[0].1, tri[1].1, tri[2].1];
            let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            if area.abs() < 1.0e-6 {
                continue;
            }
            let low = [a.x.min(b.x).min(c.x), a.y.min(b.y).min(c.y)];
            let high = [a.x.max(b.x).max(c.x), a.y.max(b.y).max(c.y)];
            if high[0] < 0.0 || high[1] < 0.0 || low[0] > picture.width || low[1] > picture.height {
                continue;
            }
            let (x0, x1) = (cell(low[0].max(0.0), width), cell(high[0], width));
            let (y0, y1) = (cell(low[1].max(0.0), height), cell(high[1], height));
            for row in y0..=y1 {
                for column in x0..=x1 {
                    let at = Pixel::new(float(column) + 0.5, float(row) + 0.5);
                    let w0 = ((b.x - at.x) * (c.y - at.y) - (b.y - at.y) * (c.x - at.x)) / area;
                    let w1 = ((c.x - at.x) * (a.y - at.y) - (c.y - at.y) * (a.x - at.x)) / area;
                    if w0 < 0.0 || w1 < 0.0 || w0 + w1 > 1.0 {
                        continue;
                    }
                    let ray = picture.ray(at);
                    let toward = normal.dot(ray.direction);
                    if toward.abs() < 1.0e-9 {
                        continue;
                    }
                    let reach = normal.dot(tri[0].0 - ray.origin) / toward;
                    if reach <= 0.0 || reach >= depth[row * width + column] {
                        continue;
                    }
                    if depth[row * width + column].is_infinite() {
                        covered += 1;
                    }
                    depth[row * width + column] = reach;
                    let direction = ray.direction.normalize();
                    let back = toward > 0.0;
                    let facing = if back { normal * -1.0 } else { normal };
                    let uv = tri_uvs.map(|uvs| {
                        let hit = ray.origin + ray.direction * reach;
                        let weights = barycentric(hit, [tri[0].0, tri[1].0, tri[2].0]);
                        [0, 1].map(|axis| uvs[0][axis] * weights[0] + uvs[1][axis] * weights[1] + uvs[2][axis] * weights[2])
                    });
                    rgb[row * width + column] = shade_channel(
                        &maps,
                        uv,
                        facing,
                        direction * -1.0,
                        &rig,
                        picture.up,
                        &face_material,
                        material,
                        back,
                        channel,
                    );
                }
            }
        }
    }
    Image { width, height, rgb, depth, covered }
}

#[allow(clippy::too_many_arguments, reason = "internal pixel shading helper")]
fn shade_channel(
    maps: &genos_scene::SnapshotMaps,
    uv: Option<[f32; 2]>,
    facing: Vec3,
    view: Vec3,
    rig: &[Light; 3],
    up: Vec3,
    face_material: &PreviewMaterial,
    material: &PreviewMaterial,
    back: bool,
    channel: ViewChannel,
) -> [f32; 3] {
    let base = uv
        .and_then(|uv| maps.texture.as_deref().map(|tex| tex.sample(uv)))
        .unwrap_or(face_material.base);
    let ao = uv
        .and_then(|uv| maps.ao_map.as_deref().map(|tex| tex.sample_linear(uv)[0]))
        .unwrap_or(1.0);
    let roughness = uv
        .and_then(|uv| maps.roughness_map.as_deref().map(|tex| tex.sample_linear(uv)[0]))
        .unwrap_or(material.roughness);
    let metallic = uv
        .and_then(|uv| maps.metallic_map.as_deref().map(|tex| tex.sample_linear(uv)[0]))
        .unwrap_or(material.metallic);
    match channel {
        ViewChannel::Lit => {
            let surface = PreviewMaterial { base: mul(base, ao), metallic, roughness };
            shade(facing, view, rig, up, &surface, back)
        }
        ViewChannel::Albedo => encode_srgb_quantised(base),
        ViewChannel::Normal => {
            let display = uv
                .and_then(|uv| maps.normal_map.as_deref().map(|tex| tex.sample_linear(uv)))
                .unwrap_or([facing.x * 0.5 + 0.5, facing.y * 0.5 + 0.5, facing.z * 0.5 + 0.5]);
            quantise_display(display)
        }
        ViewChannel::Ao => quantise_display([ao; 3]),
        ViewChannel::Roughness => quantise_display([roughness; 3]),
    }
}

/// The weights of `point` on the triangle's corners, summing to one.
fn barycentric(point: Vec3, corners: [Vec3; 3]) -> [f32; 3] {
    let (edge_b, edge_c, to) = (corners[1] - corners[0], corners[2] - corners[0], point - corners[0]);
    let (bb, bc, cc) = (edge_b.dot(edge_b), edge_b.dot(edge_c), edge_c.dot(edge_c));
    let (tb, tc) = (to.dot(edge_b), to.dot(edge_c));
    let det = bb * cc - bc * bc;
    if det.abs() <= f32::EPSILON {
        return [1.0, 0.0, 0.0];
    }
    let v = (cc * tb - bc * tc) / det;
    let w = (bb * tc - bc * tb) / det;
    [1.0 - v - w, v, w]
}

/// The image as rectangles spanning `area`: each image pixel is mapped across
/// the panel so the fill lines up with strokes and bones drawn in panel pixels.
pub(super) fn paints(image: &Image, area: Rect) -> Vec<Paint> {
    let mut out = Vec::new();
    if image.width == 0 || image.height == 0 {
        return out;
    }
    let sx = area.w / float(image.width);
    let sy = area.h / float(image.height);
    for row in 0..image.height {
        let mut column = 0;
        while column < image.width {
            let colour = image.rgb[row * image.width + column];
            let mut end = column + 1;
            while end < image.width && same(image.rgb[row * image.width + end], colour) {
                end += 1;
            }
            if !same(colour, BACKGROUND) {
                let rect = Rect { x: area.x + float(column) * sx, y: area.y + float(row) * sy, w: float(end - column) * sx, h: sy };
                let w = rect.w.min(area.x + area.w - rect.x);
                let h = rect.h.min(area.y + area.h - rect.y);
                if w > 0.0 && h > 0.0 {
                    out.push(Paint { x: rect.x, y: rect.y, w, h, color: colour, alpha: 1.0 });
                }
            }
            column = end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: usize, height: usize) -> Picture {
        Picture::looking(Vec3::new(0.0, 0.0, 4.0), Vec3::new(0.0, 0.0, -1.0), float(width), float(height), genos_gizmo::DEFAULT_VIEW_TAN, 0.0)
    }

    /// A square of side `size` in the plane `z`, facing +z, centred on the axis.
    fn square(snapshot: &mut MeshSnapshot, size: f32, z: f32) {
        let first = u32::try_from(snapshot.positions.len()).unwrap_or(0);
        let h = size * 0.5;
        snapshot.positions.extend([[-h, -h, z], [h, -h, z], [h, h, z], [-h, h, z]]);
        snapshot.faces.push((first..first + 4).collect());
    }

    fn centre(image: &Image) -> [f32; 3] {
        image.rgb[image.height / 2 * image.width + image.width / 2]
    }

    fn luma(rgb: [f32; 3]) -> f32 {
        0.3 * rgb[0] + 0.6 * rgb[1] + 0.1 * rgb[2]
    }

    #[test]
    fn a_face_toward_the_eye_is_lit_and_the_background_is_left_alone() {
        let mut snapshot = MeshSnapshot::default();
        square(&mut snapshot, 1.0, 0.0);
        let image = render(&snapshot, &picture(40, 40), [40, 40], &PreviewMaterial::default());
        assert!(image.covered > 40, "{}", image.covered);
        assert!(luma(centre(&image)) > luma(BACKGROUND) * 3.0, "{:?}", centre(&image));
        assert!(same(image.rgb[0], BACKGROUND));
    }

    #[test]
    fn the_nearer_face_wins_whichever_is_listed_first() {
        let mut far_first = MeshSnapshot::default();
        square(&mut far_first, 1.0, -1.0);
        square(&mut far_first, 0.5, 0.0);
        let mut near_first = MeshSnapshot::default();
        square(&mut near_first, 0.5, 0.0);
        square(&mut near_first, 1.0, -1.0);
        let material = PreviewMaterial::default();
        let a = render(&far_first, &picture(40, 40), [40, 40], &material);
        let b = render(&near_first, &picture(40, 40), [40, 40], &material);
        assert!(a.rgb.iter().zip(&b.rgb).all(|(x, y)| same(*x, *y)));
        assert_eq!(a.covered, b.covered);
    }

    #[test]
    fn a_face_turned_away_is_drawn_dim() {
        let mut front = MeshSnapshot::default();
        square(&mut front, 1.0, 0.0);
        let mut back = MeshSnapshot::default();
        square(&mut back, 1.0, 0.0);
        back.faces[0].reverse();
        let material = PreviewMaterial::default();
        let seen = render(&front, &picture(40, 40), [40, 40], &material);
        let turned = render(&back, &picture(40, 40), [40, 40], &material);
        assert!(luma(centre(&turned)) < luma(centre(&seen)) * 0.8, "{:?} {:?}", centre(&turned), centre(&seen));
    }

    #[test]
    fn metal_keeps_less_diffuse_than_plastic() {
        let mut snapshot = MeshSnapshot::default();
        square(&mut snapshot, 1.0, 0.0);
        let rough = PreviewMaterial { base: [0.8, 0.2, 0.2], metallic: 0.0, roughness: 0.9 };
        let metal = PreviewMaterial { metallic: 1.0, ..rough };
        let plastic = render(&snapshot, &picture(40, 40), [40, 40], &rough);
        let steel = render(&snapshot, &picture(40, 40), [40, 40], &metal);
        assert!(!same(centre(&plastic), centre(&steel)));
        // A rough metal face away from the highlight is darker than rough plastic.
        assert!(luma(centre(&steel)) < luma(centre(&plastic)), "{:?} {:?}", centre(&steel), centre(&plastic));
    }

    #[test]
    fn a_coloured_face_and_a_textured_face_draw_their_own_colours() {
        let mut snapshot = MeshSnapshot::default();
        square(&mut snapshot, 1.0, 0.0);
        let material = PreviewMaterial::default();
        let plain = centre(&render(&snapshot, &picture(40, 40), [40, 40], &material));
        snapshot.face_colors = vec![Some([0.8, 0.05, 0.05])];
        let red = centre(&render(&snapshot, &picture(40, 40), [40, 40], &material));
        assert!(red[0] > red[1] * 2.0 && !same(red, plain), "a red part draws red: {red:?} (plain {plain:?})");
        // A 2 x 1 image: the left half green, the right half blue. The square's
        // UVs run left to right, so its left side is green and its right blue.
        snapshot.texture = Some(std::sync::Arc::new(genos_scene::SnapshotTexture { path: "t.png".into(), width: 2, height: 1, rgba: vec![0, 220, 0, 255, 0, 0, 220, 255] }));
        snapshot.face_uvs = vec![vec![[0.1, 0.5], [0.9, 0.5], [0.9, 0.5], [0.1, 0.5]]];
        let image = render(&snapshot, &picture(40, 40), [40, 40], &material);
        let row = image.height / 2 * image.width;
        let (left, right) = (image.rgb[row + image.width / 2 - 2], image.rgb[row + image.width / 2 + 2]);
        assert!(left[1] > left[2] && left[1] > left[0], "the left of the face is green: {left:?}");
        assert!(right[2] > right[1] && right[2] > right[0], "the right of the face is blue: {right:?}");
    }

    #[test]
    fn a_held_meshs_face_draws_with_its_own_maps_not_the_documents() {
        let one = |rgba: [u8; 4]| Some(std::sync::Arc::new(genos_scene::SnapshotTexture { path: String::new(), width: 1, height: 1, rgba: rgba.to_vec() }));
        let mut snapshot = MeshSnapshot::default();
        square(&mut snapshot, 1.0, 0.0);
        snapshot.texture = one([0, 220, 0, 255]);
        snapshot.face_uvs = vec![vec![[0.5, 0.5]; 4]];
        let material = PreviewMaterial::default();
        let own = centre(&render(&snapshot, &picture(40, 40), [40, 40], &material));
        assert!(own[1] > own[0] && own[1] > own[2], "the document's own map is green: {own:?}");
        snapshot.held_maps = vec![genos_scene::SnapshotMaps { texture: one([220, 0, 0, 255]), ..genos_scene::SnapshotMaps::default() }];
        snapshot.face_maps = vec![1];
        let held = centre(&render(&snapshot, &picture(40, 40), [40, 40], &material));
        assert!(held[0] > held[1] && held[0] > held[2], "the held mesh's own map is red: {held:?}");
    }

    #[test]
    fn runs_of_one_colour_become_one_rectangle_each() {
        let mut snapshot = MeshSnapshot::default();
        square(&mut snapshot, 1.0, 0.0);
        let image = render(&snapshot, &picture(40, 40), [40, 40], &PreviewMaterial::default());
        let area = Rect { x: 10.0, y: 20.0, w: 120.0, h: 120.0 };
        let paints = paints(&image, area);
        assert!(!paints.is_empty());
        assert!(paints.len() < image.covered, "{} runs for {} pixels", paints.len(), image.covered);
        assert!(paints.iter().all(|p| p.x >= area.x && p.x + p.w <= area.x + area.w + 0.01 && p.y >= area.y && p.y + p.h <= area.y + area.h + 0.01));
    }

    #[test]
    fn a_centre_pixel_is_drawn_at_the_centre_of_the_panel() {
        let area = Rect { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 };
        let width = cells(area.w);
        let height = cells(area.h);
        let mut rgb = vec![BACKGROUND; width * height];
        let column = width / 2;
        let row = height / 2;
        rgb[row * width + column] = [1.0, 0.0, 0.0];
        let image = Image { width, height, rgb, depth: vec![0.0; width * height], covered: 1 };
        let made = paints(&image, area);
        assert_eq!(made.len(), 1, "one centre pixel");
        let mid_x = made[0].x + made[0].w * 0.5;
        let mid_y = made[0].y + made[0].h * 0.5;
        assert!((mid_x - 640.0).abs() < made[0].w, "x {mid_x} w {}", made[0].w);
        assert!((mid_y - 360.0).abs() < made[0].h, "y {mid_y} h {}", made[0].h);
    }
}
