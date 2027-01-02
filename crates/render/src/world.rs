#![expect(
    clippy::must_use_candidate,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "TODO(lint-2026-10-14): pre-existing wildcard match. docs/LINT_RULES.md"
)]

//! What the renderer can draw, and what it may skip on screen.
//!
//! Fixed parts are the authored floor, walls, and solids. A mesh can move by
//! replacing its pose. Particles are cards. A card can face the camera, sit at
//! an angle, take world light, emit light, and show one texture-map frame.
//! A shader is either a mesh-space grid, optionally displaced by a height map,
//! or a screen-space pass.

mod grass_cover;
mod weather;

use genos_math::Mat4;
use genos_scene::{Scene, SceneHandle, Shape, Solid, Vec3};

/// Axis-aligned box in world space. Y is up.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub center: [f32; 3],
    pub half: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderSpace {
    Mesh,
    Screen,
}

#[derive(Clone, Debug)]
pub struct Displacement {
    pub width: u32,
    pub height: u32,
    pub heights: Vec<u8>,
    pub origin: [f32; 3],
    pub scale: [f32; 3],
}

#[derive(Clone, Debug)]
pub enum FixedPart {
    Floor,
    /// The roof over the floor footprint, when the scene has one.
    Ceiling,
    Wall(usize),
    Solid(usize),
}

/// One frame rectangle in a particle image. The origin is the top-left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParticleFrame {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Pixels a particle card can show. `frames` play in order for `frame_seconds` each.
#[derive(Clone, Debug)]
pub struct ParticleImage {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA8. The length is `width * height * 4`.
    pub pixels: Vec<u8>,
    pub frames: Vec<ParticleFrame>,
    pub frame_seconds: f32,
}

/// One shelf-packed RGBA8 image the material shaders sample.
///
/// `key` is 0 when the atlas is empty. A non-empty atlas never uses key 0.
#[derive(Clone, Debug, Default)]
pub struct MaterialAtlas {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA8, length `width * height * 4`. Top to bottom.
    /// Empty when [`Self::block_format`] is a block format.
    pub rgba: crate::AtlasPixels,
    pub key: u64,
    /// `VkFormat`. 0 is RGBA8 in `rgba`. 146 is BC7 sRGB, 141 is BC5.
    pub block_format: u32,
    /// Prebuilt mips, finest first. Block bytes, not RGBA. The streamer copies
    /// these and does not filter them (ADR 0035).
    pub block_mips: Vec<crate::material_stream::MipLevel>,
}

impl MaterialAtlas {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        let mut atlas = Self {
            width,
            height,
            rgba: rgba.into(),
            key: 0,
            block_format: 0,
            block_mips: Vec::new(),
        };
        atlas.rehash();
        atlas
    }

    pub(crate) fn rehash(&mut self) {
        self.rehash_pages(&mut Vec::new());
    }

    fn rehash_pages(&mut self, pages: &mut Vec<Option<u64>>) {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        if self.width == 0
            || self.height == 0
            || (self.rgba.is_empty() && self.block_mips.is_empty())
        {
            self.key = 0;
            return;
        }
        let mut hasher = DefaultHasher::new();
        self.width.hash(&mut hasher);
        self.height.hash(&mut hasher);
        self.block_format.hash(&mut hasher);
        // Hash page contents independently so refilling a shelf in the middle
        // of a large world never invalidates the digest of every later row.
        pages.resize(self.rgba.len().div_ceil(HASH_PAGE_BYTES), None);
        for (bytes, key) in self.rgba.chunks(HASH_PAGE_BYTES).zip(pages) {
            let hash = key.get_or_insert_with(|| {
                let mut page = DefaultHasher::new();
                bytes.hash(&mut page);
                page.finish()
            });
            hash.hash(&mut hasher);
        }
        for mip in &self.block_mips {
            mip.width.hash(&mut hasher);
            mip.height.hash(&mut hasher);
            mip.rgba.hash(&mut hasher);
        }
        let key = hasher.finish();
        self.key = if key == 0 { 1 } else { key };
    }
}

/// G-buffer material flag: rgb is base colour, readers apply `(1 − metallic)`.
pub const MAT_BASE: u32 = 1;
/// Colour-atlas alpha is metallic (opaque materials with a metallic-roughness map).
pub const MAT_ALPHA_METAL: u32 = 2;
/// Normal-atlas alpha is roughness.
pub const MAT_NORMAL_ROUGH: u32 = 4;
/// Normal atlas is a flat normal plus roughness. Do not perturb.
pub const MAT_FLAT_NORMAL: u32 = 8;
/// glTF PBR surface: albedo already carries physical diffuse reflectance (`1 / pi` BRDF).
pub const MAT_PBR: u32 = 16;
/// A weapon or an attachment the firer holds: a scope's portal cuts it
/// (`scope_portal.glsl`).
pub const MAT_VIEWMODEL: u32 = 32;
/// Upward-wound heightfield with an optional repeating detail map over its vertex albedo.
pub const MAT_TERRAIN: u32 = 1 << 24;
/// Use the column's pavement reservoir outside the metre-scale runoff survey.
pub const MAT_PAVEMENT: u32 = 1 << 31;
/// Opaque material with linear height in the colour texture's alpha.
pub const MAT_DETAIL_HEIGHT: u32 = 1 << 27;

// Height and finish layers are mutually exclusive. Leave 8..15 for occlusion.
const HEIGHT_BITS: u32 = (255 << 16) | (3 << 28);

impl Surface {
    pub fn set_height_span_mm(&mut self, span: u16) {
        let mm = u32::from(span.clamp(1, 1000));
        self.material_flags = (self.material_flags & !HEIGHT_BITS) | MAT_DETAIL_HEIGHT
            | ((mm & 255) << 16) | ((mm >> 8) << 28);
    }

    #[must_use]
    pub fn height_span_mm(&self) -> u16 {
        let flags = self.material_flags;
        let mm = ((flags >> 16) & 255) | ((flags >> 28) & 3) << 8;
        match u16::try_from(mm) {
            Ok(span @ 1..=1000) => span,
            _ => genos_load::PbrMaterial::DEFAULT_HEIGHT_SPAN_MM,
        }
    }
}

/// Optical properties of a single thin sheet. Tint comes from the mesh color.
#[derive(Clone, Copy, Debug)]
pub struct Glass {
    pub opacity: f32,
    pub ior: f32,
    pub thickness_mm: f32,
}

impl Glass {
    /// The glTF alpha factor specifies opacity for 4 mm of glass.
    #[must_use]
    pub fn pane(opacity: f32) -> Self {
        Self { opacity, ior: 1.5, thickness_mm: 4.0 }
    }

    pub(crate) fn effective_opacity(self) -> f32 {
        let transmission = 1.0 - self.opacity.clamp(0.0, 1.0);
        1.0 - transmission.powf(self.thickness_mm.max(0.0) / 4.0)
    }
}

/// A rectangle in a [`MaterialAtlas`], in texels. `w == 0` means no texture.
#[derive(Clone, Copy, Debug, Default)]
pub struct Surface {
    pub glass: Option<Glass>,
    pub mirror: bool,
    pub color: [u32; 4],
    pub normal: [u32; 4],
    /// Discard below this alpha. 0 keeps the whole surface.
    pub cutoff: f32,
    /// Percentage of available drainage for opaque pavement.
    pub drain_percent: u8,
    pub two_sided: bool,
    /// Roughness factor used when the normal atlas does not carry roughness.
    pub roughness: f32,
    /// Metallic factor used when the colour atlas alpha is not metallic.
    pub metallic: f32,
    /// [`MAT_BASE`], [`MAT_ALPHA_METAL`], [`MAT_NORMAL_ROUGH`], [`MAT_FLAT_NORMAL`], [`MAT_PBR`], [`MAT_TERRAIN`].
    pub material_flags: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct MeshOcclusion {
    pub rect: [u16; 4],
    /// Empty reuses the mesh's primary coordinates.
    pub texcoords: Vec<[f32; 2]>,
    pub strength: u8,
    pub vertex_key: u64,
}

/// Dual quaternion `(real, dual)` for one skinned bone on the GPU (32 bytes, std430).
/// `real` is `[x, y, z, w]` unit rotation quaternion; `dual` is `[x, y, z, w]`
/// translation half-product `0.5 * (t_quat * real)`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneDualQuat {
    pub real: [f32; 4],
    pub dual: [f32; 4],
}

impl BoneDualQuat {
    pub const IDENTITY: Self = Self {
        real: [0.0, 0.0, 0.0, 1.0],
        dual: [0.0, 0.0, 0.0, 0.0],
    };
}

#[derive(Clone, Debug)]
pub enum DrawKind {
    Fixed(FixedPart),
    Terrain {
        patch: crate::TerrainPatch,
        surface: usize,
        /// Zero selects the fine surface. One selects the coarse surface.
        blend: f32,
    },
    Mesh {
        /// Placements share the four corner arrays. Use `Arc::make_mut` for local edits.
        vertices: std::sync::Arc<Vec<[f32; 3]>>,
        /// Object-space normals, one per vertex. Empty means a flat face normal.
        normals: std::sync::Arc<Vec<[f32; 3]>>,
        /// Texture coordinates, one per vertex. Empty means the vertex albedo.
        texcoords: std::sync::Arc<Vec<[f32; 2]>>,
        color: [f32; 3],
        /// Albedo of each vertex, one per vertex. Empty means `color` on
        /// every vertex. A textured surface ignores it.
        colors: std::sync::Arc<Vec<[f32; 3]>>,
        pose: [f32; 16],
        /// Emitted light (linear). Only GI draws it.
        emission: [f32; 3],
        /// Index into [`World::surfaces`]. `None` is a flat colour.
        surface: Option<usize>,
    },
    /// GPU Dual-Quaternion skinned mesh. Bind-pose geometry stays resident in the
    /// vertex pool across animation frames. Instances share immutable bind-pose
    /// arrays and update their own palette in [`World::skins`].
    SkinnedMesh {
        vertices: std::sync::Arc<[[f32; 3]]>,
        normals: std::sync::Arc<[[f32; 3]]>,
        texcoords: std::sync::Arc<[[f32; 2]]>,
        color: [f32; 3],
        colors: std::sync::Arc<[[f32; 3]]>,
        /// Four bone indices per vertex into `World::skins[skin]`.
        joints: std::sync::Arc<[[u16; 4]]>,
        /// Four bone weights per vertex (normalized on GPU).
        weights: std::sync::Arc<[[f32; 4]]>,
        pose: [f32; 16],
        emission: [f32; 3],
        surface: Option<usize>,
        /// Index into [`World::skins`] holding this instance's bone dual quaternions.
        skin: usize,
        /// Bind-pose offsets, one per vertex, added before DQS skinning: the
        /// equipped slot options' slot shapes (`docs/systems/slot-hides-and-shapes.md`).
        /// Empty adds nothing. A change uploads the bind pose once; the
        /// palette alone changes per frame.
        morph: Vec<[f32; 3]>,
        /// Triangle ranges `[first, end)` the draw skips: the regions the
        /// equipped options hide. The bind pose stays resident; a change only
        /// records the draw again.
        hidden: Vec<[u32; 2]>,
    },
    Particles {
        points: Vec<[f32; 3]>,
        /// Age in seconds, one entry per point. A missing age is zero.
        ages: Vec<f32>,
        /// Base albedo. The shade path multiplies this. It is not a built-in flame color.
        color: [f32; 3],
        size: f32,
        /// Light added to the ground fire term. Zero leaves that term unchanged.
        emission: [f32; 3],
        /// Extinction of each point as one fog card. Zero draws a card per point.
        density: f32,
        /// When true, world light multiplies `color`. When false, the card keeps `color`.
        lit: bool,
        /// When true, the card normal points at the eye. `angle` is then unused.
        face_camera: bool,
        /// Radians of yaw away from the camera when `face_camera` is false.
        angle: f32,
        image: Option<ParticleImage>,
    },
    Shader {
        space: ShaderSpace,
        displacement: Option<Displacement>,
        color: [f32; 3],
    },
}

#[derive(Clone, Debug)]
pub struct Object {
    pub hidden: bool,
    /// Include the object in the analytic lighting scene. Terrain and
    /// registered landscape meshes supply their own shadows and bounce.
    pub affects_light: bool,
    pub bounds: Bounds,
    pub kind: DrawKind,
}

impl Object {
    /// Bounds of the object as the scene holds it now. A floor, wall or solid follows
    /// edits to `World::scene` (a game may move or turn a solid every frame); other
    /// kinds keep `bounds`, which the game updates with the pose.
    pub fn live_bounds(&self, scene: &Scene) -> Bounds {
        match &self.kind {
            DrawKind::Fixed(part) => fixed_bounds(scene, part).unwrap_or(self.bounds),
            _ => self.bounds,
        }
    }
}

/// World box of one authored part. A raised wall starts at its base; a turned square
/// solid covers its turned corners.
pub fn fixed_bounds(scene: &Scene, part: &FixedPart) -> Option<Bounds> {
    match part {
        FixedPart::Floor => {
            let half_x = scene.floor.half_x;
            let half_z = scene.floor.half_z;
            let place = scene.floor_translation();
            Some(Bounds {
                center: [place.x, place.y, place.z],
                half: [half_x, 0.5, half_z],
            })
        }
        FixedPart::Ceiling => {
            let half_x = scene.floor.half_x;
            let half_z = scene.floor.half_z;
            let height = scene.ceiling.as_ref()?.height;
            let place = scene.floor_translation();
            Some(Bounds {
                center: [place.x, height, place.z],
                half: [half_x, 0.05, half_z],
            })
        }
        FixedPart::Wall(index) => {
            let wall = scene.wall_at(*index).cloned()?;
            let handle = scene.wall_handle(*index)?;
            let half = [wall.half_x, wall.height * 0.5, wall.half_z];
            let offset = Vec3::new(0.0, wall.base + wall.height * 0.5, 0.0);
            Some(posed_bounds(scene, handle, offset, half))
        }
        FixedPart::Solid(index) => {
            let solid = scene.solid_at(*index).cloned()?;
            let handle = scene.solid_handle(*index)?;
            let half = solid.size * 0.5;
            let extent = [half, solid.height * 0.5, half];
            let offset = Vec3::new(0.0, solid.height * 0.5, 0.0);
            Some(posed_bounds(scene, handle, offset, extent))
        }
    }
}

/// Half width on X and on Z of the ground box around a solid.
///
/// `yaw` is the yaw about +Y taken from the world matrix. A square's corners
/// reach `half * (|cos| + |sin|)`.
pub fn solid_reach(solid: &Solid, yaw: f32) -> f32 {
    let half = solid.size * 0.5;
    match solid.shape {
        Shape::Circle => half,
        Shape::Square => half * (yaw.cos().abs() + yaw.sin().abs()),
    }
}

/// Column-major model for an analytic box or cylinder: the object's world
/// matrix, then `offset` in local metres from the geometry origin (the base).
/// Authored sizes stay on the source; scale lives in the matrix.
#[must_use]
pub fn analytic_model(scene: &Scene, handle: SceneHandle, offset: Vec3) -> [f32; 16] {
    (scene.world_matrix(handle) * Mat4::from_translation(offset)).cols
}

/// Axis-aligned world bounds of the local box `offset ± half` after the world matrix.
#[must_use]
pub fn posed_bounds(scene: &Scene, handle: SceneHandle, offset: Vec3, half: [f32; 3]) -> Bounds {
    let matrix = scene.world_matrix(handle);
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for dx in [-half[0], half[0]] {
        for dy in [-half[1], half[1]] {
            for dz in [-half[2], half[2]] {
                let p =
                    matrix.transform_point(Vec3::new(offset.x + dx, offset.y + dy, offset.z + dz));
                min[0] = min[0].min(p.x);
                min[1] = min[1].min(p.y);
                min[2] = min[2].min(p.z);
                max[0] = max[0].max(p.x);
                max[1] = max[1].max(p.y);
                max[2] = max[2].max(p.z);
            }
        }
    }
    Bounds {
        center: [
            f32::midpoint(min[0], max[0]),
            f32::midpoint(min[1], max[1]),
            f32::midpoint(min[2], max[2]),
        ],
        half: [
            0.5 * (max[0] - min[0]),
            0.5 * (max[1] - min[1]),
            0.5 * (max[2] - min[2]),
        ],
    }
}

/// A planar mirror, a portal opening, or a water surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReflectorKind {
    Mirror,
    Portal,
    Water,
}

/// One reflector the frame may draw. An empty list leaves the picture alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reflector {
    pub kind: ReflectorKind,
    pub origin: [f32; 3],
    pub normal: [f32; 3],
    /// Where a portal opens. Mirrors and water leave this at zero.
    pub portal_to: [f32; 3],
    /// Column-major orthonormal basis of the opening. Identity for a mirror.
    pub from_basis: [f32; 9],
    /// Column-major orthonormal basis of the destination.
    pub to_basis: [f32; 9],
    /// Tangent of the window quad. A zero vector is derived from the normal.
    pub tangent: [f32; 3],
    pub bitangent: [f32; 3],
    pub half_u: f32,
    pub half_v: f32,
    /// Colour written when the view is refused or the reflection misses.
    pub albedo: [f32; 3],
    /// Window pixels `x, y, w, h`. `w == 0` means the whole window.
    pub scissor: [u32; 4],
}

impl Default for Reflector {
    fn default() -> Self {
        Self {
            kind: ReflectorKind::Mirror,
            origin: [0.0; 3],
            normal: [0.0, 1.0, 0.0],
            portal_to: [0.0; 3],
            from_basis: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            to_basis: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            tangent: [1.0, 0.0, 0.0],
            bitangent: [0.0, 0.0, 1.0],
            half_u: 1.0,
            half_v: 1.0,
            albedo: [0.5, 0.5, 0.55],
            scissor: [0; 4],
        }
    }
}

/// A finite plane the water shader raycasts. The same quad is drawn as a mesh
/// so the depth buffer and the reflection views see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadePlane {
    pub origin: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 3],
    pub bitangent: [f32; 3],
    pub half_u: f32,
    pub half_v: f32,
    pub color: [f32; 3],
}

/// Which scene a `Scene` is, from its fixed layout: the floor, walls and
/// ceiling in full, and each solid's shape and size but not its place, turn or
/// colour (solids move). Lights, sky and settings are left out: the renderer
/// follows those incrementally. Two builds of the same scene agree, so
/// rebuilding a world does not drop the surface cache. Never 0, so a renderer
/// that has drawn nothing yet is told apart.
fn scene_identity(scene: &Scene) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let f = |values: &[f32], h: &mut std::collections::hash_map::DefaultHasher| {
        for v in values {
            v.to_bits().hash(h);
        }
    };
    let fl = &scene.floor;
    f(
        &[
            fl.position.x,
            fl.position.y,
            fl.position.z,
            fl.half_x,
            fl.half_z,
        ],
        &mut h,
    );
    f(&fl.color, &mut h);
    scene.wall_len().hash(&mut h);
    for w in scene.walls() {
        f(
            &[
                w.position.x,
                w.position.y,
                w.position.z,
                w.half_x,
                w.half_z,
                w.height,
                w.base,
            ],
            &mut h,
        );
        f(&w.color, &mut h);
    }
    scene.solid_len().hash(&mut h);
    for s in scene.solids() {
        format!("{:?}", s.shape).hash(&mut h);
        f(&[s.size, s.height], &mut h);
    }
    match &scene.ceiling {
        Some(c) => {
            1u8.hash(&mut h);
            f(&[c.height], &mut h);
            f(&c.color, &mut h);
        }
        None => 0u8.hash(&mut h),
    }
    h.finish().max(1)
}

/// A moving cone of direct light. The radius in metres grows by `spread`
/// per metre along the world-space direction. Color is linear.
#[derive(Clone, Copy, Debug)]
pub struct Projector {
    pub origin: Vec3,
    pub direction: Vec3,
    pub color: [f32; 3],
    pub range: f32,
    pub radius: f32,
    pub spread: f32,
}

/// Rigid proxy for a moving mesh. The cylinder axis is local X, with
/// half[1] and half[2] equal to the radius. Pose axes must have unit length.
#[derive(Clone, Copy, Debug)]
pub struct MovingOccluder {
    pub pose: [f32; 16],
    pub half: [f32; 3],
    pub cylinder: bool,
}

/// A GPU-driven Nanite cluster batch rendered directly into the live Lighting v3 G-buffer.
#[derive(Clone, Debug)]
pub struct NaniteBatch {
    pub clusters: Vec<crate::nanite_vis::GpuClusterRecord>,
    pub vertices: Vec<crate::NaniteClusterVertex>,
    pub indices: Vec<u32>,
    pub materials: Vec<crate::nanite_vis::NaniteMaterialDesc>,
    pub instances: Vec<crate::gpu_scene::GpuInstanceRecord>,
    /// Optional full-affine per-instance transforms. When non-empty, overrides `instances`.
    pub transforms: Vec<crate::nanite_vis::GpuInstanceTransform>,
    /// Optional 4x4x4 Nanite voxel bricks rasterized into the shared visibility buffer.
    pub voxel_bricks: Vec<crate::nanite_scene::GpuVoxelBrick>,
    /// Optional per-bone 4x4 matrices indexed by `voxel_bricks[i].meta[2]`.
    pub bone_matrices: Vec<[f32; 16]>,
    pub color_atlas_rgba: Option<(Vec<u8>, u32, u32)>,
    pub lod_error_px: f32,
    pub sw_raster_tri_px: f32,
}

impl Default for NaniteBatch {
    fn default() -> Self {
        Self {
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            materials: Vec::new(),
            instances: Vec::new(),
            transforms: Vec::new(),
            voxel_bricks: Vec::new(),
            bone_matrices: Vec::new(),
            color_atlas_rgba: None,
            lod_error_px: 1.0,
            sw_raster_tri_px: 1.0e9,
        }
    }
}

// An object slot can never have this index. Distinguish a leader (its own
// index) from a standalone draw so removing one draw stays constant-time.
const NO_TEXTURE_GROUP: usize = usize::MAX;

#[derive(Clone, Debug)]
pub struct World {
    // A reused object slot must not inherit an effect's history policy.
    transient_meshes: std::collections::HashMap<usize, std::sync::Weak<Vec<[f32; 3]>>>,
    pub(crate) weather_light_key: u64,
    pub(crate) weather_bounce_key: u64,
    pub(crate) weather: Option<std::sync::Arc<[u8]>>,
    cloud_motion: weather::CloudMotion,
    cloud_drift: Option<([f32; 2], f32)>,
    /// Upper bound on resident shape blocks and particle images. This is
    /// an admission limit, not an up-front allocation.
    pub frame_budget_bytes: u64,
    /// Terrain fades into the sky at this distance. Zero leaves other scenes unchanged.
    pub terrain_horizon_m: f32,
    /// Vertical focal length in pixels for vegetation LOD. Defaults to 720p, 60 degrees.
    pub vegetation_focal_px: f32,
    pub(crate) grass_cover: grass_cover::GrassCover,
    pub(crate) plants: std::collections::HashMap<usize, crate::foliage::spatial::Batch>,
    pub(crate) plant_branches: std::collections::HashMap<usize, crate::foliage::plants::BranchRange>,
    pub effects: Vec<crate::effects::Particle>,
    /// Depth-tested translucent motion streaks for this frame.
    pub streaks: Vec<crate::effects::Streak>,
    /// World-space heat cones. Empty skips the distortion pass.
    pub heat: Vec<crate::heat::HeatSource>,
    /// Image intensifier gain in stops for the HDR display pass. Zero bypasses it.
    pub image_intensifier: u8,
    pub(crate) effect_stream: Option<crate::effects::Stream>,
    pub plant_culling: crate::foliage::PlantCulling,
    pub plant_occluder: Option<crate::foliage::TerrainOccluder>,
    pub(crate) plant_wind: crate::foliage::plants::PlantWind,
    pub scene: Scene,
    pub objects: Vec<Object>,
    // Indexed by object, just like the per-frame visibility lists. Entries
    // beyond the last assigned draw implicitly refer to their own object.
    texture_groups: Vec<usize>,
    pub(crate) lod_scales: std::collections::HashMap<usize, f32>,
    /// First 12 shapes cast per-frame sun and diffuse shadows in cone lighting.
    pub moving_occluders: Vec<MovingOccluder>,
    /// First two projectors illuminate opaque surfaces each frame.
    pub projectors: Vec<Projector>,
    /// Planar mirrors, portals, and flat water. Scene water uses the same pass.
    pub reflectors: Vec<Reflector>,
    /// Submit each frame in priority order. Up to six surface crossings form wakes.
    pub water_motions: Vec<crate::WaterMotion>,
    /// Planes the water shader raycasts, and meshes the reflection views draw.
    pub shade_planes: Vec<ShadePlane>,
    /// Draw the GGX energy swatch in the corner of the presented frame.
    pub reflection_swatch: bool,
    /// Sky radiance a water reflection uses when no plane is hit.
    pub reflection_sky: [f32; 3],
    /// Meshes the GPU software tracer sees through their SDFs (GI).
    pub fields: Vec<crate::mesh_field::FieldInstance>,
    pub(crate) object_levels: Vec<crate::pack::scenery::templates::Layout>,
    pub(crate) terrain_prototypes: Vec<usize>,
    pub(crate) dormant: Option<std::sync::Arc<crate::pack::scenery::Dormant>>,
    pub(crate) scenery: std::sync::OnceLock<std::sync::Arc<crate::pack::scenery::Index>>,
    pub(crate) fixed_scenery: Vec<Option<Bounds>>,
    pub(crate) scenery_revision: std::sync::Arc<()>,
    pub(crate) landscape: Vec<crate::landscape::Caster>,
    /// glTF triangles the CPU reference tracer sees ([`World::keep_gltf_surface`]).
    /// None traces the analytic scene alone.
    pub gltf_surface: Option<std::sync::Arc<crate::gltf_surface::GltfSurface>>,
    /// Per-texel materials. Indexed by [`DrawKind::Mesh::surface`].
    pub surfaces: Vec<Surface>,
    /// A static glTF surface can use its own UV set in the linear atlas.
    pub(crate) occlusion: std::collections::HashMap<usize, MeshOcclusion>,
    /// Base colour (sRGB RGB, linear alpha) for every surface that has one.
    pub color_atlas: MaterialAtlas,
    /// Linear images for tangent-space normals, roughness and occlusion.
    pub normal_atlas: MaterialAtlas,
    pub(crate) color_rows: AtlasRows,
    pub(crate) normal_rows: AtlasRows,
    /// More mip chains the frame streams, after the colour and normal atlases.
    /// Each names the object that supplies its distance and derivatives.
    pub stream_textures: Vec<StreamedTexture>,
    /// Per-instance bone dual-quaternion palettes indexed by [`DrawKind::SkinnedMesh::skin`].
    pub skins: Vec<Vec<BoneDualQuat>>,
    /// Skin index to resident corrective table. After the real bones, a pose
    /// carries one record per shape (parent rotation in real, weight in dual.x).
    /// Omit all driver records for ordinary blended skinning at distance.
    pub correctives: std::collections::HashMap<usize, std::sync::Arc<crate::CorrectiveTable>>,
    /// GPU-driven Nanite cluster batches shaded directly into the live Lighting v3 G-buffer.
    pub(crate) nanite_batches: Vec<NaniteBatch>,
    /// Monotonic revision bumped whenever `nanite_batches` changes.
    pub(crate) nanite_revision: u64,
    /// Pre-cooked `.gcook` v3 Nanite cluster DAGs keyed by `World::objects` index.
    pub(crate) cooked_dags: std::collections::HashMap<usize, std::sync::Arc<genos_load::ClusterDag>>,
    /// Which scene this is, from its fixed layout (see `scene_identity`). The
    /// same scene built twice gets the same value. The renderer drops the surface cache when the
    /// value changes. The light key cannot do that: it changes every frame with
    /// the fire and the puffs.
    identity: u64,
}

/// A mip chain the frame registers, viewed through one object.
#[derive(Clone, Debug)]
pub struct StreamedTexture {
    pub atlas: MaterialAtlas,
    pub object: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct AtlasRows {
    pub key: u64,
    pub open: Vec<AtlasRow>,
    pages: std::sync::Arc<Vec<Option<u64>>>,
}

const HASH_PAGE_BYTES: usize = 256 * 1024;

impl AtlasRows {
    pub(crate) fn finish(&mut self, atlas: &mut MaterialAtlas) {
        atlas.rehash_pages(std::sync::Arc::make_mut(&mut self.pages));
        self.key = atlas.key;
    }

    pub(crate) fn invalidate(&mut self, atlas: &MaterialAtlas, width: u32, y: u32, h: u32) {
        if self.key != atlas.key || width != atlas.width {
            self.pages = std::sync::Arc::default();
        } else {
            let pitch = usize::try_from(width).unwrap_or(0) * 4;
            let start = usize::try_from(y).unwrap_or(0) * pitch / HASH_PAGE_BYTES;
            let end = (usize::try_from(y + h).unwrap_or(0) * pitch).div_ceil(HASH_PAGE_BYTES);
            let n = self.pages.len();
            std::sync::Arc::make_mut(&mut self.pages)[start.min(n)..end.min(n)].fill(None);
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct AtlasRow {
    pub next_x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone)]
struct AtlasMark {
    width: u32,
    height: u32,
    key: u64,
    rows: AtlasRows,
}

impl AtlasMark {
    fn new(a: &MaterialAtlas, rows: &AtlasRows) -> Self {
        Self {
            width: a.width,
            height: a.height,
            key: a.key,
            rows: rows.clone(),
        }
    }

    fn restore(self, a: &mut MaterialAtlas, allocation: &mut AtlasRows) {
        *allocation = self.rows;
        if self.key == a.key {
            return;
        }
        let old = usize::try_from(self.width).unwrap_or(0) * 4;
        let stride = usize::try_from(a.width).unwrap_or(0) * 4;
        let rows = usize::try_from(self.height).unwrap_or(0);
        let rgba = a.rgba.make_mut();
        if old != stride {
            for y in 1..rows {
                rgba.copy_within(y * stride..y * stride + old, y * old);
            }
        }
        rgba.truncate(old * rows);
        if allocation.key == self.key {
            for row in &allocation.open {
                let x = usize::try_from(row.next_x).unwrap_or(0) * 4;
                for y in row.y..row.y + row.height {
                    let start = usize::try_from(y).unwrap_or(0) * old;
                    rgba[start + x..start + old].fill(0);
                }
            }
        }
        a.width = self.width;
        a.height = self.height;
        a.key = self.key;
    }
}

/// End of the material data before a transient model is appended.
#[derive(Clone)]
pub struct SurfaceMark {
    count: usize,
    color: AtlasMark,
    normal: AtlasMark,
}

impl World {
    /// Exclude the current mesh geometry from temporal colour history and
    /// retire newly built runtime geometry after its in-flight draws finish.
    /// Call after replacing an effect's vertices. Ordinary meshes that later
    /// occupy this slot resume normal filtering.
    pub fn mark_transient_mesh(&mut self, index: usize) {
        self.transient_meshes.retain(|_, mesh| mesh.strong_count() != 0);
        if let Some(DrawKind::Mesh { vertices, .. }) = self.objects.get(index).map(|o| &o.kind) {
            self.transient_meshes.insert(index, std::sync::Arc::downgrade(vertices));
        }
    }

    pub(crate) fn transient_mesh(&self, index: usize) -> bool {
        self.transient_meshes.get(&index).is_some_and(|mesh| {
            matches!(self.objects.get(index).map(|o| &o.kind), Some(DrawKind::Mesh { vertices, .. })
                if std::ptr::eq(mesh.as_ptr(), std::sync::Arc::as_ptr(vertices)))
        })
    }

    pub fn mark_surfaces(&self) -> SurfaceMark {
        SurfaceMark {
            count: self.surfaces.len(),
            color: AtlasMark::new(&self.color_atlas, &self.color_rows),
            normal: AtlasMark::new(&self.normal_atlas, &self.normal_rows),
        }
    }

    /// Restore marks in reverse order after removing the corresponding draws.
    pub fn restore_surfaces(&mut self, mark: SurfaceMark) {
        self.surfaces.truncate(mark.count);
        self.occlusion.retain(|&slot, _| slot < mark.count);
        self.plants.retain(|&slot, _| slot < mark.count);
        self.plant_branches.retain(|&slot, _| slot < mark.count);
        mark.color.restore(&mut self.color_atlas, &mut self.color_rows);
        mark.normal.restore(&mut self.normal_atlas, &mut self.normal_rows);
    }

    pub(crate) fn mesh_occlusion(&self, kind: &DrawKind) -> Option<&MeshOcclusion> {
        let DrawKind::Mesh { surface: Some(slot), .. } = kind else {
            return None;
        };
        self.occlusion.get(slot)
    }

    pub(crate) fn projection(&self, camera: &genos_scene::Camera, aspect: f32) -> ([f32; 16], f32) {
        if self.terrain_horizon_m <= 0.0 || camera.parallel_half > 0.0 {
            return (genos_scene::view_proj(camera, aspect), 0.0);
        }
        let eye = [camera.position.x, camera.position.y, camera.position.z];
        let mut clearance = camera.far;
        for index in self.loose_objects(true) {
            let object = &self.objects[index];
            if object.hidden { continue; }
            clearance = clearance.min(crate::pack::scenery::gap(object.bounds, eye));
            if clearance <= 2. * genos_scene::CAMERA_NEAR { break; }
        }
        if clearance > 2. * genos_scene::CAMERA_NEAR && !self.fixed_scenery.is_empty() {
            clearance = self.scenery_index().clearance(self, eye, clearance);
        }
        // The corner ray reaches the empty box before the centre ray can.
        let corner = (1.0 + camera.view_tan.powi(2) * (1.0 + aspect.powi(2))).sqrt();
        let near = (0.5 * clearance / corner).max(genos_scene::CAMERA_NEAR);
        let relative_z = near;
        (genos_scene::view_proj_with_near(camera, aspect, near), relative_z)
    }

    pub fn from_scene(mut scene: Scene) -> Self {
        scene.sync_floor();
        let identity = scene_identity(&scene);
        let mut parts = vec![FixedPart::Floor];
        if scene.ceiling.is_some() {
            parts.push(FixedPart::Ceiling);
        }
        parts.extend((0..scene.wall_len()).map(FixedPart::Wall));
        parts.extend((0..scene.solid_len()).map(FixedPart::Solid));
        let objects = parts
            .into_iter()
            .map(|part| Object {
                hidden: false,
                affects_light: true,
                bounds: fixed_bounds(&scene, &part).unwrap_or(Bounds {
                    center: [0.0; 3],
                    half: [0.0; 3],
                }),
                kind: DrawKind::Fixed(part),
            })
            .collect();
        Self {
            transient_meshes: Default::default(),
            weather_light_key: 0,
            weather_bounce_key: 0,
            weather: None,
            cloud_motion: Default::default(),
            cloud_drift: None,
            frame_budget_bytes: crate::budget::DEFAULT_BUDGET,
            terrain_horizon_m: 0.0,
            vegetation_focal_px: 624.,
            grass_cover: grass_cover::GrassCover::default(),
            plants: std::collections::HashMap::new(),
            plant_branches: std::collections::HashMap::new(),
            plant_culling: crate::foliage::PlantCulling::default(),
            plant_occluder: None,
            effects: Vec::new(),
            streaks: Vec::new(),
            heat: Vec::new(),
            image_intensifier: 0,
            effect_stream: None,
            plant_wind: crate::foliage::plants::PlantWind::default(),
            scene,
            objects,
            texture_groups: Vec::new(),
            lod_scales: std::collections::HashMap::new(),
            moving_occluders: Vec::new(),
            projectors: Vec::new(),
            reflectors: Vec::new(),
            water_motions: Vec::new(),
            shade_planes: Vec::new(),
            reflection_swatch: false,
            reflection_sky: [0.45, 0.58, 0.72],
            fields: Vec::new(),
            gltf_surface: None,
            landscape: Vec::new(),
            object_levels: Vec::new(),
            terrain_prototypes: Vec::new(),
            dormant: None,
            scenery: std::sync::OnceLock::new(),
            fixed_scenery: Vec::new(),
            scenery_revision: std::sync::Arc::default(),
            surfaces: Vec::new(),
            occlusion: std::collections::HashMap::new(),
            color_atlas: MaterialAtlas::empty(),
            normal_atlas: MaterialAtlas::empty(),
            color_rows: AtlasRows::default(),
            normal_rows: AtlasRows::default(),
            stream_textures: Vec::new(),
            skins: Vec::new(),
            correctives: std::collections::HashMap::new(),
            nanite_batches: Vec::new(),
            nanite_revision: 0,
            cooked_dags: std::collections::HashMap::new(),
            identity,
        }
    }

    /// Scale projected size for detail selection on one draw. Values above 1
    /// retain more detail. Use 1 to restore the default. A placement with
    /// multiple material draws uses the largest scale for its authored
    /// replacement, so set every draw to simplify the placement earlier.
    /// Applies to rigid cluster cuts, authored levels and plant batches with
    /// alternatives. It leaves physical bounds and texture demand unchanged.
    ///
    /// # Errors
    /// Rejects missing draws and scales that are not finite and positive.
    pub fn set_lod_scale(&mut self, index: usize, scale: f32) -> Result<(), String> {
        if index >= self.objects.len() {
            return Err(format!("missing draw {index}"));
        }
        if !scale.is_finite() || scale <= 0. {
            return Err("expected a finite positive LOD scale".into());
        }
        if self.lod_scale(index).to_bits() == scale.to_bits() {
            return Ok(());
        }
        if scale.to_bits() == 1_f32.to_bits() {
            self.lod_scales.remove(&index);
        } else {
            self.lod_scales.insert(index, scale);
        }
        if self.fixed_scenery.get(index).is_some_and(Option::is_some) {
            self.scenery.take();
            self.scenery_revision = std::sync::Arc::default();
        }
        Ok(())
    }

    /// Return the draw's detail scale, or 1 if no override is active.
    #[must_use]
    pub fn lod_scale(&self, index: usize) -> f32 {
        self.lod_scales.get(&index).copied().unwrap_or(1.)
    }

    /// Return the pre-cooked `.gcook` v3 [`genos_load::ClusterDag`] for `object_index`, if any.
    pub fn cooked_dag(&self, object_index: usize) -> Option<&std::sync::Arc<genos_load::ClusterDag>> {
        if self.cooked_dags.is_empty() {
            return None;
        }
        self.cooked_dags.get(&object_index)
    }

    /// Attach a cooked `.gcook` v3 [`genos_load::ClusterDag`] to `object_index` for
    /// root-first GPU-driven cluster page streaming.
    pub fn attach_cooked_dag(
        &mut self,
        object_index: usize,
        dag: std::sync::Arc<genos_load::ClusterDag>,
    ) {
        self.cooked_dags.insert(object_index, dag);
    }

    /// Register a pre-built [`NaniteBatch`] to be rendered directly into the live
    /// Lighting v3 G-buffer. Returns the batch index.
    pub fn add_nanite_batch(&mut self, batch: NaniteBatch) -> usize {
        let index = self.nanite_batches.len();
        self.nanite_batches.push(batch);
        self.nanite_revision = self.nanite_revision.wrapping_add(1).max(1);
        index
    }

    /// Remove all registered Nanite cluster batches from the world.
    pub fn clear_nanite_batches(&mut self) {
        if !self.nanite_batches.is_empty() {
            self.nanite_batches.clear();
            self.nanite_revision = self.nanite_revision.wrapping_add(1).max(1);
        }
    }

    /// Convert a cooked `.gcook` v3 [`genos_load::ClusterDag`] into a [`NaniteBatch`]
    /// and register it on the world. Returns the batch index.
    pub fn add_nanite_dag(
        &mut self,
        dag: &genos_load::ClusterDag,
        instances: Vec<crate::gpu_scene::GpuInstanceRecord>,
        materials: Vec<crate::nanite_vis::NaniteMaterialDesc>,
        color_atlas_rgba: Option<(Vec<u8>, u32, u32)>,
    ) -> usize {
        let mut clusters = Vec::with_capacity(dag.clusters.len());
        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        let mut pages = std::collections::HashMap::new();
        for header in &dag.clusters {
            let slot = pages.entry(header.page_id).or_insert_with(|| {
                dag.page(header.page_id)?.decoded().ok()
            });
            let Some(page) = slot.as_deref() else {
                continue;
            };
            let gpu_vert_off = u32::try_from(vertices.len()).unwrap_or(0);
            let gpu_idx_off = u32::try_from(indices.len()).unwrap_or(0);

            crate::nanite_stream::append_cluster(page, header, &mut vertices, &mut indices);

            let child_group_id = if header.is_leaf {
                crate::nanite_vis::INVALID_GPU_ID
            } else {
                header.group_id
            };
            let mut rec = crate::nanite_vis::GpuClusterRecord::from_header(
                header,
                0,
                child_group_id,
            );
            rec.vertex_offset = gpu_vert_off;
            rec.index_offset = gpu_idx_off;
            clusters.push(rec);
        }

        self.add_nanite_batch(NaniteBatch {
            clusters,
            vertices,
            indices,
            materials,
            instances,
            color_atlas_rgba,
            lod_error_px: 1.0,
            sw_raster_tri_px: 1.0e9,
            ..NaniteBatch::default()
        })
    }

    /// Object index used to collect a single texture footprint for related draws.
    /// An ungrouped object supplies its own bounds.
    #[must_use]
    pub fn texture_group(&self, object: usize) -> usize {
        self.texture_groups.get(object).copied()
            .filter(|&leader| object < self.objects.len() && leader < self.objects.len())
            .unwrap_or(object)
    }

    /// Share a texture projection across a range of draws. Repeat with the
    /// same leader for disjoint ranges. Clear membership before reusing slots.
    ///
    /// # Errors
    /// The range or its leader is outside the current object list.
    pub fn set_texture_group(&mut self, objects: std::ops::Range<usize>, leader: usize) -> Result<(), String> {
        if self.objects.get(objects.clone()).is_none() || leader >= self.objects.len() {
            return Err("missing texture group draw".into());
        }
        if objects.is_empty() {
            return Ok(());
        }
        let end = objects.end.max(leader + 1);
        if end > self.texture_groups.len() {
            self.texture_groups.resize(end, NO_TEXTURE_GROUP);
        }
        if self.texture_groups[leader] == leader && self.texture_groups[objects.clone()].iter().all(|&id| id == leader) {
            return Ok(());
        }
        // A formerly independent group can join a larger actor. Detach its
        // earlier members first so none retain a reference to a non-leader.
        if objects.clone().any(|i| i != leader && self.texture_groups[i] == i) {
            self.detach_texture_members(&objects, Some(leader));
        }
        self.texture_groups[leader] = leader;
        self.texture_groups[objects].fill(leader);
        Ok(())
    }

    /// Detach draws before removing them. If a leader disappears first,
    /// surviving objects regain their individual texture projections.
    pub fn clear_texture_group(&mut self, objects: std::ops::Range<usize>) {
        let end = objects.end.min(self.texture_groups.len());
        if objects.start >= end {
            return;
        }
        let had_leader = (objects.start..end).any(|i| self.texture_groups[i] == i);
        if end == self.texture_groups.len() {
            self.texture_groups.truncate(objects.start);
        } else {
            self.texture_groups[objects.start..end].fill(NO_TEXTURE_GROUP);
        }
        if had_leader {
            self.detach_texture_members(&objects, None);
        }
    }

    fn detach_texture_members(&mut self, removed: &std::ops::Range<usize>, retain: Option<usize>) {
        for group in &mut self.texture_groups {
            if removed.contains(group) && Some(*group) != retain {
                *group = NO_TEXTURE_GROUP;
            }
        }
    }

    /// See the `identity` field.
    pub fn identity(&self) -> u64 {
        self.identity
    }

    /// Scene the lighting traces. Hidden and off-screen objects stay in it.
    pub fn light_scene(&self) -> Scene {
        let mut scene = self.scene.clone();
        let mut drop_solids = vec![false; scene.solid_len()];
        let mut drop_walls = vec![false; scene.wall_len()];
        let mut extras = Vec::new();
        for object in &self.objects {
            match &object.kind {
                DrawKind::Fixed(FixedPart::Solid(index)) if !object.affects_light => {
                    if *index < drop_solids.len() {
                        drop_solids[*index] = true;
                    }
                }
                DrawKind::Fixed(FixedPart::Wall(index)) if !object.affects_light => {
                    if *index < drop_walls.len() {
                        drop_walls[*index] = true;
                    }
                }
                DrawKind::Fixed(_) => {}
                _ if object.affects_light => extras.push(stand_in(object)),
                _ => {}
            }
        }
        let walls: Vec<_> = scene
            .walls()
            .cloned()
            .enumerate()
            .filter(|(index, _)| !drop_walls[*index])
            .map(|(_, wall)| wall)
            .collect();
        let mut solids: Vec<_> = scene
            .solids()
            .cloned()
            .enumerate()
            .filter(|(index, _)| !drop_solids[*index])
            .map(|(_, solid)| solid)
            .collect();
        solids.extend(extras);
        let lights = scene.lights_cloned();
        scene = scene.replace_parts(walls, solids, lights);
        scene
    }
}

fn stand_in(object: &Object) -> Solid {
    let color = match &object.kind {
        DrawKind::Mesh { color, .. }
        | DrawKind::SkinnedMesh { color, .. }
        | DrawKind::Particles { color, .. }
        | DrawKind::Shader { color, .. } => *color,
        DrawKind::Fixed(_) | DrawKind::Terrain { .. } => [1.0, 1.0, 1.0],
    };
    let half = object.bounds.half[0].max(object.bounds.half[2]).max(0.05);
    Solid {
        shape: Shape::Square,
        position: genos_scene::Vec3::new(object.bounds.center[0], 0.0, object.bounds.center[2]),
        size: half * 2.0,
        height: (object.bounds.half[1] * 2.0).max(0.05),
        color,
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    }
}

pub fn identity_pose() -> [f32; 16] {
    let mut pose = [0.0; 16];
    pose[0] = 1.0;
    pose[5] = 1.0;
    pose[10] = 1.0;
    pose[15] = 1.0;
    pose
}

/// True when the box meets the camera frustum.
pub fn in_view(view_proj: &[f32; 16], bounds: Bounds) -> bool {
    frustum_planes(view_proj).iter().all(|plane| !fully_outside(*plane, bounds))
}

pub(crate) fn frustum_planes(view_proj: &[f32; 16]) -> [[f32; 4]; 6] {
    let m = view_proj;
    let row = |r: usize| [m[r], m[4 + r], m[8 + r], m[12 + r]];
    let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
    let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
    let r0 = row(0);
    let r1 = row(1);
    let r2 = row(2);
    let r3 = row(3);
    [
        add(r3, r0),
        sub(r3, r0),
        add(r3, r1),
        sub(r3, r1),
        r2,
        sub(r3, r2),
    ]
}

pub(crate) fn fully_outside(plane: [f32; 4], bounds: Bounds) -> bool {
    let extent = bounds.half[0] * plane[0].abs()
        + bounds.half[1] * plane[1].abs()
        + bounds.half[2] * plane[2].abs();
    let distance = plane[0] * bounds.center[0]
        + plane[1] * bounds.center[1]
        + plane[2] * bounds.center[2]
        + plane[3];
    distance + extent < 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_scene::{view_proj, Camera, Floor, Light, Scene, Shape, Solid, Vec3};

    pub(super) fn red_scene() -> Scene {
        {
            let mut __scene = Scene::from_lists(
                Floor {
                    position: Vec3::new(0.0, 0.0, 0.0),
                    half_x: 8.0,
                    half_z: 8.0,
                    color: [1.0, 1.0, 1.0],
                },
                Vec::new(),
                vec![Solid {
                    shape: Shape::Square,
                    position: Vec3::new(0.0, 0.0, 0.0),
                    size: 1.5,
                    height: 1.2,
                    color: [1.0, 0.0, 0.0],
                    absorption: 0.0,
                    reflectance: -1.0,
                    color_mix: -1.0,
                }],
                vec![Light {
                    position: Vec3::new(0.0, 7.0, 0.0),
                    color: [1.0, 1.0, 1.0],

                    direction: Vec3::ZERO,
                }],
            );
            __scene.ceiling = None;
            __scene.sky = None;
            __scene.lighting = genos_scene::LightingSettings::default();
            __scene.debug = genos_scene::DebugSettings::default();
            __scene.fps_counter = genos_scene::FpsCounterSettings::default();
            __scene.event_loop = genos_scene::EventLoopSettings::default();
            __scene.reflections = genos_scene::ReflectionSettings::default();
            __scene.hdr = genos_scene::HdrSettings::legacy_bytes();
            __scene.fog = genos_scene::FogSettings::default();
            __scene.menu = genos_scene::MenuSettings::default();
            __scene.particles = genos_scene::ParticleSettings::default();
            __scene
        }
    }

    #[test]
    fn hidden_and_offscreen_objects_stay_in_the_light() {
        let mut world = World::from_scene(red_scene());
        for object in &mut world.objects {
            if let DrawKind::Fixed(FixedPart::Solid(_)) = object.kind {
                object.hidden = true;
            }
        }
        let mut pose = identity_pose();
        pose[12] = -40.0;
        pose[13] = 1.0;
        pose[14] = 40.0;
        world.objects.push(Object {
            hidden: false,
            affects_light: true,
            bounds: Bounds {
                center: [-40.0, 1.0, 40.0],
                half: [0.4, 0.4, 0.4],
            },
            kind: DrawKind::Mesh {
                vertices: vec![[-0.2, 0.0, -0.2], [0.2, 0.0, -0.2], [0.0, 0.5, 0.2]].into(),
                normals: Default::default(),
                texcoords: Default::default(),
                color: [0.0, 1.0, 1.0],
                colors: Default::default(),
                pose,
                emission: [0.0; 3],
                surface: None,
            },
        });
        let camera = Camera::opening();
        let view = view_proj(&camera, 16.0 / 9.0);
        assert!(in_view(
            &view,
            Bounds {
                center: [0.0, 0.0, 0.0],
                half: [8.0, 0.5, 8.0],
            }
        ));
        assert!(!in_view(
            &view,
            Bounds {
                center: [-40.0, 1.0, 40.0],
                half: [0.4, 0.4, 0.4],
            }
        ));

        assert_eq!(world.light_scene().solid_len(), 2);
    }
}

pub fn transform_pose(pose: &[f32; 16], point: [f32; 3]) -> [f32; 3] {
    [
        pose[0] * point[0] + pose[4] * point[1] + pose[8] * point[2] + pose[12],
        pose[1] * point[0] + pose[5] * point[1] + pose[9] * point[2] + pose[13],
        pose[2] * point[0] + pose[6] * point[1] + pose[10] * point[2] + pose[14],
    ]
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    #[test]
    fn the_same_scene_built_twice_is_one_world() {
        let a = World::from_scene(super::tests::red_scene());
        let b = World::from_scene(super::tests::red_scene());
        assert_eq!(a.identity(), b.identity());
        assert_ne!(a.identity(), 0);
    }

    #[test]
    fn a_moved_lamp_or_solid_keeps_the_world_but_a_new_floor_does_not() {
        let base = super::tests::red_scene();
        let mut lamp = base.clone();
        if let Some(l) = lamp.light_at_mut(0) {
            l.position.x += 1.5;
        }
        lamp.clear_lights();
        let mut solid = base.clone();
        if let Some(s) = solid.solid_at_mut(0) {
            s.position.x += 0.5;
        }
        let mut floor = base.clone();
        floor.floor.half_x += 1.0;
        let id = World::from_scene(base).identity();
        assert_eq!(World::from_scene(lamp).identity(), id);
        assert_eq!(World::from_scene(solid).identity(), id);
        assert_ne!(World::from_scene(floor).identity(), id);
    }
}
