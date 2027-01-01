//! Surveyed plants use the source model's dimensions and exact root height.
//! Their collision joins static terrain before the initial obstacle build.
use super::super::{
    child_collision,
    imported_plants::{brush_with_collision, solid_trunk},
    Ground,
};
use genos_foliage::grass::{planted_instances, planted_models, Clump};
use genos_json::Value;
use genos_load::GltfScene;
use genos_render::{
    foliage::{Plant, PlantMesh},
    World,
};
use genos_scene_lib::TerrainFoliage;
use genos_terrain::collision::Obstacles;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

#[derive(Default)]
pub(in crate::terrain) struct Layers {
    pub(super) instances: Vec<Clump>,
    pub(in crate::terrain) solids: Vec<GltfScene>,
    solid_ids: BTreeSet<Arc<str>>,
    meshes: BTreeMap<Arc<str>, PlantMesh>,
    slots: BTreeMap<((Arc<str>, bool), usize), Batch>,
    previewing: bool,
    models: Vec<String>,
    scenery_cells: Option<u16>,
}

struct Batch {
    object: usize,
    poses: Vec<Plant>,
}

impl Batch {
    fn update(&mut self, world: &mut World, batch: &[Plant]) {
        // Keep the GPU batch and its shadow casters when only another species changed.
        if self.poses.len() == batch.len()
            && self.poses.iter().zip(batch).all(|(a, b)| {
                a.root == b.root
                    && a.height.to_bits() == b.height.to_bits()
                    && a.yaw.to_bits() == b.yaw.to_bits()
            })
        {
            return;
        }
        world.replant_terrain_plants(self.object, batch);
        self.poses.clear();
        self.poses.extend_from_slice(batch);
    }
}

impl Layers {
    pub(in crate::terrain) fn open(
        &mut self,
        dir: &Path,
        spec: &TerrainFoliage,
        models: &[String],
        cells: Option<u16>,
        obstacles: &mut Obstacles,
    ) -> Result<Option<Value>, String> {
        self.models = models.to_vec();
        self.scenery_cells = cells;
        let Some(path) = &spec.grass else {
            return Ok(None);
        };
        let history = std::fs::read_to_string(dir.join(path))
            .map_err(|e| e.to_string())
            .and_then(|s| genos_json::parse(&s))
            .map_err(|e| format!("terrain-grass {path}: {e}"))?;
        let instances = planted_instances(&history)?;
        self.load_meshes(dir, &instances)?;
        self.solids = self.solid_models(dir, &instances)?;
        for model in &self.solids {
            obstacles.add_model(model)?;
        }
        self.instances = instances;
        Ok(Some(history))
    }

    fn load_meshes(&mut self, dir: &Path, instances: &[Clump]) -> Result<(), String> {
        for plant in instances {
            let id = plant.mesh.as_ref().ok_or("plant missing mesh")?;
            if !self.meshes.contains_key(id) {
                let (mesh, solid) =
                    brush_with_collision(dir, id).map_err(|e| format!("plant {id}: {e}"))?;
                if solid {
                    self.solid_ids.insert(id.clone());
                }
                self.meshes.insert(id.clone(), mesh);
            }
        }
        Ok(())
    }

    fn solid(&self, plant: &Clump) -> bool {
        plant
            .mesh
            .as_ref()
            .is_some_and(|id| self.solid_ids.contains(id))
    }

    fn solid_models(&self, dir: &Path, instances: &[Clump]) -> Result<Vec<GltfScene>, String> {
        let trees: Vec<_> = instances
            .iter()
            .filter(|p| self.solid(p))
            .cloned()
            .collect();
        let mut models = planted_models(dir, &trees)?;
        for model in &mut models {
            model.instances.retain(solid_trunk);
        }
        Ok(models)
    }

    pub(super) fn sync(
        &mut self,
        dir: &Path,
        ground: &mut Ground,
        world: &mut World,
        eye: [f32; 3],
        instances: Vec<Clump>,
    ) -> Result<(), String> {
        if self.instances == instances {
            if self.previewing || (self.slots.is_empty() && !instances.is_empty()) {
                self.draw(world, None)?;
            }
            return Ok(());
        }
        self.load_meshes(dir, &instances)?;
        // A shrub-only edit must leave the streamed collision index intact.
        let solid = |plant: &&Clump| self.solid(plant);
        if self
            .instances
            .iter()
            .filter(solid)
            .ne(instances.iter().filter(solid))
        {
            let solids = self.solid_models(dir, &instances)?;
            let mut obstacles = child_collision::rebuild(dir, &self.models, &world.scene, &solids)?;
            obstacles.set_grades(ground.grades.clone());
            if let Some(cells) = self.scenery_cells {
                obstacles.stream_collision(eye, cells);
            }
            ground.obstacles = Arc::new(obstacles);
            self.solids = solids;
        }
        self.instances = instances;
        self.draw(world, None)
    }

    pub(super) fn rebind(&mut self, world: &mut World) {
        self.slots.clear();
        self.draw(world, None).unwrap_or_else(|e| {
            unreachable!("previously validated plant meshes and placements: {e}")
        });
    }

    fn draw(&mut self, world: &mut World, preview: Option<&[Clump]>) -> Result<(), String> {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for c in preview.unwrap_or(&self.instances) {
            let id = c.mesh.clone().ok_or("plant missing mesh")?;
            groups.entry((id, c.is_rock())).or_default().push(Plant {
                root: c.root,
                height: c.height,
                yaw: c.yaw,
            });
        }
        let limit = usize::from(u16::MAX);
        for ((id, index), slot) in &mut self.slots {
            let batch = groups
                .get(id)
                .and_then(|group| group.chunks(limit).nth(*index))
                .unwrap_or_default();
            slot.update(world, batch);
        }
        for (id, group) in groups {
            for (index, batch) in group.chunks(limit).enumerate() {
                if let std::collections::btree_map::Entry::Vacant(slot) =
                    self.slots.entry((id.clone(), index))
                {
                    let mesh = &self.meshes[&id.0];
                    let object = world.objects.len();
                    let add = if id.1 { World::add_terrain_rocks } else { World::add_terrain_plants };
                    add(world,
                        PlantMesh {
                            vertices: mesh.vertices.clone(),
                            normals: mesh.normals.clone(),
                            colors: mesh.colors.clone(),
                        },
                        batch,
                    )?;
                    slot.insert(Batch {
                        object,
                        poses: batch.to_vec(),
                    });
                }
            }
        }
        self.previewing = preview.is_some();
        Ok(())
    }
}

impl super::Foliage {
    pub(crate) fn preview_plants(
        &mut self,
        world: &mut World,
        zone: Option<(Option<usize>, &Value)>,
    ) -> Result<(), String> {
        let Some((previous, value)) = zone else {
            return if self.layers.previewing {
                self.layers.draw(world, None)
            } else {
                Ok(())
            };
        };
        let result = self
            .grass
            .preview_plants(previous, value)
            .and_then(|instances| {
                self.layers.load_meshes(&self.scene_dir, &instances)?;
                self.layers.draw(world, Some(&instances))
            });
        if result.is_err() {
            self.layers.draw(world, None)?;
        }
        result
    }

    pub(crate) fn plant_ground(&self, ground: &Ground, x: f32, z: f32, radius: f32) -> Option<f32> {
        use genos_math::{Mat4, Vec3};
        use genos_terrain::collision::{Hull, Surface};

        if !self.on_floor || !radius.is_finite() || radius < 0. {
            return None;
        }
        let y = ground.height([x, self.floor, z])?;
        if self.trees().any(|tree| {
            let trunk = &tree.segments()[0];
            (trunk.start.x - x).hypot(trunk.start.z - z) <= radius + trunk.radius
        }) {
            return None;
        }
        let hard = |surface| {
            matches!(
                surface,
                Some(Surface::Pavement | Surface::Gravel | Surface::Metal)
            )
        };
        // A narrow graded path can pass between the footprint samples.
        if ground.grades.modifiers.iter().any(|m| {
            hard(m.surface)
                && (m.plane([x, z]) - y).abs() <= radius + 0.5
                && m.distance([x, z]) <= radius
        }) {
            return None;
        }
        let obstacles = &ground.obstacles;
        for dx in [-radius, 0., radius] {
            for dz in [-radius, 0., radius] {
                let h = ground.height([x + dx, self.floor, z + dz])?;
                let contact = obstacles.surface_contact(Vec3::new(x + dx, h, z + dz));
                if contact.source() != "terrain" || hard(contact.surface) {
                    return None;
                }
            }
        }
        // A stationary sweep ignores initial overlaps. Enter from below
        // so even a thin panel or trunk through the centre blocks growth.
        let half = Vec3::new(radius.max(0.01), 0.05, radius.max(0.01));
        let slice = |dy| Hull::new(Mat4::IDENTITY, Vec3::new(x, y + dy, z), half);
        obstacles
            .sweep(slice(-1. - radius), slice(2. + radius))
            .is_none()
            .then_some(y)
    }
}
