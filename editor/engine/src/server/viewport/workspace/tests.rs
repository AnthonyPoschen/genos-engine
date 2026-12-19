use super::{object, Preferences, Project, Workspace};
use crate::server::viewport::Views;
use genos_mcp::{json, ProjectScene};
use std::{fs, path::PathBuf};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_custom_inspector_writes_the_shared_document_and_rejects_stale_edits(
) -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("genos-inspector-{}", std::process::id()));
    fs::create_dir(&path)?;
    let dir = Folder(path.canonicalize()?);
    fs::create_dir(dir.0.join(".genos"))?;
    fs::write(dir.0.join(".genos/project.toml"), "scene = \"yard.scene\"")?;
    fs::write(dir.0.join("yard.scene"), "name yard\nkind stress\ncheckpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\nsolid 1:1 2 0 0 0 2 4\n")?;
    let project = Project::discover(&dir.0, true)?;
    let scene = ProjectScene::open_in(&project.root, &project.scene)?;
    let client = scene.connect();
    let observer = scene.connect();
    let mut views = Views::new(&scene);
    let mut dock = Workspace::new(&project.root, None, &Preferences::load(None));
    let view = views.author.picture(None)?;
    dock.sync(&view);
    dock.editor
        .select(view.scene.solid_handle(0).ok_or("missing solid")?)?;
    views.workspace = Some(dock);

    let mut call = |args: &str| {
        let params = object([("arguments", json::parse(args)?)]);
        views.inspector_call(&project, &client, "editor.ui", &params)
    };
    call(
        r#"{"action":"apply","scope":"session","patch":{"inspectors":{"solid":[{"bind":"selection.height","label":"Block height","min":1,"max":8}]}}}"#,
    )?;
    let description = call("{}")?;
    let rows = description
        .get("effective")
        .and_then(|v| v.get("inspectors"))
        .and_then(|v| v.get("solid"))
        .and_then(json::Value::as_array)
        .ok_or("missing inspector")?;
    assert_eq!(rows[0].get("label"), Some(&json::string("Block height")));
    assert_eq!(observer.picture(None)?.revision, view.revision);

    call(r#"{"action":"write","binding":"selection.height","value":6,"expected_revision":1}"#)?;
    assert!(call(
        r#"{"action":"write","binding":"selection.height","value":2,"expected_revision":1}"#
    )
    .is_err_and(|error| error.contains("Current revision is 2")));
    let shared = observer.picture(None)?;
    assert_eq!(shared.revision, 2);
    assert!(!shared.dirty);
    assert_eq!(shared.scene.solid(0).height.to_bits(), 6_f32.to_bits());
    let reopened = ProjectScene::open_in(&project.root, &project.scene)?;
    let saved = reopened.connect().picture(None)?;
    assert_eq!(saved.scene.solid(0).height.to_bits(), 6_f32.to_bits());
    Ok(())
}
