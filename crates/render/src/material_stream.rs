//! CPU mip chain and the per-frame views the streamer reads.
//!
//! The sampled atlas is the finest resident mip. The transfer queue stretches
//! that mip into a device-local image; the CPU chain is not what the shader
//! loads. A missing page is that coarser mip, never an empty texel.

mod density;
mod projected;
pub(crate) use projected::DemandCache;

use std::collections::HashMap;

use genos_load::{Derivatives, TextureView};
use genos_scene::Camera;

use crate::world::{in_view, transform_pose, Bounds, DrawKind, World};

/// One mip, finest first.
#[derive(Clone, Debug)]
pub struct MipLevel {
    pub width: u32,
    pub height: u32,
    pub rgba: crate::AtlasPixels,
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

/// `rgba` is the full image. A short buffer is not a chain.
#[must_use]
#[cfg(test)]
pub fn mip_chain(width: u32, height: u32, rgba: &[u8]) -> Option<Chain> {
    let texels = usize::try_from(u64::from(width) * u64::from(height) * 4).ok()?;
    if width == 0 || height == 0 || rgba.len() < texels {
        return None;
    }
    Some(rgba_chain(width, height, rgba[..texels].to_vec().into()))
}

pub(crate) fn rgba_chain(width: u32, height: u32, rgba: crate::AtlasPixels) -> Chain {
    let mut levels = Vec::new();
    let mut level = MipLevel { width, height, rgba };
    loop {
        let last = level.width == 1 && level.height == 1;
        let next = if last { None } else { Some(downsample(level.width, level.height, &level.rgba)) };
        levels.push(level);
        match next {
            Some(down) => level = down,
            None => break,
        }
    }
    Chain {
        width,
        height,
        levels,
        format: 37,
    }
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
    calculate(world, camera, [width, height], view_proj, lens, None, None)
}

fn calculate(
    world: &World,
    camera: &Camera,
    [width, height]: [u32; 2],
    view_proj: &[f32; 16],
    lens: Option<(&[f32; 16], f32)>,
    projected: Option<(&mut DemandCache, &crate::pack::Pack)>,
    resident: Option<&genos_load::Streamer>,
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
    let mut fallback = None;
    if let Some((cache, pack)) = projected {
        cache.begin(world);
        // A current projection or terrain sample can prove the last winner
        // still needs mip zero before we visit every visible texture group.
        // Only the object index survives. Visibility, UVs and lens change.
        if let Some(streamer) = resident {
            cache.recheck(&mut frame, pack);
            if let Some(full) = frame.full_detail(None, streamer, color, normal, &mut cache.finest) {
                return full;
            }
            frame.hits.clear();
        }
        cache.prepare(&mut frame, pack);
        if let Some(streamer) = resident {
            if let Some(full) = frame.full_detail(Some(pack), streamer, color, normal, &mut cache.finest) {
                return full;
            }
        }
        fallback = Some(cache);
    }
    // A visible contribution always beats a hidden one. Walk the frustum
    // once for both atlases, retaining draw order and all off-budget objects.
    // Readbacks and validation still describe every part, including hidden ones.
    let candidates = resident.filter(|streamer| (color || normal) && world.objects.len() > projected::LARGE_VIEW && streamer.texture_count() > 0).map(|_| {
        let planes = crate::world::frustum_planes(view_proj);
        world.objects.iter().enumerate().filter_map(|(index, item)| {
            (!item.hidden && planes.iter().all(|p| !crate::world::fully_outside(*p, item.bounds)))
                .then_some(index)
        }).collect::<Vec<_>>()
    });
    if color || normal {
        if let Some(indices) = &candidates {
            frame.sample_crowd(color, normal, fallback, indices.iter().copied());
        } else {
            frame.sample_crowd(color, normal, fallback, 0..world.objects.len());
        }
    }
    for want_color in [true, false] {
        let Some(index) = texture_index(color, normal, want_color) else { continue };
        if let Some(indices) = &candidates {
            let start = out.parts.len();
            let visible = atlas_view(&mut frame, index, want_color, &mut out.parts, indices.iter().copied());
            if visible.visible {
                out.views.push(visible);
                continue;
            }
            // Without a visible tile the nearest hidden tile sets the priority.
            out.parts.truncate(start);
        }
        out.views.push(atlas_view(&mut frame, index, want_color, &mut out.parts, 0..world.objects.len()));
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

impl FrameDemand {
    /// Hidden prototypes have no meaningful world-space pose. Use the already
    /// projected copies, once per selected material, including on readback.
    pub(crate) fn with_levels(mut self, world: &World, levels: &[crate::pack::scenery::LevelView]) -> Self {
        if levels.is_empty() { return self; }
        let color = atlas_live(&world.color_atlas);
        let normal = atlas_live(&world.normal_atlas);
        for level in levels {
            let item = &world.objects[level.object];
            let Some(surface) = atlas_surface(world, &item.kind) else { continue };
            let charts = [
                (true, surface.color, &world.color_atlas),
                (false, surface.normal, &world.normal_atlas),
                (false, world.mesh_occlusion(&item.kind).map_or([0; 4], |m| m.rect.map(u32::from)), &world.normal_atlas),
            ];
            for (base, rect, atlas) in charts {
                let Some(i) = texture_index(color, normal, base) else { continue };
                let side = rect[2].min(rect[3]);
                if side == 0 { continue; }
                // Allow two face charts across the short side. Keep at least
                // eight texels across the tile to avoid sampling its neighbours.
                let rho = u32_to_f32(side) / (level.pixels * 2.).max(8.);
                let derivatives = Some(Derivatives {
                    dudx: rho / u32_to_f32(atlas.width), dvdy: rho / u32_to_f32(atlas.height),
                    dudy: 0., dvdx: 0.,
                });
                let view = &mut self.views[i];
                if !view.visible || view.derivatives.is_none_or(|d| genos_load::texel_rho(atlas.width, atlas.height, d) > rho) {
                    view.derivatives = derivatives;
                }
                view.distance = if view.visible { view.distance.min(level.depth) } else { level.depth };
                view.visible = true;
                self.parts.push(PartDemand { texture: i, object: level.object, visible: true, derivatives });
            }
        }
        self
    }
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
    projected: bool,
    distance: f32,
    visible: bool,
    derivatives: Option<Derivatives>,
}

impl Hit {
    const FAR: Self = Self {
        projected: false,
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

struct Projection<'a> {
    sample_end: usize,
    index: usize,
    vertices: &'a [[f32; 3]],
    uv: &'a [[f32; 2]],
    pose: &'a [f32; 16],
    hit: Hit,
}

impl Frame<'_> {
    // A visible group can prove that a shared atlas must stay at mip zero.
    // Only take this shortcut when every texture is already fully resident,
    // so no upload priority depends on the exact distance or footprint.
    fn full_detail(
        &mut self,
        pack: Option<&crate::pack::Pack>,
        streamer: &genos_load::Streamer,
        color: bool,
        normal: bool,
        finest: &mut [Option<usize>; 2],
    ) -> Option<FrameDemand> {
        let count = usize::from(color) + usize::from(normal);
        if count == 0 || !self.world.stream_textures.is_empty()
            || streamer.texture_count() != count
            || (0..count).any(|i| streamer.finest_resident(i) != Some(0))
            || !crate::gate::guard(crate::gate::ATLAS_FINEST_DRAW)
        {
            return None;
        }
        let mut views = Vec::with_capacity(count);
        let mut parts = Vec::new();
        let world = self.world;
        let matrix = self.view_proj;
        let eye = self.eye;
        for want_color in [true, false] {
            let Some(i) = texture_index(color, normal, want_color) else { continue };
            // Recheck last frame's winner with today's matrix and bounds.
            // No cached visibility decision survives a turn or a scene edit.
            let mut prove = |index| {
                let view = atlas_view(self, i, want_color, &mut parts, std::iter::once(index));
                // merge_hit compares normalized UV lengths. Bound either texel
                // axis of any finer winner, even on a non-square atlas.
                let step = footprint(view.derivatives?) * 1.001;
                let bound = Derivatives { dudx: step, dvdy: step, dvdx: 0., dudy: 0. };
                (view.visible && step > 0. && streamer.wanted_for(i, bound) == Some(0))
                    .then_some((index, view))
            };
            let mut found = finest[i].and_then(&mut prove);
            // Try the visible draws first. The reference set can include
            // additional visible objects beyond the draw cap.
            for packed in [true, false] {
                if found.is_some() { break; }
                let pack = pack?;
                let mut near = Vec::new();
                let consider = |index: usize| {
                    let Some(item) = world.objects.get(index) else { return };
                    if item.hidden || !in_view(matrix, item.bounds) { return; }
                    let Some(surface) = atlas_surface(world, &item.kind) else { return };
                    let rect = if want_color { surface.color } else { surface.normal };
                    if rect[2] == 0 || rect[3] == 0 { return; }
                    near.push((bounds_distance(item.bounds, eye), index));
                };
                if packed {
                    pack.draw_object.iter().copied().for_each(consider);
                } else {
                    (0..world.objects.len()).for_each(consider);
                }
                // Spend at most a small batch of direct triangle projections
                // before leaving the full scan to the parallel sampler.
                const CANDIDATES: usize = 32;
                let closest = |a: &(f32, usize), b: &(f32, usize)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
                if near.len() > CANDIDATES {
                    near.select_nth_unstable_by(CANDIDATES, closest);
                    near.truncate(CANDIDATES);
                }
                near.sort_unstable_by(closest);
                found = near.into_iter().find_map(|(_, index)| prove(index));
            }
            let (index, view) = found?;
            finest[i] = Some(index);
            views.push(view);
        }
        Some(FrameDemand { views, parts })
    }

    // A crowd can share bind-pose geometry but each projected footprint
    // still depends on its own transform. Split only the independent samples.
    // atlas_view folds the results in draw order just as on the serial path.
    fn sample_crowd(&mut self, color: bool, normal: bool, mut fallback: Option<&mut DemandCache>, candidates: impl Iterator<Item = usize>) {
        let mut jobs = Vec::new();
        let mut samples = 0;
        for index in candidates {
            let object = &self.world.objects[index];
            let (vertices, texcoords, pose, slot) = match &object.kind {
                DrawKind::SkinnedMesh { vertices, texcoords, pose, surface: Some(slot), .. } =>
                    (&vertices[..], &texcoords[..], pose, *slot),
                DrawKind::Mesh { vertices, texcoords, pose, surface: Some(slot), .. } =>
                    (&vertices[..], &texcoords[..], pose, *slot),
                DrawKind::Mesh { surface: None, .. } | DrawKind::SkinnedMesh { surface: None, .. }
                | DrawKind::Fixed(_) | DrawKind::Terrain { .. } | DrawKind::Particles { .. }
                | DrawKind::Shader { .. } => continue,
            };
            if object.hidden || vertices.len() != texcoords.len() || vertices.len() < 3
                || self.hits.contains_key(&index) {
                continue;
            }
            let Some(surface) = self.world.surfaces.get(slot) else {
                continue;
            };
            // Terrain uses world-space grain, including when drawn as a regional mesh.
            if surface.material_flags & crate::MAT_TERRAIN != 0 {
                continue;
            }
            let used = |rect: [u32; 4]| rect[2] > 0 && rect[3] > 0;
            if !(color && used(surface.color) || normal && used(surface.normal))
                || !in_view(self.view_proj, object.bounds)
            {
                continue;
            }
            if vertices.len() > 6 && fallback.as_deref_mut().is_some_and(|cache| cache.unpacked(self, index)) {
                continue;
            }
            samples += (vertices.len() / 3).min(DEMAND_SAMPLES);
            jobs.push(Projection {
                sample_end: samples,
                index,
                vertices,
                uv: texcoords,
                pose,
                hit: Hit {
                    projected: false,
                    distance: bounds_distance(object.bounds, self.eye),
                    visible: true,
                    derivatives: None,
                },
            });
        }
        if crate::scene_delta_trace() {
            eprintln!("mip_work projected={} exact={} triangles={samples}", self.hits.len(), jobs.len());
        }
        // Keep small views on the lazy path. One worker needs enough
        // projections to cover the cost of starting a thread.
        let chunks = samples / (4 * DEMAND_SAMPLES);
        if chunks < 2 {
            return;
        }
        let workers = std::thread::available_parallelism()
            .map_or(1, std::num::NonZero::get)
            .min(8)
            .min(chunks);
        if workers < 2 {
            return;
        }
        let size = samples.div_ceil(workers);
        let sample = |job: &mut Projection<'_>| {
            job.hit.derivatives = triangle_derivatives(
                job.vertices,
                job.uv,
                job.pose,
                self.viewport,
                self.view_proj,
            );
        };
        std::thread::scope(|scope| {
            // Partition by projected triangle work. Tiny props often precede
            // the whole crowd, so equal object counts can leave one busy worker.
            let mut rest = jobs.as_mut_slice();
            for worker in 1..workers {
                let boundary = rest.partition_point(|job| job.sample_end <= worker * size);
                let (group, tail) = rest.split_at_mut(boundary);
                rest = tail;
                if !group.is_empty() {
                    scope.spawn(|| group.iter_mut().for_each(sample));
                }
            }
            rest.iter_mut().for_each(sample);
        });
        self.hits
            .extend(jobs.into_iter().map(|job| (job.index, job.hit)));
    }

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
            projected: false,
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
            DrawKind::Fixed(_) | DrawKind::Terrain { .. } | DrawKind::Particles { .. } | DrawKind::Shader { .. } => return Hit::FAR,
        };
        *self.hits.entry(index).or_insert_with(|| {
            let visible = !object.hidden && in_view(self.view_proj, object.bounds);
            let derivatives = if visible {
                triangle_derivatives(vertices, texcoords, pose, self.viewport, self.view_proj)
            } else {
                None
            };
            Hit {
                projected: false,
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

fn atlas_surface<'a>(world: &'a World, kind: &DrawKind) -> Option<&'a crate::Surface> {
    let slot = match kind {
        DrawKind::Mesh { surface, .. } | DrawKind::SkinnedMesh { surface, .. } => (*surface)?,
        DrawKind::Terrain { surface, .. } => *surface,
        DrawKind::Fixed(_) | DrawKind::Particles { .. } | DrawKind::Shader { .. } => return None,
    };
    world.surfaces.get(slot)
}

fn atlas_view(
    frame: &mut Frame<'_>,
    index: usize,
    color: bool,
    parts: &mut Vec<PartDemand>,
    candidates: impl Iterator<Item = usize>,
) -> TextureView {
    let world = frame.world;
    let atlas = if color {
        &world.color_atlas
    } else {
        &world.normal_atlas
    };
    let mut view = Hit::FAR.view(index);
    for object in candidates {
        let Some(item) = world.objects.get(object) else { continue };
        let Some(surface) = atlas_surface(world, &item.kind) else { continue };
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
                .map(|deriv| {
                    let mut d = scale_to_atlas(deriv, rect[2], rect[3], atlas.width, atlas.height);
                    // A scalar bound has no preferred UV direction. Use the
                    // smaller chart scale so thin strips keep their detail.
                    if hit.projected && coords.is_empty() {
                        if rect[2] <= rect[3] { d.dvdy = 0.; } else { d.dudx = 0.; }
                    }
                    d
                });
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
        // Project the three corners together so the compiler can vectorize
        // the matrix operations. Preserve world-space rounding before clip
        // projection and reject the whole triangle if any w is invalid.
        let [(w0, s0), (w1, s1), (w2, s2)] =
            [vertices[index], vertices[index + 1], vertices[index + 2]]
                .map(|p| project(view_proj, transform_pose(pose, p), viewport));
        let valid = |w: f32| w > 1.0e-4 && w.is_finite();
        if valid(w0) && valid(w1) && valid(w2) {
            if let Some(deriv) = screen_derivatives(
                s0,
                s1,
                s2,
                texcoords[index],
                texcoords[index + 1],
                texcoords[index + 2],
            ) {
                // Each component bounds its axis length from below. A tie
                // keeps the prior triangle, so most candidates need no hypot.
                let bound = best.map_or(f32::INFINITY, |(rho, _)| rho);
                if deriv.dudx.abs() < bound
                    && deriv.dvdx.abs() < bound
                    && deriv.dudy.abs() < bound
                    && deriv.dvdy.abs() < bound
                {
                    let rho = footprint(deriv);
                    if rho > 0.0 && rho < bound {
                        best = Some((rho, deriv));
                    }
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

fn project(view_proj: &[f32; 16], world: [f32; 3], viewport: [f32; 2]) -> (f32, [f32; 2]) {
    let [x, y, z] = world;
    let clip = |i: usize| {
        view_proj[i] * x + view_proj[i + 4] * y + view_proj[i + 8] * z + view_proj[i + 12]
    };
    let w = clip(3);
    let screen = |i| (clip(i) / w * 0.5 + 0.5) * viewport[i];
    (w, [screen(0), screen(1)])
}

fn bounds_distance(bounds: Bounds, eye: [f32; 3]) -> f32 {
    let dx = bounds.center[0] - eye[0];
    let dy = bounds.center[1] - eye[1];
    let dz = bounds.center[2] - eye[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

pub(crate) fn downsample(w: u32, h: u32, source: &[u8]) -> MipLevel {
    let width = (w / 2).max(1);
    let height = (h / 2).max(1);
    let mut rgba = vec![0u8; texel_count(width, height)];
    let out_pitch = texel_count(width, 1);
    // Workers read disjoint pairs of rows. Keep small levels serial so the
    // tail of every chain does not pay for creating more threads.
    if rgba.len() >= 4 << 20 && height >= 4 && source.len() >= texel_count(w, h) {
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        let rows = rgba.len().div_ceil(out_pitch * workers);
        let input_bytes = texel_count(w, 1) * 2 * rows;
        std::thread::scope(|scope| {
            for (src, dst) in source.chunks(input_bytes).zip(rgba.chunks_mut(out_pitch * rows)) {
                scope.spawn(move || filter_rows(w, out_pitch, src, dst));
            }
        });
    } else {
        filter_rows(w, out_pitch, source, &mut rgba);
    }
    MipLevel { width, height, rgba: rgba.into() }
}

pub(crate) fn filter_rows(w: u32, out_pitch: usize, source: &[u8], rgba: &mut [u8]) {
    let pitch = texel_count(w, 1);
    let mut rows = source.chunks_exact(pitch);
    for output in rgba.chunks_exact_mut(out_pitch) {
        let Some(top) = rows.next() else { break };
        let bottom = rows.next().unwrap_or(top);
        if w == 1 {
            for i in 0..4 {
                output[i] = top[i].midpoint(bottom[i]);
            }
            continue;
        }
        let pairs = top.as_chunks::<8>().0.iter().zip(bottom.as_chunks::<8>().0);
        for (pixel, (a, b)) in output.as_chunks_mut::<4>().0.iter_mut().zip(pairs) {
            for i in 0..4 {
                let sum = u16::from(a[i]) + u16::from(a[i + 4])
                    + u16::from(b[i]) + u16::from(b[i + 4]);
                pixel[i] = u8::try_from(sum / 4).unwrap_or(255);
            }
        }
    }
}

fn texel_count(width: u32, height: u32) -> usize {
    usize::try_from(u64::from(width) * u64::from(height) * 4).unwrap_or(0)
}

#[cfg(test)]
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
    fn a_crowd_keeps_each_transform_and_the_finest_shared_mip() {
        use crate::world::{identity_pose, MaterialAtlas, Object, Surface};
        use genos_scene::{Floor, Scene, Vec3};

        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.0,
            half_z: 1.0,
            color: [0.0; 3],
        }));
        world.color_atlas = MaterialAtlas::from_rgba(8, 8, vec![255; 8 * 8 * 4]);
        world.surfaces.push(Surface {
            color: [0, 0, 8, 8],
            ..Surface::default()
        });
        let actor = Object {
            hidden: false,
            affects_light: false,
            bounds: Bounds {
                center: [0.0; 3],
                half: [1.0; 3],
            },
            kind: DrawKind::SkinnedMesh {
                vertices: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
                    .repeat(DEMAND_SAMPLES)
                    .into(),
                texcoords: [[0.0; 2], [1.0, 0.0], [0.0, 1.0]]
                    .repeat(DEMAND_SAMPLES)
                    .into(),
                normals: std::sync::Arc::default(),
                colors: std::sync::Arc::default(),
                joints: std::sync::Arc::default(),
                weights: std::sync::Arc::default(),
                color: [1.0; 3],
                pose: identity_pose(),
                emission: [0.0; 3],
                surface: Some(0),
                skin: 0,
                morph: Vec::new(),
                hidden: Vec::new(),
            },
        };
        let camera = Camera::new(0.0, 0.0, 0.0);
        let demand = |world: &World| frame_views(world, &camera, 8, 8, &identity_pose(), None);
        let first = world.objects.len();
        let mut expected = Vec::new();
        for i in 1..=16u16 {
            let mut copy = actor.clone();
            if let DrawKind::SkinnedMesh { pose, .. } = &mut copy.kind {
                pose[0] = f32::from(i) / 16.0;
                pose[5] = pose[0];
            }
            // Mix moving skins with ordinary meshes. Both must retain
            // their own footprint across the worker boundaries.
            if let DrawKind::SkinnedMesh { vertices, texcoords, pose, .. } = &copy.kind {
                if i <= 8 {
                    copy.kind = DrawKind::Mesh {
                        vertices: vertices.to_vec().into(),
                        texcoords: texcoords.to_vec().into(),
                        pose: *pose,
                        normals: Default::default(),
                        colors: Default::default(),
                        color: [1.0; 3],
                        emission: [0.0; 3],
                        surface: Some(0),
                    };
                }
            }
            world.objects.push(copy);
            let single = demand(&world);
            expected.push(single.views[0].derivatives);
            world.objects[first + usize::from(i - 1)].hidden = true;
        }
        for copy in &mut world.objects[first..] {
            copy.hidden = false;
        }
        let crowd = demand(&world);
        assert_ne!(expected[0], expected[15]);
        assert_eq!(crowd.views[0].derivatives, expected[15]);
        assert_eq!(
            crowd
                .parts
                .iter()
                .map(|p| p.derivatives)
                .collect::<Vec<_>>(),
            expected
        );
    }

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
        assert_eq!(chain.levels[1].rgba.as_slice(), &[10, 20, 30, 255]);
        let full = expand_level(&chain, 1);
        assert_eq!(full.len(), 16);
        assert_eq!(&full[0..4], &[10, 20, 30, 255]);
        assert_eq!(expand_level(&chain, 0), *chain.levels[0].rgba);
    }

    #[test]
    fn mip_filter_floors_the_channel_mean_and_repeats_a_single_row_or_column() {
        let pixels = [0, 1, 2, 255, 3, 8, 5, 251, 8, 9, 10, 249, 12, 14, 15, 248];
        assert_eq!(downsample(2, 2, &pixels).rgba.as_slice(), &[5, 8, 8, 250]);
        for (w, h) in [(1, 3), (3, 1)] {
            assert_eq!(downsample(w, h, &pixels[..12]).rgba.as_slice(), &[1, 4, 3, 253]);
        }
    }

    #[test]
    fn large_odd_atlas_keeps_the_same_box_filter_across_worker_boundaries() {
        let width = 2051_usize;
        let height = 2053_usize;
        let row = width * 4;
        let pixels: Vec<_> = (0..row * height).map(|i| (i ^ (i >> 9)).to_le_bytes()[0]).collect();
        let mip = downsample(2051, 2053, &pixels);
        let mut expected = vec![0; 1025 * 1026 * 4];
        super::filter_rows(2051, 1025 * 4, &pixels, &mut expected);
        assert_eq!(mip.rgba.len(), expected.len());
        assert!(mip.rgba.as_slice() == expected);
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
            vertices: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into(),
            texcoords: Default::default(),
            normals: Default::default(),
            color: [1.0; 3],
            colors: Default::default(),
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
                vertices: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into(),
                texcoords: vec![[0.0; 2], [1.0, 0.0], [0.0, 1.0]].into(),
                normals: Default::default(),
                color: [1.0; 3],
                colors: Default::default(),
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
