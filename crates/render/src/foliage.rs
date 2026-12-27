//! Resident foliage geometry. Animation changes only the palette and bounds.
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
use genos_foliage::{grass::Grass, strand::Batch};
use genos_math::Vec3;
use std::collections::HashMap;
use std::sync::{Arc, Weak};

// Keep even one-root patches under the draw limit for a full field.
const PATCHES_PER_DRAW: usize = 32;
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
    roots: Vec<Weak<[genos_foliage::strand::Root]>>,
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
            roots: batches
                .iter()
                .map(|batch| Arc::downgrade(batch.shared_roots()))
                .collect(),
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

#[derive(Clone, Debug)]
pub struct GrassDraw {
    material: usize,
    slots: Vec<StrandDraw>,
    active: usize,
}

impl GrassDraw {
    pub fn new(world: &mut World, grass: &Grass) -> Self {
        let mut draw = Self {
            material: surface(world, MAT_STRAND),
            slots: Vec::new(),
            active: 0,
        };
        draw.replant(world, grass);
        draw
    }

    /// Call after edits or changes to terrain residency. Reuse vacated draw slots.
    pub fn replant(&mut self, world: &mut World, grass: &Grass) {
        let batches: Vec<_> = grass.batches().collect();
        // A moving landscape keeps each patch in its own resident slot. A new
        // strip only uploads its own geometry, independent of the sort order.
        let span = if batches.first().is_some_and(|b| b.spacing() > 0) {
            1
        } else {
            PATCHES_PER_DRAW
        };
        let groups = batches.chunks(span);
        let active = groups.len();
        let lookup: HashMap<_, _> = self
            .slots
            .iter()
            .take(self.active)
            .enumerate()
            .map(|(i, slot)| (slot.roots[0].as_ptr().addr(), i))
            .collect();
        let mut old: Vec<_> = self.slots.drain(..).map(Some).collect();
        let keep: Vec<_> = groups
            .clone()
            .map(|group| {
                let i = *lookup.get(&group[0].roots().as_ptr().addr())?;
                let slot = old[i].as_ref()?;
                if slot.roots.len() != group.len()
                    || !slot.roots.iter().zip(group).all(|(roots, batch)| {
                        std::ptr::addr_eq(roots.as_ptr(), batch.roots().as_ptr())
                    })
                {
                    return None;
                }
                old[i].take()
            })
            .collect();
        let mut spare = old.into_iter().flatten();
        for (group, slot) in groups.zip(keep) {
            self.slots.push(slot.unwrap_or_else(|| {
                StrandDraw::bind(world, group, None, self.material, spare.next().as_ref())
            }));
        }
        for mut slot in spare {
            if !slot.roots.is_empty() {
                world.objects[slot.object] =
                    Geometry::default().object(slot.rest, self.material, slot.skin);
                world.skins[slot.skin] = Vec::new();
                slot.roots.clear();
            }
            self.slots.push(slot);
        }
        self.active = active;
        self.sync(world, grass);
    }

    pub fn sync(&mut self, world: &mut World, grass: &Grass) {
        let (wind, time) = grass.air();
        world.grass_cover.air = (wind.velocity != Vec3::ZERO).then(|| BoneDualQuat {
            real: [wind.velocity.x, wind.velocity.y, wind.velocity.z, time],
            dual: [wind.gust, wind.phase(), 0., 0.],
        });
        let mut batches = grass.batches();
        for draw in &self.slots[..self.active] {
            if world.skins[draw.skin].is_empty() {
                break;
            }
            for (records, batch) in world.skins[draw.skin]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(&mut batches)
            {
                write_guides(records, batch);
            }
        }
    }

    pub fn set_hidden(&self, world: &mut World, hidden: bool) {
        for slot in &self.slots[..self.active] {
            world.objects[slot.object].hidden = hidden;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        budget::FrameMemory,
        pack::pack_frame,
    };
    use genos_foliage::{grass::Stroke, Wind};
    use genos_scene::{Floor, Scene};

    #[test]
    fn a_sparse_field_fits_and_only_visible_guides_upload() -> Result<(), String> {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 80.0,
            half_z: 80.0,
            color: [0.0; 3],
        }));
        let mut grass = Grass::default();
        grass.apply(
            Stroke {
                center: [0.0; 2],
                radius: 64.0,
                density: 1,
                length: [0.2, 0.4],
                width: 0.025,
                seed: 31,
            },
            |_, _| Some(0.0),
        )?;
        let patches = grass.batches().len();
        assert!(patches > 8192);
        let mut draw = GrassDraw::new(&mut world, &grass);
        let slots = world.objects.len();
        assert!(slots < 8192);
        let mut view = identity_pose();
        view[0] = 0.01;
        view[10] = 0.005;
        view[14] = 0.5;
        let mut memory = FrameMemory::default();
        let mut frame = |world: &World| pack_frame(world, &view, [0.0; 3], &mut memory);
        grass.step(0.2, 0.1, &Wind::new(Vec3::X * 6.0, 0.8, 42), &[]);
        draw.sync(&mut world, &grass);
        let visible = frame(&world);
        let mut pool = crate::pool::MeshPool::default();
        let mut triangles = 0;
        for draw in &visible.draws {
            if let crate::pack::PackedDraw::Shape {
                key,
                material_flags,
                source: source @ crate::pack::ShapeSource::MeshRef { object_index, .. },
                ..
            } = draw
            {
                if material_flags & MAT_STRAND == 0 {
                    continue;
                }
                let vertices = crate::pack::build_shape(&world, source);
                let block = pool.insert_skinned(*key, &vertices).expect("grass shape");
                triangles +=
                    block.count / 3 * copies(*material_flags, world.objects.get(*object_index));
            }
        }
        let bytes = std::mem::size_of_val(pool.pending());
        eprintln!(
            "roots={} triangles={triangles} shape_bytes={bytes} guide_bytes={}",
            grass.root_count(),
            std::mem::size_of_val(visible.bones.as_slice())
        );
        assert_eq!(triangles, 39_366);
        assert!(bytes <= 2_600_000);
        assert_eq!(visible.bones.len(), 4 * patches);
        for (record, delta) in visible
            .bones
            .iter()
            .zip(grass.batches().flat_map(Batch::offsets))
        {
            assert_eq!(record.dual[..3], xyz(delta));
        }
        draw.set_hidden(&mut world, true);
        assert_eq!(frame(&world).bones.len(), 0);
        draw.replant(&mut world, &Grass::default());
        draw.replant(&mut world, &grass);
        assert_eq!(world.objects.len(), slots);
        assert_eq!(frame(&world).bones.len(), 4 * patches);
        Ok(())
    }

    #[test]
    fn far_grass_uploads_one_wind_record_and_one_triangle_per_anchor() -> Result<(), String> {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 2000.,
            half_z: 2000.,
            color: [0.; 3],
        }));
        let eye = Vec3::Y * 100.;
        let mut field = Grass::landscape(eye);
        field.apply(
            Stroke {
                center: [0.; 2],
                radius: 2000.,
                density: 225,
                length: [0.75, 1.25],
                width: 0.025,
                seed: 733,
            },
            |_, _| Some(0.),
        )?;
        assert_eq!(field.guide_count(), 0);
        field.step(0.1, 2., &Wind::new(Vec3::X * 5., 0.5, 42), &[]);
        let grass = GrassDraw::new(&mut world, &field);
        let mut matrix = identity_pose();
        matrix[0] = 1. / 2000.;
        matrix[5] = 1. / 2000.;
        matrix[10] = 1. / 4000.;
        matrix[14] = 0.5;
        let mut memory = FrameMemory::default();
        let mut capture = |world: &World| pack_frame(world, &matrix, xyz(eye), &mut memory);
        let frame = capture(&world);
        assert_eq!(frame.bones.len(), 1);
        assert_eq!(frame.bones[0].real, [5., 0., 0., 2.]);
        let mut anchors = 0;
        let mut stems = 0;
        for &index in &frame.draw_object {
            let obj = &world.objects[index];
            if let DrawKind::SkinnedMesh { vertices, .. } = &obj.kind {
                anchors += vertices.len() / 3;
                stems += vertices.len() / 3
                    * usize::try_from(copies(MAT_STRAND, Some(obj))).unwrap_or_default();
            }
        }
        assert_eq!(anchors, field.root_count());
        assert!(stems > 40 * anchors);
        grass.set_hidden(&mut world, true);
        assert_eq!(capture(&world).bones.len(), 0);
        Ok(())
    }
}
