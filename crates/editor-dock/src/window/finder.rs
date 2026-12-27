use std::collections::BTreeMap;

use super::{assets_pane::short_name, assets_tree::fuzzy, Editor, Row, Scene, SceneHandle, Vec3};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Object(SceneHandle),
    Asset(String),
}

#[derive(Clone, Debug)]
pub(super) struct Hit {
    pub label: String,
    pub detail: String,
    pub distance: Option<f32>,
    pub target: Target,
}

#[derive(Clone, Debug)]
pub(super) struct Finder {
    pub query: String,
    pub assets: bool,
    pub nearest: bool,
    pub radius: Option<f32>,
    pub cursor: usize,
    pub hits: Vec<Hit>,
}

impl Default for Finder {
    fn default() -> Self {
        Self {
            query: String::new(),
            assets: false,
            nearest: true,
            radius: None,
            cursor: 0,
            hits: Vec::new(),
        }
    }
}

impl Editor {
    pub(super) fn refresh_find(&mut self) {
        let find = &mut self.finder;
        find.hits = if find.assets {
            self.assets
                .find_assets(find.query.trim())
                .map(|asset| Hit {
                    label: short_name(&asset.path).to_owned(),
                    detail: format!("{}  {}", asset.kind.name(), asset.path),
                    distance: None,
                    target: Target::Asset(asset.path.clone()),
                })
                .collect()
        } else {
            find.scene_hits(&self.scene, &self.rows, self.live.camera.eye())
        };
        find.cursor = find.cursor.min(find.hits.len().saturating_sub(1));
    }

    pub(super) fn choose_find(&mut self, index: usize) -> Result<(), String> {
        let hit = self.finder.hits.get(index).ok_or("no such search result")?;
        match hit.target.clone() {
            Target::Object(handle) => {
                self.select(handle)?;
                self.frame_selection()?;
                self.frame_view()
            }
            Target::Asset(path) => self.select_asset_path(&path),
        }
    }
}

impl Finder {
    fn scene_hits(&self, scene: &Scene, rows: &[Row], eye: Vec3) -> Vec<Hit> {
        let query = self.query.trim();
        let positions = world_positions(scene);
        let mut matches = Vec::new();
        for row in rows {
            let Some(&(point, detail)) = positions.get(&row.handle) else {
                continue;
            };
            // A directional sun has no position. Keep it after local matches
            // and out of every finite range, even when its stored origin is near.
            let distance = point.map_or(f32::INFINITY, |p| (p - eye).length());
            if self.radius.is_some_and(|radius| distance > radius) {
                continue;
            }
            let score = if query.is_empty() {
                0
            } else {
                let best = fuzzy(query, &row.name)
                    .max(fuzzy(query, row.kind))
                    .max(detail.and_then(|text| fuzzy(query, text)));
                let Some(score) = best else { continue };
                score
            };
            let rank = (row.name.eq_ignore_ascii_case(query), score);
            matches.push((rank, distance, row, detail));
        }
        matches.sort_by(|a, b| {
            let proximity = a.1.total_cmp(&b.1);
            let relevance = b.0.cmp(&a.0);
            if self.nearest {
                proximity.then(relevance)
            } else {
                relevance.then(proximity)
            }
        });
        matches
            .into_iter()
            .map(|(_, distance, row, detail)| Hit {
                label: row.name.clone(),
                detail: match detail {
                    Some(path) => format!("{}  {path}", row.kind),
                    None => row.kind.to_owned(),
                },
                distance: distance.is_finite().then_some(distance),
                target: Target::Object(row.handle),
            })
            .collect()
    }
}

fn world_positions(scene: &Scene) -> BTreeMap<SceneHandle, (Option<Vec3>, Option<&str>)> {
    let mut positions = BTreeMap::new();
    positions.insert(scene.floor_handle(), (Some(scene.floor_translation()), None));
    for index in 0..scene.wall_len() {
        if let Some(handle) = scene.wall_handle(index) {
            positions.insert(handle, (Some(scene.wall_translation(index)), None));
        }
    }
    for index in 0..scene.solid_len() {
        if let Some(handle) = scene.solid_handle(index) {
            positions.insert(handle, (Some(scene.solid_translation(index)), None));
        }
    }
    for index in 0..scene.light_len() {
        if let Some(handle) = scene.light_handle(index) {
            let sun = scene.light_at(index).is_some_and(genos_scene::is_sun);
            let point = (!sun).then(|| scene.light_translation(index));
            positions.insert(handle, (point, sun.then_some("sun")));
        }
    }
    for (handle, model) in scene.models() {
        let Some(([x, y, z], _)) = scene.model_world_bounds(handle) else {
            continue;
        };
        positions.insert(handle, (Some(Vec3::new(x, y, z)), Some(model.asset.as_str())));
    }
    positions
}

#[cfg(test)]
mod tests {
    use std::fs;

    use genos_scene::{Light, Model};

    use super::{Editor, Scene, Target, Vec3};
    use crate::window::floor;

    #[test]
    fn range_and_focus_use_the_camera_eye_and_the_parent_transform() -> Result<(), String> {
        let mut editor = Editor::new();
        editor.open_demo();
        let wall = editor.scene.wall_handle(0).ok_or("missing wall")?;
        let child = editor.scene.solid_handle(0).ok_or("missing solid")?;
        let mut pose = editor.scene.local_transform(wall);
        pose.scale = Vec3::new(2.0, 2.0, 2.0);
        assert!(editor.scene.set_local(wall, pose).is_ok());
        editor.select(child)?;
        editor.drive(r#"{"do":"rename","name":"Bench"}"#)?;
        editor.select(wall)?;
        editor.set_camera(Vec3::new(2.0, 0.0, 0.0), 0.0, 0.0, 5.0);
        editor.finder.query = "SOLID".into();
        editor.finder.radius = Some(2.9);
        editor.refresh_find();
        assert!(editor.finder.hits.is_empty());
        assert!(editor.choose_find(0).is_err());
        editor.finder.radius = Some(3.0);
        editor.refresh_find();
        assert_eq!(editor.finder.hits.len(), 1);
        let hit = &editor.finder.hits[0];
        assert_eq!(hit.label, "Bench");
        assert_eq!(hit.distance, Some(3.0));
        editor.choose_find(0)?;
        assert_eq!(editor.selection, Some(child));
        for _ in 0..60 {
            editor.step_glide();
        }
        // Find measures to the base. The camera aims halfway up the scaled solid.
        assert_eq!(editor.camera().target, Vec3::new(2.0, 1.0, 2.0));
        Ok(())
    }

    #[test]
    fn thousands_of_matches_rank_by_distance_or_name_with_stable_ties() {
        let mut editor = Editor::new();
        let lights = (1..=2048u16)
            .rev()
            .map(|x| Light {
                position: Vec3::new(f32::from(x.saturating_sub(1).max(1)), 0.0, 0.0),
                direction: Vec3::ZERO,
                color: [1.0; 3],
            })
            .collect();
        editor.open_scene(Scene::from_lists(floor(), vec![], vec![], lights));
        editor.set_camera(Vec3::new(0.0, 0.0, -1.0), 0.0, 0.0, 1.0);
        editor.finder.query = "light".into();
        editor.refresh_find();
        assert_eq!(editor.finder.hits.len(), 2048);
        assert_eq!(editor.finder.hits[0].label, "Light 2047");
        assert_eq!(editor.finder.hits[1].label, "Light 2048");
        editor.finder.query = "Light 2".into();
        editor.refresh_find();
        assert_eq!(editor.finder.hits[0].distance, Some(1.0));
        editor.finder.nearest = false;
        editor.refresh_find();
        assert_eq!(editor.finder.hits[0].label, "Light 2");
    }

    #[test]
    fn the_same_query_finds_placed_models_or_unused_logical_assets() -> Result<(), String> {
        let mut editor = Editor::new();
        let mut scene = Scene::empty(floor());
        let model = Model {
            name: "Bench".into(),
            asset: "assets/furniture/oak.glb".into(),
            source: "gltf".into(),
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            vertices: 0,
            submeshes: 0,
            triangles: 0,
            materials: vec![],
            clips: vec![],
            joints: vec![],
            skeleton: String::new(),
            center: [3.0, 4.0, 0.0],
            half: [0.5; 3],
        };
        let handle = scene.spawn_model(model).map_err(|err| format!("{err:?}"))?;
        editor.open_scene(scene);
        editor.set_camera(Vec3::new(0.0, 0.0, -1.0), 0.0, 0.0, 1.0);
        editor.finder.query = "oak".into();
        editor.refresh_find();
        assert_eq!(editor.finder.hits.len(), 1);
        let hit = &editor.finder.hits[0];
        assert_eq!(hit.target, Target::Object(handle));
        assert_eq!(hit.distance, Some(5.0));
        assert!(hit.detail.contains("assets/furniture/oak.glb"));

        let dir = std::env::temp_dir().join(format!("genos_finder_{}", std::process::id()));
        let trees = dir.join("assets/trees");
        assert!(fs::create_dir(&dir).is_ok());
        assert!(fs::create_dir_all(&trees).is_ok());
        assert!(fs::write(dir.join("assets/oat_cake.glb"), "").is_ok());
        assert!(fs::write(trees.join("oak.glb"), "").is_ok());
        assert!(fs::write(trees.join("oak_albedo.png"), "").is_ok());
        let manifest = r#"{"format":"genos-asset-manifest","version":1,"name":"Oak","role":"prop",
            "description":"A garden tree.","tags":["deciduous"],
            "files":["assets/trees/oak.glb","assets/trees/oak_albedo.png"]}"#;
        assert!(fs::write(trees.join("oak.manifest"), manifest).is_ok());
        editor.set_assets_root(&dir);
        assert!(fs::write(trees.join("oak_new.glb"), "").is_ok());
        editor.finder.assets = true;
        editor.finder.radius = Some(0.0);
        editor.refresh_find();
        assert_eq!(editor.finder.hits.len(), 2);
        let hit = &editor.finder.hits[0];
        assert_eq!(hit.target, Target::Asset("assets/trees/oak.glb".into()));
        assert_eq!(hit.distance, None);
        assert_eq!(editor.finder.hits[1].label, "oat_cake.glb");
        editor.finder.query = "deciduous".into();
        editor.refresh_find();
        editor.choose_find(0)?;
        assert_eq!(editor.assets.selected_path(), Some("assets/trees/oak.glb"));
        assert!(!editor.gliding());
        assert!(fs::remove_dir_all(&dir).is_ok());
        Ok(())
    }
}
