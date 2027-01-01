//! Share authored plant transforms between terrain, physics and game visibility.
use super::Clump;
use genos_load::GltfScene;
use genos_math::{Mat4, Vec3};
use std::{collections::BTreeMap, path::Path};

/// Resolve scene-relative brush models once per mesh, preserving solid trunks
/// and the separate leaf geometry. Plant yaw rotates X towards Z.
///
/// # Errors
/// Fails if a placement references an invalid, missing or animated brush.
pub fn planted_models(dir: &Path, plants: &[Clump]) -> Result<Vec<GltfScene>, String> {
    let mut batches = BTreeMap::new();
    for plant in plants {
        let id = plant.mesh.as_deref().ok_or("plant missing mesh")?;
        let path = Path::new(id);
        if path.is_absolute()
            || !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("glb"))
        {
            return Err(format!("expected scene-relative plant GLB, got {id}"));
        }
        batches.entry(id).or_insert_with(Vec::new).push(plant);
    }
    let mut models = Vec::with_capacity(batches.len());
    for (id, batch) in batches {
        let source = dir.join(id);
        let resolved = genos_load::model_path(&source);
        let mut model = if resolved == source {
            // Do not allow a paint asset to request external buffers or images.
            genos_load::load_gltf(&genos_load::FileSource::new(source), &|_| {
                Err(genos_load::LoadError::Unrecognized)
            })
        } else {
            genos_load::load_gltf_file_scoped(&resolved).map(|(model, _)| model)
        }
        .map_err(|e| format!("plant {id}: {e}"))?;
        let parts = std::mem::take(&mut model.instances);
        if parts.is_empty() || parts.iter().any(|part| part.skin.is_some()) {
            return Err(format!("expected static plant geometry in {id}"));
        }
        model.instances.reserve(parts.len() * batch.len());
        for plant in batch {
            let size = plant.height;
            let world = Mat4::from_translation(plant.root)
                * Mat4::from_axis_angle(Vec3::Y, -plant.yaw)
                * Mat4::from_scale(Vec3::new(size, size, size));
            for part in &parts {
                let mut node = part.clone();
                node.transform = (world * Mat4::from_cols(part.transform)).cols;
                model.instances.push(node);
            }
        }
        models.push(model);
    }
    Ok(models)
}
