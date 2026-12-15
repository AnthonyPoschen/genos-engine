use super::UiLayers;
use genos_json::{object, parse, string, Value};
use std::{error::Error, fs, io, path::PathBuf};

struct Files(PathBuf);

impl Files {
    fn new(name: &str) -> io::Result<Self> {
        let root = std::env::temp_dir().join(format!("genos-ui-{name}-{}", std::process::id()));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }

    fn system(&self) -> PathBuf {
        self.0.join("system/ui.json")
    }

    fn project(&self) -> PathBuf {
        self.0.join("project/ui.json")
    }

    fn launch(&self) -> Result<UiLayers, String> {
        let mut layers = UiLayers::default();
        layers.load(Some(self.system()), Some(self.project()), validate)?;
        Ok(layers)
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn panel(ui: &Value) -> Option<&Value> {
    ui.get("panels")?.get("weather")
}

fn validate(ui: &Value) -> Result<(), String> {
    if let Some(title) = panel(ui).and_then(|panel| panel.get("title")) {
        title.as_str().ok_or("Weather title must be text")?;
    }
    Ok(())
}

#[test]
fn overrides_inherit_individual_fields_after_restart_and_reset() -> Result<(), Box<dyn Error>> {
    let files = Files::new("inherit")?;
    let mut ui = files.launch()?;
    let system = parse(r#"{"panels":{"weather":{"title":"Sky","visible":true}}}"#)?;
    let project = parse(r#"{"panels":{"weather":{"title":"Dusk"}}}"#)?;
    let preview = ui.edit("system", &system, true, validate)?;
    assert_eq!(panel(&preview), panel(&system));
    assert_eq!(ui.effective(), UiLayers::default().effective());
    assert_eq!(fs::read_dir(&files.0)?.count(), 0);

    ui.edit("system", &system, false, validate)?;
    ui.edit(
        "session",
        &parse(r#"{"panels":{"weather":{"visible":false}}}"#)?,
        false,
        validate,
    )?;
    ui.edit("project", &project, false, validate)?;
    assert_eq!(
        panel(ui.effective()),
        Some(&parse(r#"{"title":"Dusk","visible":false}"#)?)
    );
    let description = ui.describe();
    let origins = description.get("origins").ok_or("missing origins")?;
    assert_eq!(
        panel(origins),
        Some(&parse(r#"{"title":"project","visible":"session"}"#)?)
    );
    assert_eq!(parse(&fs::read_to_string(files.project())?)?, project);

    let mut restarted = files.launch()?;
    assert_eq!(
        panel(restarted.effective()),
        Some(&parse(r#"{"title":"Dusk","visible":true}"#)?)
    );
    let reset = parse(r#"{"panels":{"weather":{"title":null}}}"#)?;
    restarted.edit("project", &reset, false, validate)?;
    assert_eq!(parse(&fs::read_to_string(files.project())?)?, object([]));
    assert_eq!(panel(files.launch()?.effective()), panel(&system));
    Ok(())
}

#[test]
fn save_promotes_only_session_fields_and_respects_project_precedence() -> Result<(), Box<dyn Error>>
{
    let files = Files::new("save")?;
    let mut ui = files.launch()?;
    let project = parse(r#"{"panels":{"weather":{"title":"Rain"}}}"#)?;
    let session = parse(r#"{"panels":{"weather":{"title":"Cloud","visible":false}}}"#)?;
    ui.edit("project", &project, false, validate)?;
    ui.edit("session", &session, false, validate)?;
    ui.save("system", validate)?;
    assert_eq!(parse(&fs::read_to_string(files.system())?)?, session);
    assert_eq!(parse(&fs::read_to_string(files.project())?)?, project);
    assert_eq!(
        panel(ui.effective()),
        Some(&parse(r#"{"title":"Rain","visible":false}"#)?)
    );
    assert_eq!(ui.effective(), files.launch()?.effective());
    Ok(())
}

#[test]
fn a_higher_override_cannot_hide_invalid_saved_data() -> Result<(), Box<dyn Error>> {
    let files = Files::new("masked")?;
    let mut ui = files.launch()?;
    let project = parse(r#"{"panels":{"weather":{"title":"Clear"}}}"#)?;
    ui.edit("project", &project, false, validate)?;
    let invalid = parse(r#"{"panels":{"weather":{"title":77}}}"#)?;
    let result = ui.edit("system", &invalid, false, validate);
    assert!(result.is_err_and(|error| error.contains("Weather title must be text")));
    assert!(!files.system().exists());
    assert_eq!(panel(ui.effective()), panel(&project));
    Ok(())
}

#[test]
fn failed_writes_and_reload_keep_the_session_and_external_edits() -> Result<(), Box<dyn Error>> {
    let files = Files::new("conflict")?;
    let mut ui = files.launch()?;
    let project = parse(r#"{"panels":{"weather":{"title":"Cloud"}}}"#)?;
    let session = parse(r#"{"panels":{"weather":{"visible":false}}}"#)?;
    ui.edit("project", &project, false, validate)?;
    ui.edit("session", &session, false, validate)?;
    let before = ui.describe();
    let duplicate = r#"{"panels":{"weather":{"title":"Storm","title":"Fog"}}}"#;
    fs::write(files.project(), duplicate)?;
    assert!(ui
        .reload(validate)
        .is_err_and(|error| error.contains("Duplicate UI key title")));
    assert!(ui.save("project", validate).is_err());
    assert_eq!(fs::read_to_string(files.project())?, duplicate);
    assert_eq!(ui.describe(), before);
    fs::write(files.project(), r#"{"panels":{"weather":{"title":"Fog"}}}"#)?;
    assert!(ui.save("project", validate).is_err());
    ui.reload(validate)?;
    assert_eq!(
        panel(ui.effective()).and_then(|panel| panel.get("title")),
        Some(&string("Fog"))
    );
    ui.save("project", validate)?;
    let restarted = files.launch()?;
    assert_eq!(
        panel(restarted.effective()),
        Some(&parse(r#"{"title":"Fog","visible":false}"#)?)
    );
    Ok(())
}
