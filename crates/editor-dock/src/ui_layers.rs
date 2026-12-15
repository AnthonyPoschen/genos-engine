use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
};

use genos_json::{encode, object, parse, string, Value};

#[cfg(test)]
mod tests;

static ENGINE: LazyLock<Result<Value, String>> =
    LazyLock::new(|| parse(include_str!("ui_defaults.json")));

#[derive(Clone)]
pub(crate) struct UiLayers {
    system: FileLayer,
    project: FileLayer,
    session: Value,
    effective: Value,
}

#[derive(Clone)]
struct FileLayer {
    path: Option<PathBuf>,
    original: Option<String>,
    patch: Value,
}

impl Default for UiLayers {
    fn default() -> Self {
        Self {
            system: FileLayer::new(None),
            project: FileLayer::new(None),
            session: object([]),
            effective: ENGINE.clone().unwrap_or_else(|_| object([])),
        }
    }
}

impl UiLayers {
    pub(crate) fn load(
        &mut self,
        system: Option<PathBuf>,
        project: Option<PathBuf>,
        validate: impl Fn(&Value) -> Result<(), String>,
    ) -> Result<(), String> {
        *self = Self {
            system: FileLayer::new(system),
            project: FileLayer::new(project),
            ..Self::default()
        };
        self.reload(validate)
    }

    pub(crate) fn reload(
        &mut self,
        validate: impl Fn(&Value) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = self.clone();
        next.system.read()?;
        next.project.read()?;
        next.resolve(validate)?;
        *self = next;
        Ok(())
    }

    pub(crate) fn effective(&self) -> &Value {
        &self.effective
    }

    pub(crate) fn describe(&self) -> Value {
        let defaults = ENGINE.clone().unwrap_or_else(|_| object([]));
        let patches = [
            ("engine", defaults),
            ("system", self.system.patch.clone()),
            ("project", self.project.patch.clone()),
            ("session", self.session.clone()),
        ];
        let mut origins = object([]);
        for (scope, patch) in &patches {
            merge_fields(&mut origins, patch, Some(scope));
        }
        object([
            (
                "paths",
                object([
                    ("system", self.system.describe_path()),
                    ("project", self.project.describe_path()),
                ]),
            ),
            ("patches", object(patches)),
            ("origins", origins),
        ])
    }

    pub(crate) fn edit(
        &mut self,
        scope: &str,
        patch: &Value,
        dry_run: bool,
        validate: impl Fn(&Value) -> Result<(), String>,
    ) -> Result<Value, String> {
        check_patch(patch)?;
        let mut next = self.clone();
        let target = match scope {
            "session" => &mut next.session,
            "system" => &mut next.system.patch,
            "project" => &mut next.project.patch,
            _ => return Err("UI scope must be session, system or project".into()),
        };
        merge(target, patch);
        next.resolve(validate)?;
        if dry_run {
            return Ok(next.effective);
        }
        match scope {
            "system" => next.system.write(&next.project)?,
            "project" => next.project.write(&next.system)?,
            _ => {}
        }
        *self = next;
        Ok(self.effective.clone())
    }

    pub(crate) fn save(
        &mut self,
        scope: &str,
        validate: impl Fn(&Value) -> Result<(), String>,
    ) -> Result<(), String> {
        if !matches!(scope, "system" | "project") {
            return Err("Save UI to system or project".into());
        }
        let mut next = self.clone();
        let pending = std::mem::replace(&mut next.session, object([]));
        next.edit(scope, &pending, false, validate)?;
        *self = next;
        Ok(())
    }

    fn resolve(&mut self, validate: impl Fn(&Value) -> Result<(), String>) -> Result<(), String> {
        if self.system.path.is_some() && self.system.path == self.project.path {
            return Err("System and project UI files must have different paths".into());
        }
        self.effective = ENGINE.clone()?;
        for (scope, patch) in [
            ("system", &self.system.patch),
            ("project", &self.project.patch),
            ("session", &self.session),
        ] {
            merge(&mut self.effective, patch);
            validate(&self.effective).map_err(|error| format!("{scope} UI: {error}"))?;
        }
        Ok(())
    }
}

fn check_patch(patch: &Value) -> Result<(), String> {
    if !matches!(patch, Value::Object(_)) {
        return Err("A UI patch must be a JSON object".into());
    }
    unique_keys(patch)
}

fn unique_keys(value: &Value) -> Result<(), String> {
    if let Value::Object(fields) = value {
        let mut seen = HashSet::new();
        for (name, field) in fields {
            if !seen.insert(name) {
                return Err(format!("Duplicate UI key {name}"));
            }
            unique_keys(field)?;
        }
    } else if let Value::Array(items) = value {
        for item in items {
            unique_keys(item)?;
        }
    }
    Ok(())
}

fn merge(target: &mut Value, patch: &Value) {
    merge_fields(target, patch, None);
}

// Source tracking and effective values must agree when a layer switches
// between page, fixed offset and side placement.
fn merge_fields(target: &mut Value, patch: &Value, origin: Option<&str>) {
    let Value::Object(changes) = patch else {
        if let Some(scope) = origin {
            *target = string(scope);
        } else {
            target.clone_from(patch);
        }
        return;
    };
    if !matches!(target, Value::Object(_)) {
        *target = object([]);
    }
    if let Value::Object(fields) = target {
        for (key, update) in changes {
            let index = fields
                .iter()
                .position(|(name, _)| name == key)
                .unwrap_or_else(|| {
                    fields.push((key.clone(), Value::Null));
                    fields.len() - 1
                });
            let field = &mut fields[index].1;
            if let ("submenu", Value::Object(options)) = (key.as_str(), &mut *field) {
                // Drop only incompatible inherited fields. The new layer is
                // still validated in full, including invalid mixed options.
                match update.get("mode").and_then(Value::as_str) {
                    Some("page") => options.retain(|(k, _)| !matches!(k.as_str(), "side" | "offset")),
                    Some("fixed") => options.retain(|(k, _)| k != "side"),
                    Some("attached" | "floating") => options.retain(|(k, _)| k != "offset"),
                    _ => (),
                }
            }
            merge_fields(field, update, origin);
            if field.is_null()
                || matches!((&*field, update), (Value::Object(left), Value::Object(right)) if left.is_empty() && !right.is_empty())
            {
                fields.remove(index);
            }
        }
    }
}

impl FileLayer {
    fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            original: None,
            patch: object([]),
        }
    }

    fn describe_path(&self) -> Value {
        self.path
            .as_ref()
            .map_or(Value::Null, |path| string(path.to_string_lossy()))
    }

    fn read(&mut self) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        self.original = read_file(path)?;
        self.patch = object([]);
        if let Some(text) = &self.original {
            let overrides = parse(text)
                .and_then(|value| {
                    check_patch(&value)?;
                    Ok(value)
                })
                .map_err(|error| format!("{}: {error}", path.display()))?;
            merge(&mut self.patch, &overrides);
        }
        Ok(())
    }

    fn check_unchanged(&self) -> Result<(), String> {
        if let Some(path) = &self.path {
            if read_file(path)? != self.original {
                return Err(format!(
                    "{} changed on disk. Reload the UI before saving.",
                    path.display()
                ));
            }
        }
        Ok(())
    }

    fn write(&mut self, other: &Self) -> Result<(), String> {
        let path = self
            .path
            .as_ref()
            .ok_or("No UI file configured for this scope")?;
        let name = path.file_name().ok_or("Expected a UI file path")?;
        let temp = path.with_file_name(format!(".{}.tmp", name.to_string_lossy()));
        let fail = |error: io::Error| format!("{}: {error}", path.display());
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(fail)?;
        }
        let text = format!("{}\n", encode(&self.patch));
        let mut file =
            fs::File::create_new(&temp).map_err(|error| format!("{}: {error}", temp.display()))?;
        let result = (|| {
            if self.original.is_some() {
                file.set_permissions(fs::metadata(path).map_err(fail)?.permissions())
                    .map_err(fail)?;
            }
            file.write_all(text.as_bytes()).map_err(fail)?;
            file.sync_all().map_err(fail)?;
            self.check_unchanged()?;
            other.check_unchanged()?;
            fs::rename(&temp, path).map_err(fail)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result?;
        self.original = Some(text);
        Ok(())
    }
}

fn read_file(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => fs::read_to_string(path)
            .map(Some)
            .map_err(|error| format!("{}: {error}", path.display())),
        Ok(_) => Err(format!("{}: expected a regular UI file", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}
