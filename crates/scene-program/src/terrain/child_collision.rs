use genos_scene::Scene;
use genos_terrain::collision::Obstacles;
use std::path::Path;

pub(super) fn rebuild(
    dir: &Path,
    models: &[String],
    scene: &Scene,
    plants: &[genos_load::GltfScene],
) -> Result<Obstacles, String> {
    let mut obstacles = Obstacles::default();
    for path in models {
        let (mut model, _lease) = super::load_model(dir, path)?;
        super::children::apply_saved(path, scene, &mut model);
        obstacles
            .add_model(&model)
            .map_err(|err| format!("terrain model {path}: {err}"))?;
    }
    for model in plants {
        obstacles.add_model(model)?;
    }
    obstacles.build();
    Ok(obstacles)
}
