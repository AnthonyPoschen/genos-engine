//! Static terrain broad phase. A cell can reject all of its placements
//! before the Nanite kernel tests the individual instances and clusters.
pub(crate) mod templates;
mod levels;
use super::{relief, PixelExtent};
use crate::{nanite_world::FixedTerrainInstance, world::fully_outside, Bounds, World};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

/// Finest projected copy of a material template and nearest visible depth.
/// These are computed during the same traversal that picks the geometry.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct LevelView {
    pub object: usize,
    pub pixels: f32,
    pub depth: f32,
}

#[derive(Debug)]
struct Cell {
    bounds: Bounds,
    largest: [f32; 3],
    members: std::ops::Range<usize>,
    runs: std::ops::Range<usize>,
}

#[derive(Debug)]
struct Run {
    slot: usize,
    end: usize,
    bounds: Bounds,
}

#[derive(Debug, Default)]
pub(crate) struct Index {
    cells: Vec<Cell>,
    levels: levels::Hierarchy,
    members: Vec<usize>,
    runs: Vec<Run>,
    prototypes: Vec<usize>,
    loose: Vec<usize>,
    pub(crate) instances: Vec<FixedTerrainInstance>,
    pub(crate) slots: Vec<usize>,
}

#[derive(Debug)]
pub(crate) struct Dormant {
    hidden: Vec<bool>,
    active: Vec<usize>,
}

impl World {
    /// Release imported placements for animation before changing their poses or bounds.
    /// Pass all moving draws together so the fixed placement index rebuilds once.
    pub fn release_terrain_placements(&mut self, objects: impl IntoIterator<Item = usize>) {
        let mut changed = false;
        for index in objects {
            if let Some(slot) = self.fixed_scenery.get_mut(index) {
                changed |= slot.take().is_some();
            }
        }
        if changed {
            self.scenery.take();
            if let Some(dormant) = self.dormant.take() {
                self.set_dormant_fragments(
                    dormant.hidden.iter().enumerate().filter_map(|(i, &hidden)| hidden.then_some(i)),
                );
            }
            self.scenery_revision = Arc::default();
        }
    }

    /// Exclude hidden, controller-owned fragments until the next visibility
    /// change. Refresh after a break, reset or stream move, before drawing.
    pub fn set_dormant_fragments(&mut self, fragments: impl Iterator<Item = usize>) {
        let mut hidden = vec![false; self.fixed_scenery.len()];
        let mut count = 0;
        for i in fragments {
            if i < hidden.len() && self.objects[i].hidden {
                hidden[i] = true;
                count += 1;
            }
        }
        if count == 0 && self.dormant.is_none() {
            return;
        }
        self.scenery_revision = Arc::default();
        self.dormant = (count != 0).then(|| {
            let active = self
                .scenery_index()
                .loose
                .iter()
                .copied()
                .filter(|&i| !hidden[i])
                .collect();
            Arc::new(Dormant { hidden, active })
        });
    }

    pub(crate) fn dormant_fragment(&self, i: usize) -> bool {
        self.dormant
            .as_ref()
            .is_some_and(|d| d.hidden.get(i) == Some(&true))
    }

    pub(crate) fn scenery_index(&self) -> &Index {
        self.scenery.get_or_init(|| Arc::new(Index::build(self)))
    }

    /// Only the imported prefix is indexed. Dynamic objects may be appended
    /// and removed from the end of the world independently of that prefix.
    pub(crate) fn loose_objects(&self, clustered: bool) -> impl Iterator<Item = usize> + '_ {
        let len = self.objects.len();
        let (loose, start) =
            if clustered && !self.fixed_scenery.is_empty() && len >= self.fixed_scenery.len() {
                (
                    self.dormant.as_ref().map_or_else(
                        || self.scenery_index().loose.as_slice(),
                        |d| d.active.as_slice(),
                    ),
                    self.fixed_scenery.len(),
                )
            } else {
                (&[][..], 0)
            };
        loose.iter().copied().chain(start..len)
    }
}

pub(crate) fn gap(bounds: Bounds, eye: [f32; 3]) -> f32 {
    (0..3)
        .map(|i| (bounds.center[i] - eye[i]).abs() - bounds.half[i])
        .fold(0.0, f32::max)
}

impl Index {
    fn build(world: &World) -> Self {
        let mut index = Self::default();
        let mut cells = BTreeMap::new();
        for (i, &fixed) in world.fixed_scenery.iter().enumerate() {
            if let Some(bounds) = fixed.filter(|_| world.terrain_prototypes[i] != usize::MAX) {
                // Separate powers of two so a tree never keeps distant grass alive.
                let size = bounds.half.into_iter().fold(0., f32::max).to_bits() >> 23;
                let [x, _, z] = bounds.center.map(|v| (v / 128.).floor().to_bits());
                cells.entry((x, z, size)).or_insert_with(Vec::new).push(i);
            } else {
                index.loose.push(i);
            }
        }
        let mut slots = HashMap::new();
        // Keep the original prototype order, including when the model has
        // no companion. A group and its near draws share the same slots.
        for members in cells.values_mut() {
            members.sort_unstable_by_key(|&i| (world.terrain_prototypes[i], i));
            for &i in members.iter() {
                let id = world.terrain_prototypes[i];
                slots.entry(id).or_insert_with(|| {
                    index.prototypes.push(id);
                    index.prototypes.len() - 1
                });
            }
        }
        let grouped = index.build_levels(world, &mut slots);
        for mut members in cells.into_values() {
            // Only regular draws enter the runs. Keep all bounds for camera clearance.
            let mut regular = members.len();
            if !grouped.is_empty() {
                members.sort_by_key(|&i| grouped[i]);
                regular = members.partition_point(|&i| !grouped[i]);
            }
            // Keep prototype batches, but split dense ones into 32 m
            // patches. A single visible corner of a 128 m cell should not
            // submit the entire street to the GPU.
            let patch = |i: usize| {
                let [x, _, z] = world.fixed_scenery[i].map_or([0.; 3], |b| b.center);
                ((x / 32.).floor().to_bits(), (z / 32.).floor().to_bits())
            };
            let key = |i| (world.terrain_prototypes[i], patch(i));
            members[..regular].sort_by_key(|&i| key(i));
            let first = index.runs.len();
            let mut end = index.members.len();
            for run in members[..regular].chunk_by(|&a, &b| key(a) == key(b)) {
                let slot = slots[&world.terrain_prototypes[run[0]]];
                end += run.len();
                let bounds = levels::enclosing(run.iter().filter_map(|&i| world.fixed_scenery[i]));
                index.runs.push(Run { slot, end, bounds });
            }
            let boxes = members.iter().filter_map(|&i| world.fixed_scenery[i]);
            let bounds = levels::enclosing(boxes.clone());
            let largest = boxes.fold([0_f32; 3], |extent, b| {
                std::array::from_fn(|axis| extent[axis].max(b.half[axis]))
            });
            let start = index.members.len();
            index.members.extend(members);
            index.cells.push(Cell {
                bounds,
                largest,
                members: start..index.members.len(),
                runs: first..index.runs.len(),
            });
        }
        // Store transforms in submission order so a visible run reads adjacent
        // cache lines, even when the glTF interleaves different primitives.
        index.slots.resize(world.fixed_scenery.len(), usize::MAX);
        let mut order = vec![Vec::new(); index.prototypes.len()];
        for &i in &index.members {
            order[slots[&world.terrain_prototypes[i]]].push(i);
        }
        index.instances.reserve_exact(index.members.len());
        for i in order.into_iter().flatten() {
            index.slots[i] = index.instances.len();
            index.instances.push(FixedTerrainInstance::new(world, i));
        }
        index
    }

    pub(crate) fn clearance(&self, world: &World, eye: [f32; 3], mut nearest: f32) -> f32 {
        for cell in &self.cells {
            if gap(cell.bounds, eye) >= nearest {
                continue;
            }
            for &i in &self.members[cell.members.clone()] {
                if let Some(b) = world.fixed_scenery[i] {
                    nearest = nearest.min(gap(b, eye));
                }
            }
            if nearest <= 2. * genos_scene::CAMERA_NEAR {
                break;
            }
        }
        nearest
    }

    pub(super) fn select(
        &self,
        world: &World,
        planes: &[[f32; 4]; 6],
        pixels: Option<&PixelExtent>,
        eye: [f32; 3],
        visible: &mut Vec<usize>,
        batches: &mut HashMap<usize, (usize, Vec<usize>)>,
    ) -> Vec<LevelView> {
        let mut selected = vec![Vec::new(); self.prototypes.len()];
        for cell in &self.cells {
            let projected = world.projected_bounds(cell.bounds, eye);
            if planes.iter().any(|p| fully_outside(*p, projected)) {
                continue;
            }
            if let Some(p) = pixels {
                let closest = std::array::from_fn(|i| {
                    projected.center[i] - projected.half[i].copysign(p.depth[i])
                });
                if p.subpixel(Bounds {
                    center: closest,
                    half: cell.largest,
                }) {
                    continue;
                }
            }
            let near = !relief::outside_refinement(cell.bounds, eye);
            let mut start = cell.members.start;
            for &Run { slot, end, bounds } in &self.runs[cell.runs.clone()] {
                let members = &self.members[start..end];
                start = end;
                let projected = world.projected_bounds(bounds, eye);
                if planes.iter().any(|p| fully_outside(*p, projected))
                    || pixels.is_some_and(|p| p.subpixel(projected))
                {
                    continue;
                }
                let copies = &mut selected[slot];
                if pixels.is_some() && (!near || relief::outside_refinement(bounds, eye)) {
                    copies.extend_from_slice(members);
                    continue;
                }
                // Near displacement is baked into a unique draw. Views without
                // a pixel footprint retain exact CPU frustum tests.
                for &i in members {
                    let Some(bounds) = world.fixed_scenery[i] else {
                        continue;
                    };
                    let projected = world.projected_bounds(bounds, eye);
                    if planes.iter().any(|p| fully_outside(*p, projected))
                        || pixels.is_some_and(|p| p.subpixel(bounds))
                    {
                        continue;
                    }
                    if relief::outside_refinement(bounds, eye) {
                        copies.push(i);
                    } else {
                        visible.push(i);
                    }
                }
            }
        }
        let mut views = self.levels.select(world, planes, pixels, eye, &mut selected, visible);
        for (slot, (&id, mut copies)) in self.prototypes.iter().zip(selected).enumerate() {
            if copies.is_empty() {
                continue;
            }
            let leader = if slot >= self.levels.first_proxy { id } else { copies.swap_remove(0) };
            visible.push(leader);
            batches.insert(id, (leader, copies));
            if slot >= self.levels.first_proxy {
                views[slot - self.levels.first_proxy].object = id;
            }
        }
        views.retain(|v| v.pixels > 0.);
        views
    }
}

#[test]
fn clustered_scenery_keeps_visible_members_and_invalidates_on_import(
) -> Result<(), genos_load::LoadError> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../load/fixtures/quad.glb");
    let mut scene = genos_load::load_gltf_file(path)?;
    scene.meshes[0].primitives.truncate(1);
    scene.instances.resize(4096, scene.instances[0].clone());
    for (n, node) in (0_u16..).zip(&mut scene.instances) {
        node.transform[12] = f32::from(n % 64) * 8. - 256.;
        node.transform[14] = f32::from(n / 64) * 8. - 256.;
    }
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: genos_math::Vec3::ZERO,
        half_x: 1.,
        half_z: 1.,
        color: [0.; 3],
    }));
    let add = |world: &mut World| {
        for (_, index) in world.terrain_parts(&scene, true).collect::<Vec<_>>() {
            world.fix_terrain_placement(index);
        }
    };
    add(&mut world);
    let index = world.scenery_index();
    assert_eq!(world.loose_objects(true).collect::<Vec<_>>(), [0]);
    assert!(index.cells.len() <= 16);
    assert_eq!(index.members.len(), 4096);
    let mut camera = genos_scene::Camera::new(0., 0., 0.);
    for x in [-130., 0., 121.] {
        let eye = [x, 7., 3.];
        camera.position = genos_math::Vec3::new(x, 7., 3.);
        let matrix = genos_scene::view_proj(&camera, 1.);
        let planes = crate::world::frustum_planes(&matrix);
        let pixels = PixelExtent::new(&matrix, [720; 2]);
        let mut visible = Vec::new();
        let mut batches = HashMap::new();
        index.select(
            &world,
            &planes,
            pixels.as_ref(),
            eye,
            &mut visible,
            &mut batches,
        );
        let mut all = visible;
        for (_, copies) in batches.into_values() {
            all.extend(copies);
        }
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
        assert!(count < index.members.len() / 2);
        let mut nearest = camera.far;
        for (i, &fixed) in world.fixed_scenery.iter().enumerate() {
            let Some(b) = fixed else { continue };
            nearest = nearest.min(gap(b, eye));
            if !planes.iter().any(|p| fully_outside(*p, b))
                && !pixels.as_ref().is_some_and(|p| p.subpixel(b))
            {
                assert!(all.binary_search(&i).is_ok());
            }
        }
        assert_eq!(
            nearest.to_bits(),
            index.clearance(&world, eye, camera.far).to_bits()
        );
    }
    let snapshot = world.clone();
    add(&mut world);
    world.objects.push(world.objects[0].clone());
    assert_eq!(snapshot.scenery_index().members.len(), 4096);
    assert_eq!(world.scenery_index().members.len(), 8192);
    assert_eq!(world.loose_objects(true).collect::<Vec<_>>(), [0, 8193]);
    Ok(())
}
