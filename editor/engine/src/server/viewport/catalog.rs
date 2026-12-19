use crate::project::Project;
use genos_mcp::{
    json::{self, object, string},
    ProjectPicture, ProjectSession,
};
use genos_scene::{Vec3, PITCH_LIMIT};
use genos_scene_lib::{Checkpoint, Entry};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default)]
pub(super) struct Catalog {
    root: PathBuf,
    scenes: Vec<String>,
    meshes: Vec<String>,
    active_scene: Option<usize>,
    checkpoints: Vec<String>,
    poses: Vec<Checkpoint>,
    active_checkpoint: Option<usize>,
    review: String,
}

impl Catalog {
    pub fn scenes(&self) -> &[String] {
        &self.scenes
    }

    pub fn meshes(&self) -> &[String] {
        &self.meshes
    }

    pub fn checkpoints(&self) -> &[String] {
        &self.checkpoints
    }

    pub fn active_scene(&self) -> Option<usize> {
        self.active_scene
    }

    pub fn active_checkpoint(&self) -> Option<usize> {
        self.active_checkpoint
    }

    pub fn review(&self) -> &str {
        &self.review
    }

    pub fn refresh(&mut self, project: &Project, picture: &ProjectPicture) -> Result<(), String> {
        let mut next = Self {
            root: project.root.clone(),
            ..Self::default()
        };
        next.discover()?;
        let active = picture
            .path
            .strip_prefix(&next.root)
            .map_err(|e| e.to_string())?
            .to_str()
            .ok_or("Scene path must use UTF-8")?;
        let index = next
            .scenes
            .binary_search_by(|s| s.as_str().cmp(active))
            .map_err(|_| "Active scene is missing from the project")?;
        next.activate(index, genos_scene_lib::parse_path(&picture.path)?, picture);
        *self = next;
        Ok(())
    }

    fn discover(&mut self) -> Result<(), String> {
        let mut pending = vec![self.root.clone()];
        while let Some(dir) = pending.pop() {
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(error) if dir == self.root => {
                    return Err(format!("{}: {error}", dir.display()))
                }
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let path = entry.path();
                if kind.is_dir() {
                    if !matches!(
                        entry.file_name().to_str(),
                        Some(".git" | "target" | "node_modules" | "genos-debug")
                    ) && !boundary(&path)
                    {
                        pending.push(path);
                    }
                    continue;
                }
                if !kind.is_file() {
                    continue;
                }
                let Some(relative) = path.strip_prefix(&self.root).ok().and_then(Path::to_str)
                else {
                    continue;
                };
                if path.extension().is_some_and(|ext| ext == "scene") {
                    self.scenes.push(relative.into());
                } else if mesh_document(&path) {
                    self.meshes.push(relative.into());
                }
            }
        }
        self.scenes.sort_unstable();
        self.meshes.sort_unstable();
        Ok(())
    }

    fn activate(&mut self, index: usize, scene: Entry, picture: &ProjectPicture) {
        self.active_scene = Some(index);
        self.review = scene.review;
        self.poses = scene.checkpoints;
        self.checkpoints = self.poses.iter().map(|c| c.name.clone()).collect();
        let camera = &picture.camera;
        self.active_checkpoint = self.poses.iter().position(|point| {
            let [x, y, z] = point.eye;
            camera.position == Vec3::new(x, y, z)
                && (camera.yaw - point.yaw).abs() <= f32::EPSILON
                && (camera.pitch - point.pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT)).abs()
                    <= f32::EPSILON
        });
    }

    pub fn open_scene(
        &mut self,
        index: usize,
        author: &ProjectSession,
    ) -> Result<ProjectPicture, String> {
        let relative = self.scenes.get(index).ok_or("Unknown scene")?;
        let scene = genos_scene_lib::parse_path(&self.project_file(relative)?)?;
        author.execute("scene.open", &object([("path", string(relative))]))?;
        let picture = author.picture(None)?;
        self.activate(index, scene, &picture);
        Ok(picture)
    }

    pub fn jump(&mut self, index: usize, picture: &mut ProjectPicture) -> Result<(), String> {
        if self
            .active_scene
            .and_then(|i| self.scenes.get(i))
            .is_none_or(|s| self.root.join(s) != picture.path)
        {
            return Err("Scene changed. Reopen Settings".into());
        }
        let point = self.poses.get(index).ok_or("Unknown checkpoint")?;
        let [x, y, z] = point.eye;
        if ![x, y, z, point.yaw, point.pitch]
            .into_iter()
            .all(f32::is_finite)
        {
            return Err(format!("Invalid camera pose for {}", point.name));
        }
        picture
            .camera
            .set_pose(Vec3::new(x, y, z), point.yaw, point.pitch);
        self.active_checkpoint = Some(index);
        Ok(())
    }

    fn project_file(&self, relative: &str) -> Result<PathBuf, String> {
        let path = self.root.join(relative);
        if !path.is_file()
            || path.canonicalize().as_deref().ok() != Some(&path)
            || path
                .ancestors()
                .skip(1)
                .take_while(|p| *p != self.root)
                .any(boundary)
        {
            return Err(format!("{relative} is no longer a project file"));
        }
        Ok(path)
    }

    pub fn mesh_command(&self, index: usize) -> Result<Command, String> {
        let path = self.project_file(self.meshes.get(index).ok_or("Unknown mesh")?)?;
        let command = object([
            ("do", string("open_file")),
            (
                "path",
                string(path.to_str().ok_or("Mesh path must use UTF-8")?),
            ),
        ]);
        let editor = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("genos-editor");
        let mut process = Command::new(editor);
        process
            .current_dir(&self.root)
            .env_remove("GENOS_SCENES")
            .args(["--mcp-port", "0", "--drive"])
            .arg(json::encode(&command));
        Ok(process)
    }
}

fn boundary(path: &Path) -> bool {
    path.join(".git").exists() || path.join(".genos/project.toml").exists()
}

fn mesh_document(path: &Path) -> bool {
    let Some(extension) = path.extension() else {
        return false;
    };
    if !extension.eq_ignore_ascii_case("gmesh") && !extension.eq_ignore_ascii_case("json") {
        return false;
    }
    if path.file_name().is_some_and(|name| {
        name.to_string_lossy()
            .to_ascii_lowercase()
            .ends_with(".history.json")
    }) {
        return false;
    }
    let mut header = [0; 256];
    let Ok(read) = fs::File::open(path).and_then(|mut file| file.read(&mut header)) else {
        return false;
    };
    header.starts_with(b"GMESH001")
        || String::from_utf8_lossy(&header[..read]).contains("\"genos-mesh-document\"")
}

#[cfg(test)]
mod tests {
    use super::Catalog;
    use crate::project::Project;
    use genos_mcp::{json, ProjectScene, ProjectSession};
    use genos_scene::Vec3;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

    const MAIN: &str =
        "name entry\nkind rhai\nrhai absent.rhai\ncheckpoint yard 0 1 2 yaw 0\ncheck yard mean 1\n";
    const MESH: &str = r#"{"format":"genos-mesh-document","version":1,"mesh":{}}"#;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str) -> Result<Self> {
            let path =
                std::env::temp_dir().join(format!("genos-catalog-{name}-{}", std::process::id()));
            fs::create_dir(&path)?;
            let fixture = Self(path.canonicalize()?);
            fs::create_dir(fixture.0.join(".genos"))?;
            fs::write(
                fixture.0.join(".genos/project.toml"),
                "scene = \"main.scene\"",
            )?;
            fs::write(fixture.0.join("main.scene"), MAIN)?;
            fs::create_dir(fixture.0.join("assets"))?;
            Ok(fixture)
        }

        fn open(&self) -> Result<(Catalog, ProjectSession, ProjectSession)> {
            let project = Project::discover(&self.0, true)?;
            let owner = ProjectScene::open_in(&project.root, &project.scene)?;
            let author = owner.connect_as("author".into());
            let mut catalog = Catalog::default();
            catalog.refresh(&project, &author.picture(None)?)?;
            Ok((catalog, author, owner.connect()))
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn switching_to_a_terrain_scene_loads_the_landscape_only_for_that_view() -> Result<()> {
        let project = Fixture::new("landscape")?;
        let heights = project.0.join("flat.r16");
        fs::write(&heights, vec![0; 257 * 257 * 2])?;
        genos_terrain::pack(
            &heights,
            &project.0.join("flat.terrain"),
            [0; 2],
            [1; 2],
            [0., 1.],
        )?;
        let source = "name hill\nkind terrain\nterrain ../flat.terrain\nterrain-spacing 19.53125\nhdr bloom_intensity 0.005\ncheckpoint plan 128 5000 130 look 128 0 128\ncheck plan mean 1\n";
        let path = project.0.join("assets/plan.scene");
        fs::write(&path, source)?;
        let (mut catalog, author, agent) = project.open()?;
        let mut worlds = super::super::Worlds::default();
        let landscape = |w: &genos_render::World| {
            w.objects.iter().any(|draw| {
                let genos_render::DrawKind::Mesh {
                    surface: Some(id),
                    vertices,
                    ..
                } = &draw.kind
                else {
                    return false;
                };
                !draw.hidden
                    && !vertices.is_empty()
                    && w.surfaces[*id].material_flags & genos_render::MAT_TERRAIN != 0
            })
        };
        let picture = catalog.open_scene(0, &author)?;
        assert!(!worlds.prepare(&picture)?);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !worlds.prepare(&picture)? {
            assert!(std::time::Instant::now() < deadline, "terrain did not load");
            std::thread::park_timeout(std::time::Duration::from_millis(5));
        }
        let mut camera = picture.camera.clone();
        let region = worlds.get(&picture, &mut camera, None, None)?;
        assert!(landscape(region));
        assert!(!region.scene.hdr.legacy_bytes);
        assert!((region.scene.hdr.bloom_intensity - 0.005).abs() < f64::EPSILON);
        assert!(camera.far > 5000.);
        assert_eq!(agent.picture(None)?.name, "entry");
        let yard = catalog.open_scene(1, &author)?;
        assert!(!landscape(worlds.get(&yard, &mut camera, None, None)?));
        assert_eq!(fs::read_to_string(path)?, source);
        Ok(())
    }

    #[test]
    fn choosing_a_scene_and_checkpoint_moves_only_the_author() -> Result<()> {
        let project = Fixture::new("camera")?;
        fs::write(project.0.join("assets/second.scene"),
            "name overlook\nkind rhai\nrhai missing.rhai\nreview Inspect the bridge.\ncheckpoint gate 0 1 2 look 0 0 2\ncheckpoint roof 4 8 9 yaw 1 pitch -0.5\ncheck gate mean 1\n")?;
        let (mut catalog, author, agent) = project.open()?;
        assert_eq!(catalog.scenes(), ["assets/second.scene", "main.scene"]);
        assert_eq!(catalog.active_scene(), Some(1));
        let mut picture = catalog.open_scene(0, &author)?;
        assert_eq!(picture.name, "overlook");
        assert_eq!(catalog.active_checkpoint(), Some(0));
        assert_eq!(catalog.review(), "Inspect the bridge.");
        assert_eq!(catalog.checkpoints(), ["gate", "roof"]);
        catalog.jump(1, &mut picture)?;
        author.move_camera(picture.camera);
        assert_eq!(agent.picture(None)?.name, "entry");
        assert_eq!(
            agent.picture(Some("assets/second.scene"))?.camera.position,
            Vec3::new(0., 1., 2.)
        );
        let _ = catalog.open_scene(1, &author)?;
        let camera = catalog.open_scene(0, &author)?.camera;
        assert_eq!(camera.position, Vec3::new(4., 8., 9.));
        assert!(
            (camera.yaw - 1.).abs() < f32::EPSILON && (camera.pitch + 0.5).abs() < f32::EPSILON
        );
        assert_eq!(catalog.active_checkpoint(), Some(1));
        Ok(())
    }

    #[test]
    fn picker_excludes_other_projects_and_keeps_the_mesh_path_one_argument() -> Result<()> {
        let project = Fixture::new("mesh")?;
        for dir in ["sub/.genos", "repo/.git", "target", "genos-debug"] {
            fs::create_dir_all(project.0.join(dir))?;
            let folder = project
                .0
                .join(dir.split('/').next().ok_or("missing directory")?);
            fs::write(folder.join("hidden.scene"), MAIN)?;
            fs::write(folder.join("hidden.json"), MESH)?;
        }
        fs::write(project.0.join("sub/.genos/project.toml"), "")?;
        symlink(project.0.join("sub"), project.0.join("linked"))?;
        let relative = "assets/a \"part\".json";
        let mesh = project.0.join(relative);
        fs::write(&mesh, MESH)?;
        fs::write(project.0.join("assets/rig.history.json"), MESH)?;
        fs::write(project.0.join("assets/props.json"), "{}")?;
        fs::write(project.0.join("assets/model.gmesh"), b"GMESH001")?;
        let (catalog, _, _) = project.open()?;
        assert_eq!(catalog.scenes(), ["main.scene"]);
        assert_eq!(catalog.meshes(), [relative, "assets/model.gmesh"]);
        let command = catalog.mesh_command(0)?;
        assert_eq!(command.get_current_dir(), Some(project.0.as_path()));
        let mut args = command
            .get_args()
            .skip_while(|arg| *arg != "--drive")
            .skip(1);
        let drive = json::parse(
            args.next()
                .and_then(|s| s.to_str())
                .ok_or("missing drive")?,
        )?;
        assert_eq!(
            drive.get("do").and_then(json::Value::as_str),
            Some("open_file")
        );
        assert_eq!(
            drive.get("path").and_then(json::Value::as_str),
            mesh.to_str()
        );
        fs::remove_file(&mesh)?;
        symlink(project.0.join("sub/hidden.json"), &mesh)?;
        assert!(catalog.mesh_command(0).is_err());
        Ok(())
    }
}
