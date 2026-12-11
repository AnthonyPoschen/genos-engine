//! CPU mip chain and the per-frame views the streamer reads.
//!
//! The sampled atlas is the finest resident mip. The transfer queue stretches
//! that mip into a device-local image; the CPU chain is not what the shader
//! loads. A missing page is that coarser mip, never an empty texel.

use genos_load::{Derivatives, TextureView};
use genos_scene::Camera;

use crate::world::{in_view, transform_pose, Bounds, DrawKind, Object, Surface, World};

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
pub fn frame_views(
    world: &World,
    camera: &Camera,
    width: u32,
    height: u32,
    view_proj: &[f32; 16],
) -> FrameDemand {
    let color = atlas_live(&world.color_atlas);
    let normal = atlas_live(&world.normal_atlas);
    let mut out = FrameDemand {
        views: Vec::new(),
        parts: Vec::new(),
    };
    let frame = Frame {
        world,
        camera,
        width,
        height,
        view_proj,
    };
    if let Some(index) = texture_index(color, normal, true) {
        let view = atlas_view(&frame, index, true, &mut out.parts);
        out.views.push(view);
    }
    if let Some(index) = texture_index(color, normal, false) {
        let view = atlas_view(&frame, index, false, &mut out.parts);
        out.views.push(view);
    }
    let mut index = out.views.len();
    for streamed in &world.stream_textures {
        if !atlas_live(&streamed.atlas) {
            continue;
        }
        let view = streamed_view(world, camera, width, height, view_proj, index, streamed);
        out.parts.push(PartDemand {
            texture: index,
            object: streamed.object,
            visible: view.visible,
            derivatives: view.derivatives,
        });
        out.views.push(view);
        index += 1;
    }
    out
}

struct Frame<'a> {
    world: &'a World,
    camera: &'a Camera,
    width: u32,
    height: u32,
    view_proj: &'a [f32; 16],
}

fn streamed_view(
    world: &World,
    camera: &Camera,
    width: u32,
    height: u32,
    view_proj: &[f32; 16],
    index: usize,
    streamed: &crate::world::StreamedTexture,
) -> TextureView {
    let far = TextureView {
        index,
        distance: 1.0e6,
        visible: false,
        derivatives: None,
    };
    let Some(object) = world.objects.get(streamed.object) else {
        return far;
    };
    let (DrawKind::Mesh {
        vertices,
        texcoords,
        pose,
        ..
    }
    | DrawKind::SkinnedMesh {
        vertices,
        texcoords,
        pose,
        ..
    }) = &object.kind
    else {
        return far;
    };
    let eye = [camera.position.x, camera.position.y, camera.position.z];
    let distance = bounds_distance(object.bounds, eye);
    let visible = !object.hidden && in_view(view_proj, object.bounds);
    let derivatives = if visible {
        triangle_derivatives(vertices, texcoords, pose, width, height, view_proj)
    } else {
        None
    };
    TextureView {
        index,
        distance,
        visible,
        derivatives,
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
    frame: &Frame<'_>,
    index: usize,
    color: bool,
    parts: &mut Vec<PartDemand>,
) -> TextureView {
    let world = frame.world;
    let camera = frame.camera;
    let atlas = if color {
        &world.color_atlas
    } else {
        &world.normal_atlas
    };
    let ctx = ViewCtx {
        surfaces: &world.surfaces,
        eye: [camera.position.x, camera.position.y, camera.position.z],
        width: frame.width,
        height: frame.height,
        view_proj: frame.view_proj,
        color,
        atlas_w: atlas.width,
        atlas_h: atlas.height,
    };
    let mut view = TextureView {
        index,
        distance: 1.0e6,
        visible: false,
        derivatives: None,
    };
    for (object, item) in world.objects.iter().enumerate() {
        let Some(hit) = object_hit(item, &ctx) else {
            continue;
        };
        parts.push(PartDemand {
            texture: index,
            object,
            visible: hit.visible,
            derivatives: hit.derivatives,
        });
        merge_hit(&mut view, &hit);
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

struct Hit {
    distance: f32,
    visible: bool,
    derivatives: Option<Derivatives>,
}

struct ViewCtx<'a> {
    surfaces: &'a [Surface],
    eye: [f32; 3],
    width: u32,
    height: u32,
    view_proj: &'a [f32; 16],
    color: bool,
    atlas_w: u32,
    atlas_h: u32,
}

fn object_hit(object: &Object, ctx: &ViewCtx<'_>) -> Option<Hit> {
    let (DrawKind::Mesh {
        vertices,
        texcoords,
        pose,
        surface,
        ..
    }
    | DrawKind::SkinnedMesh {
        vertices,
        texcoords,
        pose,
        surface,
        ..
    }) = &object.kind
    else {
        return None;
    };
    let rect = surface
        .and_then(|slot| ctx.surfaces.get(slot))
        .map(|item| if ctx.color { item.color } else { item.normal })?;
    if rect[2] == 0 || rect[3] == 0 {
        return None;
    }
    let distance = bounds_distance(object.bounds, ctx.eye);
    let visible = !object.hidden && in_view(ctx.view_proj, object.bounds);
    let derivatives = if visible {
        triangle_derivatives(
            vertices,
            texcoords,
            pose,
            ctx.width,
            ctx.height,
            ctx.view_proj,
        )
        .map(|deriv| scale_to_atlas(deriv, rect[2], rect[3], ctx.atlas_w, ctx.atlas_h))
    } else {
        None
    };
    Some(Hit {
        distance,
        visible,
        derivatives,
    })
}

fn triangle_derivatives(
    vertices: &[[f32; 3]],
    texcoords: &[[f32; 2]],
    pose: &[f32; 16],
    width: u32,
    height: u32,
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
        let p0 = project(
            view_proj,
            transform_pose(pose, vertices[index]),
            width,
            height,
        );
        let p1 = project(
            view_proj,
            transform_pose(pose, vertices[index + 1]),
            width,
            height,
        );
        let p2 = project(
            view_proj,
            transform_pose(pose, vertices[index + 2]),
            width,
            height,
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

fn project(view_proj: &[f32; 16], world: [f32; 3], width: u32, height: u32) -> Option<[f32; 2]> {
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
        (ndc_x * 0.5 + 0.5) * u32_to_f32(width.max(1)),
        (ndc_y * 0.5 + 0.5) * u32_to_f32(height.max(1)),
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
        let deriv = triangle_derivatives(&vertices, &texcoords, &identity, 100, 100, &identity).unwrap_or(none);
        let coarse = triangle_derivatives(&vertices[..3], &texcoords[..3], &identity, 100, 100, &identity).unwrap_or(none);
        assert!(footprint(deriv) > 0.0, "both triangles project");
        assert!(footprint(deriv) * 50.0 < footprint(coarse), "the fine triangle sets the demand: {} against {}", footprint(deriv), footprint(coarse));
    }

    #[test]
    fn the_normal_atlas_follows_the_colour_atlas() {
        assert_eq!(texture_index(true, true, true), Some(0));
        assert_eq!(texture_index(true, true, false), Some(1));
        assert_eq!(texture_index(false, true, false), Some(0));
        assert_eq!(texture_index(false, false, true), None);
    }
}
