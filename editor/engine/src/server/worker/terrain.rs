//! Persist terrain grades independently of the solids document.
use super::{json, object, string, wire, Project, Value};
use genos_terrain::grade::{Grades, Modifier};
use std::path::{Component, Path, PathBuf};

fn sidecar(root: &Path, scene: &Path) -> Result<PathBuf, String> {
    let path = root.join(scene);
    if !scene
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
        || scene.extension().is_none_or(|ext| ext != "scene")
        || !path.is_file()
        || path.canonicalize().as_ref().ok() != Some(&path)
    {
        return Err("Expected a project-relative .scene file inside this checkout".into());
    }
    if !matches!(
        genos_scene_lib::parse_path(&path)?.kind,
        genos_scene_lib::Kind::Terrain { .. }
    ) {
        return Err("Expected a terrain scene".into());
    }
    let grades = path.with_extension("grades.json");
    match grades.symlink_metadata() {
        Ok(info) if !info.is_file() => Err("Expected a regular terrain grades file".into()),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(grades),
    }
}

fn revision(scene: &str, grades: &Grades) -> String {
    let state = object([("scene", string(scene)), ("grades", grades.to_json())]);
    genos_load::hex(&genos_load::sha256(json::encode(&state).as_bytes()))
}

pub(super) fn call(project: &Project, params: &Value) -> Result<Value, String> {
    project.verify()?;
    let args = params.get("arguments").ok_or("Missing terrain arguments")?;
    let scene = wire::text(args, "scene")?;
    let path = sidecar(&project.root, Path::new(&scene))?;
    let mut grades = Grades::load(&path)?;
    let action = wire::text(args, "action")?;
    let filter = if action == "read" {
        args.get("id").map(|_| wire::text(args, "id")).transpose()?
    } else {
        let current = revision(&scene, &grades);
        if wire::text(args, "expected_revision")? != current {
            return Err("Terrain grades changed. Read them again before editing".into());
        }
        match action.as_str() {
            "upsert" => {
                let change = Modifier::from_json(args.get("modifier").ok_or("Missing modifier")?)?;
                if let Some(old) = grades.modifiers.iter_mut().find(|m| m.id == change.id) {
                    *old = change;
                } else {
                    grades.modifiers.push(change);
                }
            }
            "delete" => {
                let id = wire::text(args, "id")?;
                let index = grades
                    .modifiers
                    .iter()
                    .position(|m| m.id == id)
                    .ok_or_else(|| format!("No terrain modifier named {id}"))?;
                grades.modifiers.remove(index);
            }
            _ => return Err("Expected read, upsert or delete".into()),
        }
        grades.save(&path)?;
        None
    };
    let revision = revision(&scene, &grades);
    Ok(object([
        ("scene", string(scene)),
        ("revision", string(revision)),
        (
            "modifiers",
            json::array(
                grades
                    .modifiers
                    .iter()
                    .filter(|m| filter.as_ref().is_none_or(|id| id == &m.id))
                    .map(Modifier::to_json)
                    .collect(),
            ),
        ),
    ]))
}
