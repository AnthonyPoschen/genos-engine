//! Rigid placements in a resident terrain model. The glTF loader has already
//! composed the parent transforms, so the editor works in world metres.
use genos_load::{GltfScene, MeshInstance};
use genos_render::{Bounds, DrawKind, World};
use genos_scene::{LocalTransform, Mat4, Model, Scene, SceneHandle};
use std::collections::{HashMap, HashSet};

struct Placement {
    handle: SceneHandle,
    draws: Vec<usize>,
    collision_pose: LocalTransform,
}

#[derive(Default)]
pub(super) struct Children {
    placements: Vec<Placement>,
    ids: HashSet<String>,
}

fn source(path: &str, node: &MeshInstance) -> String {
    let mut key = format!(
        "{path}\0{}\0",
        node.node_name.as_deref().unwrap_or_default()
    )
    .into_bytes();
    for value in node.transform {
        key.extend(value.to_le_bytes());
    }
    format!(
        "terrain-child:{}",
        &genos_load::hex(&genos_load::sha256(&key))[..16]
    )
}

fn bounds(points: impl Iterator<Item = [f32; 3]>) -> Bounds {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for p in points {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    Bounds {
        center: std::array::from_fn(|i| lo[i].midpoint(hi[i])),
        half: std::array::from_fn(|i| ((hi[i] - lo[i]) * 0.5).max(0.001)),
    }
}

fn spawn(scene: &mut Scene, row: Model, pose: LocalTransform) -> Result<SceneHandle, String> {
    let handle = scene
        .spawn_model(row)
        .map_err(|e| format!("terrain child: {e:?}"))?;
    scene
        .set_local(handle, pose)
        .map_err(|e| format!("terrain child pose: {e:?}"))?;
    Ok(handle)
}

impl Children {
    pub(super) fn attach(
        &mut self,
        path: &str,
        model: &mut GltfScene,
        scene: &mut Scene,
        defaults: &mut Scene,
        overrides: &genos_scene::saved::Overrides,
    ) -> Result<HashMap<usize, usize>, String> {
        let mut slots = HashMap::new();
        let siblings: HashSet<_> = model
            .instances
            .iter()
            .filter_map(|i| Some((i.node_name.as_deref()?, i.transform.map(f32::to_bits))))
            .collect();
        let mut numbers = HashMap::new();
        let mut boxes = HashMap::new();
        for (index, node) in model.instances.iter().enumerate() {
            let Some(name) = node
                .node_name
                .as_deref()
                .and_then(|n| n.strip_suffix(".solid"))
            else {
                continue;
            };
            // A solid paired with a visual mesh is a collision proxy, not a separate prop.
            if node.skin.is_some()
                || name.is_empty()
                || name.starts_with("damage.")
                || name.starts_with("loose.")
                || siblings.contains(&(name, node.transform.map(f32::to_bits)))
                || node.transform == Mat4::IDENTITY.cols
            {
                continue;
            }
            let mesh = &model.meshes[node.mesh];
            if !mesh.primitives.iter().any(|p| !p.indices.is_empty()) {
                continue;
            }
            let source = source(path, node);
            if !self.ids.insert(source.clone()) {
                continue;
            }
            let b = boxes.entry(node.mesh).or_insert_with(|| {
                bounds(
                    mesh.primitives
                        .iter()
                        .flat_map(|p| p.positions.iter().copied()),
                )
            });
            let pose = LocalTransform::decompose(Mat4::from_cols(node.transform));
            let t = pose.translation;
            let r = pose.rotation;
            let s = pose.scale;
            let number = numbers.entry(name).or_insert(0);
            *number += 1;
            let row = Model {
                name: format!("{} {number}", name.replace('-', " ")),
                asset: path.to_owned(),
                source,
                translation: [t.x, t.y, t.z],
                rotation: [r.x, r.y, r.z, r.w],
                scale: [s.x, s.y, s.z],
                vertices: mesh
                    .primitives
                    .iter()
                    .map(|p| u64::try_from(p.positions.len()).unwrap_or(u64::MAX))
                    .sum(),
                triangles: mesh
                    .primitives
                    .iter()
                    .map(|p| u64::try_from(p.indices.len() / 3).unwrap_or(u64::MAX))
                    .sum(),
                submeshes: u64::try_from(mesh.primitives.len()).unwrap_or(u64::MAX),
                materials: Vec::new(),
                clips: Vec::new(),
                joints: Vec::new(),
                skeleton: String::new(),
                center: b.center,
                half: b.half,
            };
            let handle = spawn(scene, row.clone(), pose)?;
            spawn(defaults, row, pose)?;
            slots.insert(index, self.placements.len());
            self.placements.push(Placement {
                handle,
                draws: Vec::new(),
                collision_pose: pose,
            });
        }
        if !slots.is_empty() {
            overrides.apply(scene)?;
            for (&i, &slot) in &slots {
                let child = &mut self.placements[slot];
                child.collision_pose = scene.local_transform(child.handle);
                model.instances[i].transform = child.collision_pose.matrix().cols;
            }
        }
        Ok(slots)
    }

    pub(super) fn bind(&mut self, slot: usize, draw: usize) {
        self.placements[slot].draws.push(draw);
    }

    pub(super) fn changed(&self, scene: &Scene) -> bool {
        self.placements
            .iter()
            .any(|p| scene.local_transform(p.handle) != p.collision_pose)
    }

    pub(super) fn committed(&mut self, scene: &Scene) {
        for p in &mut self.placements {
            p.collision_pose = scene.local_transform(p.handle);
        }
    }

    pub(super) fn sync(&self, world: &mut World, first: usize) {
        let mut moved = Vec::new();
        for p in &self.placements {
            let matrix = world.scene.local_transform(p.handle).matrix().cols;
            for &i in &p.draws {
                let index = first + i;
                if let DrawKind::Mesh { pose, .. } = &world.objects[index].kind {
                    if pose.map(f32::to_bits) != matrix.map(f32::to_bits) {
                        moved.push((index, matrix));
                    }
                }
            }
        }
        world.release_terrain_placements(moved.iter().map(|&(i, _)| i));
        for (i, matrix) in moved {
            let obj = &mut world.objects[i];
            if let DrawKind::Mesh { pose, vertices, .. } = &mut obj.kind {
                *pose = matrix;
                obj.bounds = bounds(
                    vertices
                        .iter()
                        .map(|v| genos_load::transform_point(pose, *v)),
                );
            }
        }
    }
}

pub(super) fn apply_saved(path: &str, scene: &Scene, model: &mut GltfScene) {
    let poses: HashMap<_, _> = scene
        .models()
        .filter(|(_, m)| m.asset == path && m.terrain_child_id().is_some())
        .map(|(h, m)| (m.source.as_str(), scene.local_transform(h).matrix().cols))
        .collect();
    if poses.is_empty() {
        return;
    }
    for node in &mut model.instances {
        if let Some(matrix) = poses.get(source(path, node).as_str()) {
            node.transform = *matrix;
        }
    }
}
