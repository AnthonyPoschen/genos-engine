//! GPU scene for the full-screen mesh viewer (`genos-editor`).
//!
//! When a hardware GPU is present, the mesh viewer draws the active document
//! through `genos_render::Renderer` at full window resolution with glTF
//! metallic-roughness PBR, smooth crease-weighted normals, full-resolution
//! textures, `AgX` tone mapping, and a four-light camera-relative studio rig.
//! Orbiting updates only the camera and studio lights in place so vertex
//! buffers and texture atlases stay resident on the GPU.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

use genos_editor_dock::{OrbitCamera, PreviewMaterial, ViewChannel, ViewerState};
use genos_render::{
    Bounds, DrawKind, Object, Surface, World, MAT_ALPHA_METAL, MAT_BASE, MAT_FLAT_NORMAL,
    MAT_NORMAL_ROUGH, MAT_PBR,
};
use genos_scene::{
    discover_sibling_maps, AmbientMode, Camera, DisplayTransform, ExposureMode, Floor, HdrSettings,
    Light, LightingPreset, LightingSettings, MeshSnapshot, OutputMode, Scene, Sky, SnapshotTexture,
    Vec3,
};

const STUDIO_SKY: [f32; 3] = [0.011, 0.013, 0.016];
const SMOOTH_COS: f32 = 0.573_576_45;
const MIN_ROUGHNESS: f32 = 0.04;
const STUDIO_AMBIENT_SKY: [f32; 3] = [0.30, 0.34, 0.42];
const STUDIO_AMBIENT_GROUND: [f32; 3] = [0.13, 0.12, 0.11];
const STUDIO_AMBIENT_INTENSITY: f32 = 2.4;
const MAX_CACHED_IMAGES: usize = 32;

type TexId = Option<(String, u32, u32)>;

#[derive(Clone, Debug, PartialEq)]
struct BuildKey {
    doc: String,
    look: u64,
    solid: bool,
    material: PreviewMaterial,
    channel: ViewChannel,
    albedo: TexId,
    normal: TexId,
    ao: TexId,
    roughness: TexId,
    metallic: TexId,
}

#[derive(Clone)]
struct DecodedImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

struct CachedTexture {
    modified: Option<SystemTime>,
    image: DecodedImage,
}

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
        self.albedo.is_some()
            || self.normal.is_some()
            || self.ao.is_some()
            || self.roughness.is_some()
            || self.metallic.is_some()
    }
}

/// Persistent GPU world and camera for the full-screen mesh viewer.
pub(crate) struct ViewerWorld {
    key: Option<BuildKey>,
    world: World,
    backdrop: World,
    camera: Camera,
    textures: BTreeMap<String, CachedTexture>,
}

impl ViewerWorld {
    pub(crate) fn new() -> Self {
        Self {
            key: None,
            world: empty_studio_world(),
            backdrop: empty_backdrop_world(),
            camera: Camera::opening(),
            textures: BTreeMap::new(),
        }
    }

    /// Empty world with no geometry or lighting passes, used when the CPU
    /// viewer overlay covers the full window so the main scene is not rendered.
    pub(crate) fn backdrop(&self) -> &World {
        &self.backdrop
    }

    /// Synchronize the GPU world and camera with `state`. Rebuilds geometry
    /// only when the document, pose, visible slots, solid toggle, channel, or
    /// material changes; camera movement updates only the camera and studio
    /// lights.
    pub(crate) fn sync(&mut self, state: &ViewerState<'_>) {
        let tex_id = |tex: &Option<std::sync::Arc<SnapshotTexture>>| {
            tex.as_deref()
                .map(|t| (t.path.clone(), t.width, t.height))
        };
        let key = BuildKey {
            doc: state.doc.to_owned(),
            look: state.look,
            solid: state.solid,
            material: state.material,
            channel: state.channel,
            albedo: tex_id(&state.snapshot.texture),
            normal: tex_id(&state.snapshot.normal_map),
            ao: tex_id(&state.snapshot.ao_map),
            roughness: tex_id(&state.snapshot.roughness_map),
            metallic: tex_id(&state.snapshot.metallic_map),
        };
        if self.key.as_ref() != Some(&key) {
            self.world = self.build_world(state);
            self.key = Some(key);
        }
        apply_camera(&mut self.camera, state.camera);
        if state.channel == ViewChannel::Lit {
            apply_studio_lights(&mut self.world.scene, state.camera);
        } else {
            self.world.scene.clear_lights();
        }
    }

    pub(crate) fn world(&self) -> &World {
        &self.world
    }

    pub(crate) fn camera(&self) -> &Camera {
        &self.camera
    }

    fn build_world(&mut self, state: &ViewerState<'_>) -> World {
        let mut world = if state.channel == ViewChannel::Lit {
            empty_studio_world()
        } else {
            empty_inspection_world()
        };
        if !state.solid || state.snapshot.faces.is_empty() {
            return world;
        }
        let snapshot = state.snapshot;
        let mesh = triangulate_snapshot(snapshot, state.material);
        if mesh.vertices.is_empty() {
            return world;
        }
        let maps = self.resolve_maps(snapshot);
        let (surface_index, textured_surface, flat_color, vertex_colors) =
            build_channel_surface(&mut world, state, &mesh, &maps);
        let bounds = bounds_of(&mesh.vertices);
        world.objects.push(Object {
            hidden: false,
            affects_light: false,
            bounds,
            kind: DrawKind::Mesh {
                vertices: mesh.vertices,
                normals: mesh.normals,
                texcoords: if textured_surface { mesh.texcoords } else { Vec::new() },
                color: flat_color,
                colors: vertex_colors,
                pose: genos_render::identity_pose(),
                emission: [0.0; 3],
                surface: surface_index,
            },
        });
        world
    }

    fn resolve_maps(&mut self, snapshot: &MeshSnapshot) -> ResolvedMaps {
        let siblings = snapshot
            .texture
            .as_deref()
            .filter(|t| !t.path.is_empty())
            .map_or_default(|t| discover_sibling_maps(Path::new(&t.path)));
        let albedo = snapshot
            .texture
            .as_deref()
            .map(|tex| self.load_full_texture(tex));
        let normal = snapshot
            .normal_map
            .as_deref()
            .map(|tex| self.load_full_texture(tex))
            .or_else(|| {
                siblings
                    .normal
                    .as_deref()
                    .and_then(|p| self.load_path(&p.to_string_lossy()))
            });
        let ao = snapshot
            .ao_map
            .as_deref()
            .map(|tex| self.load_full_texture(tex))
            .or_else(|| {
                siblings
                    .ao
                    .as_deref()
                    .and_then(|p| self.load_path(&p.to_string_lossy()))
            });
        let roughness = snapshot
            .roughness_map
            .as_deref()
            .map(|tex| self.load_full_texture(tex))
            .or_else(|| {
                siblings
                    .roughness
                    .as_deref()
                    .and_then(|p| self.load_path(&p.to_string_lossy()))
            });
        let metallic = snapshot
            .metallic_map
            .as_deref()
            .map(|tex| self.load_full_texture(tex))
            .or_else(|| {
                siblings
                    .metallic
                    .as_deref()
                    .and_then(|p| self.load_path(&p.to_string_lossy()))
            });
        ResolvedMaps { albedo, normal, ao, roughness, metallic }
    }

    fn load_full_texture(&mut self, tex: &SnapshotTexture) -> DecodedImage {
        if !tex.path.is_empty() {
            if let Some(image) = self.load_path(&tex.path) {
                return image;
            }
        }
        DecodedImage { width: tex.width, height: tex.height, rgba: tex.rgba.clone() }
    }

    fn load_path(&mut self, path: &str) -> Option<DecodedImage> {
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if let Some(cached) = self.textures.get(path).filter(|c| c.modified == modified) {
            return Some(cached.image.clone());
        }
        let bytes = std::fs::read(path).ok()?;
        let decoded = genos_load::decode_image(&bytes).ok()?;
        let image = DecodedImage {
            width: decoded.width,
            height: decoded.height,
            rgba: decoded.pixels,
        };
        if self.textures.len() >= MAX_CACHED_IMAGES {
            self.textures.clear();
        }
        self.textures
            .insert(path.to_owned(), CachedTexture { modified, image: image.clone() });
        Some(image)
    }
}

fn build_channel_surface(
    world: &mut World,
    state: &ViewerState<'_>,
    mesh: &Triangulated,
    maps: &ResolvedMaps,
) -> (Option<usize>, bool, [f32; 3], Vec<[f32; 3]>) {
    let roughness = state.material.roughness.clamp(MIN_ROUGHNESS, 1.0);
    let metallic = state.material.metallic.clamp(0.0, 1.0);
    match state.channel {
        ViewChannel::Lit => {
            if mesh.has_uvs && maps.any() {
                let surface =
                    add_lit_pbr_surface(world, maps, state.material.base, roughness, metallic);
                let textured = surface.is_some();
                let color = if textured { [1.0; 3] } else { state.material.base };
                let colors = if textured { Vec::new() } else { mesh.colors.clone() };
                (surface, textured, color, colors)
            } else {
                (Some(push_plain_surface(world, roughness, metallic)), false, state.material.base, mesh.colors.clone())
            }
        }
        ViewChannel::Albedo => {
            if let Some(albedo) = mesh.has_uvs.then_some(maps.albedo.as_ref()).flatten() {
                let surface =
                    add_inspection_surface(world, albedo.width, albedo.height, opaque_rgba(&albedo.rgba));
                let textured = surface.is_some();
                let color = if textured { [1.0; 3] } else { state.material.base };
                let colors = if textured { Vec::new() } else { mesh.colors.clone() };
                (surface, textured, color, colors)
            } else {
                (Some(push_plain_surface(world, 1.0, 0.0)), false, state.material.base, mesh.colors.clone())
            }
        }
        ViewChannel::Normal => {
            if let Some(normal) = mesh.has_uvs.then_some(maps.normal.as_ref()).flatten() {
                let surface =
                    add_inspection_surface(world, normal.width, normal.height, opaque_rgba(&normal.rgba));
                let textured = surface.is_some();
                let colors = if textured { Vec::new() } else { normals_as_linear_colors(&mesh.normals) };
                (surface, textured, [1.0; 3], colors)
            } else {
                (Some(push_plain_surface(world, 1.0, 0.0)), false, [1.0; 3], normals_as_linear_colors(&mesh.normals))
            }
        }
        ViewChannel::Ao => {
            if let Some(ao) = mesh.has_uvs.then_some(maps.ao.as_ref()).flatten() {
                let surface =
                    add_inspection_surface(world, ao.width, ao.height, grayscale_rgba(&ao.rgba));
                (surface, surface.is_some(), [1.0; 3], Vec::new())
            } else {
                (Some(push_plain_surface(world, 1.0, 0.0)), false, [1.0; 3], Vec::new())
            }
        }
        ViewChannel::Roughness => {
            let flat_r = srgb_to_linear(state.material.roughness.clamp(0.0, 1.0));
            if let Some(rough) = mesh.has_uvs.then_some(maps.roughness.as_ref()).flatten() {
                let surface =
                    add_inspection_surface(world, rough.width, rough.height, grayscale_rgba(&rough.rgba));
                let textured = surface.is_some();
                let color = if textured { [1.0; 3] } else { [flat_r; 3] };
                (surface, textured, color, Vec::new())
            } else {
                (Some(push_plain_surface(world, 1.0, 0.0)), false, [flat_r; 3], Vec::new())
            }
        }
    }
}

fn push_plain_surface(world: &mut World, roughness: f32, metallic: f32) -> usize {
    world.surfaces.push(Surface {
        color: [0; 4],
        normal: [0; 4],
        cutoff: 0.0,
        two_sided: false,
        roughness,
        metallic,
        material_flags: MAT_BASE | MAT_PBR,
    });
    world.surfaces.len() - 1
}

fn add_inspection_surface(world: &mut World, width: u32, height: u32, rgba: Vec<u8>) -> Option<usize> {
    world.add_pbr_surface((width, height, rgba), None, 1.0, 0.0, MAT_BASE | MAT_PBR)
}

fn add_lit_pbr_surface(
    world: &mut World,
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
    for y in 0..ch {
        for x in 0..cw {
            let dst = usize::try_from((y * cw + x) * 4).unwrap_or(0);
            let mut rgb_srgb = maps
                .albedo
                .as_ref()
                .map_or(fallback_srgb, |a| sample_nearest_rgb(a, x, y, cw, ch));
            if let Some(ao) = &maps.ao {
                let ao_val = f32::from(sample_nearest_r(ao, x, y, cw, ch)) / 255.0;
                for channel in &mut rgb_srgb {
                    let lin = srgb_to_linear(f32::from(*channel) / 255.0) * ao_val;
                    *channel = linear_to_srgb_u8(lin);
                }
            }
            color_rgba[dst] = rgb_srgb[0];
            color_rgba[dst + 1] = rgb_srgb[1];
            color_rgba[dst + 2] = rgb_srgb[2];
            color_rgba[dst + 3] = maps
                .metallic
                .as_ref()
                .map_or(255, |m| sample_nearest_r(m, x, y, cw, ch));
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
        for y in 0..nh {
            for x in 0..nw {
                let dst = usize::try_from((y * nw + x) * 4).unwrap_or(0);
                let n = maps
                    .normal
                    .as_ref()
                    .map_or([128, 128, 255], |nm| sample_nearest_rgb(nm, x, y, nw, nh));
                nr_rgba[dst] = n[0];
                nr_rgba[dst + 1] = n[1];
                nr_rgba[dst + 2] = n[2];
                nr_rgba[dst + 3] = maps
                    .roughness
                    .as_ref()
                    .map_or(255, |rm| sample_nearest_r(rm, x, y, nw, nh).max(min_rough_byte));
            }
        }
        if maps.normal.is_none() {
            flags |= MAT_FLAT_NORMAL;
        }
        if maps.roughness.is_some() {
            flags |= MAT_NORMAL_ROUGH;
        }
        Some((nw, nh, nr_rgba))
    } else {
        None
    };
    world.add_pbr_surface((cw, ch, color_rgba), normal_rough, roughness, metallic, flags)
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
    if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb_u8(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    quantize_u8(s)
}

fn quantize_u8(s: f32) -> u8 {
    let clamped = (s.clamp(0.0, 1.0) * 255.0 + 0.5).floor();
    let mut best = 0_u8;
    for byte in 0..=u8::MAX {
        if f32::from(byte) <= clamped {
            best = byte;
        }
    }
    best
}

fn empty_inspection_world() -> World {
    let mut scene = Scene::from_lists(
        Floor {
            position: Vec3::new(0.0, -1000.0, 0.0),
            half_x: 0.01,
            half_z: 0.01,
            color: [0.0; 3],
        },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    scene.ceiling = None;
    scene.sky = Some(Sky { color: STUDIO_SKY });
    let mut lighting = LightingSettings::preset(LightingPreset::High);
    lighting.cone.enabled = false;
    lighting.direct.enabled = false;
    lighting.direct.specular = false;
    lighting.direct.max_lights = 0;
    lighting.direct.resolution_scale = 1;
    lighting.shadows.enabled = false;
    lighting.sky = false;
    lighting.emissive = false;
    lighting.ambient.mode = AmbientMode::Constant;
    lighting.ambient.color = [1.0, 1.0, 1.0];
    lighting.ambient.ground = [1.0, 1.0, 1.0];
    lighting.ambient.intensity = std::f32::consts::PI;
    scene.lighting = lighting;
    let mut hdr = HdrSettings::for_preset(LightingPreset::High);
    hdr.display = DisplayTransform::Legacy;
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

fn empty_studio_world() -> World {
    let mut scene = Scene::from_lists(
        Floor {
            position: Vec3::new(0.0, -1000.0, 0.0),
            half_x: 0.01,
            half_z: 0.01,
            color: [0.0; 3],
        },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    scene.ceiling = None;
    scene.sky = Some(Sky { color: STUDIO_SKY });
    let mut lighting = LightingSettings::preset(LightingPreset::High);
    lighting.cone.enabled = false;
    lighting.direct.enabled = true;
    lighting.direct.specular = true;
    lighting.direct.max_lights = 0;
    lighting.direct.resolution_scale = 1;
    lighting.shadows.enabled = false;
    lighting.sky = true;
    lighting.emissive = false;
    lighting.ambient.mode = AmbientMode::Hemisphere;
    lighting.ambient.color = STUDIO_AMBIENT_SKY;
    lighting.ambient.ground = STUDIO_AMBIENT_GROUND;
    lighting.ambient.intensity = STUDIO_AMBIENT_INTENSITY;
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

fn empty_backdrop_world() -> World {
    let mut scene = Scene::from_lists(
        Floor {
            position: Vec3::new(0.0, -2000.0, 0.0),
            half_x: 0.01,
            half_z: 0.01,
            color: [0.0; 3],
        },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    scene.ceiling = None;
    scene.sky = Some(Sky { color: STUDIO_SKY });
    let mut lighting = LightingSettings::preset(LightingPreset::Fallback);
    lighting.direct.enabled = false;
    lighting.shadows.enabled = false;
    lighting.ambient.mode = AmbientMode::Off;
    lighting.sky = false;
    lighting.emissive = false;
    scene.lighting = lighting;
    scene.hdr = HdrSettings::legacy_bytes();
    let mut world = World::from_scene(scene);
    if let Some(floor) = world.objects.first_mut() {
        floor.hidden = true;
        floor.affects_light = false;
    }
    world
}

fn apply_camera(camera: &mut Camera, orbit: OrbitCamera) {
    camera.view_tan = genos_gizmo::DEFAULT_VIEW_TAN;
    camera.parallel_half = 0.0;
    camera.captured = false;
    camera.set_pose(orbit.eye(), orbit.yaw, orbit.pitch);
}

fn apply_studio_lights(scene: &mut Scene, orbit: OrbitCamera) {
    let picture = orbit.picture(1.0, 1.0);
    let travel = |right: f32, up: f32, back: f32| {
        let toward = (picture.right * right + picture.up * up - picture.forward * back).normalize();
        Vec3::new(-toward.x, -toward.y, -toward.z)
    };
    let rig = [
        (travel(-0.5, 0.7, 0.6), [3.2, 3.1, 2.9]),
        (travel(0.8, 0.1, 0.6), [0.70, 0.78, 1.00]),
        (travel(0.2, 0.5, -0.8), [1.35, 1.40, 1.55]),
        (travel(0.0, -0.85, 0.45), [0.35, 0.33, 0.31]),
    ];
    scene.clear_lights();
    for (direction, color) in rig {
        scene.push_light(Light {
            position: Vec3::ZERO,
            color,
            direction,
        });
    }
}

struct Triangulated {
    vertices: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    texcoords: Vec<[f32; 2]>,
    colors: Vec<[f32; 3]>,
    has_uvs: bool,
}

fn triangulate_snapshot(snapshot: &MeshSnapshot, material: PreviewMaterial) -> Triangulated {
    let face_normals = compute_face_normals(snapshot);
    let vertex_faces = build_vertex_faces(snapshot, &face_normals);
    let has_uvs = !snapshot.face_uvs.is_empty()
        && snapshot.face_uvs.len() == snapshot.faces.len()
        && snapshot
            .faces
            .iter()
            .zip(&snapshot.face_uvs)
            .all(|(face, uvs)| uvs.len() == face.len());
    let has_colors = snapshot.face_colors.iter().any(Option::is_some);
    let mut vertices = Vec::new();
    let mut normals = Vec::new();
    let mut texcoords = Vec::new();
    let mut colors = Vec::new();
    for (face_index, face) in snapshot.faces.iter().enumerate() {
        if face.len() < 3 {
            continue;
        }
        let points64: Option<Vec<[f64; 3]>> = face
            .iter()
            .map(|corner| {
                let idx = usize::try_from(*corner).ok()?;
                let p = snapshot.positions.get(idx)?;
                Some([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
            })
            .collect();
        let Some(points64) = points64 else { continue };
        let face_normal = face_normals[face_index];
        let corner_normals: Vec<[f32; 3]> = face
            .iter()
            .map(|corner| {
                let idx = usize::try_from(*corner).unwrap_or(usize::MAX);
                smooth_normal(&vertex_faces, idx, face_normal)
            })
            .collect();
        let face_color = snapshot
            .face_colors
            .get(face_index)
            .copied()
            .flatten()
            .unwrap_or(material.base);
        let face_uvs = if has_uvs {
            snapshot.face_uvs.get(face_index)
        } else {
            None
        };
        for [a, b, c] in genos_workbench::triangulate(&points64) {
            let tri_pos = [a, b, c].map(|k| {
                let idx = usize::try_from(face[k]).unwrap_or(0);
                snapshot.positions[idx]
            });
            let edge1 = sub(tri_pos[1], tri_pos[0]);
            let edge2 = sub(tri_pos[2], tri_pos[0]);
            if length_sq(cross(edge1, edge2)) <= 1.0e-18 {
                continue;
            }
            let shift_u = face_uvs.map_or(0.0, |uvs| {
                let min_u = uvs[a][0].min(uvs[b][0]).min(uvs[c][0]);
                if min_u < 0.0 { (-min_u).ceil() } else { 0.0 }
            });
            for (slot, k) in [a, b, c].into_iter().enumerate() {
                vertices.push(tri_pos[slot]);
                normals.push(corner_normals[k]);
                if let Some(uvs) = face_uvs {
                    texcoords.push([uvs[k][0] + shift_u, uvs[k][1]]);
                }
                if has_colors {
                    colors.push(face_color);
                }
            }
        }
    }
    Triangulated {
        vertices,
        normals,
        texcoords,
        colors,
        has_uvs,
    }
}

fn compute_face_normals(snapshot: &MeshSnapshot) -> Vec<[f32; 3]> {
    snapshot
        .faces
        .iter()
        .map(|face| {
            let mut sum = [0.0_f32; 3];
            let count = face.len();
            if count < 3 {
                return [0.0, 1.0, 0.0];
            }
            for i in 0..count {
                let (Some(ai), Some(bi)) = (
                    usize::try_from(face[i]).ok(),
                    usize::try_from(face[(i + 1) % count]).ok(),
                ) else {
                    return [0.0, 1.0, 0.0];
                };
                let (Some(a), Some(b)) = (snapshot.positions.get(ai), snapshot.positions.get(bi))
                else {
                    return [0.0, 1.0, 0.0];
                };
                sum[0] += (a[1] - b[1]) * (a[2] + b[2]);
                sum[1] += (a[2] - b[2]) * (a[0] + b[0]);
                sum[2] += (a[0] - b[0]) * (a[1] + b[1]);
            }
            normalize_or(sum, [0.0, 1.0, 0.0])
        })
        .collect()
}

fn build_vertex_faces(
    snapshot: &MeshSnapshot,
    face_normals: &[[f32; 3]],
) -> Vec<Vec<([f32; 3], f32)>> {
    let mut table = vec![Vec::new(); snapshot.positions.len()];
    for (face_index, face) in snapshot.faces.iter().enumerate() {
        let count = face.len();
        if count < 3 {
            continue;
        }
        let normal = face_normals[face_index];
        for i in 0..count {
            let (Some(pi), Some(ci), Some(ni)) = (
                usize::try_from(face[(i + count - 1) % count]).ok(),
                usize::try_from(face[i]).ok(),
                usize::try_from(face[(i + 1) % count]).ok(),
            ) else {
                continue;
            };
            let (Some(prev), Some(curr), Some(next)) = (
                snapshot.positions.get(pi),
                snapshot.positions.get(ci),
                snapshot.positions.get(ni),
            ) else {
                continue;
            };
            let e0 = normalize_or(sub(*prev, *curr), [1.0, 0.0, 0.0]);
            let e1 = normalize_or(sub(*next, *curr), [0.0, 1.0, 0.0]);
            let angle = dot(e0, e1).clamp(-1.0, 1.0).acos().max(1.0e-4);
            table[ci].push((normal, angle));
        }
    }
    table
}

fn smooth_normal(
    vertex_faces: &[Vec<([f32; 3], f32)>],
    vertex: usize,
    face_normal: [f32; 3],
) -> [f32; 3] {
    let Some(entries) = vertex_faces.get(vertex) else {
        return face_normal;
    };
    let mut sum = [0.0_f32; 3];
    for &(other_normal, weight) in entries {
        if dot(face_normal, other_normal) >= SMOOTH_COS {
            sum[0] += other_normal[0] * weight;
            sum[1] += other_normal[1] * weight;
            sum[2] += other_normal[2] * weight;
        }
    }
    normalize_or(sum, face_normal)
}

fn bounds_of(positions: &[[f32; 3]]) -> Bounds {
    let mut low = [f32::MAX; 3];
    let mut high = [f32::MIN; 3];
    for p in positions {
        for axis in 0..3 {
            low[axis] = low[axis].min(p[axis]);
            high[axis] = high[axis].max(p[axis]);
        }
    }
    Bounds {
        center: [
            f32::midpoint(low[0], high[0]),
            f32::midpoint(low[1], high[1]),
            f32::midpoint(low[2], high[2]),
        ],
        half: [
            ((high[0] - low[0]) * 0.5).max(1.0e-3),
            ((high[1] - low[1]) * 0.5).max(1.0e-3),
            ((high[2] - low[2]) * 0.5).max(1.0e-3),
        ],
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length_sq(v: [f32; 3]) -> f32 {
    dot(v, v)
}

fn normalize_or(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let len = length_sq(v).sqrt();
    if len > 1.0e-8 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::expect_used, clippy::panic, reason = "a test aborts when a fixture fails")]

    use super::*;

    fn unit_cube() -> MeshSnapshot {
        let positions = vec![
            [-0.5, -0.5, -0.5],
            [0.5, -0.5, -0.5],
            [0.5, 0.5, -0.5],
            [-0.5, 0.5, -0.5],
            [-0.5, -0.5, 0.5],
            [0.5, -0.5, 0.5],
            [0.5, 0.5, 0.5],
            [-0.5, 0.5, 0.5],
        ];
        let faces = vec![
            vec![4, 5, 6, 7],
            vec![1, 0, 3, 2],
            vec![5, 1, 2, 6],
            vec![0, 4, 7, 3],
            vec![7, 6, 2, 3],
            vec![0, 1, 5, 4],
        ];
        MeshSnapshot {
            name: "cube".into(),
            kind: "native".into(),
            revision: 1,
            positions,
            faces,
            ..MeshSnapshot::default()
        }
    }

    #[test]
    fn cube_keeps_hard_edges_while_gentle_bend_blends_smooth_normals() {
        let cube = unit_cube();
        let tri = triangulate_snapshot(&cube, PreviewMaterial::default());
        assert_eq!(tri.vertices.len(), 36);
        assert_eq!(tri.normals.len(), 36);
        for n in &tri.normals[..6] {
            assert!((n[2] - 1.0).abs() < 1.0e-4, "cube +Z face stays flat: {n:?}");
        }
        let bent = MeshSnapshot {
            positions: vec![
                [-1.0, 0.0, 0.0],
                [0.0, 0.2, 0.0],
                [1.0, 0.0, 0.0],
                [-1.0, 0.0, 1.0],
                [0.0, 0.2, 1.0],
                [1.0, 0.0, 1.0],
            ],
            faces: vec![vec![0, 3, 4, 1], vec![1, 4, 5, 2]],
            ..MeshSnapshot::default()
        };
        let smooth = triangulate_snapshot(&bent, PreviewMaterial::default());
        let shared = smooth
            .vertices
            .iter()
            .zip(&smooth.normals)
            .filter(|(p, _)| p[0].abs() < 1.0e-5)
            .map(|(_, n)| *n)
            .collect::<Vec<_>>();
        assert_ne!(shared.len(), 0);
        for n in shared {
            assert!(n[0].abs() < 1.0e-4 && n[1] > 0.99, "shared ridge blends to +Y: {n:?}");
        }
    }

    #[test]
    fn negative_uvs_shift_non_negative_and_pbr_surface_is_built() {
        let mut snapshot = unit_cube();
        snapshot.texture = Some(std::sync::Arc::new(SnapshotTexture {
            path: String::new(),
            width: 2,
            height: 2,
            rgba: vec![200; 16],
        }));
        snapshot.face_uvs = vec![vec![[-0.4, 0.0], [0.6, 0.0], [0.6, 1.0], [-0.4, 1.0]]; 6];
        let mut vw = ViewerWorld::new();
        let state = ViewerState {
            doc: "cube",
            look: 1,
            snapshot: &snapshot,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial { base: [0.8, 0.2, 0.2], metallic: 0.9, roughness: 0.0 },
            channel: ViewChannel::Lit,
        };
        vw.sync(&state);
        assert_eq!(vw.world().objects.len(), 2);
        let DrawKind::Mesh { texcoords, surface, .. } = &vw.world().objects[1].kind else {
            panic!("expected mesh draw");
        };
        assert_eq!(texcoords.len(), 36);
        assert!(texcoords.iter().all(|uv| uv[0] >= 0.0), "negative U shifted above sentinel");
        let s = vw.world().surfaces[surface.expect("surface")];
        assert!(s.roughness >= MIN_ROUGHNESS, "roughness 0 clamped above unset sentinel");
        assert!((s.metallic - 0.9).abs() < 1.0e-5);
        assert_eq!(s.material_flags, MAT_BASE | MAT_PBR);
        assert!(vw.world().scene.lighting.direct.specular);
        assert!(!vw.world().scene.hdr.legacy_bytes);
        let mut off = state;
        off.solid = false;
        vw.sync(&off);
        assert_eq!(vw.world().objects.len(), 1, "solid off leaves only the hidden floor");
        let backdrop = vw.backdrop();
        assert_eq!(backdrop.objects.len(), 1);
        assert!(backdrop.objects[0].hidden);
        assert!(!backdrop.scene.lighting.direct.enabled && !backdrop.scene.lighting.cone.enabled);
    }

    fn write_solid_png(path: &Path, rgba: [u8; 4]) {
        let mut bgra = Vec::with_capacity(16);
        for _ in 0..4 {
            bgra.extend_from_slice(&[rgba[2], rgba[1], rgba[0], rgba[3]]);
        }
        std::fs::write(path, genos_debug::png::encode_png(2, 2, &bgra)).expect("write png");
    }

    #[test]
    fn sibling_pbr_maps_auto_discover_and_pack_color_and_normal_atlases() {
        let dir = std::env::temp_dir().join(format!(
            "genos-viewer-pbr-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ).replace(['(', ')'], ""));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let albedo_path = dir.join("hero_albedo.png");
        write_solid_png(&albedo_path, [200, 160, 120, 255]);
        write_solid_png(&dir.join("hero_normal.png"), [128, 192, 255, 255]);
        write_solid_png(&dir.join("hero_ao.png"), [128, 128, 128, 255]);
        write_solid_png(&dir.join("hero_roughness.png"), [90, 90, 90, 255]);
        write_solid_png(&dir.join("hero_metallic.png"), [210, 210, 210, 255]);

        let mut snapshot = unit_cube();
        snapshot.texture = Some(std::sync::Arc::new(SnapshotTexture {
            path: albedo_path.to_string_lossy().into_owned(),
            width: 2,
            height: 2,
            rgba: [200, 160, 120, 255].repeat(4),
        }));
        snapshot.face_uvs = vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]; 6];

        let mut vw = ViewerWorld::new();
        let state = ViewerState {
            doc: "hero",
            look: 1,
            snapshot: &snapshot,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
        };
        vw.sync(&state);
        let DrawKind::Mesh { surface, .. } = &vw.world().objects[1].kind else {
            panic!("expected mesh draw");
        };
        let surf = vw.world().surfaces[surface.expect("surface")];
        assert_eq!(
            surf.material_flags,
            MAT_BASE | MAT_PBR | MAT_ALPHA_METAL | MAT_NORMAL_ROUGH
        );
        assert!(surf.color[2] == 2 && surf.color[3] == 2);
        assert!(surf.normal[2] == 2 && surf.normal[3] == 2);
        assert_ne!(vw.world().color_atlas.key, 0);
        assert_ne!(vw.world().normal_atlas.key, 0);
        // Color atlas RGB is AO-darkened (< 200) and alpha holds metallic (~210).
        assert!(vw.world().color_atlas.rgba[0] < 180, "AO darkened red: {}", vw.world().color_atlas.rgba[0]);
        assert_eq!(vw.world().color_atlas.rgba[3], 210, "metallic stored in color alpha");
        // Normal atlas RGB holds tangent-space normal and alpha holds roughness (~90).
        assert_eq!(&vw.world().normal_atlas.rgba[..4], &[128, 192, 255, 90]);

        // Test channel inspection modes on the same PBR snapshot.
        for (channel, expected_rgb) in [
            (ViewChannel::Albedo, [200_u8, 160, 120]),
            (ViewChannel::Normal, [128, 192, 255]),
            (ViewChannel::Ao, [128, 128, 128]),
            (ViewChannel::Roughness, [90, 90, 90]),
        ] {
            let mut ch_state = state;
            ch_state.channel = channel;
            vw.sync(&ch_state);
            assert!(!vw.world().scene.lighting.direct.enabled, "{channel:?} disables direct lights");
            assert_eq!(vw.world().scene.lighting.ambient.mode, AmbientMode::Constant);
            assert_eq!(vw.world().scene.hdr.display, DisplayTransform::Legacy);
            assert_eq!(vw.world().normal_atlas.key, 0, "{channel:?} leaves normal atlas empty");
            assert_eq!(
                &vw.world().color_atlas.rgba[..3],
                &expected_rgb,
                "{channel:?} color atlas pixel mismatch"
            );
        }

        // Roughness without normal map sets MAT_FLAT_NORMAL | MAT_NORMAL_ROUGH.
        let mut rough_only = unit_cube();
        rough_only.face_uvs = vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]; 6];
        rough_only.roughness_map = Some(std::sync::Arc::new(SnapshotTexture {
            path: String::new(),
            width: 2,
            height: 2,
            rgba: [110, 110, 110, 255].repeat(4),
        }));
        vw.sync(&ViewerState {
            doc: "rough-only",
            look: 2,
            snapshot: &rough_only,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
        });
        let DrawKind::Mesh { surface, .. } = &vw.world().objects[1].kind else {
            panic!("expected mesh draw");
        };
        let surf = vw.world().surfaces[surface.expect("surface")];
        assert_eq!(
            surf.material_flags,
            MAT_BASE | MAT_PBR | MAT_FLAT_NORMAL | MAT_NORMAL_ROUGH
        );
        assert_eq!(&vw.world().normal_atlas.rgba[..4], &[128, 128, 255, 110]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
