//! Route the nursery's upright, vertex-coloured glTFs through the same wind
//! and visibility buffers as planted clumps. Collision consumes the full model
//! first. An editor child retains its ordinary draw and transform binding.
use genos_load::{GltfScene, MeshInstance};
use genos_math::Vec3;
use genos_render::{
    foliage::{Plant, PlantMesh},
    World,
};
use std::collections::{BTreeMap, HashMap};

fn placement(node: &MeshInstance) -> Option<Plant> {
    let m = node.transform;
    let h = m[5];
    if node.skin.is_some() || h <= 0. || !m.iter().all(|v| v.is_finite()) {
        return None;
    }
    let tolerance = 0.0001 * h;
    if [
        m[1],
        m[4],
        m[6],
        m[9],
        m[0] - m[10],
        m[2] + m[8],
        m[0].hypot(m[2]) - h,
    ]
    .iter()
    .any(|v| v.abs() > tolerance)
    {
        return None;
    }
    Some(Plant {
        root: Vec3::new(m[12], m[13], m[14]),
        height: h,
        // The plant shader rotates the XZ plane rather than the Y axis.
        yaw: m[2].atan2(m[0]),
    })
}

/// Brushes use a single reusable model at the local origin. Never load
/// external buffers or textures from a path supplied by paint history.
///
/// # Errors
/// Rejects missing, transformed or skinned components.
pub fn brush_mesh(dir: &std::path::Path, id: &str) -> Result<PlantMesh, String> {
    brush_with_collision(dir, id).map(|(mesh, _)| mesh)
}

pub(super) fn solid_trunk(node: &MeshInstance) -> bool {
    matches!(node.node_name.as_deref().and_then(|name| name.rsplit_once('.')), Some((_, "solid")))
}

pub(super) fn brush_with_collision(dir: &std::path::Path, id: &str) -> Result<(PlantMesh, bool), String> {
    let path = std::path::Path::new(id);
    if path.is_absolute()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("glb"))
    {
        return Err("expected grass:0 through grass:7 or a scene-relative .glb".into());
    }
    let source = dir.join(path);
    let resolved = genos_load::model_path(&source);
    let model = if resolved == source {
        let file = genos_load::FileSource::new(source);
        genos_load::load_gltf(&file, &|_| Err(genos_load::LoadError::Unrecognized))
    } else {
        // A cooked-only release carries the scene inside the sidecar. Pass
        // the resolved path directly so brush input can never load a GLB
        // with an external resolver, even if the file changes on disk.
        genos_load::load_gltf_file_scoped(&resolved).map(|(model, _)| model)
    }
    .map_err(|e| e.to_string())?;
    if model.instances.is_empty() {
        return Err("expected plant geometry".into());
    }
    // The nursery exports solid trunks and decorative leaves separately.
    // Only merge distinct meshes sharing the same support point.
    let mut seen = std::collections::BTreeSet::new();
    let mut plant = PlantMesh {
        vertices: Vec::new(),
        normals: Vec::new(),
        colors: Vec::new(),
    };
    for instance in &model.instances {
        if instance.skin.is_some()
            || instance.transform != genos_math::Mat4::IDENTITY.cols
            || !seen.insert(instance.mesh)
        {
            return Err(
                "expected distinct rigid plant parts with transforms baked into the mesh".into(),
            );
        }
        let part = triangles(&model, instance.mesh)?;
        plant.vertices.extend(part.vertices);
        plant.normals.extend(part.normals);
        plant.colors.extend(part.colors);
    }
    let solid = model.instances.iter().any(solid_trunk);
    Ok((plant, solid))
}

fn triangles(model: &GltfScene, mesh: usize) -> Result<PlantMesh, String> {
    let mut vertices = Vec::new();
    let mut normals = Vec::new();
    let mut colors = Vec::new();
    for part in &model
        .meshes
        .get(mesh)
        .ok_or("missing plant mesh")?
        .primitives
    {
        let material = part.material
            .map(|id| model.materials.get(id).ok_or("missing plant material"))
            .transpose()?;
        if !part.indices.len().is_multiple_of(3) {
            return Err("expected plant triangles".into());
        }
        for &i in &part.indices {
            let j = usize::try_from(i).map_err(|_| "plant index overflow")?;
            vertices.push(*part.positions.get(j).ok_or("invalid plant vertex")?);
            normals.push(*part.normals.get(j).ok_or("missing plant normal")?);
            let rgb = part.colors.get(j).copied().unwrap_or([1.; 3]);
            // The instanced plant shader carries linear colour per vertex.
            // Bake the brush's embedded base map with the normal glTF sampler.
            let tint = material.map_or([1.; 3], |m| {
                if let Some(slot) = m.base_color_texture {
                    let uv = part.texcoord_sets.get(slot.texcoord as usize)
                        .and_then(|set| set.get(j))
                        .or_else(|| part.texcoords.get(j))
                        .copied().unwrap_or_default();
                    genos_load::shade_uv(m, &model.images, uv).base
                } else {
                    [m.base_color[0], m.base_color[1], m.base_color[2]]
                }
            });
            colors.push(std::array::from_fn(|c| tint[c] * rgb[c]));
        }
    }
    Ok(PlantMesh {
        vertices,
        normals,
        colors,
    })
}

pub(super) fn extract(
    world: &mut World,
    model: &mut GltfScene,
    children: &mut HashMap<usize, usize>,
) -> Result<(), String> {
    let tagged: Vec<_> = model
        .meshes
        .iter()
        .map(|mesh| {
            !mesh.primitives.is_empty()
                && mesh.primitives.iter().all(|p| {
                    let Some(m) = p.material.and_then(|id| model.materials.get(id)) else {
                        return false;
                    };
                    m.name
                        .as_deref()
                        .and_then(|s| s.strip_prefix("Foliage "))
                        .is_some_and(|id| {
                            id.len() == 6 && id.bytes().all(|b| b.is_ascii_hexdigit())
                        })
                        && m.base_color_texture.is_none()
                        && !p.indices.is_empty()
                        && p.indices.len().is_multiple_of(3)
                        && p.positions.len() == p.normals.len()
                })
        })
        .collect();
    if !tagged.contains(&true) {
        return Ok(());
    }
    let mut groups = BTreeMap::<usize, Vec<Plant>>::new();
    let mut slots = HashMap::new();
    let mut index = 0;
    let mut kept = 0;
    model.instances.retain(|node| {
        let i = index;
        index += 1;
        if let Some(&slot) = children.get(&i) {
            slots.insert(kept, slot);
        } else if tagged[node.mesh] {
            if let Some(plant) = placement(node) {
                groups.entry(node.mesh).or_default().push(plant);
                return false;
            }
        }
        kept += 1;
        true
    });
    *children = slots;
    for (mesh, placements) in groups {
        for batch in placements.chunks(usize::from(u16::MAX)) {
            world.add_terrain_plants(triangles(model, mesh)?, batch)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_load::{GltfMesh, PbrMaterial, Primitive};
    use genos_math::Mat4;
    use genos_scene::{Floor, Scene};

    #[test]
    fn textured_brush_bakes_linear_base_map_with_vertex_and_material_tint() -> Result<(), String> {
        use genos_load::{Image, Sampler, TextureSlot};
        let scene = GltfScene {
            images: vec![Image {
                width: 2,
                height: 1,
                pixels: vec![128, 0, 0, 255, 0, 255, 0, 255],
            }],
            materials: vec![PbrMaterial {
                base_color: [0.5, 0.5, 0.5, 1.],
                base_color_texture: Some(TextureSlot {
                    image: 0,
                    texcoord: 0,
                    sampler: Sampler::default(),
                    scale: 1.,
                }),
                ..PbrMaterial::default()
            }],
            meshes: vec![GltfMesh {
                name: None,
                primitives: vec![Primitive {
                    positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
                    normals: vec![[0., 0., 1.]; 3],
                    indices: vec![0, 1, 2],
                    texcoords: vec![[0.25, 0.5], [0.75, 0.5], [0.25, 0.5]],
                    colors: vec![[0.5; 3]; 3],
                    material: Some(0),
                    ..Primitive::default()
                }],
            }],
            ..GltfScene::default()
        };
        let mesh = triangles(&scene, 0)?;
        assert!((mesh.colors[0][0] - 0.05397).abs() < 0.0001);
        assert!((mesh.colors[1][1] - 0.25).abs() < 0.0001);
        assert!(mesh.colors[1][0] < 0.0001);
        Ok(())
    }

    #[test]
    fn a_shared_crown_keeps_its_rotation_and_leaves_editable_draws_alone() -> Result<(), String> {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 10.,
            half_z: 10.,
            color: [0.; 3],
        }));
        let before = world.objects.len();
        let transform = (Mat4::from_translation(Vec3::new(10., 5., 9.))
            * Mat4::from_axis_angle(Vec3::Y, 1.)
            * Mat4::from_scale(Vec3::new(2., 2., 2.)))
        .cols;
        let node = MeshInstance {
            mesh: 0,
            node_name: Some("crown".into()),
            transform,
            skin: None,
        };
        let plant = placement(&node).unwrap();
        assert!((plant.yaw + 1.).abs() < 0.0001);
        let mut scene = GltfScene {
            meshes: vec![GltfMesh {
                name: None,
                primitives: vec![Primitive {
                    positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
                    normals: vec![[0., 0., 1.]; 3],
                    indices: vec![0, 1, 2],
                    material: Some(0),
                    ..Primitive::default()
                }],
            }],
            instances: vec![node; 4],
            materials: vec![PbrMaterial {
                name: Some("Foliage 123abc".into()),
                ..PbrMaterial::default()
            }],
            ..GltfScene::default()
        };
        scene.instances[1].transform[12] = 14.;
        scene.instances[3].transform[5] = 3.;
        let mut children = HashMap::from([(2, 5)]);
        extract(&mut world, &mut scene, &mut children)?;
        assert_eq!(world.objects.len(), before + 1);
        assert_eq!(world.objects[before].bounds.center, [12., 6., 9.]);
        assert_eq!(scene.instances.len(), 2);
        assert_eq!(children[&0], 5);
        assert_eq!(scene.instances[1].transform[5], 3.);
        Ok(())
    }
}
