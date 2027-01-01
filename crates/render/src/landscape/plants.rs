use crate::{DrawKind, Object, World, foliage::spatial::Batch};

fn batch<'a>(world: &'a World, object: &Object) -> Option<&'a Batch> {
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
    /// Refresh rest-pose shadows after replanting a small preview.
    /// Trace up to 2048 of the tallest placements at least half a metre high.
    pub fn refresh_plant_shadows(&mut self) {
        const LIMIT: usize = 2048;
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
            let Some(source) = self.landscape_caster(group[0].0) else { continue };
            for &(_, id, _) in group {
                let mut part = source.clone();
                part.plant = Some(id);
                self.landscape.push(part);
            }
        }
    }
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
