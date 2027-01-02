use crate::{DrawKind, Object, World, foliage::spatial::Batch};

pub(super) fn batch<'a>(world: &'a World, object: &Object) -> Option<&'a Batch> {
    let DrawKind::Mesh { surface: Some(slot), .. } = &object.kind else {
        return None;
    };
    world.plants.get(slot)
}

pub(super) fn pose(world: &World, object: &Object, id: u16) -> Option<[f32; 16]> {
    let record = batch(world, object)?.index.plants.get(usize::from(id))?.record;
    let [x, y, z, h] = record.real;
    let [cos, sin, ..] = record.dual;
    // Match the XZ rotation in strands.glsl before wind bends the tips.
    Some([
        h * cos, 0., h * sin, 0.,
        0., h, 0., 0.,
        -h * sin, 0., h * cos, 0.,
        x, y, z, 1.,
    ])
}

impl World {
    /// Import a terrain plant batch with one resting shadow per placement.
    ///
    /// # Errors
    /// Rejects invalid triangles or placements as in [`World::add_plants`].
    pub fn add_terrain_plants(
        &mut self,
        mesh: crate::foliage::PlantMesh,
        plants: &[crate::foliage::Plant],
    ) -> Result<(), String> {
        let object = self.add_plants(mesh.vertices, mesh.normals, mesh.colors, plants)?;
        let count = u16::try_from(plants.len()).map_err(|_| "too many terrain plants")?;
        self.add_plant_shadows(object, 0..count);
        Ok(())
    }

    /// Register static, rough stone with the same shadow and editing
    /// support as foliage, without bending the mesh in wind.
    ///
    /// # Errors
    /// Rejects invalid meshes and placements like [`World::add_terrain_plants`].
    pub fn add_terrain_rocks(
        &mut self,
        mesh: crate::foliage::PlantMesh,
        rocks: &[crate::foliage::Plant],
    ) -> Result<(), String> {
        let slot = self.surfaces.len();
        self.add_terrain_plants(mesh, rocks)?;
        if let Some(batch) = self.plants.get_mut(&slot) {
            batch.kind = crate::foliage::spatial::BatchKind::Rock;
        }
        Ok(())
    }

    /// Replace the placements and rest shadows of an existing terrain batch.
    /// Empty batches keep their mesh slot for undo and subsequent edits.
    ///
    /// # Panics
    /// Requires a terrain plant object and at most 65535 valid placements.
    pub fn replant_terrain_plants(&mut self, object: usize, plants: &[crate::foliage::Plant]) {
        let count = u16::try_from(plants.len()).unwrap_or_else(|_| unreachable!("terrain batch size"));
        // Shadows read poses from the batch. Retain their local mesh trees
        // across tuning edits and only resize the placement list.
        let mut kept = 0;
        let previous = self.landscape.len();
        self.landscape.retain(|part| {
            if let Some(id) = part.plant.filter(|_| part.object == object) {
                if id >= count {
                    return false;
                }
                kept += 1;
            }
            true
        });
        if previous != self.landscape.len() {
            self.scenery_revision = Default::default();
        }
        if plants.is_empty() {
            self.objects[object].hidden = true;
        } else {
            crate::foliage::plants::replant(self, object, plants);
            if kept < count {
                self.add_plant_shadows(object, kept..count);
            }
        }
    }

    fn add_plant_shadows(&mut self, object: usize, ids: impl Iterator<Item = u16>) {
        let Some(mut source) = self.landscape_caster(object) else { return };
        // A plant is compact. Keep one world bound per placement and share
        // the entire local triangle tree, even for a dense crown.
        let bounds = source.roots.iter().fold(genos_mesh::Aabb::EMPTY, |b, (_, r)| b.union(r));
        source.roots = [(0, bounds)].into();
        self.landscape.extend(ids.map(|id| {
            let mut part = source.clone();
            part.plant = Some(id);
            part
        }));
    }

    /// Refresh rest-pose shadows after replanting a small preview.
    /// Trace up to 2048 of the tallest placements at least half a metre high.
    pub fn refresh_plant_shadows(&mut self) {
        const LIMIT: usize = 2048;
        self.scenery_revision = Default::default();
        self.landscape.retain(|part| part.plant.is_none());
        let mut tall = Vec::new();
        for (index, object) in self.objects.iter().enumerate() {
            if object.hidden {
                continue;
            }
            let Some(batch) = batch(self, object) else { continue };
            for &id in &batch.members {
                let height = batch.index.plants[usize::from(id)].record.real[3];
                if height >= 0.5 {
                    tall.push((index, id, height));
                }
            }
        }
        if tall.len() > LIMIT {
            tall.sort_by(|a, b| b.2.total_cmp(&a.2));
            tall.truncate(LIMIT);
            tall.sort_unstable_by_key(|&(index, id, _)| (index, id));
        }
        for group in tall.chunk_by(|a, b| a.0 == b.0) {
            self.add_plant_shadows(group[0].0, group.iter().map(|&(_, id, _)| id));
        }
    }
}

#[test]
fn replanted_crowns_keep_their_colors_for_billboards_and_beam_hits() -> Result<(), String> {
    use crate::{
        cache_probe::unpack_rgb9e5,
        foliage::{Plant, PlantMesh},
        nanite_world::{NanitePlantInput, NaniteWorldCompiler},
    };
    use genos_math::Vec3;
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: Vec3::ZERO, half_x: 1., half_z: 1., color: [0.; 3],
    }));
    let vertices = [
        [0., 0., 0.], [0.25, 0., 0.], [0., 0., 1.],
        [0., 1., 0.], [0.75, 1., 0.], [0., 1., 1.],
    ].repeat(128);
    let red = [1., 0., 0.];
    let green = [0., 1., 0.];
    let mesh = PlantMesh {
        normals: vec![[0., 1., 0.]; vertices.len()],
        colors: [red, red, red, green, green, green].repeat(128),
        vertices,
    };
    let index = world.objects.len();
    let mut plant = Plant { root: Vec3::ZERO, height: 1., yaw: 0. };
    world.add_terrain_plants(mesh, &[plant])?;
    plant.root.z = 1000.;
    world.replant_terrain_plants(index, &[plant]);

    let scene = super::Landscape { world: &world, parts: &world.landscape };
    let mut trees = super::InstanceTrees::default();
    let (_, geometry) = trees.keys(scene, 1);
    let mut words = Vec::new();
    trees.update(scene, geometry, true, |at, data| {
        words.resize(words.len().max(at + data.len()), 0);
        words[at..at + data.len()].copy_from_slice(data);
    });
    let beam_albedo = words[2 + super::NODE_WORDS + 13];
    assert_eq!(unpack_rgb9e5(beam_albedo), [0.25, 0.75, 0.]);

    let mut compiler = NaniteWorldCompiler::default();
    let record = batch(&world, &world.objects[index]).unwrap().index.plants[0].record;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let frame = loop {
        compiler.begin_frame();
        compiler.push_plant_batch(&world, &NanitePlantInput {
            forward: [0., 0., 1.], focal_px: 500., key: 1, object_id: 1,
            color: [1.; 3], emission: [0.; 3], roughness: 0.9, metallic: 0.,
            material_flags: 0, obj_index: Some(index), placements: &[record],
            branches: Default::default(), eye: [0.; 3],
        });
        let frame = compiler.finish_frame(&world, [0.; 3], 0., 0., [0., 0., 1.], None);
        if !frame.voxel_bricks.is_empty() {
            break frame;
        }
        assert!(frame.candidates.len() > 0, "no mesh before the billboard arrived");
        assert!(std::time::Instant::now() < deadline, "missing crown billboard");
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    let material = usize::try_from(frame.voxel_bricks[0].meta[1]).unwrap();
    let flags = frame.materials[material].extra_flags;
    assert_eq!(unpack_rgb9e5(flags[2]), red);
    assert_eq!(unpack_rgb9e5(flags[3]), green);
    Ok(())
}

#[test]
fn preview_shadows_follow_tall_plants_and_retire_hidden_batches() -> Result<(), String> {
    use super::Landscape;
    use crate::{foliage::Plant, world::transform_pose};
    use genos_math::Vec3;
    use genos_scene::{Floor, Scene};

    let mut scene = Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 16.,
        half_z: 16.,
        color: [0.; 3],
    });
    scene.lighting.cone.enabled = true;
    scene.lighting.cone.bounce = true;
    let mut world = World::from_scene(scene);
    let object = world.add_plants(
        vec![[0.; 3], [1., 1., 0.], [0., 1., 0.]],
        vec![[0., 0., 1.]; 3],
        vec![[1.; 3]; 3],
        &[0.2, 2., 3.].map(|height| Plant {
            root: Vec3::new(height, 0., 4.),
            height,
            yaw: std::f32::consts::FRAC_PI_2,
        }),
    )?;
    let tips = |world: &World| {
        let scene = Landscape::new(world);
        scene.parts.iter().filter_map(|part| scene.pose(part))
            .map(|pose| transform_pose(&pose, [1., 1., 0.]))
            .collect::<Vec<_>>()
    };
    assert!(tips(&world).is_empty());
    world.refresh_plant_shadows();
    let actual = tips(&world);
    assert_eq!(actual.len(), 2);
    for (tip, expected) in actual.iter().zip([[2., 2., 6.], [3., 3., 7.]]) {
        for (a, b) in tip.iter().zip(expected) {
            assert!((a - b).abs() < 1e-5);
        }
    }
    world.objects[object].hidden = true;
    world.refresh_plant_shadows();
    world.objects[object].hidden = false;
    assert!(tips(&world).is_empty());
    Ok(())
}

#[test]
fn terrain_shadows_include_small_shrubs_beyond_the_preview_budget() -> Result<(), String> {
    use crate::foliage::{Plant, PlantMesh};
    use genos_math::Vec3;
    use genos_scene::{Floor, Scene};

    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 16.,
        half_z: 16.,
        color: [0.; 3],
    }));
    let mesh = || PlantMesh {
        vertices: vec![[0.; 3], [1., 1., 0.], [0., 1., 0.]],
        normals: vec![[0., 0., 1.]; 3],
        colors: vec![[1.; 3]; 3],
    };
    let trees: Vec<_> = (0..2048_u16).map(|x| Plant {
        root: Vec3::new(f32::from(x), 0., 0.),
        height: 4.,
        yaw: 0.,
    }).collect();
    let slot = world.objects.len();
    world.add_terrain_plants(mesh(), &trees)?;
    world.add_terrain_plants(mesh(), &[Plant {
        root: Vec3::new(1., 0., 3.),
        height: 0.25,
        yaw: std::f32::consts::FRAC_PI_2,
    }])?;

    let scene = super::Landscape::new(&world);
    let mut tips = scene.parts.iter().filter_map(|part| scene.pose(part))
        .map(|pose| crate::world::transform_pose(&pose, [1., 1., 0.]));
    assert!(tips.any(|tip| tip == [1., 0.25, 3.25]));
    assert_eq!(scene.caster_count(), 2049);
    let mut cache = super::InstanceTrees::default();
    let mut sync = |world: &World| {
        let view = super::Landscape::new(world);
        let (key, geometry) = cache.keys(view, 1);
        let checked = cache.checked_count();
        cache.update(view, geometry, false, |_, _| {});
        (key, checked)
    };
    let (original, _) = sync(&world);
    assert_eq!(sync(&world), (original, 0));
    world.objects[slot].hidden = true;
    assert_ne!(sync(&world).0, original);
    world.objects[slot].hidden = false;
    assert_eq!(sync(&world).0, original);
    let mut shifted = trees.clone();
    shifted[99].root.z += 1.;
    world.replant_terrain_plants(slot, &shifted);
    let (new_key, checked) = sync(&world);
    assert_ne!(new_key, original);
    assert_eq!(checked, trees.len());
    assert_eq!(sync(&world), (new_key, 0));
    world.replant_terrain_plants(slot, &trees[100..102]);
    let moved = super::Landscape::new(&world);
    assert_eq!(moved.caster_count(), 3);
    assert!(moved.parts.iter().filter_map(|part| moved.pose(part))
        .any(|pose| pose[12] == 100.));
    world.replant_terrain_plants(slot, &[]);
    assert_eq!(super::Landscape::new(&world).caster_count(), 1);
    world.replant_terrain_plants(slot, &trees[..4]);
    assert_eq!(super::Landscape::new(&world).caster_count(), 5);
    Ok(())
}
