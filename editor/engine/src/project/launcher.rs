//! Only the interactive editor command reads the checkout's launch settings.
use super::{json, present, project_file, Project, Value};
use std::{fs, path::Path, process::Command};

const FILE: &str = ".genos/launch.json";

impl Project {
    #[allow(
        clippy::disallowed_methods,
        reason = "preserve explicit editor environment overrides"
    )]
    pub fn editor_command(&self) -> Result<Option<Command>, String> {
        if !present(&self.root.join(FILE))? {
            return Ok(None);
        }
        let path = project_file(&self.root, Path::new(FILE))?;
        let text = fs::read_to_string(&path).map_err(|e| format!("{FILE}: {e}"))?;
        let config = json::parse(&text).map_err(|e| format!("{FILE}: {e}"))?;
        let required = |key| {
            config
                .get(key)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("{FILE} requires a nonempty {key} string"))
        };
        let scene = project_file(&self.root, Path::new(required("scene")?))?;
        let name = scene
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid editor scene name")?;
        if scene.extension().is_none_or(|ext| ext != "scene") {
            return Err(format!("{FILE} requires a .scene file"));
        }
        let mut command = Command::new("cargo");
        command
            .current_dir(&self.root)
            .args(["run", "--quiet", "--locked", "--release"]);
        if config.get("features").is_some() {
            command.arg(format!("--features={}", required("features")?));
        }
        command.arg(format!("--bin={}", required("bin")?));
        let scene_flag = match config.get("resume") {
            Some(Value::Bool(true)) => "--default-scene",
            None | Some(Value::Bool(false)) => "--scene",
            Some(_) => return Err(format!("{FILE} resume must be a boolean")),
        };
        command.args(["--", scene_flag, name]);
        if let Some(env) = config.get("env") {
            let Value::Object(fields) = env else {
                return Err(format!("{FILE} env must be an object"));
            };
            for (key, value) in fields {
                let value = value
                    .as_str()
                    .ok_or_else(|| format!("{FILE} env values must be strings"))?;
                if std::env::var_os(key).is_none() {
                    command.env(key, value);
                }
            }
        }
        command.env(
            "GENOS_SCENES",
            scene.parent().ok_or("missing scene directory")?,
        );
        Ok(Some(command))
    }
}
