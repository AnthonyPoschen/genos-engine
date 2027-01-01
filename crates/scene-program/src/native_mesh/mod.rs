//! Native mesh rendering shared by runtime prefabs and the editor.
use genos_render::{
    BoneDualQuat, DrawKind, Object, Surface, SurfaceBatch, World, MAT_ALPHA_METAL, MAT_BASE, MAT_FLAT_NORMAL, MAT_NORMAL_ROUGH, MAT_PBR,
};
use genos_scene::{discover_sibling_maps, MeshSnapshot, PreviewMaterial, SnapshotTexture, ViewChannel};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) mod animated;
mod corrected_skin;
mod geometry;
mod lod;
pub use lod::SkinLod;
mod spawn;
pub(crate) mod stage;
mod static_mesh;
pub(crate) mod textures;
pub use textures::release_texture_cache;
pub use crate::placed::Transform;
pub use animated::{AnimatedInstance, AnimatedMesh, PreparedAnimatedMesh};
use corrected_skin::CorrectedSkin;
use geometry::bounds_of;
pub use geometry::{triangulate_snapshot, Triangulated};
pub use spawn::{Instance, NativeScene};
pub use static_mesh::{PreparedStaticMesh, ResidentStaticMesh, StaticInstance, StaticMesh};

/// A visible outfit in its current pose. The editor can select diagnostic channels.
pub struct MeshDraw<'a> {
    pub snapshot: &'a MeshSnapshot,
    pub rest_positions: &'a [[f32; 3]],
    pub material: PreviewMaterial,
    pub channel: ViewChannel,
}
pub const MIN_ROUGHNESS: f32 = 0.04;
// Generated maps may have no path, and reloads can keep both path and
// dimensions. Snapshots share immutable images across frames via Arc.
#[derive(Clone, Debug)]
pub struct TexId(std::sync::Weak<SnapshotTexture>);

impl PartialEq for TexId {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}

/// One map set the shown faces read: its number, whether all its faces have
/// UVs, and its albedo, normal, AO, roughness and metallic maps.
pub type SetKey = (u16, bool, [Option<TexId>; 5]);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VertexColorSource {
    None,
    Mesh,
    Normals,
}

#[derive(Clone, Copy, Debug)]
pub struct CachedSurface {
    pub index: Option<usize>,
    textured: bool,
    flat_color: [f32; 3],
    color_source: VertexColorSource,
}

impl Default for CachedSurface {
    fn default() -> Self {
        Self {
            index: None,
            textured: false,
            flat_color: [1.0; 3],
            color_source: VertexColorSource::None,
        }
    }
}

pub(crate) fn is_native(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gmesh"))
}

type DecodedImage = std::sync::Arc<SnapshotTexture>;

#[derive(Default)]
struct ResolvedMaps {
    albedo: Option<DecodedImage>,
    normal: Option<DecodedImage>,
    ao: Option<DecodedImage>,
    roughness: Option<DecodedImage>,
    metallic: Option<DecodedImage>,
}

impl ResolvedMaps {
    fn any(&self) -> bool {
        self.albedo.is_some() || self.normal.is_some() || self.ao.is_some() || self.roughness.is_some() || self.metallic.is_some()
    }
}

/// Prepare one draw per visible material and register its surfaces together.
/// No surface packing or file access is needed when duplicating a prepared instance.
#[must_use]
pub fn append(world: &mut World, state: &MeshDraw<'_>, sets: &[SetKey]) -> Vec<(u16, CachedSurface)> {
    let gpu_skinned = use_gpu_skinning(state);
    let skin = world.skins.len();
    let mut surfaces = Vec::new();
    world.batch_surfaces(|world| {
        let positions = if gpu_skinned {
            state.rest_positions
        } else {
            &state.snapshot.positions
        };
        for &(set, has_uvs, _) in sets {
            let part = of_set(state.snapshot, set);
            let mesh = triangulate_snapshot(&part, positions, state.material, gpu_skinned);
            if mesh.vertices.is_empty() {
                continue;
            }
            let prepared = if has_uvs && state.channel == ViewChannel::Lit {
                crate::finish_maps::add_surface(world, &state.snapshot.maps(set))
                    .or_else(|| packed_surface(world, &part, state.material))
            } else {
                None
            };
            let surface = if let Some(index) = prepared {
                CachedSurface {
                    index: Some(index),
                    textured: true,
                    flat_color: [1.0; 3],
                    color_source: VertexColorSource::None,
                }
            } else {
                let maps = resolve_maps(&part);
                build_channel_surface(world, state, has_uvs, &maps)
            };
            push_mesh_object(world.objects, mesh, surface, gpu_skinned.then_some(skin));
            surfaces.push((set, surface));
        }
    });
    if gpu_skinned && !surfaces.is_empty() {
        world.skins.push(skin_palette_for(state.snapshot));
    }
    surfaces
}

/// Reuse the existing materials after a pose or topology change.
pub fn update_geometry(world: &mut World, state: &MeshDraw<'_>, surfaces: &[(u16, CachedSurface)], skin: Option<usize>) {
    let positions = if skin.is_some() {
        state.rest_positions
    } else {
        &state.snapshot.positions
    };
    for &(set, surface) in surfaces {
        let mesh = triangulate_snapshot(&of_set(state.snapshot, set), positions, state.material, skin.is_some());
        if !mesh.vertices.is_empty() {
            push_mesh_object(&mut world.objects, mesh, surface, skin);
        }
    }
}

fn packed_surface(world: &mut SurfaceBatch<'_>, snapshot: &MeshSnapshot, material: PreviewMaterial) -> Option<usize> {
    let albedo = snapshot.texture.as_ref()?;
    let normal = snapshot.normal_map.as_ref()?;
    let preview = (albedo.width, albedo.height);
    for map in [snapshot.ao_map.as_ref()?, snapshot.roughness_map.as_ref()?, snapshot.metallic_map.as_ref()?] {
        if !map.path.is_empty() || (map.width, map.height) != preview {
            return None;
        }
    }
    let orm = discover_sibling_maps(Path::new(&albedo.path)).orm?;
    let [color, normal] = textures::packed_maps([&albedo.path, &normal.path, orm.to_str()?], preview)?;
    let copy = |t: DecodedImage| (t.width, t.height, std::sync::Arc::unwrap_or_clone(t).rgba);
    world.add_pbr_surface(
        copy(color),
        Some(copy(normal)),
        material.roughness.clamp(MIN_ROUGHNESS, 1.0),
        material.metallic.clamp(0.0, 1.0),
        MAT_BASE | MAT_PBR | MAT_ALPHA_METAL | MAT_NORMAL_ROUGH | genos_render::MAT_BAKED_VISIBILITY,
    )
}

fn resolve_maps(snapshot: &MeshSnapshot) -> ResolvedMaps {
    let siblings = snapshot
        .texture
        .as_deref()
        .filter(|t| !t.path.is_empty())
        .map_or_default(|t| discover_sibling_maps(Path::new(&t.path)));
    let albedo = snapshot.texture.as_ref().map(load_full_texture);
    let normal = snapshot
        .normal_map
        .as_ref()
        .map(load_full_texture)
        .or_else(|| siblings.normal.as_deref().and_then(|p| load_path(&p.to_string_lossy())));
    // All three unpacked preview channels lack a path. Recover the
    // original AO before multiplying it into the full-size albedo.
    let orm = siblings.orm.as_deref();
    let ao = snapshot
        .ao_map
        .as_ref()
        .map(|tex| load_channel_texture(tex, orm, 0))
        .or_else(|| siblings.ao.as_deref().and_then(|p| load_path(&p.to_string_lossy())));
    let roughness = snapshot
        .roughness_map
        .as_ref()
        .map(|tex| load_channel_texture(tex, orm, 1))
        .or_else(|| siblings.roughness.as_deref().and_then(|p| load_path(&p.to_string_lossy())));
    let metallic = snapshot
        .metallic_map
        .as_ref()
        .map(|tex| load_channel_texture(tex, orm, 2))
        .or_else(|| siblings.metallic.as_deref().and_then(|p| load_path(&p.to_string_lossy())));
    ResolvedMaps {
        albedo,
        normal,
        ao,
        roughness,
        metallic,
    }
}

fn load_full_texture(tex: &DecodedImage) -> DecodedImage {
    if !tex.path.is_empty() {
        if let Some(image) = load_path(&tex.path) {
            return image;
        }
    }
    tex.clone()
}

fn load_channel_texture(tex: &DecodedImage, orm: Option<&Path>, channel: usize) -> DecodedImage {
    if tex.path.is_empty() {
        if let Some(full) = orm.and_then(|p| load_path(&p.to_string_lossy())) {
            // Full-size channels were already unpacked during snapshot preparation.
            if (full.width, full.height) != (tex.width, tex.height) {
                return crate::mesh_snapshot::extract_channel(&full, channel);
            }
        }
    }
    load_full_texture(tex)
}

fn load_path(path: &str) -> Option<DecodedImage> {
    crate::mesh_snapshot::texture_at(path, u32::MAX)
}

/// The faces of `snapshot` that read map set `set`, with those maps as its own.
fn of_set(snapshot: &MeshSnapshot, set: u16) -> std::borrow::Cow<'_, MeshSnapshot> {
    if snapshot.face_maps.is_empty() {
        std::borrow::Cow::Borrowed(snapshot)
    } else {
        std::borrow::Cow::Owned(snapshot.of_map_set(set))
    }
}

/// Each map set the faces read, in order, with whether all its faces have
/// UVs and which maps it has.
#[must_use]
pub fn set_keys(snapshot: &MeshSnapshot) -> Vec<SetKey> {
    let tex_id = |tex: &Option<std::sync::Arc<SnapshotTexture>>| tex.as_ref().map(|t| TexId(std::sync::Arc::downgrade(t)));
    let mut uvs: BTreeMap<u16, bool> = BTreeMap::new();
    for (at, face) in snapshot.faces.iter().enumerate() {
        let complete = snapshot.face_uvs.get(at).is_some_and(|uv| uv.len() == face.len());
        let all = uvs.entry(snapshot.map_set_of(at)).or_insert(true);
        *all = *all && complete;
    }
    uvs.into_iter()
        .map(|(set, has_uvs)| {
            let maps = snapshot.maps(set);
            let ids = [
                tex_id(&maps.texture),
                tex_id(&maps.normal_map),
                tex_id(&maps.ao_map),
                tex_id(&maps.roughness_map),
                tex_id(&maps.metallic_map),
            ];
            (set, has_uvs, ids)
        })
        .collect()
}

#[must_use]
pub fn use_gpu_skinning(state: &MeshDraw<'_>) -> bool {
    let s = state.snapshot;
    !s.has_correctives && !s.bones.is_empty() && s.skin_influences.len() == state.rest_positions.len() && !state.rest_positions.is_empty()
}

#[must_use]
pub fn skin_palette_for(snapshot: &MeshSnapshot) -> Vec<BoneDualQuat> {
    if snapshot.bone_dual_quats.len() == snapshot.bones.len() && !snapshot.bone_dual_quats.is_empty() {
        snapshot
            .bone_dual_quats
            .iter()
            .map(|&[real, dual]| BoneDualQuat { real, dual })
            .collect()
    } else {
        vec![BoneDualQuat::IDENTITY; snapshot.bones.len().max(1)]
    }
}

fn push_mesh_object(objects: &mut Vec<Object>, mesh: Triangulated, surface: CachedSurface, skin: Option<usize>) {
    let mut bounds = bounds_of(&mesh.vertices);
    if skin.is_some() {
        // Pad skeletal bounds so posed limbs/weapons stay inside frustum culling.
        bounds.half = bounds.half.map(|h| h * 2.0 + 0.5);
    }
    let vertex_colors = match surface.color_source {
        VertexColorSource::None => Vec::new(),
        VertexColorSource::Mesh => mesh.colors,
        VertexColorSource::Normals => normals_as_linear_colors(&mesh.normals),
    };
    let texcoords = if surface.textured { mesh.texcoords } else { Vec::new() };
    let kind = if let Some(skin) = skin {
        DrawKind::SkinnedMesh {
            vertices: mesh.vertices.into(),
            normals: mesh.normals.into(),
            texcoords: texcoords.into(),
            color: surface.flat_color,
            colors: vertex_colors.into(),
            joints: mesh.joints.into(),
            weights: mesh.weights.into(),
            pose: genos_render::identity_pose(),
            emission: [0.0; 3],
            surface: surface.index,
            skin,
            // The viewer skins from the worn rest pose it is given, and filters hidden faces.
            morph: Vec::new(),
            hidden: Vec::new(),
        }
    } else {
        DrawKind::Mesh {
            vertices: mesh.vertices.into(),
            normals: mesh.normals.into(),
            texcoords: texcoords.into(),
            color: surface.flat_color,
            colors: vertex_colors.into(),
            pose: genos_render::identity_pose(),
            emission: [0.0; 3],
            surface: surface.index,
        }
    };
    objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds,
        kind,
    });
}

fn plain_surface(
    world: &mut SurfaceBatch<'_>,
    roughness: f32,
    metallic: f32,
    flat_color: [f32; 3],
    color_source: VertexColorSource,
) -> CachedSurface {
    CachedSurface {
        index: Some(push_plain_surface(world, roughness, metallic)),
        textured: false,
        flat_color,
        color_source,
    }
}

fn build_channel_surface(world: &mut SurfaceBatch<'_>, state: &MeshDraw<'_>, has_uvs: bool, maps: &ResolvedMaps) -> CachedSurface {
    let roughness = state.material.roughness.clamp(MIN_ROUGHNESS, 1.0);
    let metallic = state.material.metallic.clamp(0.0, 1.0);
    match state.channel {
        ViewChannel::Lit if has_uvs && maps.any() => {
            let index = add_lit_pbr_surface(world, maps, state.material.base, roughness, metallic);
            let textured = index.is_some();
            CachedSurface {
                index,
                textured,
                flat_color: if textured { [1.0; 3] } else { state.material.base },
                color_source: if textured {
                    VertexColorSource::None
                } else {
                    VertexColorSource::Mesh
                },
            }
        }
        ViewChannel::Lit => plain_surface(world, roughness, metallic, state.material.base, VertexColorSource::Mesh),
        ViewChannel::Albedo => {
            let Some(albedo) = has_uvs.then_some(maps.albedo.as_ref()).flatten() else {
                return plain_surface(world, 1.0, 0.0, state.material.base, VertexColorSource::Mesh);
            };
            let index = add_inspection_surface(world, albedo.width, albedo.height, opaque_rgba(&albedo.rgba));
            let textured = index.is_some();
            CachedSurface {
                index,
                textured,
                flat_color: if textured { [1.0; 3] } else { state.material.base },
                color_source: if textured {
                    VertexColorSource::None
                } else {
                    VertexColorSource::Mesh
                },
            }
        }
        ViewChannel::Normal => {
            let Some(normal) = has_uvs.then_some(maps.normal.as_ref()).flatten() else {
                return plain_surface(world, 1.0, 0.0, [1.0; 3], VertexColorSource::Normals);
            };
            let index = add_inspection_surface(world, normal.width, normal.height, opaque_rgba(&normal.rgba));
            let textured = index.is_some();
            CachedSurface {
                index,
                textured,
                flat_color: [1.0; 3],
                color_source: if textured {
                    VertexColorSource::None
                } else {
                    VertexColorSource::Normals
                },
            }
        }
        ViewChannel::Ao => {
            let Some(ao) = has_uvs.then_some(maps.ao.as_ref()).flatten() else {
                return plain_surface(world, 1.0, 0.0, [1.0; 3], VertexColorSource::None);
            };
            let index = add_inspection_surface(world, ao.width, ao.height, grayscale_rgba(&ao.rgba));
            CachedSurface {
                index,
                textured: index.is_some(),
                flat_color: [1.0; 3],
                color_source: VertexColorSource::None,
            }
        }
        ViewChannel::Roughness => {
            let flat_r = srgb_to_linear(state.material.roughness.clamp(0.0, 1.0));
            let Some(rough) = has_uvs.then_some(maps.roughness.as_ref()).flatten() else {
                return plain_surface(world, 1.0, 0.0, [flat_r; 3], VertexColorSource::None);
            };
            let index = add_inspection_surface(world, rough.width, rough.height, grayscale_rgba(&rough.rgba));
            let textured = index.is_some();
            CachedSurface {
                index,
                textured,
                flat_color: if textured { [1.0; 3] } else { [flat_r; 3] },
                color_source: VertexColorSource::None,
            }
        }
    }
}

fn push_plain_surface(world: &mut SurfaceBatch<'_>, roughness: f32, metallic: f32) -> usize {
    world.surfaces.push(Surface {
        color: [0; 4],
        normal: [0; 4],
        cutoff: 0.0,
        two_sided: false,
        roughness,
        metallic,
        material_flags: MAT_BASE | MAT_PBR,
        ..Default::default()
    });
    world.surfaces.len() - 1
}

fn add_inspection_surface(world: &mut SurfaceBatch<'_>, width: u32, height: u32, rgba: Vec<u8>) -> Option<usize> {
    world.add_pbr_surface((width, height, rgba), None, 1.0, 0.0, MAT_BASE | MAT_PBR)
}

fn add_lit_pbr_surface(
    world: &mut SurfaceBatch<'_>,
    maps: &ResolvedMaps,
    fallback_base: [f32; 3],
    roughness: f32,
    metallic: f32,
) -> Option<usize> {
    let reference = maps
        .albedo
        .as_ref()
        .or(maps.normal.as_ref())
        .or(maps.ao.as_ref())
        .or(maps.roughness.as_ref())
        .or(maps.metallic.as_ref())?;
    let (cw, ch) = (reference.width, reference.height);
    let pixels = usize::try_from(u64::from(cw) * u64::from(ch)).ok()?;
    let mut color_rgba = vec![0_u8; pixels * 4];
    let fallback_srgb = [
        linear_to_srgb_u8(fallback_base[0]),
        linear_to_srgb_u8(fallback_base[1]),
        linear_to_srgb_u8(fallback_base[2]),
    ];
    let apply_ao = occlusion();
    for y in 0..ch {
        for x in 0..cw {
            let dst = usize::try_from((y * cw + x) * 4).unwrap_or(0);
            let mut rgb_srgb = maps.albedo.as_ref().map_or(fallback_srgb, |a| sample_nearest_rgb(a, x, y, cw, ch));
            if let Some(ao) = &maps.ao {
                apply_ao(&mut rgb_srgb, sample_nearest_r(ao, x, y, cw, ch));
            }
            color_rgba[dst] = rgb_srgb[0];
            color_rgba[dst + 1] = rgb_srgb[1];
            color_rgba[dst + 2] = rgb_srgb[2];
            color_rgba[dst + 3] = maps.metallic.as_ref().map_or(255, |m| sample_nearest_r(m, x, y, cw, ch));
        }
    }
    let mut flags = MAT_BASE | MAT_PBR;
    if maps.metallic.is_some() {
        flags |= MAT_ALPHA_METAL;
    }
    let normal_rough = if maps.normal.is_some() || maps.roughness.is_some() {
        let nr_ref = maps.normal.as_ref().or(maps.roughness.as_ref())?;
        let (nw, nh) = (nr_ref.width, nr_ref.height);
        let nr_pixels = usize::try_from(u64::from(nw) * u64::from(nh)).ok()?;
        let mut nr_rgba = vec![0_u8; nr_pixels * 4];
        let min_rough_byte = quantize_u8(MIN_ROUGHNESS);
        let factor = quantize_u8(roughness);
        for y in 0..nh {
            for x in 0..nw {
                let dst = usize::try_from((y * nw + x) * 4).unwrap_or(0);
                let n = maps
                    .normal
                    .as_ref()
                    .map_or([128, 128, 255], |nm| sample_nearest_rgb(nm, x, y, nw, nh));
                let rough = maps
                    .roughness
                    .as_ref()
                    .map_or(factor, |rm| sample_nearest_r(rm, x, y, nw, nh).max(min_rough_byte));
                let texel = if maps.normal.is_some() {
                    let ao = maps.ao.as_ref().map_or(255, |map| sample_nearest_r(map, x, y, nw, nh));
                    genos_render::pack_visible_normal([n[0], n[1]], ao, rough)
                } else {
                    [128, 128, 255, rough]
                };
                nr_rgba[dst..dst + 4].copy_from_slice(&texel);
            }
        }
        if maps.normal.is_none() {
            flags |= MAT_FLAT_NORMAL;
        } else {
            flags |= genos_render::MAT_BAKED_VISIBILITY;
        }
        flags |= MAT_NORMAL_ROUGH;
        Some((nw, nh, nr_rgba))
    } else {
        None
    };
    world.add_pbr_surface((cw, ch, color_rgba), normal_rough, roughness, metallic, flags)
}

fn occlusion() -> impl Fn(&mut [u8], u8) {
    let srgb_to_lin: [f32; 256] = std::array::from_fn(|i| srgb_to_linear(f32::from(u8::try_from(i).unwrap_or(0)) / 255.0));
    let lin_to_srgb: Vec<u8> = (0..=4096_u16).map(|i| linear_to_srgb_u8(f32::from(i) / 4096.0)).collect();
    move |rgb, ao| {
        let value = f32::from(ao) / 255.0;
        for channel in rgb {
            *channel = lin_to_srgb[unit_to_lut_index(srgb_to_lin[usize::from(*channel)] * value)];
        }
    }
}

fn sample_nearest_offset(img: &DecodedImage, x: u32, y: u32, dw: u32, dh: u32) -> usize {
    let sx = if img.width == dw {
        x
    } else {
        u32::try_from(u64::from(x) * u64::from(img.width) / u64::from(dw.max(1)))
            .unwrap_or(0)
            .min(img.width.saturating_sub(1))
    };
    let sy = if img.height == dh {
        y
    } else {
        u32::try_from(u64::from(y) * u64::from(img.height) / u64::from(dh.max(1)))
            .unwrap_or(0)
            .min(img.height.saturating_sub(1))
    };
    usize::try_from((sy * img.width + sx) * 4).unwrap_or(0)
}

fn sample_nearest_rgb(img: &DecodedImage, x: u32, y: u32, dw: u32, dh: u32) -> [u8; 3] {
    let at = sample_nearest_offset(img, x, y, dw, dh);
    if at + 2 < img.rgba.len() {
        [img.rgba[at], img.rgba[at + 1], img.rgba[at + 2]]
    } else {
        [255, 255, 255]
    }
}

fn sample_nearest_r(img: &DecodedImage, x: u32, y: u32, dw: u32, dh: u32) -> u8 {
    let at = sample_nearest_offset(img, x, y, dw, dh);
    img.rgba.get(at).copied().unwrap_or(255)
}

fn opaque_rgba(src: &[u8]) -> Vec<u8> {
    let mut out = src.to_vec();
    for px in out.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    out
}

fn grayscale_rgba(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len());
    for px in src.as_chunks::<4>().0 {
        out.extend_from_slice(&[px[0], px[0], px[0], 255]);
    }
    out
}

fn normals_as_linear_colors(normals: &[[f32; 3]]) -> Vec<[f32; 3]> {
    normals
        .iter()
        .map(|n| {
            [
                srgb_to_linear((n[0] * 0.5 + 0.5).clamp(0.0, 1.0)),
                srgb_to_linear((n[1] * 0.5 + 0.5).clamp(0.0, 1.0)),
                srgb_to_linear((n[2] * 0.5 + 0.5).clamp(0.0, 1.0)),
            ]
        })
        .collect()
}

fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb_u8(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    quantize_u8(s)
}

fn unit_to_lut_index(v: f32) -> usize {
    // Adding 2^23 aligns the significand to integer units with round-to-nearest-even.
    let biased = v.clamp(0.0, 1.0) * 4096.0 + 8_388_608.0;
    usize::try_from(biased.to_bits() & 0x1FFF).unwrap_or(4096).min(4096)
}

fn quantize_u8(s: f32) -> u8 {
    let biased = s.clamp(0.0, 1.0) * 255.0 + 8_388_608.0;
    u8::try_from(biased.to_bits() & 0xFF).unwrap_or(255)
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_scene::{Floor, Scene, Vec3};

    #[test]
    fn packed_occlusion_keeps_adjacent_light_and_dark_texels_in_both_views() {
        let dir = std::env::temp_dir().join(format!("genos-packed-ao-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create texture directory");
        let write = |name: &str, bgra: &[u8]| {
            std::fs::write(dir.join(name), genos_debug::png::encode_png(2, 2, bgra)).expect("write PNG");
        };
        write("skin_albedo.png", &[255; 16]);
        write("skin_normal.png", &[255, 128, 127, 255].repeat(4));
        write("skin_orm.png", &[17, 0, 0, 255, 61, 160, 255, 255].repeat(2));
        let maps = crate::mesh_snapshot::maps_beside(&dir.join("skin.gmesh"), None, 1);
        assert_eq!(maps.ao_map.as_ref().expect("preview").width, 1);
        let snapshot = MeshSnapshot {
            positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            faces: vec![vec![0, 1, 2]],
            face_uvs: vec![vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]],
            texture: maps.texture,
            normal_map: maps.normal_map,
            ao_map: maps.ao_map,
            roughness_map: maps.roughness_map,
            metallic_map: maps.metallic_map,
            ..MeshSnapshot::default()
        };
        for channel in [ViewChannel::Lit, ViewChannel::Lit, ViewChannel::Ao] {
            let mut world = World::from_scene(Scene::empty(Floor {
                position: Vec3::new(0.0, 0.0, 0.0),
                half_x: 1.0,
                half_z: 1.0,
                color: [0.5; 3],
            }));
            let draw = MeshDraw { snapshot: &snapshot, rest_positions: &snapshot.positions, material: PreviewMaterial::default(), channel };
            let surfaces = append(&mut world, &draw, &set_keys(&snapshot));
            let surface = world.surfaces[surfaces[0].1.index.expect("textured")];
            assert_eq!(&surface.color[2..], &[2, 2], "{channel:?}");
            let rgba = &world.color_atlas.rgba;
            assert_eq!([rgba[0], rgba[4]], [0, 255], "{channel:?}");
            if channel == ViewChannel::Lit {
                assert_eq!([rgba[3], rgba[7]], [17, 61]);
                assert_eq!(surface.material_flags & genos_render::MAT_BAKED_VISIBILITY, genos_render::MAT_BAKED_VISIBILITY);
                let normals = &world.normal_atlas.rgba;
                assert_eq!([normals[2], normals[6]], [255, 0], "blocked and open");
                for (texel, roughness) in normals[..8].as_chunks::<4>().0.iter().zip([10., 160.]) {
                    assert_eq!(texel[..2], [127, 128]);
                    assert!((1.125 * f32::from(texel[3]) - roughness).abs() < 1.);
                }
            }
        }
        std::fs::remove_dir_all(dir).expect("remove texture directory");
    }
}
