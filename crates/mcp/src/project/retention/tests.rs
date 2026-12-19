use super::{lock, now, HistorySettings, ProjectScene, Value};
use crate::json::{object, parse, string};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Scenes(PathBuf);

impl Scenes {
    fn create(name: &str) -> Result<Self, String> {
        let path = std::env::temp_dir().join(format!("history-{name}-{}", std::process::id()));
        fs::create_dir(&path).map_err(|e| e.to_string())?;
        let fixture = Self(path);
        for scene in ["home", "active", "saved", "dirty"] {
            fs::write(fixture.0.join(format!("{scene}.scene")),format!("name {scene}\nkind stress\ncheckpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\nsolid 1:1 2 0 0 0 2 4\n")).map_err(|e|e.to_string())?;
        }
        Ok(fixture)
    }
    fn open(&self) -> Result<ProjectScene, String> {
        ProjectScene::open(&self.0.join("home.scene"))
    }
}

impl Drop for Scenes {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn count(value: &Value, key: &str) -> Result<usize, String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(<[Value]>::len)
        .ok_or_else(|| format!("missing {key}"))
}

#[test]
fn idle_sweep_drops_only_unused_clean_documents_and_their_private_views() -> Result<(), String> {
    let files = Scenes::create("unload")?;
    let project = files.open()?;
    let client = project.connect();
    client.update_history(&parse(r#"{"idle_minutes":1}"#)?)?;
    client.execute("scene.open", &object([("path", string("active.scene"))]))?;
    client.execute(
        "set_object",
        &parse(r#"{"scene":"dirty.scene","handle":"solid:1","height":7,"expected_revision":1}"#)?,
    )?;
    client.execute("set_object",&parse(r#"{"scene":"saved.scene","handle":"solid:1","height":3,"expected_revision":1,"request_id":"old"}"#)?)?;
    client.execute(
        "scene.save",
        &parse(r#"{"scene":"saved.scene","expected_revision":2}"#)?,
    )?;
    assert_eq!(count(&client.history_status(), "documents")?, 4);
    let after = Instant::now() + Duration::from_secs(61);
    project.maintain_at(after, now());
    assert_eq!(count(&client.history_status(), "documents")?, 3);
    assert_eq!(count(&client.snapshot(), "views")?, 2);
    assert!(client.picture(Some("dirty.scene"))?.dirty);
    assert_eq!(client.picture(None)?.name, "active");
    let checkpoint = project.checkpoint()?;
    let restored = ProjectScene::resume(&files.0, &files.0.join("home.scene"), &checkpoint)?;
    let other = restored.connect();
    other.restore(&client.snapshot())?;
    let receipt = other.execute(
        "scene.request_status",
        &parse(r#"{"scene":"saved.scene","request_id":"old"}"#)?,
    )?;
    assert_eq!(receipt.get("revision").and_then(Value::as_u64), Some(2));
    assert_eq!(
        other
            .picture(Some("saved.scene"))?
            .scene
            .solid(0)
            .height
            .to_bits(),
        3_f32.to_bits()
    );
    Ok(())
}

#[test]
fn activity_expires_by_disconnect_and_age_while_undo_and_receipts_survive() -> Result<(), String> {
    let files = Scenes::create("disconnect")?;
    let project = files.open()?;
    let observer = project.connect_as("author".into());
    observer.update_history(&parse(
        r#"{"activity_minutes":3,"disconnected_minutes":1}"#,
    )?)?;
    let update =
        parse(r#"{"handle":"solid:1","height":7,"expected_revision":1,"request_id":"known"}"#)?;
    let agent = project.connect_as("visitor".into());
    agent.execute("set_object", &update)?;
    assert!(agent.execute("set_object", &update).is_err());
    assert_eq!(count(&observer.history_status(), "activity")?, 1);
    let resumed = project.connect_as("visitor".into());
    drop(agent);
    project.maintain_at(Instant::now(), now() + 61);
    assert_eq!(count(&observer.history_status(), "activity")?, 1);
    drop(resumed);
    observer.execute(
        "set_object",
        &parse(r#"{"handle":"solid:1","height":8,"expected_revision":2}"#)?,
    )?;
    project.checkpoint()?;
    let reopened = files.open()?;
    let viewer = reopened.connect_as("author".into());
    let status = viewer.history_status();
    let events = status
        .get("activity")
        .and_then(Value::as_array)
        .ok_or("missing activity")?;
    assert_eq!(events.len(), 2);
    assert_eq!(
        events[1].get("connected").and_then(Value::as_bool),
        Some(false)
    );
    assert_eq!(events[1].get("fields"), Some(&parse(r#"["height"]"#)?));
    reopened.maintain_at(Instant::now(), now() + 61);
    assert_eq!(count(&viewer.history_status(), "activity")?, 1);
    reopened.maintain_at(Instant::now(), now() + 181);
    assert_eq!(count(&viewer.history_status(), "activity")?, 0);
    let known = viewer.execute("scene.request_status", &parse(r#"{"request_id":"known"}"#)?)?;
    assert_eq!(known.get("revision").and_then(Value::as_u64), Some(2));
    viewer.execute("scene.undo", &parse(r#"{"expected_revision":3}"#)?)?;
    assert_eq!(
        viewer.picture(None)?.scene.solid(0).height.to_bits(),
        7_f32.to_bits()
    );
    Ok(())
}

#[test]
fn settings_conflict_or_failed_write_preserves_undo_and_previous_limits() -> Result<(), String> {
    let files = Scenes::create("conflict")?;
    let project = files.open()?;
    let client = project.connect();
    for (rev, height) in [(1, 6), (2, 7)] {
        client.execute(
            "set_object",
            &parse(&format!(
                r#"{{"handle":"solid:1","height":{height},"expected_revision":{rev}}}"#
            ))?,
        )?;
    }
    client.update_history(&parse(r#"{"undo_limit":9}"#)?)?;
    let file = files.0.join(".genos/history.json");
    fs::write(&file, r#"{"undo_limit":77}"#).map_err(|e| e.to_string())?;
    assert!(client
        .update_history(&parse(r#"{"undo_limit":1}"#)?)
        .is_err());
    assert_eq!(lock(&project.retention).settings.undo_limit, 9);
    assert_eq!(HistorySettings::load(&files.0)?.undo_limit, 77);
    for rev in [3, 4] {
        client.execute(
            "scene.undo",
            &object([("expected_revision", crate::json::int(rev))]),
        )?;
    }
    assert_eq!(
        client.picture(None)?.scene.solid(0).height.to_bits(),
        4_f32.to_bits()
    );
    Ok(())
}
