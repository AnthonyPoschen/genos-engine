use genos_scene::Scene;
use genos_terrain::collision::Obstacles;
use std::path::Path;

pub(super) fn rebuild(dir: &Path, models: &[String], scene: &Scene) -> Result<Obstacles, String> {
    let mut obstacles = Obstacles::default();
    for path in models {
        let (mut model, _lease) = super::load_model(dir, path)?;
        super::children::apply_saved(path, scene, &mut model);
        obstacles
            .add_model(&model)
            .map_err(|err| format!("terrain model {path}: {err}"))?;
    }
    obstacles.build();
    Ok(obstacles)
}
