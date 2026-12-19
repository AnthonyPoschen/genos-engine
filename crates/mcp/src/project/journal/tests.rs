#![expect(clippy::unwrap_used, reason = "a failed fixture stops the test")]

use super::{Journal, OpenMode, Record};
use crate::json::{self, Value};
use std::fs;
use std::path::PathBuf;

const BASE: &str =
    "name workshop\nkind rhai\nrhai absent.rhai\ncheckpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\n";
const EXTERNAL: &str =
    "name other\nkind rhai\nrhai absent.rhai\ncheckpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\n";

fn edit() -> Record {
    Record {
        revision: 7,
        saved_revision: 5,
        text: format!("{BASE}solid 7:3 2 0 0 0.3 1 4\n"),
        history: json::array(vec![json::string("client 1")]),
    }
}

struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("genos-journal-{name}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("main.scene"), BASE).unwrap();
        Self(root)
    }

    fn open(&self) -> Journal {
        Journal::new(&self.0, &self.0.join("main.scene"), OpenMode::Recover).unwrap()
    }

    fn recover(&self) -> Result<Record, String> {
        let journal = self.open();
        let base = fs::read_to_string(&journal.scene).unwrap();
        journal
            .load(&base, OpenMode::Recover)?
            .ok_or_else(|| "missing recovery".into())
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn recovery_resolves_a_save_interrupted_before_or_after_the_scene_rename() {
    let project = Project::new("interrupted");
    let journal = project.open();
    let record = edit();
    journal.store(BASE, &record).unwrap();
    journal.write(BASE, &record, super::Phase::Saving).unwrap();

    let before = project.recover().unwrap();
    assert_eq!(before.saved_revision, 5);
    assert_eq!(before.text, record.text);
    assert_eq!(fs::read_to_string(&journal.scene).unwrap(), BASE);

    journal.write(BASE, &record, super::Phase::Saving).unwrap();
    genos_scene_lib::replace_scene_text(&journal.scene, &record.text).unwrap();
    let after = project.recover().unwrap();
    assert_eq!((after.saved_revision, after.revision), (7, 7));
    assert_eq!(after.history, json::array(vec![json::string("client 1")]));

    fs::write(&journal.scene, EXTERNAL).unwrap();
    let changed = project.recover().unwrap();
    assert_eq!(changed.text, EXTERNAL);
    assert_eq!(changed.history, Value::Null);
    assert_eq!((changed.saved_revision, changed.revision), (8, 8));
    assert_eq!(project.recover().unwrap().revision, 8);
}

#[test]
fn a_matching_external_edit_is_not_a_save() {
    let project = Project::new("external");
    let journal = project.open();
    let record = edit();
    journal.store(BASE, &record).unwrap();
    fs::write(&journal.scene, &record.text).unwrap();
    let error = project.recover().unwrap_err();
    assert!(error.contains("changed on disk"), "{error}");
    assert!(error.contains(journal.path.to_str().unwrap()));
    fs::write(&journal.scene, BASE).unwrap();
    assert_eq!(project.recover().unwrap().saved_revision, 5);
}

#[cfg(unix)]
#[test]
fn a_failed_save_keeps_the_edit_and_cancels_the_save_intent() {
    let project = Project::new("readonly");
    let journal = project.open();
    let record = edit();
    journal.store(BASE, &record).unwrap();
    let permissions = journal.scene.metadata().unwrap().permissions();
    let mut readonly = permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&journal.scene, readonly).unwrap();
    let error = journal.save(BASE, &record).unwrap_err();
    assert!(error.contains("read-only"), "{error}");
    assert_eq!(fs::read_to_string(&journal.scene).unwrap(), BASE);

    fs::set_permissions(&journal.scene, permissions).unwrap();
    fs::write(&journal.scene, &record.text).unwrap();
    assert!(project.recover().unwrap_err().contains("conflict"));
    fs::write(&journal.scene, BASE).unwrap();
    assert_eq!(project.recover().unwrap().text, record.text);
}

#[test]
fn recovery_rejects_incompatible_or_corrupt_snapshots_without_rewriting_them() {
    let project = Project::new("format");
    let journal = project.open();
    journal.store(BASE, &edit()).unwrap();
    let original = fs::read_to_string(&journal.path).unwrap();
    for (from, to, reason) in [
        (r#""schema":1"#, r#""schema":2"#, "schema"),
        ("main.scene", "other.scene", "scene path"),
        ("client 1", "client 2", "checksum"),
    ] {
        let corrupt = original.replace(from, to);
        fs::write(&journal.path, &corrupt).unwrap();
        let error = project.recover().unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert_eq!(fs::read_to_string(&journal.path).unwrap(), corrupt);
    }
}

#[cfg(unix)]
#[test]
fn redirected_recovery_and_scene_paths_cannot_overwrite_other_files() {
    use std::os::unix::fs::symlink;

    let project = Project::new("symlink");
    let other = Project::new("target");
    let target = other.0.join("main.scene");
    let journal = project.open();
    let dir = project.0.join("genos-debug/project-server");
    fs::remove_dir(&dir).unwrap();
    symlink(&other.0, &dir).unwrap();
    assert!(journal.store(BASE, &edit()).is_err());
    assert_eq!(fs::read_dir(&other.0).unwrap().count(), 1);
    fs::remove_file(&dir).unwrap();

    let journal = project.open();
    journal.store(BASE, &edit()).unwrap();
    fs::remove_file(&journal.scene).unwrap();
    symlink(&target, &journal.scene).unwrap();
    assert!(journal.save(BASE, &edit()).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), BASE);
}
