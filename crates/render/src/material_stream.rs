//! CPU mip chain and the per-frame views the streamer reads.
//!
//! The sampled atlas is the finest resident mip. The transfer queue stretches
//! that mip into a device-local image; the CPU chain is not what the shader
//! loads. A missing page is that coarser mip, never an empty texel.

use std::collections::HashMap;

use genos_load::{Derivatives, TextureView};
use genos_scene::Camera;

use crate::world::{in_view, transform_pose, Bounds, DrawKind, World};

/// One mip, finest first.
#[derive(Clone, Debug)]
pub struct MipLevel {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Box-filtered chain down to 1×1.
#[derive(Clone, Debug)]
pub struct Chain {
    pub width: u32,
    pub height: u32,
    pub levels: Vec<MipLevel>,
    /// `VkFormat` of `levels`. 37 is RGBA8. A block format's level bytes are the
    /// compressed payload, not `width * height * 4`.
    pub format: i32,
}

impl Chain {
    #[must_use]
    pub fn level_bytes(&self) -> Vec<u64> {
        self.levels
            .iter()
            .map(|level| u64::try_from(level.rgba.len()).unwrap_or(u64::MAX))
            .collect()
    }

    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.level_bytes().into_iter().sum()
    }
}

/// `rgba` is the full image. A short buffer is not a chain.
#[must_use]
pub fn mip_chain(width: u32, height: u32, rgba: &[u8]) -> Option<Chain> {
    let texels = usize::try_from(u64::from(width) * u64::from(height) * 4).ok()?;
    if width == 0 || height == 0 || rgba.len() < texels {
        return None;
    }
    let mut levels = Vec::new();
    let mut level = MipLevel {
        width,
        height,
        rgba: rgba[..texels].to_vec(),
    };
    loop {
        let last = level.width == 1 && level.height == 1;
        let next = if last { None } else { Some(downsample(&level)) };
        levels.push(level);
        match next {
            Some(down) => level = down,
            None => break,
        }
    }
    Some(Chain {
        width,
        height,
        levels,
        format: 37,
    })
}

/// Nearest stretch of `level` onto the full image. A missing level is white,
/// which is the factor stand-in, not black. The frame does not call this;
/// the transfer blit is the stretch the shader sees.
#[cfg(test)]
#[must_use]
pub fn expand_level(chain: &Chain, level: usize) -> Vec<u8> {
    let Some(mip) = chain.levels.get(level) else {
        return vec![255u8; texel_count(chain.width, chain.height)];
    };
    let dest = texel_count(chain.width, chain.height);
    let mut out = vec![255u8; dest];
    let full_w = chain.width.max(1);
    let full_h = chain.height.max(1);
    let mip_w = mip.width.max(1);
    let mip_h = mip.height.max(1);
    for y in 0..full_h {
        for x in 0..full_w {
            let sx = x * mip_w / full_w;
            let sy = y * mip_h / full_h;
            let from = texel_index(sy, mip_w, sx);
            let to = texel_index(y, full_w, x);
            if from + 4 <= mip.rgba.len() && to + 4 <= out.len() {
                out[to..to + 4].copy_from_slice(&mip.rgba[from..from + 4]);
            }
        }
    }
    out
}

/// Colour atlas is index 0 when it exists. The normal atlas follows it.
#[must_use]
pub fn texture_index(color: bool, normal: bool, want_color: bool) -> Option<usize> {
    if want_color {
        color.then_some(0)
    } else if normal {
        Some(usize::from(color))
    } else {
        None
    }
}

/// One draw's own mip demand on one streamed texture: the per-part probe.
#[derive(Clone, Copy, Debug)]
pub struct PartDemand {
    /// The streamer's texture index.
    pub texture: usize,
    /// The world object that draws through it.
    pub object: usize,
    pub visible: bool,
    pub derivatives: Option<Derivatives>,
}

/// The frame's views and each draw's own demand on them.
pub struct FrameDemand {
    /// One view per registered atlas. The finest visible draw wins.
    pub views: Vec<TextureView>,
    pub parts: Vec<PartDemand>,
}

/// One view per registered atlas, and the demand of every draw on it.
///
/// Every draw that reads an atlas shares its one resident mip, so the view
/// carries the finest footprint of all the visible draws, not that of the
/// nearest. The nearest draw used to win: on the soldier the five part maps
/// share one colour atlas, and from the front a near part with large texels
/// held the whole atlas at a coarse mip, which the stretch drew as blocks.
#[must_use]
pub(crate) fn frame_views(
    world: &World,
    camera: &Camera,
    width: u32,
    height: u32,
    view_proj: &[f32; 16],
    lens: Option<(&[f32; 16], f32)>,
) -> FrameDemand {
    let color = atlas_live(&world.color_atlas);
    let normal = atlas_live(&world.normal_atlas);
    let mut out = FrameDemand {
        views: Vec::new(),
        parts: Vec::new(),
    };
    let mut frame = Frame {
        world,
        eye: [camera.position.x, camera.position.y, camera.position.z],
        viewport: [u32_to_f32(width.max(1)), u32_to_f32(height.max(1))],
        view_proj,
        lens,
        camera,
        hits: HashMap::new(),
    };
    if let Some(index) = texture_index(color, normal, true) {
        let view = atlas_view(&mut frame, index, true, &mut out.parts);
        out.views.push(view);
    }
    if let Some(index) = texture_index(color, normal, false) {
        let view = atlas_view(&mut frame, index, false, &mut out.parts);
        out.views.push(view);
    }
    for streamed in &world.stream_textures {
        if !atlas_live(&streamed.atlas) {
            continue;
        }
        let index = out.views.len();
        let mut hit = frame.hit(streamed.object);
        frame.apply_lens(streamed.object, &mut hit);
        let view = hit.view(index);
        out.parts.push(PartDemand {
            texture: index,
            object: streamed.object,
            visible: view.visible,
            derivatives: view.derivatives,
        });
        out.views.push(view);
    }
    out
}

struct Frame<'a> {
    world: &'a World,
    eye: [f32; 3],
    viewport: [f32; 2],
    view_proj: &'a [f32; 16],
    lens: Option<(&'a [f32; 16], f32)>,
    camera: &'a Camera,
    hits: HashMap<usize, Hit>,
}

#[derive(Clone, Copy)]
struct Hit {
    distance: f32,
    visible: bool,
    derivatives: Option<Derivatives>,
}

impl Hit {
    const FAR: Self = Self {
        distance: 1.0e6,
        visible: false,
        derivatives: None,
    };

    fn view(self, index: usize) -> TextureView {
        TextureView {
            index,
            distance: self.distance,
            visible: self.visible,
            derivatives: self.derivatives,
        }
    }
}

impl Frame<'_> {
    // The centred lens multiplies both screen axes by the same amount.
    // UV steps therefore shrink by 1/M. Adjust the final UV set once, before
    // the finest visible part wins the shared atlas.
    fn apply_lens(&self, index: usize, hit: &mut Hit) {
        if let Some((matrix, mag)) = self.lens {
            if hit.visible && in_view(matrix, self.world.objects[index].bounds) {
                if let Some(d) = &mut hit.derivatives {
                    d.dudx /= mag;
                    d.dudy /= mag;
                    d.dvdx /= mag;
                    d.dvdy /= mag;
                }
            }
        }
    }

    fn terrain_hit(&self, bounds: Bounds, hidden: bool) -> Hit {
        // gbuffer.frag uses four grain bands. The widest one needs the
        // finest mip since each texel spans more world space.
        const WIDEST_PERIOD_M: f32 = 4.0 * 5.3 * 5.3 * 5.3;
        if hidden || !in_view(self.view_proj, bounds) {
            return Hit::FAR;
        }
        let nearest = std::array::from_fn(|i| {
            ((bounds.center[i] - self.eye[i]).abs() - bounds.half[i]).max(0.0)
        });
        let [x, y, z] = nearest;
        let distance = (x * x + y * y + z * z).sqrt().max(genos_scene::CAMERA_NEAR);
        let half = if self.camera.parallel_half > 0.0 {
            self.camera.parallel_half
        } else {
            distance * self.camera.view_tan
        };
        let step = 2.0 * half / (self.viewport[1] * WIDEST_PERIOD_M);
        Hit {
            distance,
            visible: true,
            derivatives: Some(Derivatives { dudx: step, dvdx: 0.0, dudy: 0.0, dvdy: step }),
        }
    }

    fn hit(&mut self, index: usize) -> Hit {
        let Some(object) = self.world.objects.get(index) else {
            return Hit::FAR;
        };
        // The regional mesh and its replacement share the same world-space
        // projection. Their grid UVs must not change texture demand at handoff.
        let terrain = match &object.kind {
            DrawKind::Terrain { .. } => true,
            DrawKind::Mesh { surface: Some(id), .. } => self
                .world
                .surfaces
                .get(*id)
                .is_some_and(|s| s.material_flags & crate::MAT_TERRAIN != 0),
            DrawKind::Fixed(_)
            | DrawKind::Mesh { surface: None, .. }
            | DrawKind::SkinnedMesh { .. }
            | DrawKind::Particles { .. }
            | DrawKind::Shader { .. } => false,
        };
        if terrain {
            return self.terrain_hit(object.bounds, object.hidden);
        }
        let (vertices, texcoords, pose) = match &object.kind {
            DrawKind::Mesh { vertices, texcoords, pose, .. } =>
                (&vertices[..], &texcoords[..], pose),
            DrawKind::SkinnedMesh { vertices, texcoords, pose, .. } =>
                (&vertices[..], &texcoords[..], pose),
            _ => return Hit::FAR,
        };
        *self.hits.entry(index).or_insert_with(|| {
            let visible = !object.hidden && in_view(self.view_proj, object.bounds);
            let derivatives = if visible {
                triangle_derivatives(vertices, texcoords, pose, self.viewport, self.view_proj)
            } else {
                None
            };
            Hit {
                distance: bounds_distance(object.bounds, self.eye),
                visible,
                derivatives,
            }
        })
    }
}

fn atlas_live(atlas: &crate::world::MaterialAtlas) -> bool {
    if atlas.width == 0 || atlas.height == 0 {
        return false;
    }
    if atlas.block_format != 0 && !atlas.block_mips.is_empty() {
        return true;
    }
    let texels = u64::from(atlas.width) * u64::from(atlas.height) * 4;
    u64::try_from(atlas.rgba.len()).unwrap_or(0) >= texels
}

fn atlas_view(
    frame: &mut Frame<'_>,
    index: usize,
    color: bool,
    parts: &mut Vec<PartDemand>,
) -> TextureView {
    let world = frame.world;
    let atlas = if color {
        &world.color_atlas
    } else {
        &world.normal_atlas
    };
    let mut view = Hit::FAR.view(index);
    for (object, item) in world.objects.iter().enumerate() {
        let surface = match &item.kind {
            DrawKind::Mesh { surface, .. } | DrawKind::SkinnedMesh { surface, .. } => *surface,
            DrawKind::Terrain { surface, .. } => Some(*surface),
            DrawKind::Fixed(_) | DrawKind::Particles { .. } | DrawKind::Shader { .. } => continue,
        };
        let Some(surface) = surface.and_then(|slot| world.surfaces.get(slot)) else {
            continue;
        };
        let rect = if color { surface.color } else { surface.normal };
        let occlusion = if color { None } else { world.mesh_occlusion(&item.kind) };
        let maps = [Some((rect, &[][..])), occlusion.map(|map| (map.rect.map(u32::from), map.texcoords.as_slice()))];
        for (rect, coords) in maps.into_iter().flatten() {
            if rect[2] == 0 || rect[3] == 0 {
                continue;
            }
            let mut hit = frame.hit(object);
            if hit.visible && !coords.is_empty() {
                if let DrawKind::Mesh { vertices, pose, .. } = &item.kind {
                    hit.derivatives = triangle_derivatives(vertices, coords, pose, frame.viewport, frame.view_proj);
                }
            }
            frame.apply_lens(object, &mut hit);
            hit.derivatives = hit.derivatives
                .map(|deriv| scale_to_atlas(deriv, rect[2], rect[3], atlas.width, atlas.height));
            parts.push(PartDemand {
                texture: index,
                object,
                visible: hit.visible,
                derivatives: hit.derivatives,
            });
            merge_hit(&mut view, &hit);
        }
    }
    view
}

/// Fold one draw into an atlas view. A visible draw beats a hidden one. The
/// view keeps the nearest distance and the finest footprint of its draws.
fn merge_hit(view: &mut TextureView, hit: &Hit) {
    if hit.visible != view.visible {
        if hit.visible {
            view.visible = true;
            view.distance = hit.distance;
            view.derivatives = hit.derivatives;
        }
        return;
    }
    if !crate::gate::guard(crate::gate::ATLAS_FINEST_DRAW) {
        if hit.distance < view.distance {
            view.distance = hit.distance;
            view.derivatives = hit.derivatives;
        }
        return;
    }
    view.distance = view.distance.min(hit.distance);
    let Some(deriv) = hit.derivatives else {
        return;
    };
    let finer = view
        .derivatives
        .is_none_or(|so_far| footprint(deriv) < footprint(so_far));
    if footprint(deriv) > 0.0 && finer {
        view.derivatives = Some(deriv);
    }
}

fn triangle_derivatives(
    vertices: &[[f32; 3]],
    texcoords: &[[f32; 2]],
    pose: &[f32; 16],
    viewport: [f32; 2],
    view_proj: &[f32; 16],
) -> Option<Derivatives> {
    if texcoords.len() != vertices.len() || vertices.len() < 3 {
        return None;
    }
    // The finest footprint among up to DEMAND_SAMPLES triangles spread over
    // the draw. The first triangle alone set the demand: on a character whose
    // first triangle was low-density hidden skin, the face and the uniform
    // stayed at a coarse mip, stretched into square blocks.
    let triangles = vertices.len() / 3;
    let stride = triangles.div_ceil(DEMAND_SAMPLES).max(1);
    let mut best: Option<(f32, Derivatives)> = None;
    let mut index = 0;
    while index + 2 < vertices.len() {
        let p0 = project(view_proj, transform_pose(pose, vertices[index]), viewport);
        let p1 = project(
            view_proj,
            transform_pose(pose, vertices[index + 1]),
            viewport,
        );
        let p2 = project(
            view_proj,
            transform_pose(pose, vertices[index + 2]),
            viewport,
        );
        if let (Some(s0), Some(s1), Some(s2)) = (p0, p1, p2) {
            if let Some(deriv) = screen_derivatives(
                s0,
                s1,
                s2,
                texcoords[index],
                texcoords[index + 1],
                texcoords[index + 2],
            ) {
                let rho = footprint(deriv);
                if rho > 0.0 && best.as_ref().is_none_or(|(b, _)| rho < *b) {
                    best = Some((rho, deriv));
                }
            }
        }
        index += 3 * stride;
    }
    best.map(|(_, deriv)| deriv)
}

/// How many triangles of one draw the mip demand reads.
const DEMAND_SAMPLES: usize = 4096;

/// The longer of the two screen-axis UV steps: the texel footprint of one
/// pixel, in UV units.
fn footprint(d: Derivatives) -> f32 {
    let x = d.dudx.hypot(d.dvdx);
    let y = d.dudy.hypot(d.dvdy);
    if x.is_finite() && y.is_finite() { x.max(y) } else { 0.0 }
}

fn screen_derivatives(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    uv0: [f32; 2],
    uv1: [f32; 2],
    uv2: [f32; 2],
) -> Option<Derivatives> {
    let edge_x = p1[0] - p0[0];
    let edge_y = p1[1] - p0[1];
    let other_x = p2[0] - p0[0];
    let other_y = p2[1] - p0[1];
    let det = edge_x * other_y - other_x * edge_y;
    if !det.is_finite() || det.abs() < 1.0e-4 {
        return None;
    }
    let du1 = uv1[0] - uv0[0];
    let dv1 = uv1[1] - uv0[1];
    let du2 = uv2[0] - uv0[0];
    let dv2 = uv2[1] - uv0[1];
    Some(Derivatives {
        dudx: (du1 * other_y - du2 * edge_y) / det,
        dvdx: (dv1 * other_y - dv2 * edge_y) / det,
        dudy: (edge_x * du2 - other_x * du1) / det,
        dvdy: (edge_x * dv2 - other_x * dv1) / det,
    })
}

fn scale_to_atlas(
    deriv: Derivatives,
    rect_w: u32,
    rect_h: u32,
    atlas_w: u32,
    atlas_h: u32,
) -> Derivatives {
    let across = u32_to_f32(rect_w) / u32_to_f32(atlas_w.max(1));
    let down = u32_to_f32(rect_h) / u32_to_f32(atlas_h.max(1));
    Derivatives {
        dudx: deriv.dudx * across,
        dvdx: deriv.dvdx * down,
        dudy: deriv.dudy * across,
        dvdy: deriv.dvdy * down,
    }
}

fn project(view_proj: &[f32; 16], world: [f32; 3], viewport: [f32; 2]) -> Option<[f32; 2]> {
    let x = world[0];
    let y = world[1];
    let z = world[2];
    let clip_w = view_proj[3] * x + view_proj[7] * y + view_proj[11] * z + view_proj[15];
    if !clip_w.is_finite() || clip_w <= 1.0e-4 {
        return None;
    }
    let clip_x = view_proj[0] * x + view_proj[4] * y + view_proj[8] * z + view_proj[12];
    let clip_y = view_proj[1] * x + view_proj[5] * y + view_proj[9] * z + view_proj[13];
    let ndc_x = clip_x / clip_w;
    let ndc_y = clip_y / clip_w;
    Some([
        (ndc_x * 0.5 + 0.5) * viewport[0],
        (ndc_y * 0.5 + 0.5) * viewport[1],
    ])
}

fn bounds_distance(bounds: Bounds, eye: [f32; 3]) -> f32 {
    let dx = bounds.center[0] - eye[0];
    let dy = bounds.center[1] - eye[1];
    let dz = bounds.center[2] - eye[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn downsample(level: &MipLevel) -> MipLevel {
    let width = (level.width / 2).max(1);
    let height = (level.height / 2).max(1);
    let mut rgba = vec![0u8; texel_count(width, height)];
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0u32; 4];
            for oy in 0..2 {
                for ox in 0..2 {
                    let sx = (x * 2 + ox).min(level.width.saturating_sub(1));
                    let sy = (y * 2 + oy).min(level.height.saturating_sub(1));
                    let from = texel_index(sy, level.width, sx);
                    sum[0] = sum[0].saturating_add(u32::from(level.rgba[from]));
                    sum[1] = sum[1].saturating_add(u32::from(level.rgba[from + 1]));
                    sum[2] = sum[2].saturating_add(u32::from(level.rgba[from + 2]));
                    sum[3] = sum[3].saturating_add(u32::from(level.rgba[from + 3]));
                }
            }
            let to = texel_index(y, width, x);
            rgba[to] = u8::try_from(sum[0] / 4).unwrap_or(255);
            rgba[to + 1] = u8::try_from(sum[1] / 4).unwrap_or(255);
            rgba[to + 2] = u8::try_from(sum[2] / 4).unwrap_or(255);
            rgba[to + 3] = u8::try_from(sum[3] / 4).unwrap_or(255);
        }
    }
    MipLevel {
        width,
        height,
        rgba,
    }
}

fn texel_count(width: u32, height: u32) -> usize {
    usize::try_from(u64::from(width) * u64::from(height) * 4).unwrap_or(0)
}

fn texel_index(y: u32, width: u32, x: u32) -> usize {
    usize::try_from((u64::from(y) * u64::from(width) + u64::from(x)) * 4).unwrap_or(0)
}

fn u32_to_f32(value: u32) -> f32 {
    let mut out = 0.0f32;
    let mut bit = 1.0f32;
    let mut left = value;
    while left > 0 {
        if left & 1 == 1 {
            out += bit;
        }
        left >>= 1;
        bit *= 2.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use genos_load::Derivatives;

    use super::*;

    #[test]
    fn a_flat_image_stays_flat_down_the_chain_and_stretches_back() {
        let chain = mip_chain(
            2,
            2,
            &[
                10, 20, 30, 255, 10, 20, 30, 255, 10, 20, 30, 255, 10, 20, 30, 255,
            ],
        )
        .unwrap_or(Chain {
            width: 0,
            height: 0,
            levels: Vec::new(),
            format: 37,
        });
        assert_eq!(chain.levels.len(), 2);
        assert_eq!(chain.levels[1].rgba, vec![10, 20, 30, 255]);
        let full = expand_level(&chain, 1);
        assert_eq!(full.len(), 16);
        assert_eq!(&full[0..4], &[10, 20, 30, 255]);
        assert_eq!(expand_level(&chain, 0), chain.levels[0].rgba);
    }

    #[test]
    fn a_screen_edge_is_the_uv_slope() {
        let deriv = screen_derivatives(
            [0.0, 0.0],
            [10.0, 0.0],
            [0.0, 10.0],
            [0.0, 0.0],
            [1.0, 0.0],
            [0.0, 1.0],
        )
        .unwrap_or(Derivatives {
            dudx: -1.0,
            dvdx: -1.0,
            dudy: -1.0,
            dvdy: -1.0,
        });
        assert_eq!(deriv.dudx.to_bits(), 0.1f32.to_bits());
        assert_eq!(deriv.dvdy.to_bits(), 0.1f32.to_bits());
        assert_eq!(deriv.dvdx.to_bits(), 0.0f32.to_bits());
        assert_eq!(deriv.dudy.to_bits(), 0.0f32.to_bits());
    }

    #[test]
    fn the_demand_is_the_finest_triangle_not_the_first() {
        // Two triangles of the same screen size: the first covers a whole
        // UV unit (coarse), the second a hundredth of one (fine).
        let vertices = [[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 0.5, 0.0], [0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 0.5, 0.0]];
        let texcoords = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [0.0, 0.0], [0.01, 0.0], [0.0, 0.01]];
        let identity = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let none = Derivatives { dudx: 0.0, dvdx: 0.0, dudy: 0.0, dvdy: 0.0 };
        let deriv = triangle_derivatives(&vertices, &texcoords, &identity, [100.0; 2], &identity)
            .unwrap_or(none);
        let coarse = triangle_derivatives(
            &vertices[..3],
            &texcoords[..3],
            &identity,
            [100.0; 2],
            &identity,
        )
        .unwrap_or(none);
        assert!(footprint(deriv) > 0.0, "both triangles project");
        assert!(footprint(deriv) * 50.0 < footprint(coarse), "the fine triangle sets the demand: {} against {}", footprint(deriv), footprint(coarse));
    }

    #[test]
    fn an_aerial_handoff_keeps_the_widest_grain_band_sampled() {
        use crate::world::{identity_pose, MaterialAtlas, Object, Surface};
        use genos_scene::{Floor, Scene, Vec3};

        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.0,
            half_z: 1.0,
            color: [0.0; 3],
        }));
        world.color_atlas = MaterialAtlas::from_rgba(512, 512, vec![255; 512 * 512 * 4]);
        world.surfaces.push(Surface {
            color: [0, 0, 512, 512],
            material_flags: crate::MAT_TERRAIN,
            ..Surface::default()
        });
        let regional = DrawKind::Mesh {
            vertices: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            texcoords: Vec::new(),
            normals: Vec::new(),
            color: [1.0; 3],
            colors: Vec::new(),
            pose: identity_pose(),
            emission: [0.0; 3],
            surface: Some(0),
        };
        let inset = DrawKind::Terrain {
            patch: crate::TerrainPatch::new(Vec::new()),
            surface: 0,
            blend: 1.0,
        };
        for kind in [regional, inset] {
            world.objects.push(Object {
                hidden: false,
                affects_light: false,
                bounds: Bounds { center: [0.5; 3], half: [0.5; 3] },
                kind,
            });
        }
        // A 2 m pixel spans about 1.7 texels on the widest grain band.
        let mut camera = Camera::new(0.0, 0.0, 0.0);
        camera.parallel_half = 600.0;
        let demand = frame_views(&world, &camera, 960, 600, &identity_pose(), None);
        assert_eq!(demand.parts.len(), 2);
        assert_eq!(demand.parts[0].derivatives, demand.parts[1].derivatives);
        assert!(demand.parts[0].derivatives.is_some_and(|d| (1.0..2.0).contains(&(d.dudx * 512.0))));
    }

    #[test]
    fn each_texture_scales_the_draws_uv_steps_independently() {
        use crate::world::{identity_pose, MaterialAtlas, Object, StreamedTexture, Surface};
        use genos_scene::{Floor, Scene, Vec3};

        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.0,
            half_z: 1.0,
            color: [0.0; 3],
        }));
        let atlas = MaterialAtlas::from_rgba(8, 8, vec![255; 8 * 8 * 4]);
        world.color_atlas = atlas.clone();
        world.normal_atlas = atlas.clone();
        world.surfaces.push(Surface {
            color: [0, 0, 4, 2],
            normal: [0, 0, 2, 8],
            ..Surface::default()
        });
        let object = world.objects.len();
        world.objects.push(Object {
            hidden: false,
            affects_light: false,
            bounds: Bounds {
                center: [0.5; 3],
                half: [0.5; 3],
            },
            kind: DrawKind::Mesh {
                vertices: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                texcoords: vec![[0.0; 2], [1.0, 0.0], [0.0, 1.0]],
                normals: Vec::new(),
                color: [1.0; 3],
                colors: Vec::new(),
                pose: identity_pose(),
                emission: [0.0; 3],
                surface: Some(0),
            },
        });
        world
            .stream_textures
            .push(StreamedTexture { atlas, object });
        let camera = Camera::new(0.0, 0.0, 0.0);
        let demand = frame_views(&world, &camera, 8, 4, &identity_pose(), None);
        let steps = |dudx, dvdy| {
            Some(Derivatives {
                dudx,
                dvdy,
                dudy: 0.0,
                dvdx: 0.0,
            })
        };
        let expected = [steps(0.125, 0.125), steps(0.0625, 0.5), steps(0.25, 0.5)];
        assert_eq!(demand.views.len(), expected.len());
        assert_eq!(demand.parts.len(), expected.len());
        for (index, uv) in expected.into_iter().enumerate() {
            assert_eq!(demand.views[index].derivatives, uv);
            assert_eq!(demand.parts[index].derivatives, uv);
        }
        let lens = crate::scope::magnify(identity_pose(), 4.);
        let scoped = super::frame_views(&world, &camera, 8, 4, &identity_pose(), Some((&lens, 4.)));
        for (main, zoom) in demand.parts.iter().zip(&scoped.parts) {
            assert_eq!(main.derivatives.map(|d| d.dudx / 4.), zoom.derivatives.map(|d| d.dudx));
            assert_eq!(main.derivatives.map(|d| d.dvdy / 4.), zoom.derivatives.map(|d| d.dvdy));
        }
        world.objects[object].bounds = Bounds { center: [0.7; 3], half: [0.1; 3] };
        let side = super::frame_views(&world, &camera, 8, 4, &identity_pose(), Some((&lens, 4.)));
        assert_eq!(side.views[0].derivatives, demand.views[0].derivatives);
        world.objects[object].hidden = true;
        let hidden = frame_views(&world, &camera, 8, 4, &identity_pose(), None);
        assert_eq!(hidden.parts.len(), 3);
        assert!(hidden
            .parts
            .iter()
            .all(|part| !part.visible && part.derivatives.is_none()));
    }

    #[test]
    fn the_normal_atlas_follows_the_colour_atlas() {
        assert_eq!(texture_index(true, true, true), Some(0));
        assert_eq!(texture_index(true, true, false), Some(1));
        assert_eq!(texture_index(false, true, false), Some(0));
        assert_eq!(texture_index(false, false, true), None);
    }
}
