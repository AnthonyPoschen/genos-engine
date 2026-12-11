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
    BoneDualQuat, Bounds, DrawKind, Object, Surface, World, MAT_ALPHA_METAL, MAT_BASE,
    MAT_FLAT_NORMAL, MAT_NORMAL_ROUGH, MAT_PBR, MAT_VIEWMODEL,
};
use genos_scene::{
    discover_sibling_maps, AmbientMode, Camera, DisplayTransform, ExposureMode, Floor, HdrSettings,
    Light, LightingPreset, LightingSettings, MeshSnapshot, OutputMode, Scene, Sky, SnapshotTexture,
    Vec3,
};

const STUDIO_SKY: [f32; 3] = [0.011, 0.013, 0.016];
/// The sky while aiming down a sight (`viewer_ads`).
const ADS_SKY: [f32; 3] = [0.30, 0.38, 0.50];
/// cos 55°: `genos_meshkernel::shade::HARD_EDGE_DEGREES`, the hard-edge rule the
/// mesh bake and the game draw share, so a baked normal map lights as baked.
const SMOOTH_COS: f32 = 0.573_576_45;
const MIN_ROUGHNESS: f32 = 0.04;
const STUDIO_AMBIENT_SKY: [f32; 3] = [0.30, 0.34, 0.42];
const STUDIO_AMBIENT_GROUND: [f32; 3] = [0.13, 0.12, 0.11];
const STUDIO_AMBIENT_INTENSITY: f32 = 2.4;
const MAX_CACHED_IMAGES: usize = 32;

type TexId = Option<(String, u32, u32)>;

/// One map set the shown faces read: its number, whether all its faces have
/// UVs, and its albedo, normal, AO, roughness and metallic maps.
type SetKey = (u16, bool, [TexId; 5]);

#[derive(Clone, Debug, PartialEq)]
struct MaterialKey {
    doc: String,
    solid: bool,
    gpu_skinned: bool,
    material: PreviewMaterial,
    channel: ViewChannel,
    /// The document's own maps and each held mesh's own: one surface each.
    sets: Vec<SetKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VertexColorSource {
    None,
    Mesh,
    Normals,
}

#[derive(Clone, Copy, Debug)]
struct CachedSurface {
    index: Option<usize>,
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
    material_key: Option<MaterialKey>,
    topology: Option<u64>,
    look: Option<u64>,
    /// The surface of each map set drawn, one mesh object each, in order.
    surfaces: Vec<(u16, CachedSurface)>,
    world: World,
    backdrop: World,
    camera: Camera,
    textures: BTreeMap<String, CachedTexture>,
    /// The weapon is placed for an aim (`viewer_ads`); leaving rebuilds it.
    aimed: bool,
}

/// The chart's flat colour: it marks the chart's objects for removal.
const CHART_MARK: [f32; 3] = [0.123, 0.456, 0.789];

fn is_chart(object: &Object) -> bool {
    matches!(&object.kind, DrawKind::Mesh { color, .. } if *color == CHART_MARK)
}

impl ViewerWorld {
    pub(crate) fn new() -> Self {
        Self {
            material_key: None,
            topology: None,
            look: None,
            surfaces: Vec::new(),
            world: empty_studio_world(),
            backdrop: empty_backdrop_world(),
            camera: Camera::opening(),
            textures: BTreeMap::new(),
            aimed: false,
        }
    }

    /// Aim through the sight `state.ads` names, after [`Self::sync`]: the
    /// camera at the eye, the weapon placed and squeezed round it, the test
    /// chart, and the optic's lens for the renderer. Returns the lens and a
    /// report line (or the reason it could not aim).
    pub(crate) fn aim(&mut self, state: &ViewerState<'_>, settings: &genos_scene::ScopeSettings) -> (Option<genos_render::scope::ScopeView>, Option<String>) {
        self.world.objects.retain(|o| !is_chart(o));
        let Some(ads) = state.ads.filter(|_| state.solid) else {
            if self.aimed {
                self.aimed = false;
                self.material_key = None;
            }
            return (None, None);
        };
        let eye = crate::viewer_ads::ADS_EYE;
        self.camera.set_pose(Vec3::new(eye[0], eye[1], eye[2]), 0.0, 0.0);
        let aim = match crate::viewer_ads::resolve(state.doc, ads, settings, &self.camera) {
            Ok(aim) => aim,
            Err(e) => return (None, Some(format!("ads: {e}"))),
        };
        self.aimed = true;
        // A daylight sky behind the chart, so the lens's image, its field stop
        // and the scope shadow read against it. Leaving rebuilds the studio.
        self.world.scene.sky = Some(Sky { color: ADS_SKY });
        self.camera.view_tan = aim.camera_tan;
        let squeeze = aim.scope.as_ref().map_or((1.0, 1.0), |s| s.squeeze(aim.camera_tan));
        let pose = genos_render::scope::viewmodel_pose(aim.place, &self.camera, squeeze);
        for object in self.world.objects.iter_mut().skip(1) {
            match &mut object.kind {
                DrawKind::Mesh { pose: p, .. } | DrawKind::SkinnedMesh { pose: p, .. } => *p = pose,
                DrawKind::Fixed(_) | DrawKind::Particles { .. } | DrawKind::Shader { .. } => {}
            }
            object.bounds = Bounds { center: [eye[0], eye[1], eye[2]], half: [4.0; 3] };
        }
        for surface in &mut self.world.surfaces {
            surface.material_flags |= MAT_VIEWMODEL;
        }
        if let Some((centre, right, up, half)) = aim.chart {
            let (vertices, colors) = crate::viewer_ads::chart_mesh(centre, right, up, half);
            self.world.objects.push(Object {
                hidden: false,
                affects_light: false,
                bounds: Bounds { center: [centre.x, centre.y, centre.z], half: [half * 2.0; 3] },
                kind: DrawKind::Mesh {
                    vertices,
                    normals: Vec::new(),
                    texcoords: Vec::new(),
                    color: CHART_MARK,
                    colors,
                    pose: genos_render::identity_pose(),
                    emission: [0.0; 3],
                    surface: None,
                },
            });
        }
        (aim.scope, Some(aim.report))
    }

    /// Empty world with no geometry or lighting passes, used when the CPU
    /// viewer overlay covers the full window so the main scene is not rendered.
    pub(crate) fn backdrop(&self) -> &World {
        &self.backdrop
    }

    /// Synchronize the GPU world and camera with `state`. Rebuilds PBR atlases
    /// only when the document, solid toggle, channel, material, or textures
    /// change; skinned animation ticks update only `world.skins[0]` (bone dual
    /// quaternions) while bind-pose vertices stay resident in the GPU pool.
    pub(crate) fn sync(&mut self, state: &ViewerState<'_>) {
        let gpu_skinned = use_gpu_skinning(state);
        let mat_key = MaterialKey {
            doc: state.doc.to_owned(),
            solid: state.solid,
            gpu_skinned,
            material: state.material,
            channel: state.channel,
            sets: set_keys(state.snapshot),
        };
        if self.material_key.as_ref() != Some(&mat_key) {
            let (world, surfaces) = self.build_world(state, &mat_key.sets, gpu_skinned);
            self.world = world;
            self.surfaces = surfaces;
            self.material_key = Some(mat_key);
            self.topology = Some(state.topology);
            self.look = Some(state.look);
        } else if self.topology != Some(state.topology) || (!gpu_skinned && self.look != Some(state.look)) {
            self.update_mesh_geometry(state, gpu_skinned);
            self.topology = Some(state.topology);
            self.look = Some(state.look);
        } else if self.look != Some(state.look) {
            self.update_skin_palette(state.snapshot);
            self.look = Some(state.look);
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

    /// A world with one mesh object per map set in `sets`, each with its own
    /// surface: the document's own maps and each held mesh's own.
    fn build_world(
        &mut self,
        state: &ViewerState<'_>,
        sets: &[SetKey],
        gpu_skinned: bool,
    ) -> (World, Vec<(u16, CachedSurface)>) {
        let mut world = if state.channel == ViewChannel::Lit {
            empty_studio_world()
        } else {
            empty_inspection_world()
        };
        let mut surfaces = Vec::new();
        if !state.solid || state.snapshot.faces.is_empty() {
            return (world, surfaces);
        }
        let positions = if gpu_skinned { state.rest_positions } else { &state.snapshot.positions };
        for &(set, has_uvs, _) in sets {
            let part = of_set(state.snapshot, set);
            let mesh = triangulate_snapshot(&part, positions, state.material, gpu_skinned);
            if mesh.vertices.is_empty() {
                continue;
            }
            let maps = self.resolve_maps(&part);
            let surface = build_channel_surface(&mut world, state, has_uvs, &maps);
            push_mesh_object(&mut world, mesh, surface, gpu_skinned);
            surfaces.push((set, surface));
        }
        if gpu_skinned {
            world.skins = vec![skin_palette_for(state.snapshot)];
        }
        (world, surfaces)
    }

    fn update_mesh_geometry(&mut self, state: &ViewerState<'_>, gpu_skinned: bool) {
        // Keep the hidden floor at index 0 and replace only the mesh objects.
        self.world.objects.truncate(1);
        if !state.solid || state.snapshot.faces.is_empty() {
            return;
        }
        let positions = if gpu_skinned { state.rest_positions } else { &state.snapshot.positions };
        if gpu_skinned {
            self.update_skin_palette(state.snapshot);
        }
        for &(set, surface) in &self.surfaces {
            let mesh = triangulate_snapshot(&of_set(state.snapshot, set), positions, state.material, gpu_skinned);
            if !mesh.vertices.is_empty() {
                push_mesh_object(&mut self.world, mesh, surface, gpu_skinned);
            }
        }
    }

    fn update_skin_palette(&mut self, snapshot: &MeshSnapshot) {
        let palette = skin_palette_for(snapshot);
        if self.world.skins.is_empty() {
            self.world.skins.push(palette);
        } else {
            self.world.skins[0] = palette;
        }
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
        let orm = siblings.orm.as_deref();
        let roughness = snapshot
            .roughness_map
            .as_deref()
            .map(|tex| self.load_channel_texture(tex, orm, 1))
            .or_else(|| {
                siblings
                    .roughness
                    .as_deref()
                    .and_then(|p| self.load_path(&p.to_string_lossy()))
            });
        let metallic = snapshot
            .metallic_map
            .as_deref()
            .map(|tex| self.load_channel_texture(tex, orm, 2))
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

    /// A roughness or metallic map. The snapshot takes those channels from
    /// the packed `<stem>_orm.png` at its own halved size (no path); here the
    /// ORM is read again at full size, so they line up texel for texel with
    /// the full-size colour and normal maps.
    fn load_channel_texture(&mut self, tex: &SnapshotTexture, orm: Option<&Path>, channel: usize) -> DecodedImage {
        if tex.path.is_empty() {
            if let Some(full) = orm.and_then(|p| self.load_path(&p.to_string_lossy())) {
                let mut rgba = Vec::with_capacity(full.rgba.len());
                for px in full.rgba.as_chunks::<4>().0 {
                    let v = px[channel.min(3)];
                    rgba.extend_from_slice(&[v, v, v, 255]);
                }
                return DecodedImage { width: full.width, height: full.height, rgba };
            }
        }
        self.load_full_texture(tex)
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
fn set_keys(snapshot: &MeshSnapshot) -> Vec<SetKey> {
    let tex_id = |tex: &Option<std::sync::Arc<SnapshotTexture>>| tex.as_deref().map(|t| (t.path.clone(), t.width, t.height));
    let mut uvs: BTreeMap<u16, bool> = BTreeMap::new();
    for (at, face) in snapshot.faces.iter().enumerate() {
        let complete = snapshot.face_uvs.get(at).is_some_and(|uv| uv.len() == face.len());
        let all = uvs.entry(snapshot.map_set_of(at)).or_insert(true);
        *all = *all && complete;
    }
    uvs.into_iter()
        .map(|(set, has_uvs)| {
            let maps = snapshot.maps(set);
            let ids = [tex_id(&maps.texture), tex_id(&maps.normal_map), tex_id(&maps.ao_map), tex_id(&maps.roughness_map), tex_id(&maps.metallic_map)];
            (set, has_uvs, ids)
        })
        .collect()
}

fn use_gpu_skinning(state: &ViewerState<'_>) -> bool {
    let s = state.snapshot;
    !s.has_correctives
        && !s.bones.is_empty()
        && s.skin_influences.len() == state.rest_positions.len()
        && !state.rest_positions.is_empty()
}

fn skin_palette_for(snapshot: &MeshSnapshot) -> Vec<BoneDualQuat> {
    if snapshot.bone_dual_quats.len() == snapshot.bones.len() && !snapshot.bone_dual_quats.is_empty()
    {
        snapshot
            .bone_dual_quats
            .iter()
            .map(|&[real, dual]| BoneDualQuat { real, dual })
            .collect()
    } else {
        vec![BoneDualQuat::IDENTITY; snapshot.bones.len().max(1)]
    }
}

fn push_mesh_object(world: &mut World, mesh: Triangulated, surface: CachedSurface, gpu_skinned: bool) {
    let mut bounds = bounds_of(&mesh.vertices);
    if gpu_skinned {
        // Pad skeletal bounds so posed limbs/weapons stay inside frustum culling.
        bounds.half = bounds.half.map(|h| h * 2.0 + 0.5);
    }
    let vertex_colors = match surface.color_source {
        VertexColorSource::None => Vec::new(),
        VertexColorSource::Mesh => mesh.colors,
        VertexColorSource::Normals => normals_as_linear_colors(&mesh.normals),
    };
    let texcoords = if surface.textured { mesh.texcoords } else { Vec::new() };
    let kind = if gpu_skinned {
        DrawKind::SkinnedMesh {
            vertices: mesh.vertices,
            normals: mesh.normals,
            texcoords,
            color: surface.flat_color,
            colors: vertex_colors,
            joints: mesh.joints,
            weights: mesh.weights,
            pose: genos_render::identity_pose(),
            emission: [0.0; 3],
            surface: surface.index,
            skin: 0,
            // The viewer skins from the worn rest pose it is given, and filters hidden faces.
            morph: Vec::new(),
            hidden: Vec::new(),
        }
    } else {
        DrawKind::Mesh {
            vertices: mesh.vertices,
            normals: mesh.normals,
            texcoords,
            color: surface.flat_color,
            colors: vertex_colors,
            pose: genos_render::identity_pose(),
            emission: [0.0; 3],
            surface: surface.index,
        }
    };
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds,
        kind,
    });
}

fn plain_surface(
    world: &mut World,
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

fn build_channel_surface(
    world: &mut World,
    state: &ViewerState<'_>,
    has_uvs: bool,
    maps: &ResolvedMaps,
) -> CachedSurface {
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
                color_source: if textured { VertexColorSource::None } else { VertexColorSource::Mesh },
            }
        }
        ViewChannel::Lit => {
            plain_surface(world, roughness, metallic, state.material.base, VertexColorSource::Mesh)
        }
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
                color_source: if textured { VertexColorSource::None } else { VertexColorSource::Mesh },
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
                color_source: if textured { VertexColorSource::None } else { VertexColorSource::Normals },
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
    let srgb_to_lin: [f32; 256] =
        std::array::from_fn(|i| srgb_to_linear(f32::from(u8::try_from(i).unwrap_or(0)) / 255.0));
    let lin_to_srgb: Vec<u8> = (0..=4096_u16)
        .map(|i| linear_to_srgb_u8(f32::from(i) / 4096.0))
        .collect();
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
                    let lin = srgb_to_lin[usize::from(*channel)] * ao_val;
                    *channel = lin_to_srgb[unit_to_lut_index(lin)];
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

fn unit_to_lut_index(v: f32) -> usize {
    // Adding 2^23 aligns the significand to integer units with round-to-nearest-even.
    let biased = v.clamp(0.0, 1.0) * 4096.0 + 8_388_608.0;
    usize::try_from(biased.to_bits() & 0x1FFF).unwrap_or(4096).min(4096)
}

fn quantize_u8(s: f32) -> u8 {
    let biased = s.clamp(0.0, 1.0) * 255.0 + 8_388_608.0;
    u8::try_from(biased.to_bits() & 0xFF).unwrap_or(255)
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
    // Metals reflect the sky and ground halves of the hemisphere fill.
    lighting.ambient.specular = true;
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
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
}

fn snapshot_has_uvs(snapshot: &MeshSnapshot) -> bool {
    !snapshot.face_uvs.is_empty()
        && snapshot.face_uvs.len() == snapshot.faces.len()
        && snapshot
            .faces
            .iter()
            .zip(&snapshot.face_uvs)
            .all(|(face, uvs)| uvs.len() == face.len())
}

fn push_tri(
    out: &mut Triangulated,
    tri_pos: [[f32; 3]; 3],
    tri_norm: [[f32; 3]; 3],
    tri_uv: Option<[[f32; 2]; 3]>,
    face_color: Option<[f32; 3]>,
    tri_skin: Option<[([u16; 4], [f32; 4]); 3]>,
) {
    let edge1 = sub(tri_pos[1], tri_pos[0]);
    let edge2 = sub(tri_pos[2], tri_pos[0]);
    if length_sq(cross(edge1, edge2)) <= 1.0e-18 {
        return;
    }
    let shift_u = tri_uv.map_or(0.0, |uvs| {
        let min_u = uvs[0][0].min(uvs[1][0]).min(uvs[2][0]);
        if min_u < 0.0 { (-min_u).ceil() } else { 0.0 }
    });
    for slot in 0..3 {
        out.vertices.push(tri_pos[slot]);
        out.normals.push(tri_norm[slot]);
        if let Some(uvs) = tri_uv {
            out.texcoords.push([uvs[slot][0] + shift_u, uvs[slot][1]]);
        }
        if let Some(color) = face_color {
            out.colors.push(color);
        }
        if let Some(skin) = tri_skin {
            out.joints.push(skin[slot].0);
            out.weights.push(skin[slot].1);
        }
    }
}

fn skin_at(snapshot: &MeshSnapshot, idx: usize) -> ([u16; 4], [f32; 4]) {
    snapshot.skin_influences.get(idx).copied().unwrap_or(([0; 4], [0.0; 4]))
}

fn triangulate_snapshot(
    snapshot: &MeshSnapshot,
    positions: &[[f32; 3]],
    material: PreviewMaterial,
    gpu_skinned: bool,
) -> Triangulated {
    let face_normals = compute_face_normals(snapshot, positions);
    let vertex_faces = build_vertex_faces(snapshot, positions, &face_normals);
    let has_uvs = snapshot_has_uvs(snapshot);
    let has_colors = snapshot.face_colors.iter().any(Option::is_some);
    let est = snapshot.faces.len().saturating_mul(6);
    let mut out = Triangulated {
        vertices: Vec::with_capacity(est),
        normals: Vec::with_capacity(est),
        texcoords: if has_uvs { Vec::with_capacity(est) } else { Vec::new() },
        colors: if has_colors { Vec::with_capacity(est) } else { Vec::new() },
        joints: if gpu_skinned { Vec::with_capacity(est) } else { Vec::new() },
        weights: if gpu_skinned { Vec::with_capacity(est) } else { Vec::new() },
    };
    let mut poly_points: Vec<[f64; 3]> = Vec::new();
    let mut poly_normals: Vec<[f32; 3]> = Vec::new();
    for (face_index, face) in snapshot.faces.iter().enumerate() {
        let len = face.len();
        if len < 3 {
            continue;
        }
        let face_normal = face_normals[face_index];
        let face_color = has_colors.then(|| {
            snapshot.face_colors.get(face_index).copied().flatten().unwrap_or(material.base)
        });
        let face_uvs = has_uvs.then(|| snapshot.face_uvs.get(face_index)).flatten();
        if len == 3 || len == 4 {
            let (mut pos_buf, mut norm_buf, mut idx_buf) = ([[0.0_f32; 3]; 4], [[0.0_f32; 3]; 4], [0_usize; 4]);
            let valid = (0..len).all(|k| {
                let Some((idx, &p)) = usize::try_from(face[k]).ok().and_then(|i| Some((i, positions.get(i)?))) else {
                    return false;
                };
                idx_buf[k] = idx;
                pos_buf[k] = p;
                norm_buf[k] = smooth_normal(&vertex_faces, idx, face_normal);
                true
            });
            if !valid {
                continue;
            }
            let tris: &[[usize; 3]] = if len == 3 { &[[0, 1, 2]] } else { &[[0, 1, 2], [0, 2, 3]] };
            for &[a, b, c] in tris {
                let tri_uv = face_uvs.map(|uvs| [uvs[a], uvs[b], uvs[c]]);
                let tri_skin = gpu_skinned.then(|| [skin_at(snapshot, idx_buf[a]), skin_at(snapshot, idx_buf[b]), skin_at(snapshot, idx_buf[c])]);
                push_tri(&mut out, [pos_buf[a], pos_buf[b], pos_buf[c]], [norm_buf[a], norm_buf[b], norm_buf[c]], tri_uv, face_color, tri_skin);
            }
            continue;
        }
        poly_points.clear();
        poly_normals.clear();
        if face.iter().any(|&corner| {
            let Some((idx, &p)) = usize::try_from(corner).ok().and_then(|i| Some((i, positions.get(i)?))) else {
                return true;
            };
            poly_points.push([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
            poly_normals.push(smooth_normal(&vertex_faces, idx, face_normal));
            false
        }) {
            continue;
        }
        for [a, b, c] in genos_workbench::triangulate(&poly_points) {
            let tri_idx = [a, b, c].map(|k| usize::try_from(face[k]).unwrap_or(0));
            let tri_pos = tri_idx.map(|i| positions[i]);
            let tri_uv = face_uvs.map(|uvs| [uvs[a], uvs[b], uvs[c]]);
            let tri_skin = gpu_skinned.then(|| tri_idx.map(|i| skin_at(snapshot, i)));
            push_tri(&mut out, tri_pos, [poly_normals[a], poly_normals[b], poly_normals[c]], tri_uv, face_color, tri_skin);
        }
    }
    out
}

fn compute_face_normals(snapshot: &MeshSnapshot, positions: &[[f32; 3]]) -> Vec<[f32; 3]> {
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
                let (Some(a), Some(b)) = (positions.get(ai), positions.get(bi))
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
    positions: &[[f32; 3]],
    face_normals: &[[f32; 3]],
) -> Vec<Vec<([f32; 3], f32)>> {
    let mut table = vec![Vec::new(); positions.len()];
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
                positions.get(pi),
                positions.get(ci),
                positions.get(ni),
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
        let tri = triangulate_snapshot(&cube, &cube.positions, PreviewMaterial::default(), false);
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
        let smooth = triangulate_snapshot(&bent, &bent.positions, PreviewMaterial::default(), false);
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
            topology: 1,
            rest_positions: &snapshot.positions,
            snapshot: &snapshot,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial { base: [0.8, 0.2, 0.2], metallic: 0.9, roughness: 0.0 },
            channel: ViewChannel::Lit,
            ads: None,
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
            topology: 1,
            rest_positions: &snapshot.positions,
            snapshot: &snapshot,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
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
            topology: 1,
            rest_positions: &rough_only.positions,
            snapshot: &rough_only,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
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

    #[test]
    fn pose_tick_updates_geometry_without_rebuilding_pbr_atlases() {
        let mut snap = unit_cube();
        snap.face_uvs = vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]; 6];
        snap.roughness_map = Some(std::sync::Arc::new(SnapshotTexture {
            path: String::new(),
            width: 2,
            height: 2,
            rgba: [110, 110, 110, 255].repeat(4),
        }));
        let mut vw = ViewerWorld::new();
        vw.sync(&ViewerState {
            doc: "anim-cube",
            look: 1,
            topology: 1,
            rest_positions: &snap.positions,
            snapshot: &snap,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
        });
        let prev_color_key = vw.world().color_atlas.key;
        let prev_normal_key = vw.world().normal_atlas.key;
        let mut posed = snap.clone();
        posed.positions[0][1] += 0.5;
        vw.sync(&ViewerState {
            doc: "anim-cube",
            look: 2,
            topology: 1,
            rest_positions: &snap.positions,
            snapshot: &posed,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
        });
        assert_eq!(vw.world().color_atlas.key, prev_color_key);
        assert_eq!(vw.world().normal_atlas.key, prev_normal_key);
        let DrawKind::Mesh { vertices, .. } = &vw.world().objects[1].kind else {
            panic!("expected posed mesh draw");
        };
        assert!(vertices.iter().any(|v| (v[1] - 0.5).abs() < 1e-5));
    }

    #[test]
    fn skinned_pose_tick_updates_only_bone_palette_and_keeps_vertices_resident() {
        let mut snap = unit_cube();
        snap.bones.push(genos_scene::SnapshotBone {
            name: "root".into(),
            head: [0.0, 0.0, 0.0],
            tail: Some([0.0, 1.0, 0.0]),
            parent: None,
        });
        snap.skin_influences = vec![([0, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]); snap.positions.len()];
        let rest = snap.positions.clone();
        let mut vw = ViewerWorld::new();
        vw.sync(&ViewerState {
            doc: "skinned-cube",
            look: 1,
            topology: 1,
            rest_positions: &rest,
            snapshot: &snap,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
        });
        let DrawKind::SkinnedMesh { vertices, skin, .. } = &vw.world().objects[1].kind else {
            panic!("expected GPU-skinned draw");
        };
        assert_eq!(*skin, 0);
        let verts_ptr = vertices.as_ptr();
        assert_eq!(vw.world().skins[0], vec![BoneDualQuat::IDENTITY]);

        // Advance clip pose (look changes, topology stays 1): vertices buffer pointer must stay
        // identical (zero re-triangulation) while world.skins[0] gets the new dual quaternion.
        let moved_dq = [[0.0, 0.0, 0.0, 1.0], [0.0, 0.5, 0.0, 0.0]];
        snap.bone_dual_quats = vec![moved_dq];
        vw.sync(&ViewerState {
            doc: "skinned-cube",
            look: 2,
            topology: 1,
            rest_positions: &rest,
            snapshot: &snap,
            camera: OrbitCamera::new(),
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
        });
        let DrawKind::SkinnedMesh { vertices: after_verts, .. } = &vw.world().objects[1].kind else {
            panic!("expected GPU-skinned draw");
        };
        assert_eq!(after_verts.as_ptr(), verts_ptr, "bind-pose vertex buffer must stay resident");
        assert_eq!(vw.world().skins[0][0].dual, [0.0, 0.5, 0.0, 0.0]);
    }

    /// What the open viewer shows: the map sets of its shown faces and their count.
    fn shown_sets(editor: &genos_editor_dock::Editor) -> (Vec<u16>, usize) {
        let state = editor.viewer_state().expect("the viewer is open");
        (state.snapshot.map_sets(), state.snapshot.faces.len())
    }

    #[test]
    fn the_viewer_draws_the_test_rifle_attachments_on_both_paths_and_a_switch_changes_them() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = std::fs::read_to_string(root.join("assets/test/meshes/test_rifle.json")).expect("the test rifle");
        if text.starts_with("version https://git-lfs") {
            return;
        }
        // The test rifle with a second muzzle option to switch to.
        let muzzle = r#""5199baf36c569e92"},"clip_sets":[]}]"#;
        let long = r#""5199baf36c569e92"},"clip_sets":[]},{"name":"long","mesh":{"path":"assets/test/meshes/test_rifle/test_rail_side.json"},"clip_sets":[]}]"#;
        assert!(text.contains(muzzle), "the fixture's muzzle option");
        let dir = std::env::temp_dir().join(format!("genos-viewer-held-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("viewer_held_rifle.json");
        std::fs::write(&file, text.replacen(muzzle, long, 1)).expect("write");
        let mut editor = genos_editor_dock::Editor::new();
        editor.set_viewport([1280.0, 720.0]);
        editor.set_mesh_source(crate::MESH_SOURCE);
        let call = |editor: &mut genos_editor_dock::Editor, request: &str| editor.viewer_call(&genos_json::parse(request).expect("json")).expect(request);
        let opened = call(&mut editor, &format!(r#"{{"do":"open_file","path":"{}"}}"#, file.display()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(opened.get("shown_map_sets").and_then(genos_json::Value::as_i64), Some(6), "the rifle and its five attachments: {opened:?}");
        let (before, faces_before) = shown_sets(&editor);
        assert_eq!(before.len(), 6, "the rifle's own faces and one set per default attachment: {before:?}");
        // The GPU path: one mesh object (after the hidden floor) per map set, each its own surface.
        let mut gpu = ViewerWorld::new();
        gpu.sync(&editor.viewer_state().expect("state"));
        assert_eq!(gpu.world().objects.len(), 7, "the floor, the rifle and five attachments");
        let surfaces: std::collections::BTreeSet<Option<usize>> = gpu.surfaces.iter().map(|(_, s)| s.index).collect();
        assert_eq!(surfaces.len(), 6, "each draws with its own surface");
        // Switch the muzzle: the other attachment is drawn, the default is not.
        let switched = call(&mut editor, r#"{"do":"viewer_view","wear":{"muzzle":"long"}}"#);
        let wearing = switched.get("slots").and_then(genos_json::Value::as_array).and_then(|s| s.iter().find(|s| s.get("name").and_then(genos_json::Value::as_str) == Some("muzzle"))).and_then(|s| s.get("wearing")).and_then(genos_json::Value::as_str);
        assert_eq!(wearing, Some("long"));
        let (after, faces_after) = shown_sets(&editor);
        assert_eq!(after.len(), 6);
        assert_ne!(after, before, "the muzzle's map set is another one");
        assert_ne!(faces_after, faces_before, "the long option has another face count than the default muzzle");
        gpu.sync(&editor.viewer_state().expect("state"));
        assert_eq!(gpu.world().objects.len(), 7);
        let drawn: Vec<u16> = gpu.surfaces.iter().map(|(set, _)| *set).collect();
        assert_eq!(drawn, after, "the GPU draws the switched attachment");
        call(&mut editor, r#"{"do":"close_viewer"}"#);
    }
}
