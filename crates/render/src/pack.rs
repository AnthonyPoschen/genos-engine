#![expect(
    clippy::as_conversions,
    reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_lossless,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_precision_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_sign_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::doc_markdown,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![cfg_attr(
    test,
    expect(clippy::expect_used, reason = "a test aborts when a fixture fails")
)]
#![expect(
    clippy::many_single_char_names,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::map_unwrap_or,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::must_use_candidate,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::obfuscated_if_else,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::too_many_arguments,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::too_many_lines,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::unnested_or_patterns,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]
#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "TODO(lint-2026-10-14): pre-existing wildcard match. docs/LINT_RULES.md"
)]

//! Packed mesh and light inputs for the GPU.
//!
//! The CPU writes positions, normals, colors, texture ids, and lamp parameters.
//! It does not evaluate probe radiance or the final lit color. The learned
//! picture still has to hold on the GPU: no lamp is black, a wall blocks the
//! lamp, a face is lit only from just outside when it points at the lamp, a
//! lamp above an object colors the floor all around, a side lamp does not
//! color the far side, and a lit wall brightens the near floor shadow.

mod lamps;
mod relief;
use lamps::lamps_of;

use genos_scene::{Shape, Vec3};

use crate::budget::FrameMemory;
use crate::particles::{self, Card, FireLight, Puff};
use crate::world::{
    transform_pose, DrawKind, FixedPart, ParticleFrame, ParticleImage, ShaderSpace, World,
};

pub use genos_scene::{MAX_LAMPS, MAX_OCCLUDERS};
mod admission;
/// Bytes of the resident scene block: the fixed fields, then the lamps, occluders and
/// their grids (see [`scene_bytes`]).
pub const SCENE_CAPACITY: usize = 8 << 20;
/// Light at which a point lamp stops: half an 8-bit step of the picture on white
/// paint (the dither hides that much). Shortcut: a lamp adds nothing past
/// [`lamp_range`], losing at most this much light per lamp on an unblocked face; in
/// return a pixel or a probe ray visits only the lamps whose range covers it, so the
/// cost follows the lamps nearby instead of every lamp in the scene.
pub const LAMP_CUTOFF: f32 = 0.5 / 255.0;
/// Lamp brightness unit the shaders use (`LAMP_UNIT` in scene_rays.glsl):
/// irradiance of a unit lamp 1 m away, facing it.
pub const LAMP_UNIT: f32 = 72.0;
/// Occluder cell, in metres. The cell does not grow.
pub(crate) const OCC_CELL: f32 = 2.0;
/// Smallest lamp grid cell, in metres.
const LAMP_CELL: f32 = 4.0;
/// Most lamp grid cells along one axis.
const LAMP_CELLS: f32 = 48.0;

pub(crate) fn unorm16(value: f32) -> u16 {
    let biased = value.clamp(0.0, 1.0) * 65535.0 + 8_388_608.0;
    u16::try_from(biased.to_bits() & 0xFFFF).unwrap_or(u16::MAX)
}

/// One stored triangle corner. `shade` is 1 when the GPU lights the vertex.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct GpuVertex {
    pub pos: [f32; 3],
    pub albedo: [f32; 3],
    pub normal: [f32; 3],
    pub shade: f32,
    /// Atlas coordinates. Terrain stores the coarse height in y.
    pub uv: [f32; 2],
    /// Bone indices, coarse terrain normal, or the static mesh's occlusion rectangle.
    pub joints: [u16; 4],
    /// Bone weights, coarse terrain colour, or two f32 occlusion coordinates.
    pub weights: [u16; 4],
}

const _: () = assert!(std::mem::size_of::<GpuVertex>() == 64);
const MAT_OCCLUSION: u32 = 1 << 26;
const ATLAS_EDGE: u32 = 256;

#[derive(Clone, Copy)]
pub struct GpuObject {
    pub first: u32,
    pub count: u32,
    pub texture: u32,
    pub color: [f32; 3],
}

#[derive(Clone, Copy)]
pub struct GpuLamp {
    pub pos: [f32; 3],
    pub color: [f32; 3],
    /// True when `pos` is the direction the rays travel, not a point.
    pub directional: bool,
    /// Metres past which the lamp adds nothing ([`lamp_range`]). 0 for a sun.
    pub range: f32,
}

/// Distance at which a point lamp of `color` falls to [`LAMP_CUTOFF`] on white paint
/// facing it: the brightest channel times [`LAMP_UNIT`] over the squared distance,
/// times the paint's albedo over π.
pub fn lamp_range(color: [f32; 3]) -> f32 {
    let peak = color.iter().fold(0.0_f32, |m, c| m.max(*c));
    if peak <= 0.0 {
        return 0.0;
    }
    (peak * LAMP_UNIT * genos_scene::DEFAULT_BRDF / LAMP_CUTOFF).sqrt()
}

#[derive(Clone, Copy, PartialEq)]
pub struct GpuOcc {
    pub center: [f32; 3],
    pub shape: f32,
    pub half_x: f32,
    pub height: f32,
    pub half_z: f32,
    pub radius: f32,
    pub albedo: [f32; 3],
    /// Nepers per meter. The light shader reads only `albedo`.
    pub absorption: f32,
    /// Diffuse reflectance as an albedo, 0 to 1 (the shaders divide by π). Below zero
    /// selects the game default, white paint 0.8.
    pub reflectance: f32,
    /// Surface-color mix for bounce. Below zero selects a full tint.
    pub color_mix: f32,
    /// Turn about +Y in radians (a square solid's yaw).
    pub yaw: f32,
}

impl GpuOcc {
    /// Half extents on X and on Z of the ground box around the occluder.
    pub fn reach(&self) -> [f32; 2] {
        if self.shape > 0.5 {
            return [self.radius, self.radius];
        }
        let (s, c) = self.yaw.sin_cos();
        let (s, c) = (s.abs(), c.abs());
        [
            c * self.half_x + s * self.half_z,
            s * self.half_x + c * self.half_z,
        ]
    }
}

pub struct Pack {
    /// Visible thin panes, back to front. These never enter the opaque depth pass.
    pub glass: Vec<GpuVertex>,
    pub objects: Vec<GpuObject>,
    pub lamps: Vec<GpuLamp>,
    pub(crate) spotlights: Vec<(usize, genos_scene::Spotlight)>,
    projectors: [Option<crate::Projector>; 2],
    pub occs: Vec<GpuOcc>,
    pub eye: [f32; 3],
    pub(crate) terrain_horizon_m: f32,
    pub(crate) relative_z: f32,
    pub(crate) monitor: Option<[[f32; 4]; 10]>,
    pub(crate) scope_mask: Option<crate::scope::ScopeMask>,
    pub floor_center: [f32; 3],
    pub floor_half_x: f32,
    pub floor_half_z: f32,
    pub floor_color: [f32; 3],
    /// Underside height and color of the roof over the floor. Height 0 leaves it open.
    pub ceiling: [f32; 4],
    /// Radiance of the sky around the scene (genos_scene::Sky); zero for none.
    pub sky: [f32; 3],
    pub fire: FireLight,
    pub puffs: Vec<Puff>,
    pub(crate) view_right: [f32; 3],
    pub(crate) view_up: [f32; 3],
    pub(crate) view_forward: [f32; 3],
    pub(crate) view_tan: f32,
    /// Half the picture's height in metres in a parallel view; 0 otherwise.
    pub(crate) view_parallel: f32,
    pub(crate) view_aspect: f32,
    /// Debug word the shader reads from `grid_at.w` (gpu debug_view); 0 is the picture.
    pub(crate) debug_view: u32,
    /// Shapes and particle spans in draw order.
    pub draws: Vec<PackedDraw>,
    /// Parallel to `draws`: `world.objects` index for that draw (`usize::MAX` if none).
    pub draw_object: Vec<usize>,
    /// Parallel to `draws`: occluder index in `occs` when the object affects light.
    pub draw_occluder: Vec<Option<u32>>,
    /// Parallel to `draws`. Skins and plant batches use (base, count). Painted terrain uses
    /// (base + 1, 0) for its brush index. Distant tufts use the same offset
    /// convention for one shared wind record, with zero for still air.
    pub draw_skin: Vec<(u32, u32)>,
    /// Binding 8 stores skin palettes, grass cover and distant wind.
    pub bones: Vec<crate::world::BoneDualQuat>,
    pub(crate) tables: crate::correctives::Tables,
    /// Cells over the occluders and the lamps the light passes walk.
    pub grid: SceneGrid,
}

/// The sparse occluder directory and the lamp grid, as the shaders read them
/// (`scene_rays.glsl`). `words` holds the directory, the lamp cell table, the sun
/// list and the lamp lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneGrid {
    /// Occluder box: origin x, origin z, cell size, origin y.
    pub occ: [f32; 4],
    /// Lamp grid: low x, low z, cell size, notice band.
    pub lamp: [f32; 4],
    /// Cells on x and z of the occluder box, then of the lamp grid.
    pub dims: [u32; 4],
    /// Words where the occluder directory, the lamp cells and the sun list start.
    pub at: [u32; 3],
    pub suns: u32,
    pub words: Vec<u32>,
}

/// Cells of `cell` metres over `lo..hi` on one axis, at least one, at most `cap` (the
/// cell grows to fit).
fn grid_axis(lo: f32, hi: f32, cell: f32, cap: f32) -> (f32, u32) {
    let span = (hi - lo).max(1.0e-3);
    let cell = cell.max(span / cap);
    (cell, ((span / cell).ceil() as u32).max(1))
}

/// Store occluder cells in the camera box and point lamps by their range.
/// A ray jumps to the next stored cell. A point lamp visits the cells its range meets.
pub fn build_grid(lamps: &[GpuLamp], occs: &[GpuOcc], eye: [f32; 3], far: f32) -> SceneGrid {
    let mut grid = SceneGrid::default();
    let (origin, dims, mut words) = crate::occ_grid::occ_directory(occs, eye, far);
    grid.occ = [origin[0], origin[2], OCC_CELL, origin[1]];
    grid.dims[0] = dims[0];
    grid.dims[1] = dims[2];
    // Point lamps by range. Suns go in their own list.
    let mut lo = [f32::MAX; 2];
    let mut hi = [f32::MIN; 2];
    let mut suns = Vec::new();
    for (index, lamp) in lamps.iter().enumerate() {
        if lamp.directional {
            suns.push(index as u32);
            continue;
        }
        if lamp.range <= 0.0 {
            continue;
        }
        lo = [
            lo[0].min(lamp.pos[0] - lamp.range),
            lo[1].min(lamp.pos[2] - lamp.range),
        ];
        hi = [
            hi[0].max(lamp.pos[0] + lamp.range),
            hi[1].max(lamp.pos[2] + lamp.range),
        ];
    }
    let mut lamp_lists: Vec<Vec<u32>> = Vec::new();
    if lo[0] <= hi[0] {
        let (cx, _) = grid_axis(lo[0], hi[0], LAMP_CELL, LAMP_CELLS);
        let (cz, _) = grid_axis(lo[1], hi[1], LAMP_CELL, LAMP_CELLS);
        let cell = cx.max(cz);
        let nx = (((hi[0] - lo[0]) / cell).ceil() as u32).max(1);
        let nz = (((hi[1] - lo[1]) / cell).ceil() as u32).max(1);
        grid.lamp = [lo[0], lo[1], cell, 0.0];
        grid.dims[2] = nx;
        grid.dims[3] = nz;
        lamp_lists = vec![Vec::new(); (nx * nz) as usize];
        for (index, lamp) in lamps.iter().enumerate() {
            if lamp.directional || lamp.range <= 0.0 {
                continue;
            }
            let (px, pz, r) = (lamp.pos[0], lamp.pos[2], lamp.range);
            let x0 = (((px - r - lo[0]) / cell).floor().max(0.0) as u32).min(nx - 1);
            let x1 = (((px + r - lo[0]) / cell).floor().max(0.0) as u32).min(nx - 1);
            let z0 = (((pz - r - lo[1]) / cell).floor().max(0.0) as u32).min(nz - 1);
            let z1 = (((pz + r - lo[1]) / cell).floor().max(0.0) as u32).min(nz - 1);
            for z in z0..=z1 {
                for x in x0..=x1 {
                    // Keep the lamp only where its range circle meets the cell.
                    let cx0 = lo[0] + x as f32 * cell;
                    let cz0 = lo[1] + z as f32 * cell;
                    let dx = (cx0 - px).max(px - (cx0 + cell)).max(0.0);
                    let dz = (cz0 - pz).max(pz - (cz0 + cell)).max(0.0);
                    if dx * dx + dz * dz <= r * r {
                        lamp_lists[(z * nx + x) as usize].push(index as u32);
                    }
                }
            }
        }
    }
    // The directory already fills `words`. The lamp table follows it, then the sun
    // list, then the lamp lists. Occluder list words stay inside the directory.
    let occ_len = words.len() as u32;
    let lamp_cells = lamp_lists.len() as u32;
    grid.at = [0, occ_len, occ_len + lamp_cells * 2];
    grid.suns = suns.len() as u32;
    let lamp_table = words.len();
    words.resize(lamp_table + (lamp_cells * 2) as usize, 0);
    words.extend_from_slice(&suns);
    for (cell, list) in lamp_lists.iter().enumerate() {
        words[lamp_table + cell * 2] = words.len() as u32;
        words[lamp_table + cell * 2 + 1] = list.len() as u32;
        words.extend_from_slice(list);
    }
    grid.words = words;
    grid
}

/// One resident shape, or one particle span that changes every frame.
pub enum PackedDraw {
    Shape {
        key: u64,
        model: [f32; 16],
        color: [f32; 3],
        /// Emitted light (linear); GI only.
        emission: [f32; 3],
        /// Colour-atlas rect (x, y, w, h) in texels. `w == 0` is the vertex colour.
        color_rect: [f32; 4],
        /// Normal-atlas rect. `w == 0` keeps the vertex normal.
        normal_rect: [f32; 4],
        /// Alpha cutoff. 0 does not discard.
        cutoff: f32,
        roughness: f32,
        metallic: f32,
        material_flags: u32,
        source: ShapeSource,
    },
    Dynamic(Vec<GpuVertex>),
}

/// Local geometry for a shape block. The pose and the color stay on the instance.
pub enum ShapeSource {
    Floor {
        half_x: f32,
        half_z: f32,
    },
    /// The floor rectangle facing down.
    Ceiling {
        half_x: f32,
        half_z: f32,
    },
    /// `top` and `bottom` add those faces. A box on the floor needs no bottom.
    Box {
        half: [f32; 3],
        top: bool,
        bottom: bool,
    },
    Cylinder {
        radius: f32,
        height: f32,
    },
    MeshRef {
        object_index: usize,
        /// 1 lights the face. Above 1.15 marks it two-sided in the G-buffer.
        shade: f32,
    },
    Refined { object_index: usize, shade: f32, spec: Box<relief::Refinement> },
    Baked(Vec<GpuVertex>),
}

pub(crate) fn build_shape<'a>(world: &'a World, source: &'a ShapeSource) -> std::borrow::Cow<'a, [GpuVertex]> {
    let white = [1.0, 1.0, 1.0];
    let mut verts = Vec::new();
    match source {
        ShapeSource::Floor { half_x, half_z } => {
            push_floor_local(&mut verts, *half_x, *half_z, white);
        }
        ShapeSource::Ceiling { half_x, half_z } => {
            push_ceiling_local(&mut verts, *half_x, *half_z, white);
        }
        ShapeSource::Box { half, top, bottom } => {
            push_box(&mut verts, white, [0.0, 0.0, 0.0], *half, *top, *bottom);
        }
        ShapeSource::Cylinder { radius, height } => {
            push_cylinder(&mut verts, white, 0.0, 0.0, *radius, *height);
        }
        ShapeSource::MeshRef {
            object_index,
            shade,
        } => match world.objects.get(*object_index).map(|o| &o.kind) {
            Some(DrawKind::Terrain { patch, .. }) => return patch.vertices.corners().collect::<Vec<_>>().into(),
            Some(kind @ DrawKind::Mesh { .. }) => {
                return rigid_vertices(kind, *shade, world.mesh_occlusion(kind)).into();
            }
            Some(DrawKind::SkinnedMesh {
                vertices,
                morph,
                normals,
                texcoords,
                colors,
                joints,
                weights,
                ..
            }) => {
                let pose = crate::world::identity_pose();
                push_skinned_mesh(
                    &mut verts, vertices, morph, normals, texcoords, *shade, white, colors, joints,
                    weights, &pose,
                );
            }
            _ => {}
        },
        ShapeSource::Refined { object_index, shade, spec } => {
            let original = ShapeSource::MeshRef { object_index: *object_index, shade: *shade };
            let base = build_shape(world, &original);
            return spec.build(&base).unwrap_or_else(|| base.into_owned()).into();
        }
        ShapeSource::Baked(verts_in) => return verts_in.as_slice().into(),
    }
    verts.into()
}

fn spin_y(direction: Vec3, yaw: f32) -> Vec3 {
    if yaw == 0.0 {
        return direction;
    }
    let (sin, cos) = yaw.sin_cos();
    Vec3::new(
        direction.x * cos + direction.z * sin,
        direction.y,
        -direction.x * sin + direction.z * cos,
    )
}

fn same_point(world: Vec3, local: Vec3) -> bool {
    world.x.to_bits() == local.x.to_bits()
        && world.y.to_bits() == local.y.to_bits()
        && world.z.to_bits() == local.z.to_bits()
}

fn floor_center_of(scene: &genos_scene::Scene) -> [f32; 3] {
    let position = scene.floor.position;
    let place = scene.floor_translation();
    if same_point(place, position) {
        [position.x, position.y, position.z]
    } else {
        [place.x, place.y, place.z]
    }
}

pub(crate) fn translation(x: f32, y: f32, z: f32) -> [f32; 16] {
    let mut model = crate::world::identity_pose();
    model[12] = x;
    model[13] = y;
    model[14] = z;
    model
}

impl World {
    /// True when a visible object has at least one candidate in the main frustum.
    /// A plant batch can span the camera even with every placement outside.
    #[must_use]
    pub fn object_in_view(&self, object: &crate::world::Object, view_proj: &[f32; 16]) -> bool {
        self.object_in_frustum(object, &crate::world::frustum_planes(view_proj))
    }

    fn object_in_frustum(&self, object: &crate::world::Object, planes: &[[f32; 4]; 6]) -> bool {
        let visible = |bounds| planes.iter().all(|plane| !crate::world::fully_outside(*plane, bounds));
        if object.hidden || !visible(relief::bounds(self, object)) {
            return false;
        }
        if let DrawKind::Mesh { surface: Some(slot), .. } = &object.kind {
            if let Some(batch) = self.plants.get(slot) {
                return batch.iter().any(|p| visible(p.wind_bounds(self.plant_wind)));
            }
        }
        true
    }
}

pub fn pack_frame(
    world: &World,
    view_proj: &[f32; 16],
    eye: [f32; 3],
    memory: &mut FrameMemory,
) -> Pack {
    pack_frame_with_lens(world, view_proj, eye, memory, None, None, None, PlantRaster::default()).0
}

/// Counts after culling. Each lens range is a prefix of the corresponding
/// branch variant. Head and tail are exclusive vertex counts on either end.
#[derive(Clone, Copy, Default)]
pub(crate) struct CopyRanges {
    pub(crate) lens: u32,
    pub(crate) alternate_lens: u32,
    pub(crate) inner: u32,
    pub(crate) alternate_inner: u32,
    pub(crate) alternate: u32,
    pub(crate) head: u32,
    pub(crate) tail: u32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PlantRaster<'a> {
    pub mirrors: &'a [crate::mesh_mirror::MeshMirror],
    pub opaque: bool,
    pub remote: bool,
}

pub(crate) fn pack_frame_with_lens(
    world: &World,
    view_proj: &[f32; 16],
    eye: [f32; 3],
    memory: &mut FrameMemory,
    lens: Option<&[f32; 16]>,
    mask: Option<crate::scope::ScopeMask>,
    mut scan: Option<&mut crate::landscape::Scan<'_>>,
    raster: PlantRaster<'_>,
) -> (Pack, Vec<CopyRanges>, crate::foliage::PlantCullStats) {
    use crate::foliage::{PlantCulling, PlantCullStats, spatial::View};
    let mut stats = PlantCullStats::default();
    let mut view = View {
        vp: view_proj, lens: lens.filter(|_| !raster.remote), wind: world.plant_wind, terrain: None,
        mask: mask.filter(|_| matches!(world.plant_culling, PlantCulling::HiZ | PlantCulling::Gpu | PlantCulling::Hierarchy | PlantCulling::Mask)),
    };
    let terrain_grid = world.plant_occluder.as_ref().filter(|_| {
        raster.opaque && matches!(world.plant_culling, PlantCulling::HiZ | PlantCulling::Gpu | PlantCulling::Hierarchy)
    });
    let mut visibility = std::collections::HashMap::new();
    let mut ranges = Vec::new();
    let split = lens.is_some() || !world.plant_branches.is_empty();
    memory.clear_frames();
    let mut visible = Vec::new();
    let mut shape_bytes = Vec::new();
    let mut occs = Vec::new();
    let mut object_occluder: Vec<Option<u32>> = vec![None; world.objects.len()];
    let (fire, puffs) = particles::medium(world, eye);
    let mut panes = Vec::new();
    let planes = crate::world::frustum_planes(view_proj);
    let lens_planes = lens.map(crate::world::frustum_planes);
    for (index, object) in world.objects.iter().enumerate() {
        if let Some(scan) = &mut scan { scan.visit(index); }
        let remote = raster.remote && !particle_cards(object)
            && lens_planes.as_ref().is_some_and(|vp| world.object_in_frustum(object, vp));
        if let DrawKind::Mesh { surface: Some(slot), vertices, color, pose, .. } = &object.kind {
            if let Some((glass, roughness)) = world.surfaces.get(*slot)
                .and_then(|s| s.glass.map(|g| (g, s.roughness)))
            {
                if !object.hidden && (remote || world.object_in_frustum(object, &planes)) {
                    let [x, y, z] = object.bounds.center;
                    let depth = view_proj[2] * x + view_proj[6] * y + view_proj[10] * z;
                    panes.push((depth, vertices, pose, *color, glass, roughness));
                }
                continue;
            }
        }
        if object.affects_light && occs.len() < MAX_OCCLUDERS {
            if let Some(occ) = occluder(world, object) {
                object_occluder[index] = Some(u32::try_from(occs.len()).unwrap_or(u32::MAX));
                occs.push(occ);
            }
        }
        // Reflections may see beyond the main frustum.
        // Plant palettes are only consumed by the main raster. An empty LOD
        // batch has no palette and would otherwise become a rigid origin draw.
        if object.hidden {
            continue;
        }
        if !remote && !world.object_in_frustum(object, &planes) {
            if world.reflectors.is_empty() && raster.mirrors.is_empty() {
                continue;
            }
            let plant = matches!(&object.kind, DrawKind::Mesh { surface: Some(slot), .. }
                if world.plants.contains_key(slot));
            if plant || (world.reflectors.is_empty() && !raster.mirrors.iter()
                .any(|mirror| mirror.sees(object.live_bounds(&world.scene), eye))) {
                continue;
            }
        }
        visible.push(index);
    }
    let mut staged = stage_visible(world, eye, &visible, memory);
    for item in &mut staged {
        let StagedDraw::Ready { draw, object_index, .. } = item else { continue };
        let index = *object_index;
        relief::refine(world, &world.objects[index], eye, memory, draw);
        if let PackedDraw::Shape { key, source, .. } = draw {
            let bytes = world.cooked_dag(index).map_or_else(
                || memory.shape_bytes(*key).unwrap_or_else(|| shape_vertex_bytes(world, source)),
                |d| u64::try_from(d.root_page.encoded_byte_size()).unwrap_or(256).max(256),
            );
            shape_bytes.push((*key, bytes));
        }
    }
    admission::select(world, eye, memory, &mut staged, &shape_bytes);
    let places = if staged.iter().any(|d| matches!(d, StagedDraw::Particle { .. })) {
        resident_atlas(memory, world, view_proj)
    } else {
        Vec::new()
    };
    let mut bones = std::mem::take(&mut memory.bone_scratch);
    let mut tables = crate::correctives::Tables::default();
    let mut skin_ranges = vec![None; world.skins.len()];
    let mut cover_base = None;
    let mut wind_base = None;
    let mut draws = Vec::with_capacity(staged.len());
    let mut draw_object = Vec::with_capacity(staged.len());
    let mut draw_occluder = Vec::with_capacity(staged.len());
    let mut draw_skin = Vec::with_capacity(staged.len());
    let mut objects = Vec::with_capacity(staged.len());
    for item in staged {
        match item {
            StagedDraw::Ready {
                draw,
                color,
                object_index,
            } => {
                if let PackedDraw::Shape { key, .. } = &draw {
                    if !memory.contains_shape(*key) {
                        continue;
                    }
                }
                if let Some(grid) = terrain_grid.filter(|g| g.object() == object_index) {
                    view.terrain = grid.view(world, view_proj, eye);
                }
                let mut copies = CopyRanges::default();
                let skin_range = match world.objects.get(object_index).map(|o| &o.kind) {
                    Some(DrawKind::Mesh { surface: Some(slot), .. }) if world.plants.contains_key(slot) => {
                        let batch = &world.plants[slot];
                        let branches = world.plant_branches.get(slot);
                        let flags = (raster.remote || world.plant_culling != PlantCulling::Linear).then(|| {
                            visibility.entry(batch.family).or_insert_with(|| {
                                batch.index.classify_views(&view, lens.filter(|_| raster.remote), &mut stats)
                            }).as_slice()
                        });
                        let (original, other) = batch.members.split_at(branches.map_or(batch.members.len(), |b| b.original_count));
                        let mut append = |plants: &[u16]| {
                            crate::foliage::plants::append_visible(
                                batch, plants, flags, view_proj,
                                lens, world.plant_wind, &mut bones,
                            )
                        };
                        let ((base, count), hits, inner) = append(original);
                        copies.inner = inner;
                        copies.lens = hits;
                        if let Some(branch) = branches {
                            let ((_, alternates), hits, inner) = append(other);
                            copies.alternate_inner = inner;
                            copies.alternate = alternates;
                            copies.alternate_lens = hits;
                            copies.head = branch.head;
                            copies.tail = branch.tail;
                        }
                        if count + copies.alternate == 0 { continue; }
                        (base, count + copies.alternate)
                    }
                    Some(DrawKind::SkinnedMesh { skin, .. }) => {
                        skin_ranges.get_mut(*skin).map_or((0, 0), |range| {
                            *range.get_or_insert_with(|| {
                                let palette = &world.skins[*skin];
                                if let Some(table) = world.correctives.get(skin) {
                                    return tables.append(table, palette, &mut bones);
                                }
                                // Static tuft draws share one wind sample, regardless of root count.
                                // A one-based index leaves zero for calm air.
                                if palette.is_empty() && matches!(&draw, PackedDraw::Shape { material_flags, .. } if material_flags & crate::foliage::MAT_STRAND != 0) {
                                    let offset = world.grass_cover.air.map_or(0, |air| *wind_base.get_or_insert_with(|| {
                                        bones.push(air);
                                        u32::try_from(bones.len()).unwrap_or(0)
                                    }));
                                    return (offset, 0);
                                }
                                let base = u32::try_from(bones.len()).unwrap_or(u32::MAX);
                                let count = u32::try_from(palette.len()).unwrap_or(0);
                                bones.extend_from_slice(palette);
                                (base, count)
                            })
                        })
                    }
                    Some(_) if matches!(&draw, PackedDraw::Shape { material_flags, .. } if material_flags & crate::MAT_TERRAIN != 0) => {
                        let patch = world.grass_cover.for_patch(&world.objects[object_index].bounds);
                        let offset = patch.map_or(0, |records| *cover_base.get_or_insert_with(|| {
                            let offset = u32::try_from(bones.len() + 1).unwrap_or(0);
                            bones.extend_from_slice(records);
                            offset
                        }));
                        (offset, 0)
                    }
                    _ => (0, 0),
                };
                draws.push(draw);
                if split {
                    if skin_range.1 == 0 || !matches!(world.objects[object_index].kind, DrawKind::Mesh { .. }) {
                        copies.lens = if lens_planes.as_ref().is_some_and(|vp| world.object_in_frustum(&world.objects[object_index], vp)) { u32::MAX } else { 0 };
                    }
                    ranges.push(copies);
                }
                draw_object.push(object_index);
                draw_occluder.push(object_occluder.get(object_index).copied().flatten());
                draw_skin.push(skin_range);
                objects.push(gpu_object(color));
            }
            StagedDraw::Particle { index, color } => {
                let object = &world.objects[index];
                for card in particles::object_cards(object, eye) {
                    if card.textured {
                        memory.note_frame(card.frame);
                    }
                }
                let Some(draw) = pack_draw(
                    world,
                    index,
                    object,
                    eye,
                    places.get(index).copied().flatten(),
                    color,
                    memory,
                ) else {
                    continue;
                };
                draws.push(draw);
                if split {
                    ranges.push(CopyRanges { lens: 1, ..CopyRanges::default() });
                }
                draw_object.push(index);
                draw_occluder.push(object_occluder.get(index).copied().flatten());
                draw_skin.push((0, 0));
                objects.push(gpu_object(color));
            }
        }
    }
    let lamps = lamps_of(world);
    let grid = build_grid(&lamps, &occs, eye, genos_scene::CAMERA_FAR);
    panes.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut glass = Vec::new();
    for (_, vertices, pose, albedo, pane, roughness) in panes {
        let opacity = pane.effective_opacity();
        for triangle in vertices.as_chunks::<3>().0 {
            let points = [0, 1, 2].map(|i| crate::world::transform_pose(pose, triangle[i]));
            let normal = normal_of(points[0], points[1], points[2]);
            for pos in points {
                glass.push(GpuVertex {
                    pos, normal, albedo,
                    shade: opacity,
                    uv: [pane.ior, roughness],
                    joints: [0; 4], weights: [0; 4],
                });
            }
        }
    }
    let pack = Pack {
        glass,
        grid,
        objects,
        spotlights: (0..lamps.len())
            .filter_map(|i| world.scene.spotlight(i).map(|spot| (i, spot)))
            .collect(),
        lamps,
        projectors: std::array::from_fn(|i| world.projectors.get(i).copied()),
        occs,
        eye,
        terrain_horizon_m: world.terrain_horizon_m,
        relative_z: 0.0,
        monitor: None,
        scope_mask: None,
        floor_center: floor_center_of(&world.scene),
        floor_half_x: world.scene.floor.half_x,
        floor_half_z: world.scene.floor.half_z,
        floor_color: world.scene.floor.color,
        ceiling: ceiling_of(&world.scene),
        sky: sky_of(&world.scene),
        fire,
        puffs,
        view_right: [0.0; 3],
        view_up: [0.0, 1.0, 0.0],
        view_forward: [0.0, 0.0, -1.0],
        view_tan: (30.0_f32.to_radians()).tan(),
        view_parallel: 0.0,
        view_aspect: 1.0,
        debug_view: 0,
        draws,
        draw_object,
        draw_occluder,
        draw_skin,
        bones,
        tables,
    };
    (pack, ranges, stats)
}

enum StagedDraw {
    Ready {
        draw: PackedDraw,
        color: [f32; 3],
        object_index: usize,
    },
    Particle {
        index: usize,
        color: [f32; 3],
    },
}

fn particle_cards(object: &crate::world::Object) -> bool {
    matches!(object.kind, DrawKind::Particles { density, .. } if density <= 0.0)
}

fn gpu_object(color: [f32; 3]) -> GpuObject {
    GpuObject {
        first: 0,
        count: 1,
        texture: 0,
        color,
    }
}

pub(crate) fn shape_vertex_bytes(world: &World, source: &ShapeSource) -> u64 {
    if let ShapeSource::MeshRef { object_index, .. } = source {
        if let Some(DrawKind::Terrain { patch, .. }) = world.objects.get(*object_index).map(|o| &o.kind) {
            return patch.storage_bytes();
        }
        let len = match world.objects.get(*object_index).map(|o| &o.kind) {
            Some(DrawKind::Mesh { vertices, .. }) => vertices.len(),
            Some(DrawKind::SkinnedMesh { vertices, .. }) => vertices.len(),
            _ => 0,
        };
        return (len / 3 * 3 * std::mem::size_of::<GpuVertex>()) as u64;
    }
    (build_shape(world, source).len() * std::mem::size_of::<GpuVertex>()) as u64
}

fn packed_material_flags(flags: u32) -> u32 {
    if flags & crate::MAT_DETAIL_HEIGHT == 0 || crate::gate::guard(crate::gate::DETAIL_HEIGHT) {
        flags
    } else {
        flags & !crate::MAT_DETAIL_HEIGHT
    }
}

// A stable lane owns each object's geometry key even when visibility changes.
// Restore scene order before relief, admission, particle and palette processing.
fn stage_visible(world: &World, eye: [f32; 3], visible: &[usize], memory: &mut FrameMemory) -> Vec<StagedDraw> {
    use crate::budget::{MeshKeys, PACK_LANES};
    let stage = |index: usize, keys: &mut MeshKeys| {
        let object = &world.objects[index];
        let color = object_color(world, object);
        if particle_cards(object) {
            return Some(StagedDraw::Particle { index, color });
        }
        let draw = draw_with_keys(world, index, object, eye, None, color, keys)?;
        Some(StagedDraw::Ready { draw, color, object_index: index })
    };
    if visible.len() < 1024 || std::thread::available_parallelism().is_ok_and(|n| n.get() < PACK_LANES) {
        return visible.iter().filter_map(|&i| stage(i, &mut memory.mesh_keys[i % PACK_LANES])).collect();
    }
    let mut lanes: [Vec<Option<StagedDraw>>; PACK_LANES] = Default::default();
    std::thread::scope(|scope| {
        let mut work = lanes.iter_mut().zip(&mut memory.mesh_keys).enumerate();
        let run = |(lane, (out, keys)): (usize, (&mut Vec<Option<StagedDraw>>, &mut MeshKeys))| {
            out.reserve(visible.len().div_ceil(PACK_LANES));
            for &index in visible {
                if index % PACK_LANES == lane {
                    out.push(stage(index, keys));
                }
            }
        };
        let first = work.next();
        for batch in work {
            scope.spawn(move || run(batch));
        }
        if let Some(batch) = first {
            run(batch);
        }
    });
    let mut ready = lanes.map(Vec::into_iter);
    visible.iter().filter_map(|&i| ready[i % PACK_LANES].next().flatten()).collect()
}

pub(crate) fn pack_draw(
    world: &World,
    object_index: usize,
    object: &crate::world::Object,
    eye: [f32; 3],
    place: Option<AtlasPlace>,
    color: [f32; 3],
    memory: &mut FrameMemory,
) -> Option<PackedDraw> {
    let keys = &mut memory.mesh_keys[object_index % crate::budget::PACK_LANES];
    draw_with_keys(world, object_index, object, eye, place, color, keys)
}

fn draw_with_keys(
    world: &World,
    object_index: usize,
    object: &crate::world::Object,
    eye: [f32; 3],
    place: Option<AtlasPlace>,
    color: [f32; 3],
    memory: &mut crate::budget::MeshKeys,
) -> Option<PackedDraw> {
    match &object.kind {
        DrawKind::Fixed(FixedPart::Floor) => {
            let half_x = world.scene.floor.half_x;
            let half_z = world.scene.floor.half_z;
            let place = world.scene.floor_translation();
            let key = shape_key(1, &[half_x, half_z]);
            Some(PackedDraw::Shape {
                key,
                model: translation(place.x, place.y, place.z),
                color,
                emission: [0.0; 3],
                color_rect: [0.0; 4],
                normal_rect: [0.0; 4],
                cutoff: 0.0,
                roughness: 1.0,
                metallic: 0.0,
                material_flags: 0,
                source: ShapeSource::Floor { half_x, half_z },
            })
        }
        DrawKind::Fixed(FixedPart::Ceiling) => {
            let half_x = world.scene.floor.half_x;
            let half_z = world.scene.floor.half_z;
            let height = world.scene.ceiling.as_ref()?.height;
            let place = world.scene.floor_translation();
            let key = shape_key(6, &[half_x, half_z]);
            Some(PackedDraw::Shape {
                key,
                model: translation(place.x, height, place.z),
                color,
                emission: [0.0; 3],
                color_rect: [0.0; 4],
                normal_rect: [0.0; 4],
                cutoff: 0.0,
                roughness: 1.0,
                metallic: 0.0,
                material_flags: 0,
                source: ShapeSource::Ceiling { half_x, half_z },
            })
        }
        DrawKind::Fixed(FixedPart::Wall(index)) => {
            let wall = world.scene.wall_at(*index).cloned()?;
            let handle = world.scene.wall_handle(*index)?;
            let half = [wall.half_x, wall.height * 0.5, wall.half_z];
            let offset = Vec3::new(0.0, wall.base + wall.height * 0.5, 0.0);
            // A wall lower than the eye shows its top; a raised one (lintel, sill, roof
            // slab) shows its underside too. The fourth key value names the faces.
            let bottom = wall.base > 0.0;
            let key = shape_key(
                2,
                &[half[0], half[1], half[2], if bottom { 3.0 } else { 1.0 }],
            );
            Some(PackedDraw::Shape {
                key,
                model: crate::world::analytic_model(&world.scene, handle, offset),
                color,
                emission: [0.0; 3],
                color_rect: [0.0; 4],
                normal_rect: [0.0; 4],
                cutoff: 0.0,
                roughness: 1.0,
                metallic: 0.0,
                material_flags: 0,
                source: ShapeSource::Box {
                    half,
                    top: true,
                    bottom,
                },
            })
        }
        DrawKind::Fixed(FixedPart::Solid(index)) => {
            let solid = world.scene.solid_at(*index).cloned()?;
            match solid.shape {
                Shape::Square => {
                    let half = solid.size * 0.5;
                    let extent = [half, solid.height * 0.5, half];
                    let handle = world.scene.solid_handle(*index)?;
                    let offset = Vec3::new(0.0, solid.height * 0.5, 0.0);
                    let key = shape_key(2, &[extent[0], extent[1], extent[2], 1.0]);
                    Some(PackedDraw::Shape {
                        key,
                        model: crate::world::analytic_model(&world.scene, handle, offset),
                        color,
                        emission: [0.0; 3],
                        color_rect: [0.0; 4],
                        normal_rect: [0.0; 4],
                        cutoff: 0.0,
                        roughness: 1.0,
                        metallic: 0.0,
                        material_flags: 0,
                        source: ShapeSource::Box {
                            half: extent,
                            top: true,
                            bottom: false,
                        },
                    })
                }
                Shape::Circle => {
                    let radius = solid.size * 0.5;
                    let key = shape_key(3, &[radius, solid.height]);
                    let handle = world.scene.solid_handle(*index)?;
                    Some(PackedDraw::Shape {
                        key,
                        model: crate::world::analytic_model(&world.scene, handle, Vec3::ZERO),
                        color,
                        emission: [0.0; 3],
                        color_rect: [0.0; 4],
                        normal_rect: [0.0; 4],
                        cutoff: 0.0,
                        roughness: 1.0,
                        metallic: 0.0,
                        material_flags: 0,
                        source: ShapeSource::Cylinder {
                            radius,
                            height: solid.height,
                        },
                    })
                }
            }
        }
        DrawKind::Mesh { pose, emission, surface, .. }
        | DrawKind::SkinnedMesh { pose, emission, surface, .. } => {
            let (tag, vertices, texcoords, colors, morph) = match &object.kind {
                DrawKind::Mesh { vertices, texcoords, colors, .. } =>
                    (4, &vertices[..], &texcoords[..], &colors[..], &[][..]),
                DrawKind::SkinnedMesh { vertices, texcoords, colors, morph, .. } =>
                    (6, &vertices[..], &texcoords[..], &colors[..], &morph[..]),
                _ => return None,
            };
            let shade = world
                .surfaces
                .get(surface.unwrap_or(usize::MAX))
                .is_some_and(|s| s.two_sided)
                .then_some(1.2)
                .unwrap_or(1.0);
            let mut key = memory.cached_mesh_key(
                &crate::budget::MeshKeyInput {
                    world_id: world.identity(),
                    object_index,
                    positions: vertices,
                    uvs: texcoords,
                    colors,
                    shade,
                    morph,
                },
                || shape_key_mesh(tag, vertices, texcoords, colors, shade, morph, &object.kind),
            );
            // Indirect plant commands use non-indexed draws, even if a rigid copy
            // of the same mesh is already resident with an index stream.
            if surface.is_some_and(|slot| world.plants.contains_key(&slot)) {
                key ^= u64::from_le_bytes(*b"plant_vb");
            }
            // The shape's vertices carry the colours, so the draw does not tint them.
            let color = if colors.is_empty() { color } else { [1.0; 3] };
            let (color_rect, normal_rect, cutoff, roughness, metallic, mut material_flags) = world
                .surfaces
                .get(surface.unwrap_or(usize::MAX))
                .map(|s| {
                    (
                        s.color.map(|v| v as f32),
                        s.normal.map(|v| v as f32),
                        s.cutoff,
                        s.roughness,
                        s.metallic,
                        s.material_flags,
                    )
                })
                .unwrap_or(([0.0; 4], [0.0; 4], 0.0, 1.0, 0.0, 0));
            if let Some(map) = world.mesh_occlusion(&object.kind) {
                key ^= map.vertex_key;
                material_flags |= MAT_OCCLUSION | (u32::from(map.strength) << 8);
            }
            Some(PackedDraw::Shape {
                key,
                model: *pose,
                color,
                emission: *emission,
                color_rect,
                normal_rect,
                cutoff,
                roughness,
                metallic,
                material_flags: packed_material_flags(material_flags),
                source: ShapeSource::MeshRef {
                    object_index,
                    shade,
                },
            })
        }
        DrawKind::Terrain { patch, surface, blend } => {
            let material = world.surfaces.get(*surface)?;
            let weight = if crate::gate::guard(crate::gate::TERRAIN_MORPH) {
                blend.clamp(0.0, 1.0)
            } else {
                0.0
            };
            Some(PackedDraw::Shape {
                key: patch.key,
                model: crate::world::identity_pose(),
                color: [1.0; 3],
                emission: [0.0; 3],
                color_rect: material.color.map(|v| v as f32),
                normal_rect: [0.0, 0.0, 0.0, -weight],
                cutoff: 0.0,
                roughness: material.roughness,
                metallic: material.metallic,
                material_flags: packed_material_flags(material.material_flags) | crate::MAT_TERRAIN,
                source: ShapeSource::MeshRef { object_index, shade: 1.0 },
            })
        }
        DrawKind::Particles { .. } => {
            let mut verts = Vec::new();
            push_object(&mut verts, world, object, eye, place);
            if verts.is_empty() {
                None
            } else {
                Some(PackedDraw::Dynamic(verts))
            }
        }
        DrawKind::Shader {
            space: ShaderSpace::Mesh,
            displacement: Some(map),
            ..
        } => {
            let mut baked = Vec::new();
            push_height(&mut baked, map, [1.0, 1.0, 1.0]);
            if baked.is_empty() {
                return None;
            }
            let key = shape_key_verts(5, &baked);
            Some(PackedDraw::Shape {
                key,
                model: crate::world::identity_pose(),
                color,
                emission: [0.0; 3],
                color_rect: [0.0; 4],
                normal_rect: [0.0; 4],
                cutoff: 0.0,
                roughness: 1.0,
                metallic: 0.0,
                material_flags: 0,
                source: ShapeSource::Baked(baked),
            })
        }
        DrawKind::Shader { .. } => None,
    }
}

fn shape_key(tag: u64, values: &[f32]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    tag.hash(&mut hasher);
    for value in values {
        value.to_bits().hash(&mut hasher);
    }
    hasher.finish()
}

fn shape_key_mesh(
    tag: u64,
    positions: &[[f32; 3]],
    uvs: &[[f32; 2]],
    colors: &[[f32; 3]],
    shade: f32,
    morph: &[[f32; 3]],
    kind: &DrawKind,
) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    tag.hash(&mut hasher);
    shade.to_bits().hash(&mut hasher);
    if let DrawKind::SkinnedMesh { normals, joints, weights, .. } = kind {
        joints.hash(&mut hasher);
        for normal in normals.iter() {
            normal.map(f32::to_bits).hash(&mut hasher);
        }
        for blend in weights.iter() {
            blend.map(unorm16).hash(&mut hasher);
        }
    }
    // Hash contiguous streams in bulk, including their boundaries.
    for stream in [positions.as_flattened(), uvs.as_flattened(), colors.as_flattened(), morph.as_flattened()] {
        stream.len().hash(&mut hasher);
        hasher.write(crate::gpu::float_bytes(stream));
    }
    hasher.finish()
}

fn shape_key_verts(tag: u64, verts: &[GpuVertex]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    tag.hash(&mut hasher);
    for vertex in verts {
        for value in vertex.pos {
            value.to_bits().hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// The roof is a plane like the floor, so the light shaders test it directly and it
/// takes no occluder slot.
fn sky_of(scene: &genos_scene::Scene) -> [f32; 3] {
    let scale = scene.lighting.sky_ambient_scale();
    scene.sky.as_ref().map_or([0.0; 3], |sky| {
        [
            sky.color[0].max(0.0) * scale[0],
            sky.color[1].max(0.0) * scale[1],
            sky.color[2].max(0.0) * scale[2],
        ]
    })
}

fn ceiling_of(scene: &genos_scene::Scene) -> [f32; 4] {
    match &scene.ceiling {
        Some(ceiling) => [
            ceiling.height,
            ceiling.color[0],
            ceiling.color[1],
            ceiling.color[2],
        ],
        None => [0.0; 4],
    }
}

fn push_ceiling_local(out: &mut Vec<GpuVertex>, half_x: f32, half_z: f32, color: [f32; 3]) {
    let n = [0.0, -1.0, 0.0];
    push_tri(
        out,
        [-half_x, 0.0, -half_z],
        [half_x, 0.0, half_z],
        [half_x, 0.0, -half_z],
        n,
        color,
    );
    push_tri(
        out,
        [-half_x, 0.0, -half_z],
        [-half_x, 0.0, half_z],
        [half_x, 0.0, half_z],
        n,
        color,
    );
}

fn push_floor_local(out: &mut Vec<GpuVertex>, half_x: f32, half_z: f32, color: [f32; 3]) {
    let n = [0.0, 1.0, 0.0];
    push_tri(
        out,
        [-half_x, 0.0, -half_z],
        [half_x, 0.0, -half_z],
        [half_x, 0.0, half_z],
        n,
        color,
    );
    push_tri(
        out,
        [-half_x, 0.0, -half_z],
        [half_x, 0.0, half_z],
        [-half_x, 0.0, half_z],
        n,
        color,
    );
}

/// Corners of the floor, walls, and solids the shaded draw would rasterize.
/// Each triangle is three positions. A second object on the same faces adds its corners.
pub(crate) fn shape_corners(world: &World, view_proj: &[f32; 16]) -> Vec<[f32; 3]> {
    let mut verts = Vec::new();
    for object in &world.objects {
        if object.hidden || !crate::world::in_view(view_proj, relief::bounds(world, object)) {
            continue;
        }
        if !matches!(object.kind, DrawKind::Fixed(_)) {
            continue;
        }
        push_object(&mut verts, world, object, [0.0, 0.0, 0.0], None);
    }
    verts.into_iter().map(|vert| vert.pos).collect()
}

/// Byte offset of the tail in the scene block (scene_data.glsl): the fixed fields end
/// here and the lamps, occluders and grid words follow.
pub const SCENE_TAIL: usize = 288 + 10 * 16;

/// Bytes matching the std430 scene block the shaders read (scene_data.glsl): the fixed
/// fields, then a tail of 16-byte words with the lamps (two words each), the occluders
/// (four each) and the grid words (four per tail word). Past [`SCENE_CAPACITY`] the
/// last lamps, occluders or grid cells are dropped, never written out of bounds.
pub fn scene_bytes(pack: &Pack) -> Vec<u8> {
    let tail_words =
        |lamps: usize, occs: usize, grid: usize| lamps * 2 + occs * 4 + grid.div_ceil(4);
    let projectors = if crate::gate::guard(crate::gate::PROJECTORS) {
        pack.projectors.iter().flatten().count()
    } else {
        0
    };
    let room = (SCENE_CAPACITY - SCENE_TAIL) / 16 - projectors * 3 - pack.spotlights.len() * 2;
    let mut lamp_count = pack.lamps.len().min(MAX_LAMPS);
    let mut occ_count = pack.occs.len().min(MAX_OCCLUDERS);
    let mut grid = pack.grid.clone();
    if tail_words(lamp_count, occ_count, grid.words.len()) > room {
        // Over capacity: keep the lamps and occluders, drop the grid lists (every cell
        // empty), then trim the lists themselves if even that does not fit.
        grid = build_grid(&[], &[], pack.eye, genos_scene::CAMERA_FAR);
        lamp_count = lamp_count.min(room / 4);
        occ_count = occ_count.min((room - lamp_count * 2) / 4);
    }
    let spots = &pack.spotlights[..pack.spotlights.partition_point(|(i, _)| *i < lamp_count)];
    let words = tail_words(lamp_count, occ_count, grid.words.len()) + spots.len() * 2;
    let mut bytes = Vec::with_capacity(SCENE_TAIL + (words + projectors * 3) * 16);
    if projectors != 0 {
        grid.lamp[3] = f32::from_bits(u32::try_from(words * 4 + projectors).unwrap_or(0));
    }
    push_u32(&mut bytes, lamp_count as u32);
    push_u32(&mut bytes, occ_count as u32);
    push_u32(&mut bytes, pack.objects.len() as u32);
    push_u32(&mut bytes, 0);
    push_f32(&mut bytes, pack.eye[0]);
    push_f32(&mut bytes, pack.eye[1]);
    push_f32(&mut bytes, pack.eye[2]);
    push_f32(&mut bytes, pack.terrain_horizon_m);
    push_f32(&mut bytes, pack.fire.position[0]);
    push_f32(&mut bytes, pack.fire.position[1]);
    push_f32(&mut bytes, pack.fire.position[2]);
    push_f32(&mut bytes, pack.fire.strength);
    push_f32(&mut bytes, pack.fire.color[0]);
    push_f32(&mut bytes, pack.fire.color[1]);
    push_f32(&mut bytes, pack.fire.color[2]);
    push_f32(&mut bytes, 0.0);
    push_f32(&mut bytes, pack.floor_center[0]);
    push_f32(&mut bytes, pack.floor_center[1]);
    push_f32(&mut bytes, pack.floor_center[2]);
    push_f32(&mut bytes, pack.floor_half_x);
    push_f32(&mut bytes, pack.floor_half_z);
    push_f32(&mut bytes, pack.floor_color[0]);
    push_f32(&mut bytes, pack.floor_color[1]);
    push_f32(&mut bytes, pack.floor_color[2]);
    push_f32(&mut bytes, pack.view_right[0]);
    push_f32(&mut bytes, pack.view_right[1]);
    push_f32(&mut bytes, pack.view_right[2]);
    push_f32(&mut bytes, pack.view_tan);
    push_f32(&mut bytes, pack.view_up[0]);
    push_f32(&mut bytes, pack.view_up[1]);
    push_f32(&mut bytes, pack.view_up[2]);
    push_f32(&mut bytes, pack.view_parallel);
    push_f32(&mut bytes, pack.view_forward[0]);
    push_f32(&mut bytes, pack.view_forward[1]);
    push_f32(&mut bytes, pack.view_forward[2]);
    push_f32(&mut bytes, pack.view_aspect);
    for value in pack.ceiling {
        push_f32(&mut bytes, value);
    }
    for value in pack.sky {
        push_f32(&mut bytes, value);
    }
    push_f32(&mut bytes, pack.relative_z);
    for value in grid.occ.into_iter().chain(grid.lamp) {
        push_f32(&mut bytes, value);
    }
    for value in grid.dims {
        push_u32(&mut bytes, value);
    }
    let lamp_at = 0u32;
    let occ_at = lamp_at + lamp_count as u32 * 2;
    let spot_at = occ_at + occ_count as u32 * 4;
    let grid_at = spot_at + u32::try_from(spots.len()).unwrap_or(0) * 2;
    for value in [lamp_at, occ_at, grid_at, grid.suns] {
        push_u32(&mut bytes, value);
    }
    for value in grid.at.into_iter().chain([pack.debug_view]) {
        push_u32(&mut bytes, value);
    }
    for value in pack.scope_mask.map_or([0.; 8], crate::scope::ScopeMask::lighting_words) {
        push_f32(&mut bytes, value);
    }
    for value in pack.monitor.unwrap_or_default().into_iter().flatten() {
        push_f32(&mut bytes, value);
    }
    debug_assert_eq!(bytes.len(), SCENE_TAIL);
    let mut next_spot = 0;
    for (i, lamp) in pack.lamps[..lamp_count].iter().enumerate() {
        push_f32(&mut bytes, lamp.pos[0]);
        push_f32(&mut bytes, lamp.pos[1]);
        push_f32(&mut bytes, lamp.pos[2]);
        // A negative tag points to the cone word after the occluders.
        let tag = if spots.get(next_spot).is_some_and(|(index, _)| *index == i) {
            let offset = spot_at + u32::try_from(next_spot).unwrap_or(0) * 2;
            next_spot += 1;
            -(offset as f32)
        } else {
            f32::from(lamp.directional)
        };
        push_f32(&mut bytes, tag);
        push_f32(&mut bytes, lamp.color[0]);
        push_f32(&mut bytes, lamp.color[1]);
        push_f32(&mut bytes, lamp.color[2]);
        push_f32(&mut bytes, if lamp.directional { 0.0 } else { lamp.range });
    }
    for occ in &pack.occs[..occ_count] {
        let (s, c) = occ.yaw.sin_cos();
        push_f32(&mut bytes, occ.center[0]);
        push_f32(&mut bytes, occ.center[1]);
        push_f32(&mut bytes, occ.center[2]);
        push_f32(&mut bytes, occ.shape);
        push_f32(&mut bytes, occ.half_x);
        push_f32(&mut bytes, occ.height);
        push_f32(&mut bytes, occ.half_z);
        push_f32(&mut bytes, occ.radius);
        push_f32(&mut bytes, occ.albedo[0]);
        push_f32(&mut bytes, occ.albedo[1]);
        push_f32(&mut bytes, occ.albedo[2]);
        push_f32(&mut bytes, occ.absorption);
        push_f32(&mut bytes, occ.reflectance);
        push_f32(&mut bytes, occ.color_mix);
        push_f32(&mut bytes, c);
        push_f32(&mut bytes, s);
    }
    for &(index, spot) in spots {
        for value in [spot.axis.x, spot.axis.y, spot.axis.z, spot.outer_cos] {
            push_f32(&mut bytes, value);
        }
        push_u32(&mut bytes, u32::try_from(index).unwrap_or(u32::MAX));
        push_u32(&mut bytes, u32::from(spot.soft_spill));
        bytes.extend_from_slice(&[0; 8]);
    }
    for word in &grid.words {
        push_u32(&mut bytes, *word);
    }
    while !bytes.len().is_multiple_of(16) {
        push_u32(&mut bytes, 0);
    }
    for light in pack.projectors.iter().flatten().take(projectors) {
        let p = light.origin;
        let d = light.direction.normalize();
        let [r, g, b] = light.color;
        for value in [
            p.x, p.y, p.z, light.range,
            d.x, d.y, d.z, light.radius,
            r, g, b, light.spread,
        ] {
            push_f32(&mut bytes, value);
        }
    }
    debug_assert!(
        bytes.len() <= SCENE_CAPACITY,
        "scene block is {} bytes",
        bytes.len()
    );
    bytes
}

pub(crate) fn apply_view(pack: &mut Pack, camera: &genos_scene::Camera, aspect: f32) {
    let (right, up, forward) = camera.basis();
    pack.view_right = [right.x, right.y, right.z];
    pack.view_up = [up.x, up.y, up.z];
    pack.view_forward = [forward.x, forward.y, forward.z];
    pack.view_tan = camera.view_tan;
    pack.view_parallel = camera.parallel_half.max(0.0);
    pack.view_aspect = aspect.max(0.01);
}

pub fn overlay_vertex(pos: [f32; 3], color: [f32; 3]) -> GpuVertex {
    GpuVertex {
        pos,
        albedo: color,
        normal: [0.0; 3],
        shade: 0.0,
        uv: [-1.0, -1.0],
        joints: [0; 4],
        weights: [0; 4],
    }
}

fn occluder(world: &World, object: &crate::world::Object) -> Option<GpuOcc> {
    match &object.kind {
        DrawKind::Fixed(FixedPart::Floor) | DrawKind::Fixed(FixedPart::Ceiling) => None,
        DrawKind::Fixed(FixedPart::Wall(index)) => {
            let wall = world.scene.wall_at(*index).cloned()?;
            let place = world.scene.wall_point(
                *index,
                Vec3::new(
                    wall.position.x,
                    wall.position.y + wall.base + wall.height * 0.5,
                    wall.position.z,
                ),
            );
            let yaw = world.scene.wall_yaw(*index);
            Some(GpuOcc {
                center: [place.x, place.y, place.z],
                shape: 0.0,
                half_x: wall.half_x,
                height: wall.height,
                half_z: wall.half_z,
                radius: 0.0,
                albedo: wall.color,
                absorption: wall.absorption,
                reflectance: wall.reflectance,
                color_mix: wall.color_mix,
                yaw,
            })
        }
        DrawKind::Fixed(FixedPart::Solid(index)) => {
            let solid = world.scene.solid_at(*index).cloned()?;
            let mut occ = solid_occ(&solid);
            let place = world.scene.solid_point(
                *index,
                Vec3::new(
                    solid.position.x,
                    solid.position.y + solid.height * 0.5,
                    solid.position.z,
                ),
            );
            occ.center = [place.x, place.y, place.z];
            occ.yaw = world.scene.solid_yaw(*index);
            Some(occ)
        }
        _ => Some(GpuOcc {
            center: object.bounds.center,
            shape: 0.0,
            half_x: object.bounds.half[0],
            height: object.bounds.half[1] * 2.0,
            half_z: object.bounds.half[2],
            radius: 0.0,
            albedo: object_color(world, object),
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
            yaw: 0.0,
        }),
    }
}

fn solid_occ(solid: &genos_scene::Solid) -> GpuOcc {
    let half = solid.size * 0.5;
    let shape = match solid.shape {
        Shape::Square => 0.0,
        Shape::Circle => 1.0,
    };
    GpuOcc {
        center: [solid.position.x, solid.height * 0.5, solid.position.z],
        shape,
        half_x: half,
        height: solid.height,
        half_z: half,
        radius: half,
        albedo: solid.color,
        absorption: solid.absorption,
        reflectance: solid.reflectance,
        color_mix: solid.color_mix,
        yaw: 0.0,
    }
}

fn object_color(world: &World, object: &crate::world::Object) -> [f32; 3] {
    match &object.kind {
        DrawKind::Terrain { .. } => [1.0; 3],
        DrawKind::Fixed(FixedPart::Floor) => world.scene.floor.color,
        DrawKind::Fixed(FixedPart::Ceiling) => world
            .scene
            .ceiling
            .as_ref()
            .map_or([1.0, 1.0, 1.0], |ceiling| ceiling.color),
        DrawKind::Fixed(FixedPart::Wall(index)) => world
            .scene
            .wall_at(*index)
            .map(|wall| wall.color)
            .unwrap_or([1.0; 3]),
        DrawKind::Fixed(FixedPart::Solid(index)) => world
            .scene
            .solid_at(*index)
            .map(|solid| solid.color)
            .unwrap_or([1.0; 3]),
        DrawKind::Mesh { color, .. }
        | DrawKind::SkinnedMesh { color, .. }
        | DrawKind::Particles { color, .. }
        | DrawKind::Shader { color, .. } => *color,
    }
}

fn push_object(
    out: &mut Vec<GpuVertex>,
    world: &World,
    object: &crate::world::Object,
    eye: [f32; 3],
    place: Option<AtlasPlace>,
) {
    match &object.kind {
        DrawKind::Fixed(FixedPart::Floor) => push_floor(out, world),
        DrawKind::Fixed(FixedPart::Ceiling) => {
            if let Some(ceiling) = world.scene.ceiling.clone() {
                let position = world.scene.floor.position;
                let half_x = world.scene.floor.half_x;
                let half_z = world.scene.floor.half_z;
                let place = world.scene.floor_translation();
                let (x, y, z) = if same_point(place, position) {
                    (position.x, ceiling.height, position.z)
                } else {
                    (place.x, ceiling.height + (place.y - position.y), place.z)
                };
                let mut local = Vec::new();
                push_ceiling_local(&mut local, half_x, half_z, ceiling.color);
                for mut vertex in local {
                    vertex.pos[0] += x;
                    vertex.pos[1] += y;
                    vertex.pos[2] += z;
                    out.push(vertex);
                }
            }
        }
        DrawKind::Fixed(FixedPart::Wall(index)) => {
            if let (Some(wall), Some(handle)) = (
                world.scene.wall_at(*index).cloned(),
                world.scene.wall_handle(*index),
            ) {
                let first = out.len();
                push_box(
                    out,
                    wall.color,
                    [0.0, 0.0, 0.0],
                    [wall.half_x, wall.height * 0.5, wall.half_z],
                    true,
                    wall.base > 0.0,
                );
                let model = crate::world::analytic_model(
                    &world.scene,
                    handle,
                    Vec3::new(0.0, wall.base + wall.height * 0.5, 0.0),
                );
                transform_shape_vertices(out, first, &model);
            }
        }
        DrawKind::Fixed(FixedPart::Solid(index)) => {
            if let (Some(solid), Some(handle)) = (
                world.scene.solid_at(*index).cloned(),
                world.scene.solid_handle(*index),
            ) {
                let first = out.len();
                match solid.shape {
                    Shape::Square => {
                        let half = solid.size * 0.5;
                        push_box(
                            out,
                            solid.color,
                            [0.0, 0.0, 0.0],
                            [half, solid.height * 0.5, half],
                            true,
                            false,
                        );
                        let model = crate::world::analytic_model(
                            &world.scene,
                            handle,
                            Vec3::new(0.0, solid.height * 0.5, 0.0),
                        );
                        transform_shape_vertices(out, first, &model);
                    }
                    Shape::Circle => {
                        push_cylinder(out, solid.color, 0.0, 0.0, solid.size * 0.5, solid.height);
                        let model = crate::world::analytic_model(&world.scene, handle, Vec3::ZERO);
                        transform_shape_vertices(out, first, &model);
                    }
                }
            }
        }
        DrawKind::Mesh {
            vertices,
            normals,
            texcoords,
            color,
            colors,
            pose,
            surface,
            ..
        } => {
            let shade = world
                .surfaces
                .get(surface.unwrap_or(usize::MAX))
                .is_some_and(|s| s.two_sided)
                .then_some(1.2)
                .unwrap_or(1.0);
            push_mesh(
                out, vertices, normals, texcoords, shade, *color, colors, pose,
            );
        }
        DrawKind::SkinnedMesh {
            vertices,
            morph,
            normals,
            texcoords,
            color,
            colors,
            joints,
            weights,
            pose,
            surface,
            ..
        } => {
            let shade = world
                .surfaces
                .get(surface.unwrap_or(usize::MAX))
                .is_some_and(|s| s.two_sided)
                .then_some(1.2)
                .unwrap_or(1.0);
            push_skinned_mesh(
                out, vertices, morph, normals, texcoords, shade, *color, colors, joints, weights, pose,
            );
        }
        DrawKind::Particles {
            density,
            points,
            size,
            ..
        } => {
            if *density > 0.0 {
                push_fog_billboard(out, points, *size, eye);
            } else {
                push_particle_cards(out, object, eye, place);
            }
        }
        DrawKind::Shader {
            space: ShaderSpace::Mesh,
            displacement: Some(map),
            color,
        } => push_height(out, map, *color),
        DrawKind::Shader { .. } | DrawKind::Terrain { .. } => {}
    }
}

fn push_floor(out: &mut Vec<GpuVertex>, world: &World) {
    let position = world.scene.floor.position;
    let half_x = world.scene.floor.half_x;
    let half_z = world.scene.floor.half_z;
    let color = world.scene.floor.color;
    let place = world.scene.floor_translation();
    let (x, y, z) = if same_point(place, position) {
        (position.x, 0.0, position.z)
    } else {
        (place.x, place.y - position.y, place.z)
    };
    let x0 = x - half_x;
    let x1 = x + half_x;
    let z0 = z - half_z;
    let z1 = z + half_z;
    let n = [0.0, 1.0, 0.0];
    push_tri(out, [x0, y, z0], [x1, y, z0], [x1, y, z1], n, color);
    push_tri(out, [x0, y, z0], [x1, y, z1], [x0, y, z1], n, color);
}

/// Move local vertices into the world with a full model, including pitch, roll, and scale.
fn transform_shape_vertices(out: &mut [GpuVertex], first: usize, model: &[f32; 16]) {
    let matrix = genos_math::Mat4 { cols: *model };
    let inverse = matrix.inverse();
    for vert in &mut out[first..] {
        vert.pos = crate::world::transform_pose(model, vert.pos);
        let n = Vec3::new(vert.normal[0], vert.normal[1], vert.normal[2]);
        let c = inverse.cols;
        let world_n = Vec3::new(
            Vec3::new(c[0], c[1], c[2]).dot(n),
            Vec3::new(c[4], c[5], c[6]).dot(n),
            Vec3::new(c[8], c[9], c[10]).dot(n),
        );
        let len = world_n.length();
        if len > 1.0e-12 {
            let u = world_n * (1.0 / len);
            vert.normal = [u.x, u.y, u.z];
        }
    }
}

fn push_box(
    out: &mut Vec<GpuVertex>,
    color: [f32; 3],
    center: [f32; 3],
    half: [f32; 3],
    top: bool,
    bottom: bool,
) {
    let x0 = center[0] - half[0];
    let x1 = center[0] + half[0];
    let y0 = center[1] - half[1];
    let y1 = center[1] + half[1];
    let z0 = center[2] - half[2];
    let z1 = center[2] + half[2];
    let face = |out: &mut Vec<GpuVertex>, a, b, c, d, n| {
        push_tri(out, a, b, c, n, color);
        push_tri(out, a, c, d, n, color);
    };
    face(
        out,
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
        [0.0, 0.0, 1.0],
    );
    face(
        out,
        [x1, y0, z0],
        [x0, y0, z0],
        [x0, y1, z0],
        [x1, y1, z0],
        [0.0, 0.0, -1.0],
    );
    face(
        out,
        [x1, y0, z1],
        [x1, y0, z0],
        [x1, y1, z0],
        [x1, y1, z1],
        [1.0, 0.0, 0.0],
    );
    face(
        out,
        [x0, y0, z0],
        [x0, y0, z1],
        [x0, y1, z1],
        [x0, y1, z0],
        [-1.0, 0.0, 0.0],
    );
    if top {
        face(
            out,
            [x0, y1, z1],
            [x1, y1, z1],
            [x1, y1, z0],
            [x0, y1, z0],
            [0.0, 1.0, 0.0],
        );
    }
    if bottom {
        face(
            out,
            [x0, y0, z0],
            [x1, y0, z0],
            [x1, y0, z1],
            [x0, y0, z1],
            [0.0, -1.0, 0.0],
        );
    }
}

fn push_cylinder(
    out: &mut Vec<GpuVertex>,
    color: [f32; 3],
    x: f32,
    z: f32,
    radius: f32,
    height: f32,
) {
    let sides = 64u32;
    for i in 0..sides {
        let a0 = (i as f32) / sides as f32 * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32) / sides as f32 * std::f32::consts::TAU;
        let n0 = [a0.cos(), 0.0, a0.sin()];
        let n1 = [a1.cos(), 0.0, a1.sin()];
        let p0 = [x + n0[0] * radius, 0.0, z + n0[2] * radius];
        let p1 = [x + n1[0] * radius, 0.0, z + n1[2] * radius];
        let p2 = [p1[0], height, p1[2]];
        let p3 = [p0[0], height, p0[2]];
        // Radial normals meet at the shared edge, so the side has no bright facet line.
        let side = |out: &mut Vec<GpuVertex>, a, b, c, na, nb, nc| {
            for (pos, normal) in [(a, na), (b, nb), (c, nc)] {
                out.push(GpuVertex {
                    pos,
                    albedo: color,
                    normal,
                    shade: 1.0,
                    uv: [-1.0, -1.0],
                    joints: [0; 4],
                    weights: [0; 4],
                });
            }
        };
        side(out, p0, p1, p2, n0, n1, n1);
        side(out, p0, p2, p3, n0, n1, n0);
        // The cap sits just inside the side so a brighter top pixel cannot
        // stick out as a one-pixel ridge.
        let inset = (radius - 0.01).max(0.0);
        let t0 = [x + a0.cos() * inset, height, z + a0.sin() * inset];
        let t1 = [x + a1.cos() * inset, height, z + a1.sin() * inset];
        push_tri(out, [x, height, z], t0, t1, [0.0, 1.0, 0.0], color);
    }
}

pub(crate) fn mesh_normal(pose: &[f32; 16], n: [f32; 3], flat: [f32; 3]) -> [f32; 3] {
    let spun = [
        pose[0] * n[0] + pose[4] * n[1] + pose[8] * n[2],
        pose[1] * n[0] + pose[5] * n[1] + pose[9] * n[2],
        pose[2] * n[0] + pose[6] * n[1] + pose[10] * n[2],
    ];
    let len = (spun[0] * spun[0] + spun[1] * spun[1] + spun[2] * spun[2]).sqrt();
    if len > 1.0e-6 {
        [spun[0] / len, spun[1] / len, spun[2] / len]
    } else {
        flat
    }
}

fn push_mesh(
    out: &mut Vec<GpuVertex>,
    vertices: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    shade: f32,
    color: [f32; 3],
    colors: &[[f32; 3]],
    pose: &[f32; 16],
) {
    for (index, tri) in vertices.chunks(3).enumerate() {
        if tri.len() < 3 {
            continue;
        }
        let a = transform_pose(pose, tri[0]);
        let b = transform_pose(pose, tri[1]);
        let c = transform_pose(pose, tri[2]);
        let flat = normal_of(a, b, c);
        let corner = |k: usize| {
            let Some(n) = normals.get(index * 3 + k).copied() else {
                return flat;
            };
            mesh_normal(pose, n, flat)
        };
        let uv = |k: usize| uvs.get(index * 3 + k).copied().unwrap_or([-1.0, -1.0]);
        for (pos, k) in [(a, 0), (b, 1), (c, 2)] {
            out.push(GpuVertex {
                pos,
                albedo: colors.get(index * 3 + k).copied().unwrap_or(color),
                normal: corner(k),
                shade,
                uv: uv(k),
                joints: [0; 4],
                weights: [0; 4],
            });
        }
    }
}

fn push_skinned_mesh(
    out: &mut Vec<GpuVertex>,
    vertices: &[[f32; 3]],
    morph: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    shade: f32,
    color: [f32; 3],
    colors: &[[f32; 3]],
    joints: &[[u16; 4]],
    weights: &[[f32; 4]],
    pose: &[f32; 16],
) {
    for (index, tri) in vertices.chunks(3).enumerate() {
        if tri.len() < 3 {
            continue;
        }
        // Slot shapes go on the bind pose before the GPU skins it.
        let worn = |k: usize| {
            let p = tri[k];
            let d = morph.get(index * 3 + k).copied().unwrap_or([0.0; 3]);
            [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
        };
        let a = transform_pose(pose, worn(0));
        let b = transform_pose(pose, worn(1));
        let c = transform_pose(pose, worn(2));
        let flat = normal_of(a, b, c);
        let corner = |k: usize| {
            let Some(n) = normals.get(index * 3 + k).copied() else {
                return flat;
            };
            let spun = [
                pose[0] * n[0] + pose[4] * n[1] + pose[8] * n[2],
                pose[1] * n[0] + pose[5] * n[1] + pose[9] * n[2],
                pose[2] * n[0] + pose[6] * n[1] + pose[10] * n[2],
            ];
            let len = (spun[0] * spun[0] + spun[1] * spun[1] + spun[2] * spun[2]).sqrt();
            if len > 1.0e-6 {
                [spun[0] / len, spun[1] / len, spun[2] / len]
            } else {
                flat
            }
        };
        let uv = |k: usize| uvs.get(index * 3 + k).copied().unwrap_or([-1.0, -1.0]);
        for (pos, k) in [(a, 0), (b, 1), (c, 2)] {
            let vi = index * 3 + k;
            out.push(GpuVertex {
                pos,
                albedo: colors.get(vi).copied().unwrap_or(color),
                normal: corner(k),
                shade,
                uv: uv(k),
                joints: joints.get(vi).copied().unwrap_or([0; 4]),
                weights: weights.get(vi).copied().unwrap_or([0.0; 4]).map(unorm16),
            });
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct AtlasPlace {
    x: u32,
    y: u32,
    atlas_w: u32,
    atlas_h: u32,
    /// Atlas size the frame rectangle was measured in, before a budget scale.
    source_w: u32,
    source_h: u32,
}

struct AtlasLayout {
    width: u32,
    height: u32,
    places: Vec<Option<AtlasPlace>>,
}

fn particle_sources<'a>(world: &'a World, view_proj: &[f32; 16]) -> Vec<Option<&'a ParticleImage>> {
    world
        .objects
        .iter()
        .map(|object| match &object.kind {
            DrawKind::Particles { image, density, .. }
                if *density <= 0.0
                    && !object.hidden
                    && crate::world::in_view(view_proj, object.live_bounds(&world.scene)) =>
            {
                image.as_ref()
            }
            _ => None,
        })
        .collect()
}

fn source_key(sources: &[Option<&ParticleImage>]) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    for source in sources {
        match source {
            None => 0u8.hash(&mut hasher),
            Some(image) => {
                1u8.hash(&mut hasher);
                image.width.hash(&mut hasher);
                image.height.hash(&mut hasher);
                image.pixels.hash(&mut hasher);
                image.frames.len().hash(&mut hasher);
                for frame in &image.frames {
                    frame.x.hash(&mut hasher);
                    frame.y.hash(&mut hasher);
                    frame.width.hash(&mut hasher);
                    frame.height.hash(&mut hasher);
                }
            }
        }
    }
    hasher.finish()
}

fn atlas_layout(sources: &[Option<&ParticleImage>]) -> AtlasLayout {
    let mut cursor_x = 0u32;
    let mut cursor_y = 0u32;
    let mut row_h = 0u32;
    let mut used_w = 0u32;
    let mut used_h = 0u32;
    let mut spots: Vec<Option<(u32, u32)>> = Vec::new();
    for image in sources {
        let Some(image) = image else {
            spots.push(None);
            continue;
        };
        if image.width == 0
            || image.height == 0
            || image.width > ATLAS_EDGE
            || image.height > ATLAS_EDGE
        {
            spots.push(None);
            continue;
        }
        if cursor_x + image.width > ATLAS_EDGE {
            cursor_y += row_h;
            cursor_x = 0;
            row_h = 0;
        }
        if cursor_y + image.height > ATLAS_EDGE {
            spots.push(None);
            continue;
        }
        spots.push(Some((cursor_x, cursor_y)));
        cursor_x += image.width;
        row_h = row_h.max(image.height);
        used_w = used_w.max(cursor_x);
        used_h = used_h.max(cursor_y + image.height);
    }
    if used_w == 0 || used_h == 0 {
        return AtlasLayout {
            width: 0,
            height: 0,
            places: vec![None; sources.len()],
        };
    }
    let places = spots
        .into_iter()
        .map(|spot| {
            spot.map(|(x, y)| AtlasPlace {
                x,
                y,
                atlas_w: used_w,
                atlas_h: used_h,
                source_w: used_w,
                source_h: used_h,
            })
        })
        .collect();
    AtlasLayout {
        width: used_w,
        height: used_h,
        places,
    }
}

/// Copy source pixels into one atlas. A cache hit does not call this.
fn blit_atlas(sources: &[Option<&ParticleImage>], layout: &AtlasLayout) -> Vec<u8> {
    let mut pixels = vec![0u8; (layout.width * layout.height * 4) as usize];
    for (image, place) in sources.iter().zip(&layout.places) {
        let (Some(image), Some(place)) = (image, place) else {
            continue;
        };
        for row in 0..image.height {
            for col in 0..image.width {
                let src = ((row * image.width + col) * 4) as usize;
                let dst = (((place.y + row) * layout.width + place.x + col) * 4) as usize;
                if src + 3 < image.pixels.len() && dst + 3 < pixels.len() {
                    pixels[dst..dst + 4].copy_from_slice(&image.pixels[src..src + 4]);
                }
            }
        }
    }
    pixels
}

fn resident_atlas(
    memory: &mut FrameMemory,
    world: &World,
    view_proj: &[f32; 16],
) -> Vec<Option<AtlasPlace>> {
    let sources = particle_sources(world, view_proj);
    let layout = atlas_layout(&sources);
    if layout.width == 0 || layout.height == 0 {
        return layout.places;
    }
    let key = source_key(&sources);
    if memory.image_matches(key) {
        let (width, height) = memory.image_size();
        memory.admit_image(key, width, height, &[]);
    } else {
        let pixels = blit_atlas(&sources, &layout);
        memory.admit_image(key, layout.width, layout.height, &pixels);
    }
    scale_places(layout, memory)
}

fn scale_places(layout: AtlasLayout, memory: &FrameMemory) -> Vec<Option<AtlasPlace>> {
    if !memory.image_resident() {
        return vec![None; layout.places.len()];
    }
    let (width, height) = memory.image_size();
    if width == layout.width && height == layout.height {
        return layout.places;
    }
    if layout.width == 0 || layout.height == 0 || width == 0 || height == 0 {
        return vec![None; layout.places.len()];
    }
    layout
        .places
        .into_iter()
        .map(|place| {
            place.map(|place| AtlasPlace {
                x: place.x * width / layout.width,
                y: place.y * height / layout.height,
                atlas_w: width,
                atlas_h: height,
                source_w: layout.width,
                source_h: layout.height,
            })
        })
        .collect()
}

pub(crate) fn image_bytes(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    push_u32(&mut bytes, width);
    push_u32(&mut bytes, height);
    push_u32(&mut bytes, 0);
    push_u32(&mut bytes, 0);
    let count = (width * height) as usize;
    for index in 0..count {
        let offset = index * 4;
        let r = pixels.get(offset).copied().unwrap_or(0) as u32;
        let g = pixels.get(offset + 1).copied().unwrap_or(0) as u32;
        let b = pixels.get(offset + 2).copied().unwrap_or(0) as u32;
        let a = pixels.get(offset + 3).copied().unwrap_or(0) as u32;
        push_u32(&mut bytes, r | (g << 8) | (b << 16) | (a << 24));
    }
    bytes
}

fn push_particle_cards(
    out: &mut Vec<GpuVertex>,
    object: &crate::world::Object,
    eye: [f32; 3],
    place: Option<AtlasPlace>,
) {
    for card in particles::object_cards(object, eye) {
        // 1.25 marks a thin card. The fragment lights either face.
        let shade = if card.lit { 1.25 } else { 0.0 };
        let uv = [
            atlas_uv(&card, 0, place),
            atlas_uv(&card, 1, place),
            atlas_uv(&card, 2, place),
            atlas_uv(&card, 3, place),
        ];
        push_tri_uv(
            out,
            card.corners[0],
            card.corners[1],
            card.corners[2],
            card.normal,
            card.albedo,
            shade,
            [uv[0], uv[1], uv[2]],
        );
        push_tri_uv(
            out,
            card.corners[0],
            card.corners[2],
            card.corners[3],
            card.normal,
            card.albedo,
            shade,
            [uv[0], uv[2], uv[3]],
        );
    }
}

fn atlas_uv(card: &Card, index: usize, place: Option<AtlasPlace>) -> [f32; 2] {
    let Some(place) = place else {
        return [-1.0, -1.0];
    };
    if !card.textured || place.atlas_w == 0 || place.atlas_h == 0 {
        return [-1.0, -1.0];
    }
    let corner = card.uv[index];
    if corner[0] < 0.0 {
        return [-1.0, -1.0];
    }
    let frame: ParticleFrame = card.frame;
    // A budget scale shrinks the atlas. The frame rect is still in source pixels.
    let sx = place.atlas_w as f32 / place.source_w.max(1) as f32;
    let sy = place.atlas_h as f32 / place.source_h.max(1) as f32;
    let px = place.x as f32 + (frame.x as f32 + corner[0] * frame.width as f32) * sx;
    let py = place.y as f32 + (frame.y as f32 + corner[1] * frame.height as f32) * sy;
    [px / place.atlas_w as f32, py / place.atlas_h as f32]
}

fn push_fog_billboard(out: &mut Vec<GpuVertex>, points: &[[f32; 3]], radius: f32, eye: [f32; 3]) {
    if points.is_empty() {
        return;
    }
    let mut center = [0.0; 3];
    for point in points {
        for axis in 0..3 {
            center[axis] += point[axis];
        }
    }
    let scale = 1.0 / points.len() as f32;
    for value in &mut center {
        *value *= scale;
    }
    let (right, up) = billboard_axes(eye, center);
    // The card has to be nearer than the flames or the depth test hides the fog.
    let mut toward = [eye[0] - center[0], eye[1] - center[1], eye[2] - center[2]];
    let reach = length3(toward).max(0.001);
    toward = scale3(toward, 1.2 / reach);
    let place = [
        center[0] + toward[0],
        center[1] + toward[1],
        center[2] + toward[2],
    ];
    let mut half_w = radius;
    let mut half_h = radius;
    for point in points {
        let dx = point[0] - center[0];
        let dy = point[1] - center[1];
        let dz = point[2] - center[2];
        let along_r = (dx * right[0] + dy * right[1] + dz * right[2]).abs() + radius;
        let along_u = (dx * up[0] + dy * up[1] + dz * up[2]).abs() + radius;
        half_w = half_w.max(along_r);
        half_h = half_h.max(along_u);
    }
    let corner = |rx: f32, uy: f32| {
        [
            place[0] + right[0] * rx + up[0] * uy,
            place[1] + right[1] * rx + up[1] * uy,
            place[2] + right[2] * rx + up[2] * uy,
        ]
    };
    let n = [eye[0] - place[0], eye[1] - place[1], eye[2] - place[2]];
    push_tri_shade(
        out,
        corner(-half_w, -half_h),
        corner(half_w, -half_h),
        corner(half_w, half_h),
        n,
        [0.0; 3],
        2.0,
    );
    push_tri_shade(
        out,
        corner(-half_w, -half_h),
        corner(half_w, half_h),
        corner(-half_w, half_h),
        n,
        [0.0; 3],
        2.0,
    );
}

fn billboard_axes(eye: [f32; 3], point: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let mut forward = [point[0] - eye[0], point[1] - eye[1], point[2] - eye[2]];
    let flen = length3(forward).max(1.0e-4);
    forward = scale3(forward, 1.0 / flen);
    let mut right = [-forward[2], 0.0, forward[0]];
    let rlen = length3(right);
    if rlen < 1.0e-4 {
        right = [1.0, 0.0, 0.0];
    } else {
        right = scale3(right, 1.0 / rlen);
    }
    let up = [
        forward[1] * right[2] - forward[2] * right[1],
        forward[2] * right[0] - forward[0] * right[2],
        forward[0] * right[1] - forward[1] * right[0],
    ];
    (right, up)
}

fn length3(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn scale3(v: [f32; 3], scale: f32) -> [f32; 3] {
    [v[0] * scale, v[1] * scale, v[2] * scale]
}

fn push_height(out: &mut Vec<GpuVertex>, map: &crate::world::Displacement, color: [f32; 3]) {
    let width = map.width.max(2);
    let height = map.height.max(2);
    let at = |ix: u32, iz: u32| {
        let u = ix as f32 / (width - 1) as f32;
        let v = iz as f32 / (height - 1) as f32;
        let sample = map
            .heights
            .get((iz * map.width + ix) as usize)
            .copied()
            .unwrap_or(0) as f32
            / 255.0;
        [
            map.origin[0] + u * map.scale[0],
            map.origin[1] + sample * map.scale[1],
            map.origin[2] + v * map.scale[2],
        ]
    };
    for iz in 0..height - 1 {
        for ix in 0..width - 1 {
            let a = at(ix, iz);
            let b = at(ix + 1, iz);
            let c = at(ix + 1, iz + 1);
            let d = at(ix, iz + 1);
            let n = [0.0, 1.0, 0.0];
            push_tri(out, a, b, c, n, color);
            push_tri(out, a, c, d, n, color);
        }
    }
}

fn push_tri(
    out: &mut Vec<GpuVertex>,
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
) {
    push_tri_shade(out, a, b, c, normal, color, 1.0);
}

fn push_tri_shade(
    out: &mut Vec<GpuVertex>,
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
    shade: f32,
) {
    push_tri_uv(
        out,
        a,
        b,
        c,
        normal,
        color,
        shade,
        [[-1.0, -1.0], [-1.0, -1.0], [-1.0, -1.0]],
    );
}

fn push_tri_uv(
    out: &mut Vec<GpuVertex>,
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
    shade: f32,
    uv: [[f32; 2]; 3],
) {
    for (pos, uv) in [(a, uv[0]), (b, uv[1]), (c, uv[2])] {
        out.push(GpuVertex {
            pos,
            albedo: color,
            normal,
            shade,
            uv,
            joints: [0; 4],
            weights: [0; 4],
        });
    }
}

fn normal_of(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let ux = b[0] - a[0];
    let uy = b[1] - a[1];
    let uz = b[2] - a[2];
    let vx = c[0] - a[0];
    let vy = c[1] - a[1];
    let vz = c[2] - a[2];
    let nx = uy * vz - uz * vy;
    let ny = uz * vx - ux * vz;
    let nz = ux * vy - uy * vx;
    let len = (nx * nx + ny * ny + nz * nz).sqrt();
    if len < 1.0e-8 {
        [0.0, 1.0, 0.0]
    } else {
        [nx / len, ny / len, nz / len]
    }
}

fn push_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_ne_bytes());
}

fn push_f32(bytes: &mut Vec<u8>, value: f32) {
    bytes.extend_from_slice(&value.to_ne_bytes());
}

/// The vertex spans `(first, count)` of a resident shape at `offset` with
/// `count` vertices that a draw records when the triangle ranges `hidden`
/// (`[first, end)`, sorted or not, overlapping or not) are skipped.
pub(crate) fn shown_spans(offset: u32, count: u32, hidden: &[[u32; 2]]) -> Vec<(u32, u32)> {
    if hidden.is_empty() {
        return vec![(offset, count)];
    }
    let mut cuts: Vec<[u32; 2]> = hidden
        .iter()
        .map(|[a, b]| [a.saturating_mul(3).min(count), b.saturating_mul(3).min(count)])
        .filter(|[a, b]| a < b)
        .collect();
    cuts.sort_unstable();
    let mut out = Vec::new();
    let mut at = 0_u32;
    for [a, b] in cuts {
        if a > at {
            out.push((offset + at, a - at));
        }
        at = at.max(b);
    }
    if at < count {
        out.push((offset + at, count - at));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;
    use crate::FrameMemory;
    use genos_scene::{view_proj, Camera, Floor, Light, Scene, Shape, Solid, Vec3, Wall};

    #[test]
    fn regional_terrain_preserves_mesh_corners_with_and_without_detail() {
        use crate::{TerrainPatch, TerrainVertex};
        let positions = [[-0., 40., 1.], [0., 42., 2.], [1., 41., 1.], [1., 43., 2.]];
        let normals = [[-0., 0.9, 0.1], [0., 1., 0.], [0.3, 1., 0.1], [0., 0.4, 0.5]];
        let colors = [[0.1; 3], [0.2; 3], [0.3; 3], [0.4; 3]];
        let indices = [0, 1, 2, 2, 1, 3].repeat(4);
        for detail in [false, true] {
            let uv = if detail {
                [[0., 0.], [0., 0.25], [0.25, 0.], [0.25, 0.25]]
            } else {
                [[-1.; 2]; 4]
            };
            let unique = (0..4).map(|i| {
                TerrainVertex::regional(positions[i], normals[i], colors[i], uv[i])
            }).collect();
            let mut expected = Vec::new();
            let expand = |v: [[f32; 3]; 4]| indices.iter().map(|&i| v[i]).collect::<Vec<_>>();
            let texcoords = if detail { indices.iter().map(|&i| uv[i]).collect() } else { Vec::new() };
            push_mesh(&mut expected, &expand(positions), &expand(normals), &texcoords, 1.0,
                      [1.; 3], &expand(colors), &crate::identity_pose());
            let ids: Vec<_> = indices.iter().map(|&i| u32::try_from(i).expect("small grid")).collect();
            let patch = TerrainPatch::regional(unique, &ids).expect("valid grid");
            assert_eq!(patch.len(), expected.len());
            assert_eq!(patch.storage_bytes(), 6 * 64);
            for (v, old) in patch.vertices.corners().zip(expected) {
                assert_eq!(v.pos.map(f32::to_bits), old.pos.map(f32::to_bits));
                assert_eq!(v.normal.map(f32::to_bits), old.normal.map(f32::to_bits));
                assert_eq!(v.albedo.map(f32::to_bits), old.albedo.map(f32::to_bits));
                assert_eq!(v.uv.map(f32::to_bits), old.uv.map(f32::to_bits));
                assert_eq!((v.shade, v.weights, v.joints), (old.shade, old.weights, old.joints));
            }
        }
    }

    #[test]
    fn hidden_triangle_ranges_split_the_draw_into_the_shown_spans() {
        assert_eq!(shown_spans(30, 12, &[]), vec![(30, 12)]);
        assert_eq!(shown_spans(30, 12, &[[1, 2]]), vec![(30, 3), (36, 6)], "triangle 1 is vertices 3..6");
        assert_eq!(shown_spans(30, 12, &[[3, 4], [0, 2]]), vec![(36, 3)], "unsorted ranges");
        assert_eq!(shown_spans(30, 12, &[[0, 2], [1, 3]]), vec![(39, 3)], "overlapping ranges");
        assert!(shown_spans(30, 12, &[[0, 99]]).is_empty(), "all hidden draws nothing");
    }

    #[test]
    fn packed_objects_name_their_vertex_ranges() {
        let scene = {
            let mut __scene = Scene::from_lists(
                Floor {
                    position: Vec3::new(0.0, 0.0, 0.0),
                    half_x: 4.0,
                    half_z: 4.0,
                    color: [1.0, 1.0, 1.0],
                },
                vec![Wall {
                    base: 0.0,
                    position: Vec3::new(1.0, 0.0, 0.0),
                    half_x: 0.2,
                    half_z: 1.0,
                    height: 2.0,
                    color: [0.8, 0.8, 0.8],
                    absorption: 0.0,
                    reflectance: -1.0,
                    color_mix: -1.0,
                }],
                vec![Solid {
                    shape: Shape::Square,
                    position: Vec3::new(-1.0, 0.0, 0.5),
                    size: 1.0,
                    height: 1.0,
                    color: [1.0, 0.0, 0.0],
                    absorption: 0.0,
                    reflectance: -1.0,
                    color_mix: -1.0,
                }],
                vec![Light {
                    position: Vec3::new(0.0, 4.0, 0.0),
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
        };
        let world = World::from_scene(scene);
        let camera = Camera::opening();
        let view = view_proj(&camera, 16.0 / 9.0);
        let eye = [camera.position.x, camera.position.y, camera.position.z];
        let mut memory = FrameMemory::default();
        let pack = pack_frame(&world, &view, eye, &mut memory);
        assert!(pack.objects.len() >= 2);
        for object in &pack.objects {
            assert!(object.count > 0);
            assert_eq!(object.texture, 0, "an empty texture reference stays zero");
        }
        let bytes = scene_bytes(&pack);
        let obj_count = u32::from_ne_bytes(bytes[8..12].try_into().unwrap());
        assert_eq!(obj_count, pack.objects.len() as u32);
        let solid = pack.draws.iter().find_map(|draw| match draw {
            PackedDraw::Shape {
                key,
                model,
                color,
                source: ShapeSource::Box { .. },
                ..
            } if color[1] < 0.5 => Some((*key, *model)),
            _ => None,
        });
        let (key, model) = solid.expect("the solid keeps a shape block");
        let mut moved = world.clone();
        moved.scene.solid_mut(0).position.x += 1.5;
        let again = pack_frame(&moved, &view, eye, &mut memory);
        let again_key = again.draws.iter().find_map(|draw| match draw {
            PackedDraw::Shape {
                key: moved_key,
                color,
                source: ShapeSource::Box { .. },
                ..
            } if color[1] < 0.5 => Some(*moved_key),
            _ => None,
        });
        assert_eq!(Some(key), again_key, "a moved solid keeps the shape key");
        let moved_model = again.draws.iter().find_map(|draw| match draw {
            PackedDraw::Shape {
                key: moved_key,
                model,
                source: ShapeSource::Box { .. },
                ..
            } if *moved_key == key => Some(*model),
            _ => None,
        });
        assert_ne!(
            model[12],
            moved_model.expect("the moved solid keeps the same block")[12]
        );
    }

    #[test]
    fn a_parented_lamp_and_wall_match_the_tracer() {
        use crate::world::{DrawKind, FixedPart};
        use genos_scene::set_parent;
        let parent = Solid {
            shape: Shape::Square,
            position: Vec3::new(10.0, 0.0, 0.0),
            size: 1.0,
            height: 2.0,
            color: [0.2, 0.2, 0.2],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        };
        let wall = Wall {
            base: 0.0,
            position: Vec3::new(0.0, 0.0, 3.0),
            half_x: 2.0,
            half_z: 0.25,
            height: 2.0,
            color: [0.8, 0.8, 0.8],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        };
        let lamp = Light {
            position: Vec3::new(4.0, 2.0, 0.0),
            color: [1.0, 1.0, 1.0],
            direction: Vec3::ZERO,
        };
        let mut scene = Scene::from_lists(
            Floor {
                position: Vec3::ZERO,
                half_x: 30.0,
                half_z: 30.0,
                color: [1.0, 1.0, 1.0],
            },
            vec![wall],
            vec![parent],
            vec![lamp],
        );
        let parent = scene.solid_handle(0).expect("parent");
        scene
            .set_rotation(
                parent,
                genos_scene::Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2),
            )
            .expect("turn");
        let wall = scene.wall_handle(0).expect("wall");
        let lamp = scene.light_handle(0).expect("lamp");
        set_parent(&mut scene, wall, parent).expect("wall link");
        set_parent(&mut scene, lamp, parent).expect("lamp link");
        let place = scene.light_translation(0);
        let drawn = World::from_scene(scene.clone());
        let lamps = lamps_of(&drawn);
        assert_eq!(lamps.len(), 1);
        assert!(
            (lamps[0].pos[0] - place.x).abs() < 1.0e-4
                && (lamps[0].pos[1] - place.y).abs() < 1.0e-4
                && (lamps[0].pos[2] - place.z).abs() < 1.0e-4,
            "lamp {:?} world {place:?}",
            lamps[0].pos
        );
        let (_, _, target) = crate::trace::lamp_toward(&scene, 0, [0.0, 0.0, 0.0]);
        assert!(
            (target[0] - place.x).abs() < 1.0e-4
                && (target[1] - place.y).abs() < 1.0e-4
                && (target[2] - place.z).abs() < 1.0e-4,
            "tracer {target:?} world {place:?}"
        );
        let mut verts = Vec::new();
        for object in &drawn.objects {
            if let DrawKind::Fixed(FixedPart::Wall(0)) = object.kind {
                push_object(&mut verts, &drawn, object, [0.0, 0.0, 0.0], None);
            }
        }
        let max_z = verts
            .iter()
            .map(|vert| vert.pos[2])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((max_z - 2.0).abs() < 1.0e-3, "wall mesh z {max_z}");
        let hit = crate::trace::ray_land(&scene, [13.0, 1.0, 5.0], [13.0, 1.0, 0.0]).expect("hit");
        assert!(
            (hit.0[0] - 13.0).abs() < 1.0e-2 && (hit.0[2] - 2.0).abs() < 1.0e-2,
            "tracer hit {:?}",
            hit.0
        );
    }

    #[test]
    fn a_pitched_and_scaled_solid_keeps_its_authored_size_in_the_shape_key() {
        use genos_scene::Quat;
        let mut scene = {
            let mut __scene = Scene::from_lists(
                Floor {
                    position: Vec3::ZERO,
                    half_x: 4.0,
                    half_z: 4.0,
                    color: [1.0; 3],
                },
                Vec::new(),
                vec![Solid {
                    shape: Shape::Square,
                    position: Vec3::new(0.0, 0.0, 0.0),
                    size: 1.0,
                    height: 2.0,
                    color: [1.0, 0.0, 0.0],
                    absorption: 0.0,
                    reflectance: -1.0,
                    color_mix: -1.0,
                }],
                Vec::new(),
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
        };
        let handle = scene.solid_handle(0).expect("solid");
        scene
            .set_rotation(handle, Quat::from_axis_angle(Vec3::X, 0.4))
            .expect("pitch");
        scene
            .set_scale(handle, Vec3::new(2.0, 1.0, 1.0))
            .expect("scale");
        assert!((scene.solid_at(0).expect("solid").size - 1.0).abs() < 1.0e-6);
        let world = World::from_scene(scene);
        let camera = Camera::opening();
        let view = view_proj(&camera, 16.0 / 9.0);
        let mut memory = FrameMemory::default();
        let pack = pack_frame(&world, &view, [0.0, 2.0, 6.0], &mut memory);
        let model = pack
            .draws
            .iter()
            .find_map(|draw| match draw {
                PackedDraw::Shape {
                    model,
                    source: ShapeSource::Box { half, .. },
                    ..
                } => {
                    assert!((half[0] - 0.5).abs() < 1.0e-5, "authored half {half:?}");
                    Some(*model)
                }
                _ => None,
            })
            .expect("box");
        // A pitch about X tilts +Y into Z, so the model is not a yaw-about-Y matrix.
        assert!(
            model[6].abs() > 0.1 || model[9].abs() > 0.1,
            "pitch missing: {model:?}"
        );
        // Per-axis scale on X is in the first column length.
        let sx = (model[0] * model[0] + model[1] * model[1] + model[2] * model[2]).sqrt();
        assert!((sx - 2.0).abs() < 0.05, "scale x {sx}");
    }
}
pub(crate) fn rigid_vertices(
    kind: &DrawKind,
    shade: f32,
    occlusion: Option<&crate::world::MeshOcclusion>,
) -> Vec<GpuVertex> {
    let DrawKind::Mesh { vertices, normals, texcoords, colors, .. } = kind else {
        return Vec::new();
    };
    let mut verts = Vec::with_capacity(vertices.len());
    push_mesh(
        &mut verts, vertices, normals, texcoords, shade, [1.; 3], colors,
        &crate::world::identity_pose(),
    );
    if let Some(map) = occlusion {
        for (i, vertex) in verts.iter_mut().enumerate() {
            let uv = map.texcoords.get(i).copied().unwrap_or(vertex.uv);
            let [u, v] = uv.map(|x| {
                let [a, b, c, d] = x.to_le_bytes();
                [u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])]
            });
            vertex.joints = map.rect;
            vertex.weights = [u[0], u[1], v[0], v[1]];
        }
    }
    verts
}
