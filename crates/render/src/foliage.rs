//! Resident foliage geometry. Animation changes only the palette and bounds.
mod blade;
mod canopy;
pub use canopy::CanopyDraw;
mod meadow;
pub mod nanite_foliage;
pub(crate) mod plants;
mod plant_lod;
pub(crate) mod spatial;
pub use spatial::{PlantCulling, PlantCullStats};
pub(crate) mod terrain_cull;
pub use terrain_cull::TerrainOccluder;
pub use plant_lod::{PlantLods, PlantMesh};
pub use plants::Plant;
mod trees;

pub use trees::TreeDraw;

use crate::world::{identity_pose, BoneDualQuat, Bounds, DrawKind, Object, Surface, World};
use genos_foliage::strand::Batch;
use genos_math::Vec3;
mod grass;
pub use grass::{GrassDraw, GrassGroups, bundle_preview, grass_preview};

pub(crate) const MAT_STRAND: u32 = 1 << 25;

/// Near grass instances select blade triangles. Distant instances select stems.
pub(crate) fn copies(flags: u32, object: Option<&Object>) -> u32 {
    if flags & MAT_STRAND == 0 {
        return 1;
    }
    let Some(DrawKind::SkinnedMesh { joints, .. }) = object.map(|o| &o.kind) else {
        return 1;
    };
    let Some(&[_, side, species, _]) = joints.first() else {
        return 1;
    };
    if side < 4 && species != 0 {
        return 3;
    }
    if side >= 8 && !crate::gate::guard(crate::gate::GRASS_CLUMPS) {
        return 1;
    }
    u32::from(genos_foliage::grass::meadow::stems(side))
}

fn xyz(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

fn perpendicular(direction: Vec3) -> Vec3 {
    let axis = if direction.z.abs() < 0.9 {
        Vec3::Z
    } else {
        Vec3::X
    };
    direction.cross(axis).normalize()
}

fn bounds(points: impl Iterator<Item = (Vec3, f32)>) -> Bounds {
    let mut low = [f32::MAX; 3];
    let mut high = [f32::MIN; 3];
    for (p, radius) in points {
        for (i, value) in xyz(p).into_iter().enumerate() {
            low[i] = low[i].min(value - radius);
            high[i] = high[i].max(value + radius);
        }
    }
    Bounds {
        center: std::array::from_fn(|i| f32::midpoint(low[i], high[i])),
        half: std::array::from_fn(|i| ((high[i] - low[i]) * 0.5).max(0.0)),
    }
}

fn surface(world: &mut World, flags: u32) -> usize {
    if let Some(index) = world.surfaces.iter().position(|s| {
        s.material_flags == flags
            && s.two_sided
            && s.color == [0; 4]
            && s.normal == [0; 4]
            && s.roughness.to_bits() == 0.84_f32.to_bits()
            && s.metallic == 0.0
            && s.cutoff == 0.0
    }) {
        return index;
    }
    let index = world.surfaces.len();
    world.surfaces.push(Surface {
        two_sided: true,
        roughness: 0.84,
        material_flags: flags,
        ..Surface::default()
    });
    index
}

#[derive(Default)]
struct Geometry {
    vertices: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    texcoords: Vec<[f32; 2]>,
    colors: Vec<[f32; 3]>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
}

impl Geometry {
    fn with_capacity(count: usize) -> Self {
        Self {
            vertices: Vec::with_capacity(count),
            normals: Vec::with_capacity(count),
            texcoords: Vec::with_capacity(count),
            colors: Vec::with_capacity(count),
            joints: Vec::with_capacity(count),
            weights: Vec::with_capacity(count),
        }
    }

    fn object(self, bounds: Bounds, surface: usize, skin: usize) -> Object {
        Object {
            hidden: self.vertices.is_empty(),
            affects_light: false,
            bounds,
            kind: DrawKind::SkinnedMesh {
                vertices: self.vertices.into(),
                normals: self.normals.into(),
                texcoords: self.texcoords.into(),
                colors: self.colors.into(),
                joints: self.joints.into(),
                weights: self.weights.into(),
                color: [1.0; 3],
                pose: identity_pose(),
                emission: [0.0; 3],
                surface: Some(surface),
                skin,
                morph: Vec::new(),
                hidden: Vec::new(),
            },
        }
    }
}

fn ribbons(mesh: &mut Geometry, batch: &Batch, color: [f32; 3], base: u16) {
    for root in batch.roots() {
        let [u, v] = root.uv;
        let axis = root.direction.normalize();
        let side = perpendicular(axis);
        let (sin, cos) = (u * 77.0 + v * 39.0).sin_cos();
        let width = (side * cos + axis.cross(side) * sin) * (0.5 * root.width);
        let mut vertex = |t: f32, edge: f32| {
            let p = root.position + axis * (t * root.length) + width * edge;
            mesh.vertices.push(xyz(p));
            let weights = [(1.0 - u) * (1.0 - v), u * (1.0 - v), (1.0 - u) * v, u * v];
            mesh.normals.push(xyz(axis));
            mesh.texcoords.push([t, root.length]);
            mesh.colors
                .push(color.map(|c| c * (0.25 + t * 0.85) * (0.87 + 0.2 * sin)));
            mesh.joints.push([base, 0, 0, 0]);
            mesh.weights.push(weights);
        };
        vertex(0.0, -1.0);
        vertex(0.0, 1.0);
        vertex(0.5, -0.68);
        vertex(0.5, -0.68);
        vertex(0.0, 1.0);
        vertex(0.5, 0.68);
        vertex(0.5, -0.68);
        vertex(0.5, 0.68);
        vertex(1.0, 0.0);
    }
}

#[derive(Clone, Debug)]
pub struct StrandDraw {
    object: usize,
    skin: usize,
    rest: Bounds,
}

impl StrandDraw {
    /// Bind any oriented patch of hair, fur or grass with a linear RGB tint.
    pub fn new(world: &mut World, batch: &Batch, color: [f32; 3]) -> Self {
        let material = surface(world, MAT_STRAND);
        let mut draw = Self::bind(world, &[batch], Some(color), material, None);
        draw.sync(world, batch);
        draw
    }

    fn bind(
        world: &mut World,
        batches: &[&Batch],
        tint: Option<[f32; 3]>,
        material: usize,
        slot: Option<&Self>,
    ) -> Self {
        let rest = bounds(batches.iter().flat_map(|batch| {
            let side = batch.spacing();
            batch.roots().iter().enumerate().map(move |(i, r)| {
                let reach = batch.footprints().get(i).map_or(0., |f| {
                    f.radius * (1. + f.slope[0].abs() + f.slope[1].abs())
                });
                let length = if side <= 1 { r.length } else { 1.3 * r.length };
                (r.position, length + r.width + reach)
            })
        }));
        let skin = slot.map_or_else(
            || {
                world.skins.push(Vec::new());
                world.skins.len() - 1
            },
            |s| s.skin,
        );
        let records = batches.iter().filter(|b| b.simulated()).count() * 4;
        world.skins[skin].resize(records, BoneDualQuat::IDENTITY);
        let capacity = batches
            .iter()
            .map(|b| {
                let ribbon = tint.is_some() && b.spacing() == 0;
                let roots = b.roots().len();
                if ribbon {
                    9 * roots
                } else if b.spacing() < 4 {
                    3 * (roots + roots.div_ceil(10))
                } else {
                    3 * roots
                }
            })
            .sum();
        let mut geometry = Geometry::with_capacity(capacity);
        for (i, batch) in batches.iter().enumerate() {
            let base = u16::try_from(i * 4).unwrap_or_default();
            if let Some(color) = tint.filter(|_| batch.spacing() == 0) {
                ribbons(&mut geometry, batch, color, base);
            } else {
                meadow::grow(&mut geometry, batch, base, tint);
            }
        }
        let mesh = geometry.object(rest, material, skin);
        let object = if let Some(s) = slot {
            world.objects[s.object] = mesh;
            s.object
        } else {
            world.objects.push(mesh);
            world.objects.len() - 1
        };
        Self {
            object,
            skin,
            rest,
        }
    }

    pub fn sync(&mut self, world: &mut World, batch: &Batch) {
        let obj = &mut world.objects[self.object];
        if let DrawKind::SkinnedMesh { pose, .. } = &mut obj.kind {
            let translation = xyz(batch.translation());
            pose[12..15].copy_from_slice(&translation);
            obj.bounds.center = std::array::from_fn(|i| self.rest.center[i] + translation[i]);
        }
        write_guides(&mut world.skins[self.skin], batch);
    }
}

fn write_guides(records: &mut [BoneDualQuat], batch: &Batch) {
    let bend = crate::gate::guard(crate::gate::STRAND_BEND);
    for (record, offset) in records.iter_mut().zip(batch.offsets()) {
        record.dual = if bend {
            [offset.x, offset.y, offset.z, 0.0]
        } else {
            [0.0; 4]
        };
    }
}
